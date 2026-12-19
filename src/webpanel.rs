//! Web panel management for the terminal: one-step enabling with automatic
//! public address, port, secret panel path, login code and HTTPS; the Web
//! Panel menu (port, login, path, certificate, IP restrictions, start/stop)
//! and the installation summary.
//!
//! Every change goes through [`apply`]: validate, check the port, make sure
//! the certificate matches the address, save, restart, then verify the
//! local HTTPS path. A failed restart restores the previous configuration.

use std::net::IpAddr;
use std::path::Path;

use crate::app::exit;
use crate::cli_i18n::Lang;
use crate::config::{Config, TlsMode, WebConfig};
use crate::console::palette;
use crate::netdetect;
use crate::ops;
use crate::tui::{self, Tone, item, ltr, out, rtl, t};

pub const DEFAULT_PORT: u16 = 7780;

// ------------------------------------------------------------------ access

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    Restricted,
    Localhost,
}

pub fn access(w: &WebConfig) -> Access {
    if w.allowed_sources.iter().any(|n| n.prefix_len() == 0) {
        Access::Public
    } else if !w.allowed_sources.is_empty()
        && w.allowed_sources.iter().all(|n| n.addr().is_loopback())
    {
        Access::Localhost
    } else {
        Access::Restricted
    }
}

fn unspecified_for(host: &str) -> IpAddr {
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        IpAddr::from([0u16; 8])
    } else {
        IpAddr::from([0u8, 0, 0, 0])
    }
}

/// Reachable from every address; authentication still applies.
pub fn make_public(w: &mut WebConfig) {
    if !w.bind.is_unspecified() {
        w.bind = unspecified_for(&w.public_host);
    }
    w.allowed_sources = vec![
        "0.0.0.0/0".parse().expect("static cidr"),
        "::/0".parse().expect("static cidr"),
    ];
    w.allow_internet = true;
}

pub fn make_restricted(w: &mut WebConfig, nets: Vec<ipnet::IpNet>) {
    if w.bind.is_loopback() {
        w.bind = unspecified_for(&w.public_host);
    }
    w.allow_internet = nets.iter().any(|n| n.prefix_len() == 0);
    w.allowed_sources = nets;
}

/// Loopback only (reach it through an SSH tunnel).
pub fn make_localhost(w: &mut WebConfig) {
    w.bind = IpAddr::from([127u8, 0, 0, 1]);
    w.public_host = "127.0.0.1".into();
    w.allowed_sources = vec!["127.0.0.1/32".parse().expect("static cidr")];
    w.allow_internet = false;
}

// ------------------------------------------------------------------ path

const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";

/// 16 URL-safe characters from the OS CSPRNG (about 92 bits).
pub fn new_panel_path() -> Result<String, String> {
    let limit = 256 - 256 % ALPHABET.len();
    let mut s = String::with_capacity(16);
    while s.len() < 16 {
        let b = crate::secrets::random_bytes::<32>().map_err(|e| e.to_string())?;
        for x in b {
            if (x as usize) < limit && s.len() < 16 {
                s.push(ALPHABET[x as usize % ALPHABET.len()] as char);
            }
        }
    }
    Ok(s)
}

// ------------------------------------------------------------------ apply

#[derive(Default)]
pub struct Report {
    pub new_code: Option<String>,
    pub lab_ca: Option<std::path::PathBuf>,
    pub local_check: Option<Result<String, String>>,
    pub firewall: Option<String>,
    pub restarted: bool,
}

fn port_owned_by_us(old: &Config, new: &Config) -> bool {
    old.web.enabled && old.web.port == new.web.port && ops::service_active()
}

/// Validate, prepare the certificate, save, restart and verify.
pub fn apply(config_path: &Path, old: &Config, mut cfg: Config) -> Result<Report, String> {
    let mut rep = Report::default();
    cfg.validate().map_err(|e| e.to_string())?;
    if cfg.web.enabled
        && !port_owned_by_us(old, &cfg)
        && let Err(e) = ops::port_free(cfg.web.bind, cfg.web.port)
    {
        return Err(format!(
            "port {} is in use by another program ({e}); choose another port",
            cfg.web.port
        ));
    }
    if cfg.web.enabled {
        let host_ok = crate::tls::load_and_verify(
            &cfg.web.cert_path,
            &cfg.web.key_path,
            &cfg.web.public_host,
            crate::domain::UnixMillis::now(),
        )
        .is_ok();
        if !host_ok {
            match cfg.web.tls_mode {
                TlsMode::Lab => {
                    let f = ops::tls_lab(&mut cfg).map_err(|e| e.to_string())?;
                    rep.lab_ca = Some(f.ca_cert);
                }
                _ => {
                    return Err(
                        "the installed certificate does not cover this address; open Certificate to replace it"
                            .into(),
                    );
                }
            }
        } else if cfg.web.tls_mode == TlsMode::Lab {
            rep.lab_ca = Some(ops::tls_dir(&cfg).join("lab-ca.pem")).filter(|p| p.exists());
        }
        if !ops::pin_is_set(&cfg).map_err(|e| e.to_string())? {
            match ops::reset_pin(&cfg, None).map_err(|e| e.to_string())? {
                ops::NewPin::Generated(p) => rep.new_code = Some(p.as_str().to_string()),
                ops::NewPin::Custom => {}
            }
        }
    }
    ops::write_config(config_path, &cfg).map_err(|e| e.to_string())?;
    if ops::ivm_unit_installed() {
        if let Err(e) = ops::systemctl(&["restart", "ivm.service"]) {
            let _ = ops::write_config(config_path, old);
            let _ = ops::systemctl(&["restart", "ivm.service"]);
            return Err(format!(
                "the service did not restart ({e}); the previous settings were restored"
            ));
        }
        rep.restarted = true;
        if cfg.web.enabled {
            rep.local_check = Some(local_check_retry(&cfg));
        }
    }
    if cfg.web.enabled && access(&cfg.web) != Access::Localhost {
        rep.firewall = firewall_note(cfg.web.port);
    }
    Ok(rep)
}

fn local_check_retry(cfg: &Config) -> Result<String, String> {
    let mut last = Err(String::new());
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(750));
        last = ops::local_https_check(cfg);
        if last.is_ok() {
            break;
        }
    }
    last
}

/// Explain a host firewall that would block the panel. Nothing is changed.
pub fn firewall_note(port: u16) -> Option<String> {
    let ufw = std::process::Command::new("ufw")
        .arg("status")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string());
    if let Some(s) = ufw
        && s.contains("Status: active")
    {
        let allowed = s.lines().any(|l| {
            let l = l.trim_start();
            (l.starts_with(&format!("{port}/tcp")) || l.starts_with(&format!("{port} ")))
                && l.contains("ALLOW")
        });
        if !allowed {
            return Some(format!(
                "ufw is active and does not allow port {port}. To open it: sudo ufw allow {port}/tcp"
            ));
        }
        return None;
    }
    let firewalld = std::process::Command::new("firewall-cmd")
        .arg("--state")
        .output()
        .ok()
        .is_some_and(|o| o.status.success());
    if firewalld {
        let open = std::process::Command::new("firewall-cmd")
            .arg(format!("--query-port={port}/tcp"))
            .output()
            .ok()
            .is_some_and(|o| o.status.success());
        if !open {
            return Some(format!(
                "firewalld is active and port {port}/tcp is closed. To open it: sudo firewall-cmd --permanent --add-port={port}/tcp && sudo firewall-cmd --reload"
            ));
        }
    }
    None
}

// ------------------------------------------------------------------ enable

fn valid_host(lang: Lang) -> impl Fn(&str) -> Result<String, String> {
    move |a: &str| {
        let h = a.trim().trim_start_matches('[').trim_end_matches(']');
        let ok = crate::config::valid_public_host(h)
            && h.parse::<IpAddr>()
                .map_or(true, |ip| !ip.is_unspecified() && !ip.is_loopback());
        if ok {
            Ok(h.to_ascii_lowercase())
        } else {
            Err(rtl(
                lang,
                t(
                    lang,
                    "Enter this server's public IP address or a domain name, e.g. 203.0.113.10 or panel.example.com.",
                    "آدرس IP عمومی این سرور یا یک نام دامنه وارد کنید، مثلاً 203.0.113.10 یا panel.example.com.",
                ),
            ))
        }
    }
}

/// Public address for the URL: detected automatically, asked once if
/// detection fails. `None` when the operator cancels.
pub fn detect_host(lang: Lang, interactive: bool) -> Option<String> {
    if let Some(d) = netdetect::detect(true) {
        return Some(d.ip.to_string());
    }
    out(&tui::notice(
        Tone::Warn,
        &rtl(
            lang,
            t(
                lang,
                "The public address of this server could not be detected.",
                "آدرس عمومی این سرور شناسایی نشد.",
            ),
        ),
    ));
    if !interactive {
        return None;
    }
    tui::ask_valid(
        lang,
        "Public IP or domain",
        "IP عمومی یا دامنه",
        None,
        valid_host(lang),
    )
}

fn pick_port(old: &Config) -> u16 {
    let want = if old.web.port == 0 {
        DEFAULT_PORT
    } else {
        old.web.port
    };
    let any = IpAddr::from([0u8, 0, 0, 0]);
    if (old.web.enabled && ops::service_active() && old.web.port == want)
        || ops::port_free(any, want).is_ok()
    {
        return want;
    }
    (DEFAULT_PORT..=DEFAULT_PORT + 40)
        .find(|p| ops::port_free(any, *p).is_ok())
        .unwrap_or(want)
}

pub struct EnableOpts {
    pub host: Option<String>,
    pub assume_yes: bool,
    pub install: bool,
}

/// `ivm web enable` and the installer's "Enable Web Panel?" step.
/// Existing settings that work are kept: credentials, certificates, a
/// configured port and existing access restrictions on an enabled panel.
pub fn enable(config_path: &Path, lang: Lang, o: EnableOpts) -> u8 {
    let old = match Config::load(config_path) {
        Ok(c) => c,
        Err(e) => {
            out(&tui::notice(Tone::Bad, &e.to_string()));
            return exit::CONFIG;
        }
    };
    let interactive = tui::interactive();
    if old.web.enabled && !old.web.panel_path.is_empty() && o.host.is_none() {
        out(&summary(lang, &old, None, o.install));
        return exit::OK;
    }
    if !o.assume_yes {
        if !interactive {
            out("Use --yes to enable the web panel without a terminal.\n");
            return exit::CONFIG;
        }
        out(&tui::notice(
            Tone::Warn,
            &rtl(
                lang,
                t(
                    lang,
                    "The panel will open to all IP addresses over HTTPS, protected by a login code and rate limits.",
                    "پنل از همه آدرس‌ها از طریق HTTPS در دسترس خواهد بود و با کد ورود و محدودیت تلاش محافظت می‌شود.",
                ),
            ),
        ));
        match tui::yes_no(lang, "Enable Web Panel?", "پنل وب فعال شود؟", true) {
            Some(true) => {}
            _ => {
                out(&tui::notice(
                    Tone::Plain,
                    &rtl(
                        lang,
                        t(
                            lang,
                            "Skipped. Enable it later: sudo ivm > Web Panel",
                            "رد شد. بعداً از sudo ivm > پنل وب فعال کنید.",
                        ),
                    ),
                ));
                return exit::OK;
            }
        }
    }
    out(&tui::notice(
        Tone::Plain,
        &rtl(
            lang,
            t(
                lang,
                "Setting up the web panel…",
                "در حال راه‌اندازی پنل وب…",
            ),
        ),
    ));
    let host = match o.host {
        Some(h) => match valid_host(lang)(&h) {
            Ok(h) => h,
            Err(e) => {
                out(&tui::notice(Tone::Bad, &e));
                return exit::CONFIG;
            }
        },
        None => match detect_host(lang, interactive) {
            Some(h) => h,
            None => return exit::CONFIG,
        },
    };
    let mut cfg = old.clone();
    let keep_restrictions = old.web.enabled && access(&old.web) == Access::Restricted;
    cfg.web.public_host = host;
    cfg.web.port = pick_port(&old);
    if cfg.web.panel_path.is_empty() {
        match new_panel_path() {
            Ok(p) => cfg.web.panel_path = p,
            Err(e) => {
                out(&tui::notice(Tone::Bad, &e));
                return exit::INTERNAL;
            }
        }
    }
    if keep_restrictions {
        if cfg.web.bind.is_loopback() {
            cfg.web.bind = unspecified_for(&cfg.web.public_host);
        }
    } else {
        cfg.web.bind = unspecified_for(&cfg.web.public_host);
        make_public(&mut cfg.web);
    }
    cfg.web.enabled = true;
    match apply(config_path, &old, cfg.clone()) {
        Ok(rep) => {
            out(&summary(lang, &cfg, Some(&rep), o.install));
            exit::OK
        }
        Err(e) => {
            out(&tui::notice(Tone::Bad, &e));
            exit::CONFIG
        }
    }
}

/// The compact result screen (installation complete / panel ready).
pub fn summary(lang: Lang, cfg: &Config, rep: Option<&Report>, install: bool) -> String {
    let p = palette();
    let w = tui::width();
    let mut o = String::new();
    o.push_str(&tui::title(
        lang,
        if install {
            "IVM — Installation Complete"
        } else {
            "IVM — Web Panel Ready"
        },
        if install {
            "IVM — نصب کامل شد"
        } else {
            "IVM — پنل وب آماده است"
        },
    ));
    o.push_str(&tui::separator(w));
    let svc = if ops::service_active() {
        tui::tone(t(lang, "Running", "در حال اجرا"), Tone::Good)
    } else {
        tui::tone(t(lang, "Stopped", "متوقف"), Tone::Bad)
    };
    let mut items: Vec<(&str, &str, String)> = vec![
        ("Service", "سرویس", svc),
        (
            "Web Panel",
            "پنل وب",
            if cfg.web.enabled {
                tui::tone(t(lang, "Enabled", "فعال"), Tone::Good)
            } else {
                tui::tone(t(lang, "Disabled", "غیرفعال"), Tone::Bad)
            },
        ),
    ];
    if cfg.web.enabled {
        items.push(("Server IP", "IP سرور", ltr(&cfg.web.public_host)));
        items.push(("Panel Port", "پورت پنل", ltr(&cfg.web.port.to_string())));
        items.push((
            "Panel URL",
            "نشانی پنل",
            format!("{}{}{}", p.bold, ltr(&cfg.web.url()), p.reset),
        ));
        if let Some(code) = rep.and_then(|r| r.new_code.as_deref()) {
            items.push((
                "Login Code",
                "کد ورود",
                format!("{}{}{}{}", p.bold, p.bright, ltr(code), p.reset),
            ));
        }
        items.push(("Access", "دسترسی", access_label(lang, &cfg.web)));
        items.push((
            "HTTPS",
            "HTTPS",
            tui::tone(
                &format!(
                    "{} ({})",
                    t(lang, "Enabled", "فعال"),
                    tls_label(lang, cfg.web.tls_mode)
                ),
                Tone::Good,
            ),
        ));
    }
    items.push(("Management", "مدیریت", ltr("sudo ivm")));
    o.push_str(&tui::rows(lang, w, &items));
    o.push_str(&tui::separator(w));
    if let Some(r) = rep {
        if r.new_code.is_some() {
            o.push_str(&tui::notice(
                Tone::Warn,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Save your login code securely. It is shown only once.",
                        "کد ورود را در جای امن نگه دارید. فقط یک بار نمایش داده می‌شود.",
                    ),
                ),
            ));
        }
        match &r.local_check {
            Some(Ok(_)) => o.push_str(&tui::notice(
                Tone::Good,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Local HTTPS check passed. Outside access is not verified from here.",
                        "بررسی محلی HTTPS موفق بود. دسترسی از بیرون از اینجا بررسی نمی‌شود.",
                    ),
                ),
            )),
            Some(Err(e)) => o.push_str(&tui::notice(
                Tone::Bad,
                &format!(
                    "{} {}",
                    rtl(
                        lang,
                        t(
                            lang,
                            "Local HTTPS check failed:",
                            "بررسی محلی HTTPS ناموفق بود:"
                        )
                    ),
                    crate::redact::redact(e)
                ),
            )),
            None => {}
        }
        if let Some(f) = &r.firewall {
            o.push_str(&tui::notice(Tone::Warn, f));
        }
    }
    if cfg.web.enabled && cfg.web.tls_mode == TlsMode::Lab {
        o.push_str(&tui::notice(
            Tone::Plain,
            &rtl(
                lang,
                t(
                    lang,
                    "The certificate is issued by this server, not a public CA: the browser shows a warning once. For a trusted certificate: Web Panel > Certificate.",
                    "گواهی توسط خود سرور صادر شده و عمومی نیست؛ مرورگر یک بار هشدار می‌دهد. برای گواهی معتبر: پنل وب > گواهی.",
                ),
            ),
        ));
    }
    o
}

fn access_label(lang: Lang, w: &WebConfig) -> String {
    match access(w) {
        Access::Public => tui::tone(t(lang, "Public — all IPs", "عمومی — همه IPها"), Tone::Warn),
        Access::Restricted => format!(
            "{} ({})",
            t(lang, "Restricted", "محدود"),
            ltr(&w
                .allowed_sources
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "))
        ),
        Access::Localhost => t(lang, "Localhost only", "فقط localhost").to_string(),
    }
}

fn tls_label(lang: Lang, m: TlsMode) -> &'static str {
    match m {
        TlsMode::Lab => t(lang, "local certificate", "گواهی محلی"),
        TlsMode::Import => t(lang, "imported certificate", "گواهی واردشده"),
        TlsMode::Acme => t(lang, "Let's Encrypt", "Let's Encrypt"),
    }
}

// ------------------------------------------------------------------ menu

fn header(lang: Lang, cfg: &Config) -> String {
    let w = tui::width();
    let p = palette();
    let running = cfg.web.enabled && ops::service_active();
    let status = if running {
        tui::tone(t(lang, "● Running", "● در حال اجرا"), Tone::Good)
    } else {
        tui::tone(t(lang, "● Stopped", "● متوقف"), Tone::Bad)
    };
    let mut items: Vec<(&str, &str, String)> = vec![("Status", "وضعیت", status)];
    items.push((
        "Panel URL",
        "نشانی پنل",
        if cfg.web.enabled {
            format!("{}{}{}", p.bold, ltr(&cfg.web.url()), p.reset)
        } else {
            "—".into()
        },
    ));
    items.push(("Port", "پورت", ltr(&cfg.web.port.to_string())));
    items.push((
        "Panel Path",
        "مسیر پنل",
        if cfg.web.panel_path.is_empty() {
            tui::tone(t(lang, "/ (none)", "/ (ندارد)"), Tone::Warn)
        } else {
            ltr(&format!("/{}/", cfg.web.panel_path))
        },
    ));
    items.push(("Access", "دسترسی", access_label(lang, &cfg.web)));
    items.push((
        "TLS",
        "TLS",
        match ops::cert_summary(cfg) {
            Ok(_) => tui::tone(
                &format!(
                    "{} ({})",
                    t(lang, "Enabled", "فعال"),
                    tls_label(lang, cfg.web.tls_mode)
                ),
                Tone::Good,
            ),
            Err(_) if cfg.web.enabled => {
                tui::tone(t(lang, "Certificate problem", "مشکل گواهی"), Tone::Bad)
            }
            Err(_) => "—".into(),
        },
    ));
    items.push((
        "Login",
        "ورود",
        match ops::credential_kind(cfg) {
            Some(crate::auth::pin::CredentialKind::Password) => {
                t(lang, "Password configured", "رمز عبور تنظیم شده").to_string()
            }
            Some(crate::auth::pin::CredentialKind::Code { length }) => {
                if lang == Lang::Fa {
                    rtl(lang, &format!("کد ورود {length} رقمی تنظیم شده"))
                } else {
                    format!("{length}-digit code configured")
                }
            }
            None => tui::tone(t(lang, "Not set", "تنظیم نشده"), Tone::Warn),
        },
    ));
    let mut o = tui::title(lang, "Web Panel", "پنل وب");
    o.push_str(&tui::separator(w));
    o.push_str(&tui::rows(lang, w, &items));
    o.push_str(&tui::separator(w));
    o
}

/// Result of a menu action: show a message and wait, or redraw at once.
enum Done {
    Wait,
    Redraw,
}

pub fn menu(config_path: &Path, lang: Lang) -> u8 {
    let mut flash: Option<String> = None;
    loop {
        let cfg = match Config::load(config_path) {
            Ok(c) => c,
            Err(e) => {
                out(&tui::notice(Tone::Bad, &e.to_string()));
                return exit::CONFIG;
            }
        };
        tui::clear();
        out(&header(lang, &cfg));
        if let Some(f) = flash.take() {
            out(&f);
        }
        let legacy = cfg.web.enabled && cfg.web.panel_path.is_empty();
        let stop = if cfg.web.enabled {
            item(
                "8",
                "Stop Panel",
                "Disable web dashboard",
                "توقف پنل",
                "غیرفعال‌کردن داشبورد",
            )
        } else {
            item(
                "8",
                "Start Panel",
                "Enable web dashboard",
                "شروع پنل",
                "فعال‌کردن داشبورد",
            )
        };
        let mut items = vec![
            item(
                "1",
                "Panel Port",
                "Change listening port",
                "پورت پنل",
                "تغییر پورت",
            ),
            item(
                "2",
                "New Login Code",
                "Generate new access code",
                "کد ورود جدید",
                "ساخت کد تازه",
            ),
            item(
                "3",
                "Custom Password",
                "Set a secure password",
                "رمز دلخواه",
                "تنظیم رمز امن",
            ),
            item(
                "4",
                "Panel Path",
                "Change or regenerate",
                "مسیر پنل",
                "تغییر یا ساخت دوباره",
            ),
            item(
                "5",
                "Certificate",
                "HTTPS settings",
                "گواهی",
                "تنظیمات HTTPS",
            ),
            item(
                "6",
                "IP Restrictions",
                "Public or restricted",
                "محدودیت IP",
                "عمومی یا محدود",
            ),
            item(
                "7",
                "Restart Panel",
                "Restart web dashboard",
                "راه‌اندازی دوباره",
                "ری‌استارت داشبورد",
            ),
            stop,
            item(
                "9",
                "Advanced",
                "Bind address and hostname",
                "پیشرفته",
                "آدرس اتصال و نام میزبان",
            ),
        ];
        if legacy {
            items.push(item(
                "10",
                "Quick Setup",
                "Public IP, access, secret path",
                "راه‌اندازی سریع",
                "IP عمومی، دسترسی، مسیر مخفی",
            ));
        }
        items.push(item("0", "Back", "", "بازگشت", ""));
        let w = tui::width();
        out(&tui::menu(lang, w, &items));
        let keys: Vec<&str> = items.iter().map(|i| i.key).collect();
        let r = match tui::choose(lang, &keys).as_str() {
            "0" => return exit::OK,
            "1" => change_port(config_path, lang, &cfg),
            "2" => new_code(&cfg, lang),
            "3" => custom_password(&cfg, lang),
            "4" => path_menu(config_path, lang, &cfg),
            "5" => cert_menu(config_path, lang),
            "6" => access_menu(config_path, lang, &cfg),
            "7" => restart(lang),
            "8" if cfg.web.enabled => stop_panel(config_path, lang),
            "8" => start_panel(config_path, lang, &cfg),
            "9" => advanced_menu(config_path, lang, &cfg),
            "10" => {
                quick_setup(config_path, lang, &cfg);
                Done::Wait
            }
            _ => Done::Redraw,
        };
        if let Done::Wait = r {
            tui::pause(lang);
        }
        let _ = flash.take();
    }
}

fn report(lang: Lang, r: Result<Report, String>, cfg_after: Option<&Config>) -> Done {
    match r {
        Ok(rep) => {
            out(&tui::notice(
                Tone::Good,
                &rtl(lang, t(lang, "Saved and applied.", "ذخیره و اعمال شد.")),
            ));
            if let Some(c) = cfg_after.filter(|c| c.web.enabled) {
                out(&tui::rows(
                    lang,
                    tui::width(),
                    &[("Panel URL", "نشانی پنل", ltr(&c.web.url()))],
                ));
            }
            if let Some(code) = &rep.new_code {
                out(&tui::rows(
                    lang,
                    tui::width(),
                    &[("Login Code", "کد ورود", ltr(code))],
                ));
            }
            match &rep.local_check {
                Some(Ok(_)) => out(&tui::notice(
                    Tone::Good,
                    &rtl(
                        lang,
                        t(
                            lang,
                            "Local HTTPS check passed.",
                            "بررسی محلی HTTPS موفق بود.",
                        ),
                    ),
                )),
                Some(Err(e)) => out(&tui::notice(
                    Tone::Bad,
                    &format!(
                        "{} {}",
                        rtl(
                            lang,
                            t(
                                lang,
                                "Local HTTPS check failed:",
                                "بررسی محلی HTTPS ناموفق بود:"
                            )
                        ),
                        crate::redact::redact(e)
                    ),
                )),
                None => {}
            }
            if let Some(f) = &rep.firewall {
                out(&tui::notice(Tone::Warn, f));
            }
        }
        Err(e) => out(&tui::notice(Tone::Bad, &e)),
    }
    Done::Wait
}

fn change_port(config_path: &Path, lang: Lang, cfg: &Config) -> Done {
    let Some(port) = tui::ask_valid(
        lang,
        "New port (1-65535)",
        "پورت جدید (۱ تا ۶۵۵۳۵)",
        Some(&cfg.web.port.to_string()),
        |a| {
            a.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| {
                rtl(
                    lang,
                    t(
                        lang,
                        "Enter a number from 1 to 65535.",
                        "عددی بین ۱ و ۶۵۵۳۵ وارد کنید.",
                    ),
                )
            })
        },
    ) else {
        return Done::Redraw;
    };
    if port == cfg.web.port {
        return Done::Redraw;
    }
    let mut new = cfg.clone();
    new.web.port = port;
    let r = apply(config_path, cfg, new.clone());
    report(lang, r, Some(&new))
}

fn new_code(cfg: &Config, lang: Lang) -> Done {
    if tui::yes_no(
        lang,
        "Generate a new login code? All browsers will be signed out.",
        "کد ورود جدید ساخته شود؟ همه مرورگرها خارج می‌شوند.",
        true,
    ) != Some(true)
    {
        return Done::Redraw;
    }
    match ops::reset_pin(cfg, None) {
        Ok(ops::NewPin::Generated(p)) => {
            out(&tui::rows(
                lang,
                tui::width(),
                &[(
                    "Login Code",
                    "کد ورود",
                    format!("{}{}{}", palette().bold, ltr(p.as_str()), palette().reset),
                )],
            ));
            out(&tui::notice(
                Tone::Warn,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Shown once. All sessions were signed out.",
                        "فقط یک بار نمایش داده می‌شود. همه نشست‌ها بسته شدند.",
                    ),
                ),
            ));
        }
        Ok(ops::NewPin::Custom) => {}
        Err(e) => out(&tui::notice(Tone::Bad, &e.to_string())),
    }
    Done::Wait
}

fn custom_password(cfg: &Config, lang: Lang) -> Done {
    out(&tui::notice(
        Tone::Plain,
        &rtl(
            lang,
            t(
                lang,
                "At least 10 characters, or a code of at least 8 digits. Input is hidden.",
                "دست‌کم ۱۰ نویسه، یا کدی با دست‌کم ۸ رقم. ورودی نمایش داده نمی‌شود.",
            ),
        ),
    ));
    for _ in 0..3 {
        match ops::prompt_custom_pin(
            t(lang, "  New password: ", "  رمز جدید: "),
            t(lang, "  Repeat password: ", "  تکرار رمز: "),
        ) {
            Ok(p) => {
                return match ops::reset_pin(cfg, Some(p)) {
                    Ok(_) => {
                        out(&tui::notice(
                            Tone::Good,
                            &rtl(
                                lang,
                                t(
                                    lang,
                                    "Password set. All sessions were signed out.",
                                    "رمز تنظیم شد. همه نشست‌ها بسته شدند.",
                                ),
                            ),
                        ));
                        Done::Wait
                    }
                    Err(e) => {
                        out(&tui::notice(Tone::Bad, &e.to_string()));
                        Done::Wait
                    }
                };
            }
            Err(e) if e == "mismatch" => out(&tui::notice(
                Tone::Warn,
                &rtl(
                    lang,
                    t(
                        lang,
                        "The entries differ. Try again.",
                        "دو ورودی یکسان نیستند. دوباره امتحان کنید.",
                    ),
                ),
            )),
            Err(e) => out(&tui::notice(Tone::Warn, &e)),
        }
    }
    out(&tui::notice(
        Tone::Plain,
        &rtl(lang, t(lang, "Nothing was changed.", "چیزی تغییر نکرد.")),
    ));
    Done::Wait
}

fn sub(lang: Lang, en: &'static str, fa: &'static str, items: &[crate::tui::Item]) -> String {
    tui::clear();
    out(&tui::title(lang, en, fa));
    out(&tui::separator(tui::width()));
    out(&tui::menu(lang, tui::width(), items));
    let keys: Vec<&str> = items.iter().map(|i| i.key).collect();
    tui::choose(lang, &keys)
}

fn path_menu(config_path: &Path, lang: Lang, cfg: &Config) -> Done {
    let c = sub(
        lang,
        "Panel Path",
        "مسیر پنل",
        &[
            item(
                "1",
                "Regenerate",
                "New random path",
                "ساخت دوباره",
                "مسیر تصادفی تازه",
            ),
            item(
                "2",
                "Custom Path",
                "Choose your own",
                "مسیر دلخواه",
                "انتخاب مسیر",
            ),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let path = match c.as_str() {
        "1" => match new_panel_path() {
            Ok(p) => p,
            Err(e) => {
                out(&tui::notice(Tone::Bad, &e));
                return Done::Wait;
            }
        },
        "2" => match tui::ask_valid(
            lang,
            "Path (8-64 letters, digits, - or _)",
            "مسیر (۸ تا ۶۴ حرف، رقم، - یا _)",
            None,
            |a| crate::config::normalize_panel_path(a).map_err(str::to_string),
        ) {
            Some(p) => p,
            None => return Done::Redraw,
        },
        _ => return Done::Redraw,
    };
    let mut new = cfg.clone();
    new.web.panel_path = path;
    let r = apply(config_path, cfg, new.clone());
    out(&tui::notice(
        Tone::Plain,
        &rtl(
            lang,
            t(
                lang,
                "The old address stops working; bookmarks need the new URL.",
                "نشانی قبلی دیگر کار نمی‌کند؛ نشانی جدید را ذخیره کنید.",
            ),
        ),
    ));
    report(lang, r, Some(&new))
}

fn parse_nets(lang: Lang) -> impl Fn(&str) -> Result<Vec<ipnet::IpNet>, String> {
    move |a: &str| {
        let mut v = Vec::new();
        for part in a.split([',', ' ']).filter(|s| !s.is_empty()) {
            let net = part
                .parse::<ipnet::IpNet>()
                .or_else(|_| part.parse::<IpAddr>().map(ipnet::IpNet::from))
                .map_err(|_| {
                    format!(
                        "{} {part}",
                        rtl(
                            lang,
                            t(
                                lang,
                                "Not an IP address or network:",
                                "آدرس یا شبکه نامعتبر:"
                            )
                        )
                    )
                })?;
            v.push(net.trunc());
        }
        if v.is_empty() {
            Err(rtl(
                lang,
                t(
                    lang,
                    "Enter at least one address.",
                    "دست‌کم یک آدرس وارد کنید.",
                ),
            ))
        } else {
            Ok(v)
        }
    }
}

fn access_menu(config_path: &Path, lang: Lang, cfg: &Config) -> Done {
    let c = sub(
        lang,
        "IP Restrictions",
        "محدودیت IP",
        &[
            item(
                "1",
                "Public Access",
                "All IP addresses",
                "دسترسی عمومی",
                "همه آدرس‌ها",
            ),
            item(
                "2",
                "Restricted",
                "Custom networks",
                "محدود",
                "شبکه‌های دلخواه",
            ),
            item(
                "3",
                "Localhost Only",
                "SSH tunnel",
                "فقط localhost",
                "تونل SSH",
            ),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let mut new = cfg.clone();
    match c.as_str() {
        "1" => {
            out(&tui::notice(
                Tone::Warn,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Anyone can open the login page. Keep a strong login code.",
                        "هر کسی می‌تواند صفحه ورود را باز کند. کد ورود قوی نگه دارید.",
                    ),
                ),
            ));
            if tui::yes_no(
                lang,
                "Allow all IP addresses?",
                "همه آدرس‌ها مجاز شوند؟",
                true,
            ) != Some(true)
            {
                return Done::Redraw;
            }
            if new.web.public_host == "127.0.0.1" {
                match detect_host(lang, true) {
                    Some(h) => new.web.public_host = h,
                    None => return Done::Wait,
                }
            }
            new.web.bind = unspecified_for(&new.web.public_host);
            make_public(&mut new.web);
        }
        "2" => {
            let Some(nets) = tui::ask_valid(
                lang,
                "Allowed IPs or networks, comma separated",
                "IPها یا شبکه‌های مجاز، جدا با کاما",
                None,
                parse_nets(lang),
            ) else {
                return Done::Redraw;
            };
            if new.web.public_host == "127.0.0.1" {
                match detect_host(lang, true) {
                    Some(h) => new.web.public_host = h,
                    None => return Done::Wait,
                }
            }
            make_restricted(&mut new.web, nets);
        }
        "3" => make_localhost(&mut new.web),
        _ => return Done::Redraw,
    }
    let r = apply(config_path, cfg, new.clone());
    report(lang, r, Some(&new))
}

fn restart(lang: Lang) -> Done {
    match ops::systemctl(&["restart", "ivm.service"]) {
        Ok(_) => out(&tui::notice(
            Tone::Good,
            &rtl(lang, t(lang, "Restarted.", "دوباره راه‌اندازی شد.")),
        )),
        Err(e) => out(&tui::notice(Tone::Bad, &e)),
    }
    Done::Wait
}

fn stop_panel(config_path: &Path, lang: Lang) -> Done {
    if tui::yes_no(
        lang,
        "Stop the web panel? Monitoring keeps running.",
        "پنل وب متوقف شود؟ پایش ادامه می‌یابد.",
        false,
    ) != Some(true)
    {
        return Done::Redraw;
    }
    crate::menu::web_disable(config_path);
    Done::Wait
}

fn start_panel(config_path: &Path, lang: Lang, cfg: &Config) -> Done {
    if cfg.web.public_host == "127.0.0.1" && access(&cfg.web) == Access::Localhost {
        // Never configured for browsers: run the full automatic setup.
        enable(
            config_path,
            lang,
            EnableOpts {
                host: None,
                assume_yes: false,
                install: false,
            },
        );
        return Done::Wait;
    }
    let mut new = cfg.clone();
    new.web.enabled = true;
    let r = apply(config_path, cfg, new.clone());
    report(lang, r, Some(&new))
}

/// Migration for panels set up by earlier releases: detected public
/// address, public access and a secret path. Credentials, certificate and
/// port are kept. Asked explicitly; never done during an upgrade.
fn quick_setup(config_path: &Path, lang: Lang, cfg: &Config) {
    out(&tui::notice(
        Tone::Warn,
        &rtl(
            lang,
            t(
                lang,
                "This opens the panel to all IP addresses under a new secret path.",
                "این کار پنل را با یک مسیر مخفی جدید به روی همه آدرس‌ها باز می‌کند.",
            ),
        ),
    ));
    if tui::yes_no(lang, "Continue?", "ادامه؟", true) != Some(true) {
        return;
    }
    let mut new = cfg.clone();
    if let Some(h) = detect_host(lang, true) {
        new.web.public_host = h;
    } else {
        return;
    }
    if new.web.panel_path.is_empty() {
        match new_panel_path() {
            Ok(p) => new.web.panel_path = p,
            Err(e) => {
                out(&tui::notice(Tone::Bad, &e));
                return;
            }
        }
    }
    new.web.bind = unspecified_for(&new.web.public_host);
    make_public(&mut new.web);
    match apply(config_path, cfg, new.clone()) {
        Ok(rep) => out(&summary(lang, &new, Some(&rep), false)),
        Err(e) => out(&tui::notice(Tone::Bad, &e)),
    }
}

fn advanced_menu(config_path: &Path, lang: Lang, cfg: &Config) -> Done {
    let c = sub(
        lang,
        "Advanced",
        "پیشرفته",
        &[
            item(
                "1",
                "Bind Address",
                "Listening interface",
                "آدرس اتصال",
                "رابط شنود",
            ),
            item(
                "2",
                "Public Hostname",
                "IP or domain in the URL",
                "نام میزبان",
                "IP یا دامنه در نشانی",
            ),
            item(
                "3",
                "Detect Address",
                "Find public IP again",
                "شناسایی آدرس",
                "یافتن دوباره IP عمومی",
            ),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let mut new = cfg.clone();
    match c.as_str() {
        "1" => {
            let Some(ip) = tui::ask_valid(
                lang,
                "Bind address (0.0.0.0 = all interfaces)",
                "آدرس اتصال (0.0.0.0 = همه رابط‌ها)",
                Some(&cfg.web.bind.to_string()),
                |a| {
                    let ip: IpAddr = a.parse().map_err(|_| {
                        rtl(
                            lang,
                            t(
                                lang,
                                "Enter an IP address of this server.",
                                "یک آدرس IP از این سرور وارد کنید.",
                            ),
                        )
                    })?;
                    if ip.is_unspecified() || ops::port_free(ip, 0).is_ok() {
                        Ok(ip)
                    } else {
                        Err(rtl(
                            lang,
                            t(
                                lang,
                                "This address is not on this server.",
                                "این آدرس روی این سرور نیست.",
                            ),
                        ))
                    }
                },
            ) else {
                return Done::Redraw;
            };
            new.web.bind = ip;
        }
        "2" => {
            let Some(h) = tui::ask_valid(
                lang,
                "Public IP or domain",
                "IP عمومی یا دامنه",
                Some(&cfg.web.public_host),
                valid_host(lang),
            ) else {
                return Done::Redraw;
            };
            new.web.public_host = h;
        }
        "3" => match netdetect::detect(true) {
            Some(d) => {
                out(&tui::rows(
                    lang,
                    tui::width(),
                    &[("Detected", "شناسایی‌شده", ltr(&d.ip.to_string()))],
                ));
                if d.ip.to_string() == cfg.web.public_host {
                    return Done::Wait;
                }
                if tui::yes_no(lang, "Use this address?", "از این آدرس استفاده شود؟", true)
                    != Some(true)
                {
                    return Done::Redraw;
                }
                new.web.public_host = d.ip.to_string();
            }
            None => {
                out(&tui::notice(
                    Tone::Warn,
                    &rtl(
                        lang,
                        t(lang, "No public address found.", "آدرس عمومی پیدا نشد."),
                    ),
                ));
                return Done::Wait;
            }
        },
        _ => return Done::Redraw,
    }
    let r = apply(config_path, cfg, new.clone());
    report(lang, r, Some(&new))
}

fn cert_menu(config_path: &Path, lang: Lang) -> Done {
    use crate::cli::TlsAction;
    let c = sub(
        lang,
        "Certificate",
        "گواهی",
        &[
            item(
                "1",
                "Let's Encrypt",
                "Trusted, automatic",
                "Let's Encrypt",
                "معتبر و خودکار",
            ),
            item(
                "2",
                "Import",
                "Existing certificate",
                "وارد کردن",
                "گواهی موجود",
            ),
            item(
                "3",
                "Local Certificate",
                "Self-issued (warning)",
                "گواهی محلی",
                "صادرشده محلی (هشدار)",
            ),
            item("4", "Renew", "Renew now", "تمدید", "تمدید اکنون"),
            item("5", "Status", "Names and expiry", "وضعیت", "نام‌ها و انقضا"),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let code = match c.as_str() {
        "1" => {
            out(&tui::notice(
                Tone::Plain,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Let's Encrypt checks this server on port 80, which must be reachable from the Internet. You accept the Let's Encrypt Subscriber Agreement (letsencrypt.org/repository).",
                        "Let's Encrypt این سرور را روی پورت 80 بررسی می‌کند که باید از اینترنت در دسترس باشد. با ادامه، توافق‌نامه Let's Encrypt (letsencrypt.org/repository) را می‌پذیرید.",
                    ),
                ),
            ));
            if tui::yes_no(lang, "Request a certificate?", "گواهی درخواست شود؟", false)
                != Some(true)
            {
                return Done::Redraw;
            }
            crate::menu::tls_command(
                config_path,
                TlsAction::Acme {
                    directory: None,
                    staging: false,
                    agree_tos: true,
                    contact: None,
                    http_port: 80,
                    profile: None,
                    ca_root: None,
                },
            )
        }
        "2" => {
            let Some(cert) = tui::ask_valid(
                lang,
                "Certificate chain file (PEM)",
                "فایل زنجیره گواهی (PEM)",
                None,
                |a| Ok::<_, String>(std::path::PathBuf::from(a)),
            ) else {
                return Done::Redraw;
            };
            let Some(key) = tui::ask_valid(
                lang,
                "Private key file (PEM)",
                "فایل کلید خصوصی (PEM)",
                None,
                |a| Ok::<_, String>(std::path::PathBuf::from(a)),
            ) else {
                return Done::Redraw;
            };
            crate::menu::tls_command(config_path, TlsAction::Import { cert, key })
        }
        "3" => crate::menu::tls_command(config_path, TlsAction::Lab),
        "4" => match Config::load(config_path).map(|c| c.web.tls_mode) {
            Ok(TlsMode::Acme) => crate::menu::tls_command(
                config_path,
                TlsAction::Renew {
                    force: true,
                    json: false,
                },
            ),
            Ok(TlsMode::Lab) => crate::menu::tls_command(config_path, TlsAction::Lab),
            _ => {
                out(&tui::notice(
                    Tone::Plain,
                    &rtl(
                        lang,
                        t(
                            lang,
                            "Imported certificates are renewed by replacing the files (Import).",
                            "گواهی واردشده با جایگزینی فایل‌ها تمدید می‌شود (وارد کردن).",
                        ),
                    ),
                ));
                exit::OK
            }
        },
        "5" => crate::menu::tls_command(config_path, TlsAction::Show),
        _ => return Done::Redraw,
    };
    if code == exit::OK && c != "5" {
        out(&tui::notice(
            Tone::Plain,
            &rtl(
                lang,
                t(
                    lang,
                    "The panel loads the new certificate within a minute.",
                    "پنل گواهی جدید را ظرف یک دقیقه بارگذاری می‌کند.",
                ),
            ),
        ));
    }
    Done::Wait
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_paths_are_random_valid_and_persistent_format() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..100 {
            let p = new_panel_path().unwrap();
            assert_eq!(p.len(), 16);
            assert_eq!(crate::config::normalize_panel_path(&p).unwrap(), p);
            seen.insert(p);
        }
        assert_eq!(seen.len(), 100);
    }

    #[test]
    fn access_modes() {
        let mut w = WebConfig::default();
        assert_eq!(access(&w), Access::Localhost);
        w.public_host = "203.0.114.10".into();
        make_public(&mut w);
        assert_eq!(access(&w), Access::Public);
        assert!(w.bind.is_unspecified() && w.allow_internet);
        make_restricted(&mut w, vec!["198.51.100.0/24".parse().unwrap()]);
        assert_eq!(access(&w), Access::Restricted);
        assert!(!w.allow_internet);
        make_localhost(&mut w);
        assert_eq!(access(&w), Access::Localhost);
        assert!(w.bind.is_loopback());
        let mut v6 = WebConfig {
            public_host: "2a01:4f8::1".into(),
            ..WebConfig::default()
        };
        make_public(&mut v6);
        assert!(v6.bind.is_ipv6() && v6.bind.is_unspecified());
    }

    #[test]
    fn host_validation_rejects_answers_that_are_not_addresses() {
        let f = valid_host(Lang::En);
        for bad in ["y", "yes", "0.0.0.0", "127.0.0.1", "::", "not a host", ""] {
            assert!(f(bad).is_err(), "{bad}");
        }
        assert_eq!(f("[2a01:4f8::1]").unwrap(), "2a01:4f8::1");
        assert_eq!(f("Panel.Example.com").unwrap(), "panel.example.com");
    }

    #[test]
    fn network_lists() {
        let f = parse_nets(Lang::En);
        assert_eq!(f("198.51.100.7, 2001:db8::/32").unwrap().len(), 2);
        assert!(f("y").is_err());
        assert!(f("").is_err());
    }
}
