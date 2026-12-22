//! The root SSH menu (`sudo ivm`) and the scriptable operator commands it
//! shares with the CLI (I03, I04, I06, A02).

use crate::app::{self, AppError, exit};
use crate::cli::{TlsAction, WebSetupArgs, err, fail, out};
use crate::cli_i18n::{Lang, normalize_answer, tr};
use crate::config::{Config, TlsMode};
use crate::ops;
use crate::tui::{self, item};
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

fn load(config_path: &Path) -> Result<Config, AppError> {
    Ok(Config::load(config_path)?)
}

// ------------------------------------------------------------------- menu

pub fn run(config_path: &Path) -> u8 {
    if !interactive() {
        err(tr(Lang::En, "menu.tty"));
        return exit::CONFIG;
    }
    if ops::euid() != Some(0) {
        err(tr(Lang::En, "menu.root"));
        return exit::CONFIG;
    }
    let lang = Lang::En;
    loop {
        let cfg = load(config_path).ok();
        tui::clear();
        let items = [
            item(
                "1",
                "Web Panel",
                "Install, port, path, code",
                "پنل وب",
                "نصب، پورت، مسیر، کد",
            ),
            item(
                "2",
                "Service",
                "Start, stop, health, logs",
                "سرویس",
                "شروع، توقف، سلامت، لاگ",
            ),
            item(
                "3",
                "Telegram Bot",
                "Alerts and reports",
                "ربات تلگرام",
                "هشدار و گزارش",
            ),
            item(
                "4",
                "Backup & Restore",
                "Protect your data",
                "پشتیبان و بازیابی",
                "حفاظت از داده‌ها",
            ),
            item(
                "5",
                "Update",
                "Upgrade and rollback",
                "به‌روزرسانی",
                "ارتقا و بازگشت",
            ),
            item(
                "6",
                "Settings",
                "Language, refresh, advanced",
                "تنظیمات",
                "زبان، بازه، پیشرفته",
            ),
            item("7", "Uninstall", "Remove IVM", "حذف نصب", "حذف IVM"),
            item("0", "Exit", "", "خروج", ""),
        ];
        out(&home_screen(cfg.as_ref(), lang, &items));
        let keys: Vec<&str> = items.iter().map(|i| i.key).collect();
        let code = match tui::choose(lang, &keys).as_str() {
            "0" => {
                out("\n");
                return exit::OK;
            }
            "1" => {
                crate::webpanel::menu(config_path, lang);
                continue;
            }
            "2" => match service_menu(config_path, lang) {
                Some(c) => c,
                None => continue,
            },
            "3" => match telegram_menu(config_path, lang) {
                Some(c) => c,
                None => continue,
            },
            "4" => match screen(
                lang,
                "Backup & Restore",
                "پشتیبان و بازیابی",
                None,
                &[
                    item(
                        "1",
                        "Create Backup",
                        "Save all settings",
                        "ساخت پشتیبان",
                        "ذخیره همه تنظیمات",
                    ),
                    item(
                        "2",
                        "Verify Backup",
                        "Check a backup file",
                        "بررسی پشتیبان",
                        "بررسی فایل",
                    ),
                    item(
                        "3",
                        "Restore",
                        "From a backup file",
                        "بازیابی",
                        "از فایل پشتیبان",
                    ),
                    item("0", "Back", "", "بازگشت", ""),
                ],
            )
            .as_str()
            {
                "1" => backup_command(config_path, crate::cli::BackupAction::Create { out: None }),
                c @ ("2" | "3") => match tui::ask_valid(
                    lang,
                    "Backup file path",
                    "مسیر فایل پشتیبان",
                    None,
                    |a| {
                        let p = std::path::PathBuf::from(a);
                        if p.is_file() {
                            Ok(p)
                        } else {
                            Err(tui::rtl(
                                lang,
                                tui::t(lang, "File not found.", "فایل پیدا نشد."),
                            ))
                        }
                    },
                ) {
                    Some(file) if c == "2" => {
                        backup_command(config_path, crate::cli::BackupAction::Verify { file })
                    }
                    Some(file) => backup_command(
                        config_path,
                        crate::cli::BackupAction::Restore { file, yes: false },
                    ),
                    None => continue,
                },
                _ => continue,
            },
            "5" => match update_menu(lang) {
                Some(c) => c,
                None => continue,
            },
            "6" => match screen(
                lang,
                "Settings",
                "تنظیمات",
                None,
                &[
                    item(
                        "1",
                        "Server Refresh Interval",
                        "How often resources are read",
                        "بازه به‌روزرسانی سرور",
                        "فاصله خواندن منابع",
                    ),
                    item(
                        "2",
                        "Advanced Web Settings",
                        "Certificate, access, bind",
                        "تنظیمات پیشرفته وب",
                        "گواهی، دسترسی، اتصال",
                    ),
                    item(
                        "3",
                        "Setup Wizard",
                        "Guided first-run setup",
                        "راه‌انداز",
                        "راه‌اندازی مرحله‌به‌مرحله",
                    ),
                    item("0", "Back", "", "بازگشت", ""),
                ],
            )
            .as_str()
            {
                "1" => monitoring_menu(config_path, lang),
                "2" => {
                    crate::webpanel::advanced_settings(config_path, lang);
                    continue;
                }
                "3" => crate::console::setup(config_path),
                _ => continue,
            },
            "7" => uninstall(lang),
            _ => continue,
        };
        if code != exit::OK {
            out(&tui::notice(tui::Tone::Warn, &format!("exit {code}")));
        }
        tui::pause(lang);
    }
}

/// Gold styling is local to the root screen. Keep the compact fallback
/// for small SSH windows and leave all input and action handling to tui.
fn home_screen(cfg: Option<&Config>, lang: Lang, items: &[tui::Item]) -> String {
    let width = tui::width().min(80);
    if width < 40 {
        return home_header(cfg, lang) + &tui::menu(lang, width, items);
    }
    let snapshot = crate::console::snapshot(cfg);
    let web = cfg.map(|c| c.web.enabled);
    let color = !crate::console::palette().reset.is_empty();
    gold_home(&snapshot, web, width, items, color, tui::unicode())
}

fn gold_home(
    s: &crate::console::Snapshot,
    web: Option<bool>,
    width: usize,
    items: &[tui::Item],
    color: bool,
    unicode: bool,
) -> String {
    let n = width.saturating_sub(4);
    let paint = |code: &str, text: &str| {
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let white = "1;38;5;255";
    let gray = "38;5;247";
    let amber = "1;38;5;221";
    let red = "1;38;5;210";
    let pair = |left: &str, right: &str| {
        let used = tui::visible_len(left) + tui::visible_len(right);
        if used < n {
            format!("  {left}{}{right}\n", " ".repeat(n - used))
        } else {
            format!("  {left}\n  {right}\n")
        }
    };
    let stroke = if unicode { "─" } else { "-" };
    let rule = format!("  {}\n", paint("38;5;239", &stroke.repeat(n)));
    let mark = if unicode { "██" } else { "##" };
    let a = paint("38;5;214", mark);
    let b = paint("38;5;221", mark);
    let c = paint("38;5;229", mark);
    let mut out = format!("        {c}\n");
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    out.push_str(&pair(
        &format!("   {b} {c}   {}", paint(white, "IVM")),
        &paint(amber, version),
    ));
    let title = paint(gray, "Intelligent VPN Monitor");
    out.push_str(&format!("  {a} {b} {c}   {title}\n"));
    out.push_str(&rule);
    let status = match s.service.as_deref() {
        Some("active") => paint("1;38;5;79", if unicode { "● Running" } else { "* Running" }),
        Some("inactive" | "failed") => paint(red, "Stopped"),
        Some(_) => paint(amber, "Check service"),
        None => paint(gray, "Unknown"),
    };
    let uptime = s.uptime_s.map(crate::console::human_uptime);
    let up = format!("Up {}", uptime.as_deref().unwrap_or("--"));
    out.push_str(&pair(&status, &paint(gray, &up)));
    let tls_days = s
        .tls
        .as_deref()
        .and_then(|v| v.split_once(", valid "))
        .and_then(|(_, v)| v.split_whitespace().next()?.parse::<i64>().ok());
    let sep = if unicode { "·" } else { "/" };
    let panel = match (web, tls_days) {
        (None, _) => paint(gray, "--"),
        (Some(false), _) => paint(gray, "Disabled"),
        (Some(true), Some(d)) if d > 0 => paint(white, &format!("Enabled {sep} TLS {d}d")),
        (Some(true), Some(d)) if d < 0 => paint(red, "Enabled / TLS expired"),
        (Some(true), _) => paint(amber, "Enabled / Check TLS"),
    };
    out.push_str(&pair(&paint("38;5;254", "Web Panel"), &panel));
    let blocks = n.saturating_sub(11);
    for (name, value) in [("CPU", s.cpu_pct), ("RAM", s.mem_pct)] {
        let valid = value.filter(|v| (0.0..=100.0).contains(v));
        let filled = (valid.unwrap_or_default() * blocks as f64 / 100.0).round() as usize;
        let mut bar = paint(gray, name);
        bar.push(' ');
        let shades = ["38;5;214", "38;5;215", "38;5;221", "38;5;222", "38;5;229"];
        for i in 0..filled {
            let shade = shades[i * shades.len() / filled];
            bar.push_str(&paint(shade, if unicode { "▮" } else { "#" }));
        }
        let empty = if unicode { "▯" } else { "-" };
        bar.push_str(&paint("38;5;239", &empty.repeat(blocks - filled)));
        let pct = valid.map_or_else(|| "--".to_owned(), |v| format!("{v:.0}%"));
        out.push_str(&pair(&bar, &paint(white, &pct)));
    }
    out.push_str(&rule);
    let count = |v: Option<i64>| v.map_or_else(|| "--".to_owned(), |v| v.to_string());
    let panels = count(s.panels);
    let targets = count(s.targets);
    let incidents = count(s.incidents);
    let alert = if s.incidents.is_some_and(|v| v > 0) {
        amber
    } else {
        white
    };
    let col = n.saturating_sub(14) / 2;
    if panels.len() < col && targets.len() < col && incidents.len() <= 14 {
        let labels = format!("{:<col$}{:<col$}Open incidents", "Panels", "Targets");
        let values = format!("{panels:<col$}{targets:<col$}");
        out.push_str(&format!("  {}\n", paint(gray, &labels)));
        out.push_str(&format!(
            "  {}{}\n",
            paint(white, &values),
            paint(alert, &incidents)
        ));
    } else {
        out.push_str(&pair("Panels", &panels));
        out.push_str(&pair("Targets", &targets));
        out.push_str(&pair("Open incidents", &paint(alert, &incidents)));
    }
    out.push_str(&rule);
    for item in items {
        match item.key {
            "1" => out.push_str(&format!("  {}\n", paint(gray, "C O N T R O L"))),
            "4" => out.push_str(&format!("  {}\n", paint(gray, "M A I N T E N A N C E"))),
            _ => {}
        }
        let primary = item.key == "1";
        let key = if item.key == "0" { gray } else { amber };
        let name = if item.key == "7" { red } else { white };
        let arrow = if unicode { "›" } else { ">" };
        let right = match item.key {
            "0" | "7" => "",
            _ => arrow,
        };
        let key_text = format!("[{}]", item.key);
        let gap = n.saturating_sub(key_text.len() + 2 + item.en.len() + right.len());
        let pad = " ".repeat(gap);
        if primary && color {
            let key_cell = paint("1;38;5;221;48;5;235", &format!(" {key_text}  "));
            let label = paint("1;38;5;255;48;5;235", &format!("{}{pad}", item.en));
            let suffix = paint("1;38;5;221;48;5;235", right);
            let edge = if unicode { "┃" } else { "|" };
            let edge = paint(amber, edge);
            out.push_str(&format!("{edge}{key_cell}{label}{suffix}\n"));
        } else {
            out.push_str(&format!(
                "  {}  {}{pad}{}\n",
                paint(key, &key_text),
                paint(name, item.en),
                paint(gray, right)
            ));
        }
    }
    out.push_str(&rule);
    let credit = paint(gray, "github.com/AbolfazlMollazadeh");
    out.push_str(&format!("  {credit}\n"));
    out
}

/// Compact live status under the logo.
fn home_header(cfg: Option<&Config>, lang: Lang) -> String {
    let w = tui::width();
    let s = crate::console::snapshot(cfg);
    let mut o = tui::brand(lang, w);
    o.push_str(&tui::separator(w));
    let dash = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    let svc = match s.service.as_deref() {
        Some("active") => tui::tone(tui::t(lang, "Running", "در حال اجرا"), tui::Tone::Good),
        Some(_) => tui::tone(tui::t(lang, "Stopped", "متوقف"), tui::Tone::Bad),
        None => "—".into(),
    };
    let web = match cfg {
        Some(c) if c.web.enabled => tui::tone(tui::t(lang, "Enabled", "فعال"), tui::Tone::Good),
        Some(_) => tui::tone(tui::t(lang, "Disabled", "غیرفعال"), tui::Tone::Warn),
        None => "—".into(),
    };
    let mut rows: Vec<(&str, &str, String)> = vec![
        ("Service", "سرویس", svc),
        ("Web Panel", "پنل وب", web),
        (
            "Server",
            "سرور",
            tui::ltr(&format!(
                "CPU {} · RAM {} · up {}",
                dash(s.cpu_pct.map(|v| format!("{v:.0}%"))),
                dash(s.mem_pct.map(|v| format!("{v:.0}%"))),
                dash(s.uptime_s.map(crate::console::human_uptime))
            )),
        ),
    ];
    let (tg, pn) = (
        dash(s.targets.map(|v| v.to_string())),
        dash(s.panels.map(|v| v.to_string())),
    );
    rows.push((
        "Monitoring",
        "پایش",
        if lang == Lang::Fa {
            tui::rtl(
                lang,
                &format!("{} هدف / {} پنل", tui::ltr(&tg), tui::ltr(&pn)),
            )
        } else {
            format!("{tg} targets / {pn} panels")
        },
    ));
    if let Some(n) = s.incidents.filter(|n| *n > 0) {
        rows.push((
            "Incidents",
            "رخدادها",
            tui::tone(&n.to_string(), tui::Tone::Warn),
        ));
    }
    o.push_str(&tui::rows(lang, w, &rows));
    o.push_str(&tui::separator(w));
    o
}

/// Clear the screen and show a titled submenu; returns the chosen key.
fn screen(
    lang: Lang,
    en: &'static str,
    fa: &'static str,
    pre: Option<String>,
    items: &[tui::Item],
) -> String {
    tui::clear();
    out(&tui::title(lang, en, fa));
    out(&tui::separator(tui::width()));
    if let Some(p) = pre {
        out(&p);
    }
    out(&tui::menu(lang, tui::width(), items));
    let keys: Vec<&str> = items.iter().map(|i| i.key).collect();
    tui::choose(lang, &keys)
}

fn print_result(r: Result<String, String>) -> u8 {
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

fn l(lang: Lang, en: &'static str, fa: &'static str) -> &'static str {
    if lang == Lang::Fa { fa } else { en }
}

fn telegram_menu(config_path: &Path, lang: Lang) -> Option<u8> {
    let cfg = match load(config_path) {
        Ok(c) => c,
        Err(e) => return Some(fail(&e)),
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
    let status = match &current {
        Some(s) => tui::rows(
            lang,
            tui::width(),
            &[
                (
                    "Status",
                    "وضعیت",
                    tui::tone(l(lang, "On", "فعال"), tui::Tone::Good),
                ),
                ("Bot", "ربات", tui::ltr(&format!("@{}", s.bot_username))),
                ("Chat", "گفت‌وگو", tui::ltr(&s.chat_id.to_string())),
            ],
        ),
        None => tui::rows(
            lang,
            tui::width(),
            &[(
                "Status",
                "وضعیت",
                tui::tone(l(lang, "Not set up", "تنظیم نشده"), tui::Tone::Warn),
            )],
        ),
    };
    let mut items = vec![item(
        "1",
        "Set Up",
        "Connect or replace bot",
        "راه‌اندازی",
        "اتصال یا جایگزینی ربات",
    )];
    if current.is_some() {
        items.push(item(
            "2",
            "Turn Off",
            "Delete the token",
            "خاموش کردن",
            "حذف توکن",
        ));
    }
    items.push(item(
        "3",
        "Connection",
        "Direct or through a proxy",
        "اتصال",
        "مستقیم یا از راه پروکسی",
    ));
    items.push(item("0", "Back", "", "بازگشت", ""));
    Some(
        match screen(lang, "Telegram Bot", "ربات تلگرام", Some(status), &items).as_str() {
            "1" => match crate::console::telegram_setup(&cfg, lang) {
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
            "3" => return telegram_proxy_menu(&cfg, lang),
            "2" if current.is_some() => {
                if !confirm(
                    lang,
                    l(
                        lang,
                        "Turn off Telegram and delete the stored token?",
                        "تلگرام خاموش و توکن حذف شود؟",
                    ),
                ) {
                    return Some(exit::OK);
                }
                let r = crate::storage::Db::open(
                    &cfg.database_path(),
                    crate::storage::OpenMode::ReadWriteMigrate,
                )
                .map_err(|e| e.to_string())
                .and_then(|db| {
                    let c = db.connection();
                    crate::settings::delete(c, crate::telegram::SETTING)
                        .map_err(|e| e.to_string())?;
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
            _ => return None,
        },
    )
}

/// Telegram Bot > Connection: the optional proxy. Shows where Telegram goes,
/// never a password.
fn telegram_proxy_menu(cfg: &crate::config::Config, lang: Lang) -> Option<u8> {
    use crate::telegram::{Route, proxy};
    let open =
        |mode| crate::storage::Db::open(&cfg.database_path(), mode).map_err(|e| e.to_string());
    let stored = match open(crate::storage::OpenMode::ReadOnly).and_then(|db| proxy::stored(&db)) {
        Ok(s) => s,
        Err(e) => {
            err(&crate::redact::redact(&e));
            return Some(exit::INTERNAL);
        }
    };
    let on = stored.as_ref().is_some_and(|s| s.enabled);
    let mut rows = vec![(
        "Connection",
        "اتصال",
        if on {
            tui::tone(l(lang, "Proxy", "پروکسی"), tui::Tone::Good)
        } else {
            l(lang, "Direct", "مستقیم").to_string()
        },
    )];
    if let Some(s) = &stored {
        let login = match (s.username.is_empty(), s.has_password) {
            (true, _) => l(lang, "None", "ندارد"),
            (_, true) => l(lang, "User name and password", "نام کاربری و رمز"),
            (_, false) => l(lang, "User name only", "فقط نام کاربری"),
        };
        rows.push(("Type", "نوع", tui::ltr(s.kind.label())));
        rows.push(("Proxy", "پروکسی", tui::ltr(&s.endpoint())));
        rows.push(("Login", "ورود", login.to_string()));
    }
    let mut items = vec![if stored.is_some() {
        item(
            "1",
            "Change",
            "Enter another proxy",
            "تغییر",
            "وارد کردن پروکسی دیگر",
        )
    } else {
        item(
            "1",
            "Set Up",
            "HTTP, HTTPS or SOCKS5",
            "راه‌اندازی",
            "HTTP، HTTPS یا SOCKS5",
        )
    }];
    if stored.is_some() {
        items.push(item(
            "2",
            "Test",
            "Connect to Telegram now",
            "آزمایش",
            "اتصال به تلگرام",
        ));
        items.push(if on {
            item(
                "3",
                "Turn Off",
                "Connect directly, keep the proxy",
                "خاموش کردن",
                "اتصال مستقیم، پروکسی می‌ماند",
            )
        } else {
            item(
                "3",
                "Turn On",
                "Use this proxy",
                "روشن کردن",
                "استفاده از این پروکسی",
            )
        });
        items.push(item(
            "4",
            "Remove",
            "Delete the proxy and its password",
            "حذف",
            "حذف پروکسی و رمز آن",
        ));
    }
    items.push(item("0", "Back", "", "بازگشت", ""));
    let choice = screen(
        lang,
        "Telegram Connection",
        "اتصال تلگرام",
        Some(tui::rows(lang, tui::width(), &rows)),
        &items,
    );
    let result = (|| -> Result<Option<String>, String> {
        let key = crate::secrets::MasterKey::load(&cfg.key_path()).map_err(|e| e.to_string())?;
        let check = |p: &proxy::Proxy| -> Result<String, String> {
            out(l(
                lang,
                "Testing the proxy ...\n",
                "در حال آزمایش پروکسی ...\n",
            ));
            let db = open(crate::storage::OpenMode::ReadOnly)?;
            let token = crate::telegram::token(&db, &key);
            drop(db);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            match rt.block_on(proxy::test(&Route::Proxy(Box::new(p.clone())), token)) {
                Ok(r) => Ok(format!(
                    "{} ({:.0} ms)",
                    l(
                        lang,
                        "Connected to Telegram through the proxy",
                        "اتصال به تلگرام از راه پروکسی برقرار شد"
                    ),
                    r.telegram_ms
                )),
                Err(crate::telegram::TgError::Unauthorized) => Ok(l(
                    lang,
                    "The proxy works, but Telegram rejected the stored bot token",
                    "پروکسی کار می‌کند، اما تلگرام توکن ذخیره‌شده را نپذیرفت",
                )
                .to_string()),
                Err(e) => Err(e.to_string()),
            }
        };
        let current = || -> Result<proxy::Proxy, String> {
            let settings = stored.clone().ok_or("no proxy is stored")?;
            let db = open(crate::storage::OpenMode::ReadOnly)?;
            let password =
                proxy::stored_password(&db, &key, &settings).map_err(|e| e.to_string())?;
            Ok(proxy::Proxy { settings, password })
        };
        match (choice.as_str(), stored.is_some()) {
            ("1", _) => {
                let p = ask_proxy(lang)?;
                let msg = check(&p)?;
                let mut db = open(crate::storage::OpenMode::ReadWriteMigrate)?;
                proxy::save(&mut db, &key, &p)?;
                Ok(Some(format!(
                    "{msg}. {}",
                    l(lang, "Saved and turned on.", "ذخیره و روشن شد.")
                )))
            }
            ("2", true) => check(&current()?).map(Some),
            ("3", true) => {
                if !on {
                    out(&format!("{}\n", check(&current()?)?));
                }
                let db = open(crate::storage::OpenMode::ReadWriteMigrate)?;
                proxy::set_enabled(&db, !on)?;
                Ok(Some(
                    if on {
                        l(
                            lang,
                            "The proxy is off. Telegram is reached directly.",
                            "پروکسی خاموش است. اتصال به تلگرام مستقیم است.",
                        )
                    } else {
                        l(lang, "The proxy is on.", "پروکسی روشن است.")
                    }
                    .into(),
                ))
            }
            ("4", true) => {
                if !confirm(
                    lang,
                    l(
                        lang,
                        "Remove the proxy and its password? Telegram will be reached directly.",
                        "پروکسی و رمز آن حذف شود؟ اتصال به تلگرام مستقیم می‌شود.",
                    ),
                ) {
                    return Ok(Some(String::new()));
                }
                let db = open(crate::storage::OpenMode::ReadWriteMigrate)?;
                proxy::remove(&db)?;
                Ok(Some(l(lang, "Proxy removed.", "پروکسی حذف شد.").into()))
            }
            _ => Ok(None),
        }
    })();
    crate::ops::restore_ownership(cfg);
    match result {
        Ok(None) => None,
        Ok(Some(m)) => {
            if !m.is_empty() {
                out(&format!("{m}\n"));
            }
            Some(exit::OK)
        }
        Err(e) => {
            err(&format!(
                "{} {}",
                crate::redact::redact(&e),
                l(lang, "(nothing was changed)", "(چیزی تغییر نکرد)")
            ));
            Some(exit::DEGRADED)
        }
    }
}

fn ask_proxy(lang: Lang) -> Result<crate::telegram::proxy::Proxy, String> {
    use crate::telegram::proxy::{Proxy, ProxyKind, ProxySettings, password_ok};
    let need = || l(lang, "cancelled", "لغو شد").to_string();
    out(&format!(
        "{}\n",
        l(
            lang,
            "1 SOCKS5h (the proxy looks up Telegram)  2 SOCKS5  3 HTTP CONNECT  4 HTTPS",
            "1 SOCKS5h (نام تلگرام را پروکسی پیدا می‌کند)  2 SOCKS5  3 HTTP CONNECT  4 HTTPS"
        )
    ));
    let kind = match ask(l(lang, "Proxy type", "نوع پروکسی"), Some("1"))
        .ok_or_else(need)?
        .trim()
    {
        "1" => ProxyKind::Socks5h,
        "2" => ProxyKind::Socks5,
        "3" => ProxyKind::Http,
        "4" => ProxyKind::Https,
        _ => return Err(l(lang, "unknown proxy type", "نوع پروکسی نامعتبر است").into()),
    };
    let host = ask(l(lang, "Proxy host", "نشانی پروکسی"), None).ok_or_else(need)?;
    let port = ask(l(lang, "Proxy port", "پورت پروکسی"), None)
        .ok_or_else(need)?
        .trim()
        .parse()
        .map_err(|_| "the port must be between 1 and 65535")?;
    let username = ask(
        l(
            lang,
            "User name (empty for none)",
            "نام کاربری (خالی یعنی ندارد)",
        ),
        Some(""),
    )
    .unwrap_or_default();
    let mut settings = ProxySettings {
        enabled: true,
        kind,
        host,
        port,
        username,
        has_password: false,
    };
    settings.validate()?;
    let password = if settings.username.is_empty() {
        None
    } else {
        let p = rpassword::prompt_password(l(
            lang,
            "Password (hidden, empty for none): ",
            "رمز (نمایش داده نمی‌شود، خالی یعنی ندارد): ",
        ))
        .map_err(|e| e.to_string())?;
        if !password_ok(&p) {
            return Err("the password is not valid".into());
        }
        (!p.is_empty()).then(|| crate::redact::SecretString::new(p))
    };
    settings.has_password = password.is_some();
    Ok(Proxy { settings, password })
}

fn update_menu(lang: Lang) -> Option<u8> {
    let installer = Path::new("/usr/local/lib/ivm/ivm-install.sh");
    let a = screen(
        lang,
        "Update",
        "به‌روزرسانی",
        Some(tui::rows(
            lang,
            tui::width(),
            &[(
                "Installed",
                "نسخه نصب‌شده",
                tui::ltr(env!("CARGO_PKG_VERSION")),
            )],
        )),
        &[
            item(
                "1",
                "Update",
                "Latest signed release",
                "به‌روزرسانی",
                "آخرین نسخه امضاشده",
            ),
            item(
                "2",
                "Repair",
                "Reinstall this release",
                "تعمیر",
                "نصب دوباره همین نسخه",
            ),
            item(
                "3",
                "Roll Back",
                "Installed older release",
                "بازگشت",
                "نسخه قبلی نصب‌شده",
            ),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let action = match a.as_str() {
        "1" => "update",
        "2" => "repair",
        "3" => {
            let _ = release_command(crate::cli::ReleaseAction::List);
            return Some(
                match ask(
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
                },
            );
        }
        _ => return None,
    };
    if !installer.exists() {
        err(l(
            lang,
            "The installer copy is missing; run: bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)",
            "نسخه نصب‌کننده موجود نیست؛ اجرا کنید: bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)",
        ));
        return Some(exit::CONFIG);
    }
    // The local installer fetches and verifies the release with the pinned
    // key; it makes a verified backup before changing anything.
    let mut c = std::process::Command::new("bash");
    c.arg(installer).args(["--action", action, "--no-setup"]);
    let _ = std::io::stdout().flush();
    Some(match c.status() {
        Ok(s) if s.success() => exit::OK,
        _ => exit::INTERNAL,
    })
}

/// Monitoring interval for the first-run setup.
pub(crate) fn monitoring_interval(config_path: &Path, lang: Lang) -> u8 {
    monitoring_menu(config_path, lang)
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
    // What server nodes trust now; a change disconnects them.
    let pin_before = match action {
        TlsAction::Acme { .. } | TlsAction::Lab | TlsAction::Import { .. } => {
            crate::access::installed_pin(&cfg)
        }
        _ => None,
    };
    match action {
        TlsAction::Check => crate::access::tls_check(config_path),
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
                    crate::access::activate(&cfg, pin_before)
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
                    crate::access::activate(&cfg, pin_before)
                }
                Err(e) => {
                    err(&format!(
                        "ACME issuance failed; nothing was installed and the configuration is unchanged: {e}"
                    ));
                    crate::access::print_findings(
                        &crate::access::issuance_findings(&cfg.web.public_host, http_port),
                        true,
                    );
                    exit::DEGRADED
                }
            }
        }
        TlsAction::Renew { force, json } => {
            if cfg.web.enabled && cfg.web.tls_mode == TlsMode::Lab {
                return match ops::renew_lab(&cfg, force) {
                    Ok(Some(s)) => {
                        out(&if json {
                            format!("{}\n", serde_json::json!({ "issued": s }))
                        } else {
                            format!(
                                "This server's own certificate was issued again (expires {}); its CA is unchanged unless it was expiring. The running service loads it within a minute.\n",
                                s.not_after
                            )
                        });
                        exit::OK
                    }
                    Ok(None) => {
                        if !json {
                            out("Not due.\n");
                        }
                        exit::OK
                    }
                    Err(e) => fail(&e),
                };
            }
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
                    crate::access::activate(&cfg, pin_before)
                }
                Err(e) => fail(&e),
            },
            Err(e) => fail(&e),
        },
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
    s.push_str(&format!("  URL                 {}\n", w.url()));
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
        if let Err(e) = ops::low_port_permission(cfg.web.port) {
            err(&e);
        }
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
        cfg.web.url(),
        cfg.web.bind,
        cfg.web.port,
        cfg.web.origin(),
        cfg.web.tls_mode,
        summary.subject_alt_names.join(", "),
        summary.not_after,
        match cfg.web.tls_mode {
            TlsMode::Lab => "automatic: ivm-renew.timer re-issues it from the same CA",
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
    match a.panel_path.as_deref() {
        None => {}
        Some("random") => match crate::webpanel::new_panel_path() {
            Ok(p) => cfg.web.panel_path = p,
            Err(e) => {
                err(&e);
                return exit::INTERNAL;
            }
        },
        Some(p) => match crate::config::normalize_panel_path(p) {
            Ok(p) => cfg.web.panel_path = p,
            Err(e) => {
                err(&format!("--panel-path: {e}"));
                return exit::CONFIG;
            }
        },
    }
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

fn service_menu(config_path: &Path, lang: Lang) -> Option<u8> {
    let status = tui::rows(
        lang,
        tui::width(),
        &[(
            "Service",
            "سرویس",
            if ops::service_active() {
                tui::tone(l(lang, "Running", "در حال اجرا"), tui::Tone::Good)
            } else {
                tui::tone(l(lang, "Stopped", "متوقف"), tui::Tone::Bad)
            },
        )],
    );
    let c = screen(
        lang,
        "Service",
        "سرویس",
        Some(status),
        &[
            item("1", "Status", "Detailed state", "وضعیت", "جزئیات وضعیت"),
            item("2", "Start", "Start monitoring", "شروع", "شروع پایش"),
            item("3", "Stop", "Stop monitoring", "توقف", "توقف پایش"),
            item(
                "4",
                "Restart",
                "Restart IVM",
                "ری‌استارت",
                "راه‌اندازی دوباره",
            ),
            item("5", "Logs", "Last 50 lines", "لاگ‌ها", "۵۰ خط آخر"),
            item(
                "6",
                "Start at Boot",
                "Enable autostart",
                "اجرای خودکار",
                "فعال در بوت",
            ),
            item(
                "7",
                "No Autostart",
                "Disable at boot",
                "بدون اجرای خودکار",
                "غیرفعال در بوت",
            ),
            item(
                "8",
                "Health & Version",
                "Engine status",
                "سلامت و نسخه",
                "وضعیت موتور",
            ),
            item(
                "9",
                "Full Check",
                "All diagnostics",
                "بررسی کامل",
                "همه بررسی‌ها",
            ),
            item("0", "Back", "", "بازگشت", ""),
        ],
    );
    let r = match c.as_str() {
        "1" => ops::systemctl(&["status", "ivm.service", "--no-pager"]),
        "2" => ops::systemctl(&["start", "ivm.service"]),
        "3" => {
            if !confirm(lang, l(lang, "Stop monitoring?", "پایش متوقف شود؟")) {
                return Some(exit::OK);
            }
            ops::systemctl(&["stop", "ivm.service"])
        }
        "4" => ops::systemctl(&["restart", "ivm.service"]),
        "5" => ops::journal(50),
        "6" => ops::systemctl(&["enable", "ivm.service"]),
        "8" => return Some(health_and_version(config_path)),
        "9" => return Some(diagnose(config_path, false)),
        "7" => {
            if !confirm(
                lang,
                l(
                    lang,
                    "Disable automatic start at boot?",
                    "اجرای خودکار در بوت غیرفعال شود؟",
                ),
            ) {
                return Some(exit::OK);
            }
            ops::systemctl(&["disable", "ivm.service"])
        }
        _ => return None,
    };
    let r = r.map(|t| {
        if t.trim().is_empty() {
            l(lang, "Done.", "انجام شد.").to_string()
        } else {
            t
        }
    });
    Some(print_result(r))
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
            let restored = crate::backup::restore(&cfg, config_path, &file);
            crate::ops::restore_ownership(&cfg);
            match restored {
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
