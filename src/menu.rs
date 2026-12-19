//! The root SSH menu (`sudo ivm`) and the scriptable operator commands it
//! shares with the CLI (I03, I04, I06, A02).

use crate::app::{self, AppError, exit};
use crate::cli::{TlsAction, WebSetupArgs, err, fail, out};
use crate::cli_i18n::{Lang, normalize_answer, tr};
use crate::config::{Config, TlsMode};
use crate::ops;
use serde::Serialize;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn ask(prompt: &str, default: Option<&str>) -> Option<String> {
    match default {
        Some(d) if !d.is_empty() => out(&format!("{prompt} [{d}]: ")),
        _ => out(&format!("{prompt}: ")),
    }
    let mut line = String::new();
    let n = std::io::stdin().lock().read_line(&mut line).ok()?;
    if n == 0 {
        return None; // EOF = cancel
    }
    let v = normalize_answer(&line);
    if v.is_empty() {
        default.map(str::to_string)
    } else {
        Some(v)
    }
}

fn confirm(lang: Lang, prompt: &str) -> bool {
    matches!(
        ask(&format!("{prompt} {}", tr(lang, "yes_no")), Some("n")).as_deref(),
        Some("y" | "Y" | "yes" | "YES")
    )
}

fn pause(lang: Lang) {
    let _ = ask(tr(lang, "menu.continue"), None);
}

fn load(config_path: &Path) -> Result<Config, AppError> {
    Ok(Config::load(config_path)?)
}

// ------------------------------------------------------------------- menu

pub fn run(config_path: &Path, lang: Option<Lang>) -> u8 {
    if !interactive() {
        err(tr(Lang::En, "menu.tty"));
        return exit::CONFIG;
    }
    let lang = lang.unwrap_or_else(|| {
        match ask("Language / زبان: 1 English, 2 فارسی", Some("1")).as_deref() {
            Some("2") => Lang::Fa,
            _ => Lang::En,
        }
    });
    if ops::euid() != Some(0) {
        err(tr(lang, "menu.root"));
        return exit::CONFIG;
    }
    let mut lang = lang;
    loop {
        let cfg = load(config_path).ok();
        out(&crate::console::header(cfg.as_ref(), lang));
        let items: [(&str, &str, &str); 11] = [
            (
                "1",
                "Service: status, start, stop, restart, logs, boot",
                "سرویس: وضعیت، شروع، توقف، لاگ، بوت",
            ),
            ("2", "Setup wizard", "راه‌انداز اولیه"),
            (
                "3",
                "Web dashboard, PIN and TLS",
                "داشبورد وب، کد دسترسی و TLS",
            ),
            (
                "4",
                "Monitoring: interval, targets, panels, feeds",
                "پایش: بازه، اهداف، پنل‌ها، اشتراک‌ها",
            ),
            ("5", "Telegram notifications", "اعلان‌های تلگرام"),
            (
                "6",
                "Diagnostics, health and version",
                "عیب‌یابی، سلامت و نسخه",
            ),
            ("7", "Backup and restore", "پشتیبان‌گیری و بازیابی"),
            (
                "8",
                "Update, reinstall and roll back",
                "به‌روزرسانی، نصب دوباره و بازگشت",
            ),
            ("9", "Language / زبان", "Language / زبان"),
            ("10", "Uninstall", "حذف نصب"),
            ("0", "Exit", "خروج"),
        ];
        let p = crate::console::palette();
        for (k, en, fa) in items {
            out(&format!(
                "  {}{k:>2}{}  {}\n",
                p.bright,
                p.reset,
                if lang == Lang::Fa { fa } else { en }
            ));
        }
        let Some(choice) = ask(tr(lang, "menu.choose"), Some("0")) else {
            return exit::OK;
        };
        let code = match choice.as_str() {
            "0" => return exit::OK,
            "1" => service_menu(lang),
            "2" => crate::console::setup(config_path, Some(lang)),
            "3" => match ask(
                l(
                    lang,
                    "1 = configure dashboard, 2 = reset PIN, 3 = TLS certificate, 0 = back",
                    "۱ = پیکربندی داشبورد، ۲ = بازنشانی کد، ۳ = گواهی TLS، ۰ = بازگشت",
                ),
                Some("0"),
            )
            .as_deref()
            {
                Some("1") => web_wizard(config_path, lang),
                Some("2") => auth_reset(config_path, lang, false_or_custom(lang)),
                Some("3") => tls_menu(config_path, lang),
                _ => continue,
            },
            "4" => match ask(
                l(
                    lang,
                    "1 = server sampling interval, 2 = targets, panels and subscriptions, 0 = back",
                    "۱ = بازه نمونه‌برداری، ۲ = اهداف، پنل‌ها و اشتراک‌ها، ۰ = بازگشت",
                ),
                Some("0"),
            )
            .as_deref()
            {
                Some("1") => monitoring_menu(config_path, lang),
                Some("2") => {
                    managed_in_dashboard(cfg.as_ref(), lang);
                    exit::OK
                }
                _ => continue,
            },
            "5" => telegram_menu(config_path, lang),
            "6" => {
                let a = health_and_version(config_path);
                let b = diagnose(config_path, false);
                a.max(b)
            }
            "7" => match ask(
                l(
                    lang,
                    "1 = create backup, 2 = verify, 3 = restore, 0 = back",
                    "۱ = ساخت پشتیبان، ۲ = بررسی، ۳ = بازیابی، ۰ = بازگشت",
                ),
                Some("0"),
            )
            .as_deref()
            {
                Some("1") => {
                    backup_command(config_path, crate::cli::BackupAction::Create { out: None })
                }
                Some(c @ ("2" | "3")) => {
                    match ask(l(lang, "Backup file path", "مسیر فایل پشتیبان"), None)
                    {
                        Some(p) if !p.trim().is_empty() => {
                            let file = std::path::PathBuf::from(p.trim());
                            if c == "2" {
                                backup_command(
                                    config_path,
                                    crate::cli::BackupAction::Verify { file },
                                )
                            } else {
                                backup_command(
                                    config_path,
                                    crate::cli::BackupAction::Restore { file, yes: false },
                                )
                            }
                        }
                        _ => exit::OK,
                    }
                }
                _ => continue,
            },
            "8" => update_menu(lang),
            "9" => {
                lang = if lang == Lang::Fa { Lang::En } else { Lang::Fa };
                continue;
            }
            "10" => uninstall(lang),
            _ => {
                out(&format!("{}\n", tr(lang, "menu.invalid")));
                continue;
            }
        };
        if code != exit::OK {
            out(&format!("(exit {code})\n"));
        }
        pause(lang);
    }
}

fn l(lang: Lang, en: &'static str, fa: &'static str) -> &'static str {
    if lang == Lang::Fa { fa } else { en }
}

fn managed_in_dashboard(cfg: Option<&Config>, lang: Lang) {
    match cfg.filter(|c| c.web.enabled) {
        Some(c) => out(&format!(
            "{}\n  https://{}:{}\n",
            l(
                lang,
                "Targets (Network › Manage checks), panels (Panels › Connect a panel) and subscriptions (Subscriptions › Add) are managed in the dashboard:",
                "اهداف (شبکه › مدیریت بررسی‌ها)، پنل‌ها (پنل‌ها › اتصال پنل) و اشتراک‌ها (اشتراک‌ها › افزودن) در داشبورد مدیریت می‌شوند:"
            ),
            c.web.public_host,
            c.web.port
        )),
        None => out(&format!(
            "{}\n",
            l(
                lang,
                "Targets, panels and subscriptions are managed in the web dashboard, which is not enabled yet (menu 3 › 1).",
                "اهداف، پنل‌ها و اشتراک‌ها در داشبورد وب مدیریت می‌شوند که هنوز فعال نیست (منو ۳ › ۱)."
            )
        )),
    }
}

fn telegram_menu(config_path: &Path, lang: Lang) -> u8 {
    let cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let current =
        crate::storage::Db::open(&cfg.database_path(), crate::storage::OpenMode::ReadOnly)
            .ok()
            .and_then(|db| {
                crate::settings::get::<crate::telegram::Settings>(
                    db.connection(),
                    crate::telegram::SETTING,
                )
                .ok()
                .flatten()
            });
    match &current {
        Some(s) => out(&format!(
            "{} @{} · {} {}\n",
            l(lang, "Telegram is on:", "تلگرام فعال است:"),
            s.bot_username,
            l(lang, "chat", "گفت‌وگو"),
            s.chat_id
        )),
        None => out(&format!(
            "{}\n",
            l(lang, "Telegram is not set up.", "تلگرام تنظیم نشده است.")
        )),
    }
    match ask(
        l(
            lang,
            "1 = set up or replace, 2 = turn off and delete the token, 0 = back",
            "۱ = تنظیم یا جایگزینی، ۲ = خاموش کردن و حذف توکن، ۰ = بازگشت",
        ),
        Some("0"),
    )
    .as_deref()
    {
        Some("1") => match crate::console::telegram_setup(&cfg, lang) {
            Ok(bot) => {
                out(&format!(
                    "{} @{bot}\n",
                    l(
                        lang,
                        "Test message delivered by",
                        "پیام آزمایشی ارسال شد توسط"
                    )
                ));
                exit::OK
            }
            Err(e) => {
                err(&crate::redact::redact(&e));
                exit::INTERNAL
            }
        },
        Some("2") if current.is_some() => {
            if !confirm(
                lang,
                l(
                    lang,
                    "Turn off Telegram and delete the stored token?",
                    "تلگرام خاموش و توکن حذف شود؟",
                ),
            ) {
                return exit::OK;
            }
            let r = crate::storage::Db::open(
                &cfg.database_path(),
                crate::storage::OpenMode::ReadWriteMigrate,
            )
            .map_err(|e| e.to_string())
            .and_then(|db| {
                let c = db.connection();
                crate::settings::delete(c, crate::telegram::SETTING).map_err(|e| e.to_string())?;
                crate::settings::delete(c, crate::telegram::SETTING_STATUS)
                    .map_err(|e| e.to_string())?;
                c.execute(
                    "DELETE FROM secrets WHERE id = ?1",
                    [crate::telegram::TOKEN_ID],
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            });
            crate::ops::restore_ownership(&cfg);
            match r {
                Ok(()) => exit::OK,
                Err(e) => {
                    err(&e);
                    exit::INTERNAL
                }
            }
        }
        _ => exit::OK,
    }
}

fn update_menu(lang: Lang) -> u8 {
    let installer = Path::new("/usr/local/lib/ivm/ivm-install.sh");
    let a = ask(
        l(
            lang,
            "1 = update to the latest release, 2 = reinstall or repair, 3 = roll back to an installed release, 0 = back",
            "۱ = به‌روزرسانی به آخرین نسخه، ۲ = نصب دوباره یا تعمیر، ۳ = بازگشت به نسخه نصب‌شده، ۰ = بازگشت",
        ),
        Some("0"),
    );
    let action = match a.as_deref() {
        Some("1") => "update",
        Some("2") => "repair",
        Some("3") => {
            let _ = release_command(crate::cli::ReleaseAction::List);
            return match ask(
                l(
                    lang,
                    "Roll back to which installed release? (empty = cancel)",
                    "بازگشت به کدام نسخه نصب‌شده؟ (خالی = لغو)",
                ),
                None,
            ) {
                Some(v) if !v.trim().is_empty() => {
                    release_command(crate::cli::ReleaseAction::Rollback {
                        version: v.trim().into(),
                        yes: false,
                    })
                }
                _ => exit::OK,
            };
        }
        _ => return exit::OK,
    };
    if !installer.exists() {
        err(l(
            lang,
            "The installer copy is missing; run: bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)",
            "نسخه نصب‌کننده موجود نیست؛ اجرا کنید: bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)",
        ));
        return exit::CONFIG;
    }
    // The local installer fetches and verifies the release with the pinned
    // key; it makes a verified backup before changing anything.
    let mut c = std::process::Command::new("bash");
    c.arg(installer)
        .args(["--action", action, "--no-setup", "--lang"])
        .arg(if lang == Lang::Fa { "fa" } else { "en" });
    let _ = std::io::stdout().flush();
    match c.status() {
        Ok(s) if s.success() => exit::OK,
        _ => exit::INTERNAL,
    }
}

/// Web wizard for the first-run setup.
pub(crate) fn web_setup_wizard(config_path: &Path, lang: Lang) -> u8 {
    web_wizard(config_path, lang)
}

/// PIN reset for the first-run setup (generated or custom).
pub(crate) fn pin_reset(config_path: &Path, lang: Lang) -> u8 {
    auth_reset(config_path, lang, false_or_custom(lang))
}

/// Monitoring interval for the first-run setup.
pub(crate) fn monitoring_interval(config_path: &Path, lang: Lang) -> u8 {
    monitoring_menu(config_path, lang)
}

fn false_or_custom(lang: Lang) -> bool {
    matches!(ask(tr(lang, "pin.mode"), Some("1")).as_deref(), Some("2"))
}

// --------------------------------------------------------------- PIN reset

pub fn auth_reset(config_path: &Path, lang: Lang, custom: bool) -> u8 {
    if !interactive() {
        err(tr(lang, "pin.tty"));
        return exit::CONFIG;
    }
    let cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let choice = if custom {
        match ops::prompt_custom_pin(tr(lang, "pin.new"), tr(lang, "pin.again")) {
            Ok(p) => Some(p),
            Err(e) if e == "mismatch" => {
                err(tr(lang, "pin.mismatch"));
                return exit::CONFIG;
            }
            Err(_) => {
                err(tr(lang, "pin.policy"));
                return exit::CONFIG;
            }
        }
    } else {
        None
    };
    match ops::reset_pin(&cfg, choice) {
        Ok(ops::NewPin::Generated(p)) => {
            // Shown once, only on the interactive terminal, digits LTR.
            out(&format!(
                "\n{}\n\n        \u{2066}{}\u{2069}\n\n{}\n",
                tr(lang, "pin.generated"),
                p.as_str(),
                tr(lang, "pin.effects")
            ));
            exit::OK
        }
        Ok(ops::NewPin::Custom) => {
            out(&format!(
                "{}\n{}\n",
                tr(lang, "pin.custom_set"),
                tr(lang, "pin.effects")
            ));
            exit::OK
        }
        Err(e) => fail(&e),
    }
}

// --------------------------------------------------------------------- TLS

/// Run one ACME issuance/renewal from the root CLI.
pub fn acme_issue(cfg: &Config, force: bool) -> Result<crate::acme::Outcome, String> {
    let key = crate::secrets::MasterKey::load(&cfg.key_path()).map_err(|e| e.to_string())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let r = rt
        .block_on(crate::acme::renew(cfg, &key, force))
        .map_err(|e| e.to_string());
    ops::restore_ownership(cfg);
    r
}

pub fn tls_command(config_path: &Path, action: TlsAction) -> u8 {
    let mut cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    match action {
        TlsAction::Show => match ops::cert_summary(&cfg) {
            Ok(s) => {
                out(&format!(
                    "{}\n",
                    serde_json::to_string_pretty(&s).unwrap_or_default()
                ));
                exit::OK
            }
            Err(e) => {
                err(&e.to_string());
                exit::DEGRADED
            }
        },
        TlsAction::Lab => match ops::tls_lab(&mut cfg) {
            Ok(f) => match ops::write_config(config_path, &cfg) {
                Ok(()) => {
                    out(&format!(
                        "Lab certificate written. Install this CA on your devices:\n  {}\n",
                        f.ca_cert.display()
                    ));
                    exit::OK
                }
                Err(e) => fail(&e),
            },
            Err(e) => fail(&e),
        },
        TlsAction::Acme {
            directory,
            agree_tos,
            contact,
            http_port,
            profile,
            ca_root,
            staging,
        } => {
            let directory = directory.unwrap_or_else(|| {
                if staging {
                    crate::config::LETS_ENCRYPT_STAGING.to_string()
                } else {
                    crate::config::LETS_ENCRYPT.to_string()
                }
            });
            cfg.web.acme = Some(crate::config::AcmeConfig {
                directory_url: directory,
                contact,
                agree_tos,
                http_port,
                profile,
                ca_root,
            });
            cfg.web.tls_mode = TlsMode::Acme;
            let mut probe = cfg.clone();
            probe.web.enabled = true;
            if let Err(e) = probe.validate() {
                return fail(&e.into());
            }
            match acme_issue(&cfg, true) {
                Ok(o) => {
                    if let Err(e) = ops::write_config(config_path, &cfg) {
                        return fail(&e);
                    }
                    let s = o.issued.as_ref();
                    out(&format!(
                        "Certificate issued and installed. Names: {}. Expires {}.\nRenewal: enable `ivm-renew.timer` (installed with IVM); it renews at two thirds of the validity.\n",
                        s.map(|s| s.subject_alt_names.join(", "))
                            .unwrap_or_default(),
                        s.map(|s| s.not_after.clone()).unwrap_or_default()
                    ));
                    exit::OK
                }
                Err(e) => {
                    err(&format!(
                        "ACME issuance failed; nothing was installed and the configuration is unchanged: {e}"
                    ));
                    exit::DEGRADED
                }
            }
        }
        TlsAction::Renew { force, json } => {
            if cfg.web.tls_mode != TlsMode::Acme {
                if !json {
                    out("The web certificate is not managed by ACME; nothing to renew.\n");
                }
                return exit::OK;
            }
            match acme_issue(&cfg, force) {
                Ok(o) => {
                    if json {
                        out(&format!(
                            "{}\n",
                            serde_json::to_string(&o).unwrap_or_default()
                        ));
                    } else {
                        match (&o.decision, &o.issued) {
                            (_, Some(s)) => out(&format!(
                                "Renewed. Expires {}. The running service reloads it within a minute.\n",
                                s.not_after
                            )),
                            (crate::acme::Decision::NotDue { renew_at_ms }, _) => out(&format!(
                                "Not due. Renewal planned at {}.\n",
                                crate::domain::UnixMillis(*renew_at_ms).to_rfc3339()
                            )),
                            (crate::acme::Decision::BackingOff { retry_at_ms }, _) => {
                                out(&format!(
                                    "Backing off after {} failure(s); next attempt after {}.\n",
                                    o.state.consecutive_failures,
                                    crate::domain::UnixMillis(*retry_at_ms).to_rfc3339()
                                ))
                            }
                            _ => {}
                        }
                    }
                    exit::OK
                }
                Err(e) => {
                    err(&format!(
                        "renewal failed; the current certificate stays active: {e}"
                    ));
                    exit::DEGRADED
                }
            }
        }
        TlsAction::Rollback => match crate::acme::rollback(&cfg) {
            Ok(s) => {
                ops::restore_ownership(&cfg);
                out(&format!(
                    "Previous certificate restored (expires {}). The service reloads it within a minute.\n",
                    s.not_after
                ));
                exit::OK
            }
            Err(e) => {
                err(&e.to_string());
                exit::CONFIG
            }
        },
        TlsAction::Import { cert, key } => match ops::tls_import(&mut cfg, &cert, &key) {
            Ok(s) => match ops::write_config(config_path, &cfg) {
                Ok(()) => {
                    out(&format!(
                        "Imported. Names: {}. Expires {}.\nYou are responsible for renewing this certificate; IVM reloads a valid replacement at the same path within a minute.\n",
                        s.subject_alt_names.join(", "),
                        s.not_after
                    ));
                    exit::OK
                }
                Err(e) => fail(&e),
            },
            Err(e) => fail(&e),
        },
    }
}

fn tls_menu(config_path: &Path, lang: Lang) -> u8 {
    match ask(tr(lang, "tls.menu"), Some("1")).as_deref() {
        Some("1") => tls_command(config_path, TlsAction::Show),
        Some("2") => tls_command(config_path, TlsAction::Lab),
        Some("3") => {
            let (Some(c), Some(k)) = (
                ask(tr(lang, "web.cert"), None),
                ask(tr(lang, "web.key"), None),
            ) else {
                return exit::OK;
            };
            tls_command(
                config_path,
                TlsAction::Import {
                    cert: c.into(),
                    key: k.into(),
                },
            )
        }
        _ => exit::OK,
    }
}

// --------------------------------------------------------------- web setup

struct WebPlan {
    cfg: Config,
    import: Option<(std::path::PathBuf, std::path::PathBuf)>,
}

fn describe_plan(old: &Config, new: &Config) -> String {
    let w = &new.web;
    let mut s = String::new();
    s.push_str(&format!(
        "  web.enabled         {} -> true\n",
        old.web.enabled
    ));
    s.push_str(&format!("  listen              {}:{}\n", w.bind, w.port));
    s.push_str(&format!("  URL                 {}\n", w.origin()));
    s.push_str(&format!(
        "  allowed sources     {}\n",
        w.allowed_sources
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    ));
    s.push_str(&format!(
        "  Internet exposure   {}\n",
        if w.allow_internet { "ACCEPTED" } else { "no" }
    ));
    s.push_str(&format!("  certificate         {:?}\n", w.tls_mode));
    s
}

fn apply_web_plan(config_path: &Path, lang: Lang, plan: WebPlan, assume_yes: bool) -> u8 {
    let old = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let mut cfg = plan.cfg;
    if let Err(e) = cfg.validate() {
        return fail(&e.into());
    }
    // Port conflict check (only meaningful when our own listener is not the
    // current owner of that port).
    let same_listener =
        old.web.enabled && old.web.bind == cfg.web.bind && old.web.port == cfg.web.port;
    if !same_listener && let Err(e) = ops::port_free(cfg.web.bind, cfg.web.port) {
        err(&format!("{} ({e})", tr(lang, "web.port_busy")));
        return exit::CONFIG;
    }
    out(&format!(
        "{}\n{}",
        tr(lang, "web.changes"),
        describe_plan(&old, &cfg)
    ));
    if !assume_yes && !confirm(lang, tr(lang, "web.apply")) {
        out(&format!("{}\n", tr(lang, "cancelled")));
        return exit::OK;
    }
    // Certificate first; nothing is enabled unless it validates.
    let lab = match (&plan.import, cfg.web.tls_mode) {
        (Some((c, k)), _) => match ops::tls_import(&mut cfg, c, k) {
            Ok(_) => None,
            Err(e) => return fail(&e),
        },
        (None, TlsMode::Lab) => match ops::tls_lab(&mut cfg) {
            Ok(f) => Some(f),
            Err(e) => return fail(&e),
        },
        (None, TlsMode::Acme) => match acme_issue(&cfg, true) {
            Ok(_) => None,
            Err(e) => {
                err(&e);
                return exit::CONFIG;
            }
        },
        (None, TlsMode::Import) => {
            if let Err(e) = ops::cert_summary(&cfg) {
                err(&e.to_string());
                return exit::CONFIG;
            }
            None
        }
    };
    let summary = match ops::cert_summary(&cfg) {
        Ok(s) => s,
        Err(e) => {
            err(&e.to_string());
            return exit::CONFIG;
        }
    };
    // PIN: preserve an existing verifier; provision one if none exists.
    match ops::pin_is_set(&cfg) {
        Ok(true) => {}
        Ok(false) if interactive() => match ops::reset_pin(&cfg, None) {
            Ok(ops::NewPin::Generated(p)) => out(&format!(
                "\n{}\n\n        \u{2066}{}\u{2069}\n\n",
                tr(lang, "pin.generated"),
                p.as_str()
            )),
            Ok(ops::NewPin::Custom) => {}
            Err(e) => return fail(&e),
        },
        Ok(false) => out(
            "No access PIN is set yet. Run `sudo ivm auth reset` in a terminal to create one.\n",
        ),
        Err(e) => return fail(&e),
    }
    cfg.web.enabled = true;
    if let Err(e) = ops::write_config(config_path, &cfg) {
        return fail(&e);
    }
    out(&format!("{}\n", tr(lang, "web.applied")));
    if ops::ivm_unit_installed() {
        out(&format!("{}\n", tr(lang, "web.restart")));
        if let Err(e) = ops::systemctl(&["restart", "ivm.service"]) {
            // Roll back to the previous configuration.
            err(&format!("restart failed: {e}"));
            let _ = ops::write_config(config_path, &old);
            let _ = ops::systemctl(&["restart", "ivm.service"]);
            err("The previous configuration was restored.");
            return exit::INTERNAL;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    } else {
        out(&format!("{}\n", tr(lang, "web.no_systemd")));
    }
    out(&format!(
        "\n  URL          {}\n  bind         {}:{}\n  origin       {}\n  certificate  {:?}, names {}, expires {}\n  renewal      {}\n",
        cfg.web.origin(),
        cfg.web.bind,
        cfg.web.port,
        cfg.web.origin(),
        cfg.web.tls_mode,
        summary.subject_alt_names.join(", "),
        summary.not_after,
        match cfg.web.tls_mode {
            TlsMode::Lab => "re-issue with `sudo ivm tls lab` before expiry",
            TlsMode::Import => "operator-managed; replace files at the same path, IVM reloads them",
            TlsMode::Acme =>
                "automatic: ivm-renew.timer renews at two thirds of the validity; IVM reloads it",
        }
    ));
    if let Some(f) = lab {
        out(&format!(
            "\n{}\n  {}\n",
            tr(lang, "web.lab_ca"),
            f.ca_cert.display()
        ));
    }
    if ops::ivm_unit_installed() {
        match ops::local_https_check(&cfg) {
            Ok(s) => out(&format!("\n{} ({s})\n", tr(lang, "web.local_ok"))),
            Err(e) => out(&format!("\n{}: {e}\n", tr(lang, "web.local_fail"))),
        }
    }
    out(&format!(
        "{}\n{}\n",
        tr(lang, "web.external"),
        tr(lang, "web.firewall").replace("{port}", &cfg.web.port.to_string())
    ));
    exit::OK
}

pub fn web_setup_noninteractive(config_path: &Path, lang: Lang, a: WebSetupArgs) -> u8 {
    let mut cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    cfg.web.bind = a.bind;
    cfg.web.port = a.port;
    cfg.web.public_host = a.public_host;
    cfg.web.allowed_sources = a.allow;
    cfg.web.allow_internet = a.allow_internet;
    let import = match (a.tls.as_str(), a.cert, a.key) {
        ("import", Some(c), Some(k)) => Some((c, k)),
        ("import", _, _) => {
            err("--tls import requires --cert and --key");
            return exit::CONFIG;
        }
        _ => None,
    };
    cfg.web.tls_mode = if import.is_some() {
        TlsMode::Import
    } else if a.tls == "acme" {
        cfg.web.acme = Some(crate::config::AcmeConfig {
            directory_url: a.acme_directory.clone().unwrap_or_else(|| {
                if a.acme_staging {
                    crate::config::LETS_ENCRYPT_STAGING.into()
                } else {
                    crate::config::LETS_ENCRYPT.into()
                }
            }),
            contact: a.contact.clone(),
            agree_tos: a.agree_tos,
            http_port: a.acme_http_port,
            profile: None,
            ca_root: a.acme_ca_root.clone(),
        });
        TlsMode::Acme
    } else {
        TlsMode::Lab
    };
    // Validate as if enabled before touching anything.
    let mut probe = cfg.clone();
    probe.web.enabled = true;
    if let Err(e) = probe.validate() {
        return fail(&e.into());
    }
    apply_web_plan(config_path, lang, WebPlan { cfg, import }, a.yes)
}

fn web_wizard(config_path: &Path, lang: Lang) -> u8 {
    let old = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    out(&format!("{}\n", tr(lang, "web.intro")));
    if old.web.enabled {
        out(&format!(
            "Current: {} (bind {}:{})\n",
            old.web.origin(),
            old.web.bind,
            old.web.port
        ));
    }
    let mut cfg = old.clone();
    let Some(bind) = ask(tr(lang, "web.bind"), Some(&old.web.bind.to_string())) else {
        return exit::OK;
    };
    let Ok(bind) = bind.parse() else {
        err("not an IP address");
        return exit::CONFIG;
    };
    cfg.web.bind = bind;
    let Some(port) = ask(tr(lang, "web.port"), Some(&old.web.port.to_string())) else {
        return exit::OK;
    };
    let Ok(port) = port.parse() else {
        err("not a port number");
        return exit::CONFIG;
    };
    cfg.web.port = port;
    let Some(host) = ask(tr(lang, "web.host"), Some(&old.web.public_host)) else {
        return exit::OK;
    };
    cfg.web.public_host = host;
    let current = old
        .web
        .allowed_sources
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let Some(src) = ask(tr(lang, "web.sources"), Some(&current)) else {
        return exit::OK;
    };
    let parsed: Result<Vec<ipnet::IpNet>, _> = src.split(',').map(|s| s.trim().parse()).collect();
    let Ok(nets) = parsed else {
        err("invalid CIDR list");
        return exit::CONFIG;
    };
    cfg.web.allow_internet = false;
    if nets.iter().any(|n| n.prefix_len() == 0) {
        out(&format!("\n{}\n", tr(lang, "web.internet_warn")));
        if !confirm(lang, tr(lang, "web.internet_confirm")) {
            out(&format!("{}\n", tr(lang, "cancelled")));
            return exit::OK;
        }
        cfg.web.allow_internet = true;
    }
    cfg.web.allowed_sources = nets;
    out(&format!("{}\n", tr(lang, "web.acme_note")));
    let import = match ask(tr(lang, "web.tls"), Some("2")).as_deref() {
        Some("1") => {
            let (Some(c), Some(k)) = (
                ask(tr(lang, "web.cert"), None),
                ask(tr(lang, "web.key"), None),
            ) else {
                return exit::OK;
            };
            cfg.web.tls_mode = TlsMode::Import;
            Some((c.into(), k.into()))
        }
        _ => {
            cfg.web.tls_mode = TlsMode::Lab;
            None
        }
    };
    apply_web_plan(config_path, lang, WebPlan { cfg, import }, false)
}

pub fn web_disable(config_path: &Path) -> u8 {
    let mut cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    cfg.web.enabled = false;
    if let Err(e) = ops::write_config(config_path, &cfg) {
        return fail(&e);
    }
    if ops::ivm_unit_installed() {
        let _ = ops::systemctl(&["restart", "ivm.service"]);
    }
    out("Web panel disabled. Monitoring continues.\n");
    exit::OK
}

// ---------------------------------------------------------- health, version

fn health_and_version(config_path: &Path) -> u8 {
    out(&format!(
        "IVM {} (AGPL-3.0) · {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    ));
    let cfg = match crate::config::Config::load(config_path) {
        Ok(c) => c,
        Err(e) => {
            err(&crate::redact::redact(&e.to_string()));
            return exit::CONFIG;
        }
    };
    match crate::app::status(&cfg) {
        Ok(s) => {
            out(&crate::app::render_status_text(&s));
            exit::OK
        }
        Err(e) => {
            err(&crate::redact::redact(&e.to_string()));
            e.exit_code()
        }
    }
}

// --------------------------------------------------------------- monitoring

fn monitoring_menu(config_path: &Path, lang: Lang) -> u8 {
    let mut cfg = match crate::config::Config::load(config_path) {
        Ok(c) => c,
        Err(e) => {
            err(&crate::redact::redact(&e.to_string()));
            return exit::CONFIG;
        }
    };
    let cur = cfg.collection.host_interval_secs;
    out(&format!(
        "{}\n",
        tr(lang, "mon.intro").replace("{cur}", &cur.to_string())
    ));
    let Some(v) = ask(tr(lang, "mon.ask"), Some(&cur.to_string())) else {
        return exit::OK;
    };
    let Ok(secs) = v.trim().parse::<u64>() else {
        err(tr(lang, "mon.invalid"));
        return exit::CONFIG;
    };
    if !(2..=3600).contains(&secs) {
        err(tr(lang, "mon.invalid"));
        return exit::CONFIG;
    }
    if secs == cur {
        return exit::OK;
    }
    cfg.collection.host_interval_secs = secs;
    // Keep the deadline valid: at most half the interval, at least 10 ms.
    let max_deadline = (secs * 1000 / 2).max(10);
    if cfg.collection.host_deadline_ms >= secs * 1000 {
        cfg.collection.host_deadline_ms = max_deadline.min(2_000);
    }
    match ops::write_config(config_path, &cfg) {
        Ok(()) => {
            out(&format!("{}\n", tr(lang, "mon.saved")));
            if confirm(lang, tr(lang, "mon.restart")) {
                return match ops::systemctl(&["restart", "ivm.service"]) {
                    Ok(_) => exit::OK,
                    Err(e) => {
                        err(&e);
                        exit::INTERNAL
                    }
                };
            }
            exit::OK
        }
        Err(e) => fail(&e),
    }
}

// ----------------------------------------------------------------- service

fn service_menu(lang: Lang) -> u8 {
    let r = match ask(tr(lang, "svc.menu"), Some("1")).as_deref() {
        Some("1") => ops::systemctl(&["status", "ivm.service", "--no-pager"]),
        Some("2") => ops::systemctl(&["start", "ivm.service"]),
        Some("3") => {
            if !confirm(lang, "Stop monitoring?") {
                return exit::OK;
            }
            ops::systemctl(&["stop", "ivm.service"])
        }
        Some("4") => ops::systemctl(&["restart", "ivm.service"]),
        Some("5") => ops::journal(50),
        Some("6") => ops::systemctl(&["enable", "ivm.service"]),
        Some("7") => {
            if !confirm(lang, "Disable automatic start at boot?") {
                return exit::OK;
            }
            ops::systemctl(&["disable", "ivm.service"])
        }
        _ => return exit::OK,
    };
    match r {
        Ok(text) => {
            out(&format!("{}\n", crate::redact::redact(&text)));
            exit::OK
        }
        Err(e) => {
            err(&e);
            exit::INTERNAL
        }
    }
}

// ------------------------------------------------------------- diagnostics

#[derive(Serialize)]
struct Check {
    name: &'static str,
    result: &'static str,
    detail: String,
}

fn free_bytes(path: &Path) -> Option<u64> {
    let out = std::process::Command::new("df")
        .arg("-Pk")
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    line.split_whitespace()
        .nth(3)?
        .parse::<u64>()
        .ok()
        .map(|k| k * 1024)
}

pub fn diagnose(config_path: &Path, json: bool) -> u8 {
    let mut checks = Vec::new();
    let mut push = |name, ok: Option<bool>, detail: String| {
        checks.push(Check {
            name,
            result: match ok {
                Some(true) => "pass",
                Some(false) => "fail",
                None => "warn",
            },
            detail,
        });
    };
    let cfg = match load(config_path) {
        Ok(c) => {
            push("config", Some(true), config_path.display().to_string());
            Some(c)
        }
        Err(e) => {
            push("config", Some(false), e.to_string());
            None
        }
    };
    if let Some(cfg) = &cfg {
        match app::status(cfg) {
            Ok(s) => {
                push(
                    "database",
                    Some(s.database_ok),
                    format!("schema v{}", s.schema_version),
                );
                let fresh = s.uptime.freshness == crate::domain::Freshness::Fresh;
                push(
                    "last_good_sample",
                    Some(fresh),
                    format!(
                        "{} ({})",
                        s.uptime
                            .last_success_at
                            .clone()
                            .unwrap_or_else(|| "never".into()),
                        s.uptime.freshness.as_str()
                    ),
                );
                push(
                    "clock",
                    Some(s.uptime.freshness != crate::domain::Freshness::ClockSkew),
                    format!("now {}", s.checked_at),
                );
            }
            Err(e) => push("database", Some(false), e.to_string()),
        }
        match free_bytes(&cfg.paths.state_dir) {
            Some(b) => push(
                "disk_headroom",
                Some(b > 256 * 1024 * 1024),
                format!(
                    "{} MiB free in {}",
                    b / 1024 / 1024,
                    cfg.paths.state_dir.display()
                ),
            ),
            None => push("disk_headroom", None, "could not measure".into()),
        }
        if cfg.web.enabled {
            match ops::cert_summary(cfg) {
                Ok(c) => {
                    let now = crate::domain::UnixMillis::now().0;
                    let days = (c.not_after_ms - now) / 86_400_000;
                    push(
                        "certificate",
                        Some(crate::tls::cert_healthy(
                            c.not_before_ms,
                            c.not_after_ms,
                            now,
                        )),
                        format!(
                            "{:?}, expires {} ({days} days)",
                            cfg.web.tls_mode, c.not_after
                        ),
                    );
                }
                Err(e) => push("certificate", Some(false), e.to_string()),
            }
            if cfg.web.tls_mode == crate::config::TlsMode::Acme {
                let st = crate::acme::load_state(cfg);
                let detail = format!(
                    "last success {}, consecutive failures {}{}",
                    st.last_success_ms
                        .map(|m| crate::domain::UnixMillis(m).to_rfc3339())
                        .unwrap_or_else(|| "never".into()),
                    st.consecutive_failures,
                    st.last_error
                        .as_deref()
                        .map(|e| format!(", last error: {e}"))
                        .unwrap_or_default()
                );
                push("acme_renewal", Some(st.consecutive_failures < 3), detail);
                push(
                    "renewal_timer",
                    ops::ivm_unit_installed().then_some(true),
                    if ops::ivm_unit_installed() {
                        ops::systemctl(&["is-active", "ivm-renew.timer"])
                            .unwrap_or_else(|e| e)
                            .trim()
                            .to_string()
                    } else {
                        "not installed under systemd".into()
                    },
                );
            }
        } else {
            push(
                "web_panel",
                None,
                "disabled (engine-only mode; no inbound listener)".into(),
            );
        }
        push(
            "service",
            None,
            if ops::ivm_unit_installed() {
                ops::systemctl(&["is-active", "ivm.service"])
                    .unwrap_or_else(|e| e)
                    .trim()
                    .to_string()
            } else {
                if ops::systemd_available() {
                    "systemd runs, but ivm.service is not installed".into()
                } else {
                    "systemd not running on this host".into()
                }
            },
        );
    }
    let failed = checks.iter().any(|c| c.result == "fail");
    if json {
        out(&format!(
            "{}\n",
            serde_json::json!({ "checks": checks, "ok": !failed })
        ));
    } else {
        out(&format!("{}\n", tr(Lang::En, "diag.title")));
        for c in &checks {
            out(&format!(
                "  [{:<4}] {:<18} {}\n",
                c.result,
                c.name,
                crate::redact::redact(&c.detail)
            ));
        }
    }
    if failed { exit::DEGRADED } else { exit::OK }
}

// --------------------------------------------------------------- uninstall

fn uninstall(lang: Lang) -> u8 {
    let script = Path::new("/usr/local/lib/ivm/uninstall.sh");
    if !script.exists() {
        err(tr(lang, "uninstall.missing"));
        return exit::CONFIG;
    }
    out(&format!("{}\n", tr(lang, "uninstall.keep")));
    if ask(tr(lang, "confirm"), None).as_deref() != Some("YES") {
        out(&format!("{}\n", tr(lang, "cancelled")));
        return exit::OK;
    }
    let purge = confirm(
        lang,
        "Also delete /etc/ivm and /var/lib/ivm (IVM data only)?",
    );
    let mut c = std::process::Command::new("/bin/sh");
    c.arg(script);
    if purge {
        c.arg("--purge");
    }
    let _ = std::io::stdout().flush();
    match c.status() {
        Ok(s) if s.success() => exit::OK,
        _ => exit::INTERNAL,
    }
}

fn confirm_en(question: &str) -> bool {
    matches!(
        ask(&format!("{question} [y/N]"), Some("n")).as_deref(),
        Some("y" | "Y" | "yes")
    )
}

pub fn backup_command(config_path: &std::path::Path, action: crate::cli::BackupAction) -> u8 {
    use crate::cli::BackupAction;
    let cfg = match crate::config::Config::load(config_path) {
        Ok(c) => c,
        Err(e) => {
            err(&e.to_string());
            return exit::CONFIG;
        }
    };
    match action {
        BackupAction::Create { out: path } => {
            let path = path.unwrap_or_else(|| {
                let dir = cfg.paths.state_dir.join("backups");
                let _ = std::fs::create_dir_all(&dir);
                let t = crate::domain::UnixMillis::now()
                    .to_rfc3339()
                    .replace([':', '.'], "-");
                dir.join(format!("ivm-{t}.ivmbak"))
            });
            match crate::backup::create(&cfg, config_path, &path) {
                Ok(m) => {
                    out(&format!(
                        "Backup written: {} (schema {}, {} entries). It contains the master key: store it securely.\n",
                        path.display(),
                        m.schema_version,
                        m.entries.len()
                    ));
                    exit::OK
                }
                Err(e) => {
                    err(&e.to_string());
                    exit::DEGRADED
                }
            }
        }
        BackupAction::Verify { file } => match crate::backup::read_verified(&file) {
            Ok((m, _)) => {
                out(&format!(
                    "OK: IVM {} backup, schema {}, observer {}, {} entries, created {}.\n",
                    m.ivm_version,
                    m.schema_version,
                    m.observer,
                    m.entries.len(),
                    crate::domain::UnixMillis(m.created_ms).to_rfc3339()
                ));
                exit::OK
            }
            Err(e) => {
                err(&e.to_string());
                exit::DEGRADED
            }
        },
        BackupAction::Restore { file, yes } => {
            if !yes
                && !confirm_en(&format!(
                    "Restore {} over the current data?",
                    file.display()
                ))
            {
                return exit::OK;
            }
            match crate::backup::restore(&cfg, config_path, &file) {
                Ok(m) => {
                    out(&format!(
                        "Restored backup from {} (schema {}). Previous files kept as *.pre-restore. Start the service: sudo systemctl start ivm\n",
                        crate::domain::UnixMillis(m.created_ms).to_rfc3339(),
                        m.schema_version
                    ));
                    exit::OK
                }
                Err(e) => {
                    err(&e.to_string());
                    exit::DEGRADED
                }
            }
        }
    }
}

pub fn release_command(action: crate::cli::ReleaseAction) -> u8 {
    use crate::cli::ReleaseAction;
    let prefix = std::path::Path::new(crate::backup::PREFIX);
    match action {
        ReleaseAction::List => match crate::backup::releases(prefix) {
            Ok((all, cur)) => {
                for r in all {
                    out(&format!(
                        "  {r}{}\n",
                        if cur.as_deref() == Some(r.as_str()) {
                            "  (current)"
                        } else {
                            ""
                        }
                    ));
                }
                exit::OK
            }
            Err(e) => {
                err(&format!(
                    "no installed releases under {}: {e}",
                    prefix.display()
                ));
                exit::CONFIG
            }
        },
        ReleaseAction::Rollback { version, yes } => {
            if !yes
                && !confirm_en(&format!(
                    "Switch to release {version} and restart the service?"
                ))
            {
                return exit::OK;
            }
            match crate::backup::rollback(prefix, &version) {
                Ok(prev) => {
                    let _ = std::process::Command::new("systemctl")
                        .args(["restart", "ivm.service"])
                        .status();
                    out(&format!(
                        "Switched from {prev} to {version}. If the older release cannot open the newer database, restore the pre-upgrade backup from the state directory's backups folder with `ivm backup restore`.\n"
                    ));
                    exit::OK
                }
                Err(e) => {
                    err(&e.to_string());
                    exit::DEGRADED
                }
            }
        }
    }
}
