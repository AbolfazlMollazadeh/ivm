//! Terminal console: the status header shown by `sudo ivm`, the first-run
//! setup wizard (`ivm setup`) and Telegram setup from the terminal.
//!
//! Every figure in the header is read from the real system or IVM's own
//! database; anything that cannot be read is shown as "—", never invented.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::time::Duration;

use crate::cli_i18n::Lang;
use crate::config::Config;

pub struct Palette {
    pub gold: &'static str,
    pub bright: &'static str,
    pub dim: &'static str,
    pub green: &'static str,
    pub red: &'static str,
    pub yellow: &'static str,
    pub bold: &'static str,
    pub reset: &'static str,
}

pub fn palette() -> Palette {
    let color = std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").is_ok_and(|t| t != "dumb");
    if !color {
        return Palette {
            gold: "",
            bright: "",
            dim: "",
            green: "",
            red: "",
            yellow: "",
            bold: "",
            reset: "",
        };
    }
    let truecolor = matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    );
    Palette {
        gold: if truecolor {
            "\x1b[38;2;212;175;55m"
        } else {
            "\x1b[38;5;178m"
        },
        bright: if truecolor {
            "\x1b[38;2;255;191;36m"
        } else {
            "\x1b[38;5;220m"
        },
        dim: "\x1b[2m",
        green: "\x1b[32m",
        red: "\x1b[31m",
        yellow: "\x1b[33m",
        bold: "\x1b[1m",
        reset: "\x1b[0m",
    }
}

fn unicode() -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .is_some_and(|v| v.to_ascii_uppercase().contains("UTF"))
}

/// Real-time facts for the header.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub service: Option<String>,
    pub uptime_s: Option<u64>,
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub dashboard: Option<String>,
    pub tls: Option<String>,
    pub panels: Option<i64>,
    pub targets: Option<i64>,
    pub subscriptions: Option<i64>,
    pub incidents: Option<i64>,
}

fn cpu_times() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/stat").ok()?;
    let f: Vec<u64> = s
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse().ok())
        .collect();
    let idle = f.get(3)? + f.get(4).copied().unwrap_or(0);
    Some((f.iter().sum(), idle))
}

pub fn snapshot(cfg: Option<&Config>) -> Snapshot {
    let mut s = Snapshot {
        service: crate::ops::systemctl(&["is-active", "ivm.service"])
            .ok()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty()),
        uptime_s: std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|u| u.split_whitespace().next()?.parse::<f64>().ok())
            .map(|u| u as u64),
        ..Snapshot::default()
    };
    if let Some((t0, i0)) = cpu_times() {
        std::thread::sleep(Duration::from_millis(250));
        if let Some((t1, i1)) = cpu_times() {
            let dt = t1.saturating_sub(t0);
            if dt > 0 {
                s.cpu_pct = Some(100.0 * (dt - i1.saturating_sub(i0).min(dt)) as f64 / dt as f64);
            }
        }
    }
    if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
        let get = |k: &str| {
            m.lines()
                .find(|l| l.starts_with(k))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        };
        if let (Some(t), Some(a)) = (get("MemTotal:"), get("MemAvailable:"))
            && t > 0.0
        {
            s.mem_pct = Some(100.0 * (t - a) / t);
        }
    }
    let Some(cfg) = cfg else { return s };
    if cfg.web.enabled {
        s.dashboard = Some(format!(
            "https://{}:{}",
            if cfg.web.public_host.contains(':') {
                format!("[{}]", cfg.web.public_host)
            } else {
                cfg.web.public_host.clone()
            },
            cfg.web.port
        ));
        s.tls = Some(match crate::ops::cert_summary(cfg) {
            Ok(c) => {
                let days = (c.not_after_ms - crate::domain::UnixMillis::now().0) / 86_400_000;
                format!("{:?}, valid {days} more days", cfg.web.tls_mode).to_lowercase()
            }
            Err(_) => "certificate problem (see TLS menu)".into(),
        });
    }
    if let Ok(db) =
        crate::storage::Db::open(&cfg.database_path(), crate::storage::OpenMode::ReadOnly)
    {
        let c = db.connection();
        let n = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0)).ok();
        s.panels = n("SELECT COUNT(*) FROM panels");
        s.targets = n("SELECT COUNT(*) FROM targets");
        s.subscriptions = n("SELECT COUNT(*) FROM subscriptions");
        s.incidents = n("SELECT COUNT(*) FROM incidents WHERE state = 'open'");
    }
    s
}

fn dash<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "—".to_string(), |x| x.to_string())
}

fn human_uptime(s: u64) -> String {
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else {
        format!("{h}h {m}m")
    }
}

/// The header block; fits a 40-column mobile SSH terminal.
pub fn header(cfg: Option<&Config>, lang: Lang) -> String {
    let p = palette();
    let s = snapshot(cfg);
    let line = if unicode() {
        "────────────────────────────────────"
    } else {
        "------------------------------------"
    };
    let fa = lang == Lang::Fa;
    let svc = match s.service.as_deref() {
        Some("active") => format!(
            "{}{}{}",
            p.green,
            if fa { "فعال" } else { "running" },
            p.reset
        ),
        Some(x) => format!("{}{x}{}", p.red, p.reset),
        None => "—".into(),
    };
    let row = |k_en: &str, k_fa: &str, v: String| {
        format!(
            "  {}{:<11}{} {v}\n",
            p.dim,
            if fa { k_fa } else { k_en },
            p.reset
        )
    };
    let mut o = String::new();
    o.push_str(&format!(
        "\n{}{} IVM{} {}{}  {}\n{}{line}{}\n",
        p.gold,
        p.bold,
        p.reset,
        p.bright,
        env!("CARGO_PKG_VERSION"),
        if fa {
            "پایشگر هوشمند VPN"
        } else {
            "Intelligent VPN Monitor"
        },
        p.gold,
        p.reset
    ));
    o.push_str(&row("Service", "سرویس", svc));
    o.push_str(&row(
        "Uptime",
        "روشن بودن",
        dash(s.uptime_s.map(human_uptime)),
    ));
    o.push_str(&row(
        "CPU / RAM",
        "پردازنده/حافظه",
        format!(
            "{} / {}",
            dash(s.cpu_pct.map(|v| format!("{v:.0}%"))),
            dash(s.mem_pct.map(|v| format!("{v:.0}%")))
        ),
    ));
    o.push_str(&row(
        "Dashboard",
        "داشبورد",
        s.dashboard.clone().unwrap_or_else(|| {
            if fa {
                "غیرفعال".into()
            } else {
                "off".into()
            }
        }),
    ));
    if let Some(t) = s.tls {
        o.push_str(&row("TLS", "TLS", t));
    }
    o.push_str(&row(
        "Monitoring",
        "پایش",
        format!(
            "{} {} · {} {} · {} {}",
            dash(s.targets),
            if fa { "هدف" } else { "targets" },
            dash(s.panels),
            if fa { "پنل" } else { "panels" },
            dash(s.subscriptions),
            if fa { "اشتراک" } else { "feeds" }
        ),
    ));
    let inc = match s.incidents {
        Some(0) => format!("{}0{}", p.green, p.reset),
        Some(n) => format!("{}{n}{}", p.yellow, p.reset),
        None => "—".into(),
    };
    o.push_str(&row("Incidents", "رخدادها", inc));
    o.push_str(&format!("{}{line}{}\n", p.gold, p.reset));
    o
}

// ------------------------------------------------------------------ input

fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

fn ask(prompt: &str, default: &str) -> String {
    let p = palette();
    if default.is_empty() {
        out(&format!("{}{prompt}{}: ", p.bright, p.reset));
    } else {
        out(&format!("{}{prompt}{} [{default}]: ", p.bright, p.reset));
    }
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let a: String = line
        .trim()
        .chars()
        .map(|c| crate::auth::pin::normalize_digit(c).unwrap_or(c))
        .collect();
    if a.is_empty() { default.to_string() } else { a }
}

fn yes(prompt: &str, default_yes: bool, lang: Lang) -> bool {
    let d = if default_yes { "y" } else { "n" };
    let hint = if lang == Lang::Fa {
        "(y/n · بله/خیر)"
    } else {
        "(y/n)"
    };
    let a = ask(&format!("{prompt} {hint}"), d);
    matches!(a.as_str(), "y" | "Y" | "yes" | "YES" | "بله" | "آره")
}

// ------------------------------------------------------------------ Telegram

/// Configure Telegram from the terminal: hidden token, numeric chat ID,
/// language and summary options; a real test message must be delivered
/// before anything is stored.
pub fn telegram_setup(cfg: &Config, lang: Lang) -> Result<String, String> {
    let fa = lang == Lang::Fa;
    out(&format!(
        "{}\n",
        if fa {
            "توکن ربات را از @BotFather و شناسه عددی تلگرام خود را آماده کنید. توکن نمایش داده نمی‌شود و رمزنگاری‌شده ذخیره می‌شود."
        } else {
            "You need the bot token from @BotFather and your numeric Telegram ID. The token is not echoed and is stored encrypted."
        }
    ));
    let token = rpassword::prompt_password(if fa {
        "توکن ربات: "
    } else {
        "Bot token: "
    })
    .map_err(|e| e.to_string())?;
    let token = token.trim().to_string();
    if token.len() > 100 || !token.contains(':') || token.chars().any(char::is_whitespace) {
        return Err("this does not look like a BotFather token".into());
    }
    let chat: i64 = ask(
        if fa {
            "شناسه عددی تلگرام شما"
        } else {
            "Your numeric Telegram ID"
        },
        "",
    )
    .parse()
    .map_err(|_| "the Telegram ID must be a number".to_string())?;
    let msg_lang = if ask(
        if fa {
            "زبان پیام‌ها: 1 English، 2 فارسی"
        } else {
            "Message language: 1 English, 2 Persian"
        },
        if fa { "2" } else { "1" },
    ) == "2"
    {
        crate::incidents::messages::Lang::Fa
    } else {
        crate::incidents::messages::Lang::En
    };
    let humor = msg_lang == crate::incidents::messages::Lang::Fa
        && yes(
            if fa {
                "حالت شوخ‌طبعی فارسی؟"
            } else {
                "Persian Humor Mode?"
            },
            false,
            lang,
        );
    let digest = yes(
        if fa {
            "خلاصه روزانه؟"
        } else {
            "Daily summary?"
        },
        true,
        lang,
    );
    let token = crate::redact::SecretString::new(token);
    let key = crate::secrets::MasterKey::load(&cfg.key_path()).map_err(|e| e.to_string())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let res = rt
        .block_on(crate::telegram::setup(
            &token,
            chat,
            &cfg.observer.label,
            msg_lang,
        ))
        .map_err(|e| e.to_string())?;
    let s = crate::telegram::Settings {
        enabled: true,
        chat_id: chat,
        language: msg_lang,
        humor,
        milestones: true,
        bot_username: res.bot_username.clone(),
        daily_digest: digest,
        digest_hour_utc: 5,
    };
    let mut db = crate::storage::Db::open(
        &cfg.database_path(),
        crate::storage::OpenMode::ReadWriteMigrate,
    )
    .map_err(|e| e.to_string())?;
    crate::secrets::SecretStore { key: &key }
        .put(&mut db, crate::telegram::TOKEN_ID, "telegram-token", &token)
        .map_err(|e| e.to_string())?;
    crate::settings::put(db.connection(), crate::telegram::SETTING, &s)
        .map_err(|e| e.to_string())?;
    crate::settings::delete(db.connection(), crate::telegram::SETTING_OFFSET)
        .map_err(|e| e.to_string())?;
    drop(db);
    crate::ops::restore_ownership(cfg);
    Ok(res.bot_username)
}

// ------------------------------------------------------------------ setup

/// First-run wizard. Every optional part can be skipped; nothing is exposed
/// to other networks without the operator choosing it in the web step.
pub fn setup(config_path: &Path, lang: Option<Lang>) -> u8 {
    use crate::app::exit;
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        eprintln!("ivm setup needs an interactive terminal");
        return exit::CONFIG;
    }
    if crate::ops::euid() != Some(0) {
        eprintln!("run: sudo ivm setup");
        return exit::CONFIG;
    }
    let lang = lang.unwrap_or_else(|| {
        if ask("Language / زبان: 1 English, 2 فارسی", "1") == "2" {
            Lang::Fa
        } else {
            Lang::En
        }
    });
    let fa = lang == Lang::Fa;
    let p = palette();
    let title = |n: u8, en: &str, f: &str| {
        out(&format!(
            "\n{}{}{n}/5{} {}{}{}\n",
            p.gold,
            p.bold,
            p.reset,
            p.bold,
            if fa { f } else { en },
            p.reset
        ));
    };
    out(&header(Config::load(config_path).ok().as_ref(), lang));

    title(1, "Web dashboard", "داشبورد وب");
    if yes(
        if fa {
            "داشبورد وب اکنون پیکربندی شود؟"
        } else {
            "Configure the web dashboard now?"
        },
        true,
        lang,
    ) {
        let _ = crate::menu::web_setup_wizard(config_path, lang);
    }

    title(2, "Access PIN", "کد دسترسی");
    if yes(
        if fa {
            "یک کد دسترسی شش‌رقمی جدید تنظیم شود؟"
        } else {
            "Set a new six-digit access PIN?"
        },
        Config::load(config_path).is_ok_and(|c| c.web.enabled),
        lang,
    ) {
        let _ = crate::menu::pin_reset(config_path, lang);
    }

    title(3, "Monitoring interval", "بازه پایش");
    if yes(
        if fa {
            "بازه نمونه‌برداری سرور تغییر کند؟ (پیش‌فرض ۱۰ ثانیه)"
        } else {
            "Change the server sampling interval? (default 10 s)"
        },
        false,
        lang,
    ) {
        let _ = crate::menu::monitoring_interval(config_path, lang);
    }

    title(
        4,
        "Telegram notifications (optional)",
        "اعلان‌های تلگرام (اختیاری)",
    );
    if yes(
        if fa {
            "تلگرام اکنون متصل شود؟"
        } else {
            "Connect Telegram now?"
        },
        false,
        lang,
    ) {
        match Config::load(config_path)
            .map_err(|e| e.to_string())
            .and_then(|c| telegram_setup(&c, lang))
        {
            Ok(bot) => out(&format!(
                "{}{}{} @{bot}\n",
                p.green,
                if fa {
                    "پیام آزمایشی ارسال شد:"
                } else {
                    "Test message delivered by"
                },
                p.reset
            )),
            Err(e) => out(&format!(
                "{}{}{} {}\n",
                p.yellow,
                if fa {
                    "تلگرام تنظیم نشد:"
                } else {
                    "Telegram was not set up:"
                },
                p.reset,
                crate::redact::redact(&e)
            )),
        }
    }

    title(
        5,
        "Targets, panels and subscriptions",
        "اهداف، پنل‌ها و اشتراک‌ها",
    );
    let cfg = Config::load(config_path).ok();
    match cfg.as_ref().filter(|c| c.web.enabled) {
        Some(c) => out(&format!(
            "{}\n  https://{}:{}\n",
            if fa {
                "این موارد در داشبورد اضافه می‌شوند (همه اختیاری‌اند):"
            } else {
                "Add them in the dashboard (all optional): Network › Manage checks, Panels › Connect a panel, Subscriptions › Add."
            },
            c.web.public_host,
            c.web.port
        )),
        None => out(if fa {
            "داشبورد فعال نیست؛ برای افزودن پنل و اشتراک ابتدا آن را با sudo ivm فعال کنید.\n"
        } else {
            "The dashboard is off; enable it with `sudo ivm` to add panels and subscriptions.\n"
        }),
    }
    out(&format!(
        "\n{}{}{}\n  {}\n  {}\n",
        p.green,
        if fa {
            "راه‌اندازی تمام شد."
        } else {
            "Setup finished."
        },
        p.reset,
        if fa {
            "منو: sudo ivm"
        } else {
            "Menu: sudo ivm"
        },
        if fa {
            "فراموشی کد دسترسی: sudo ivm auth reset"
        } else {
            "Forgot the PIN: sudo ivm auth reset"
        }
    ));
    exit::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_never_invents_values() {
        let h = header(None, Lang::En);
        assert!(h.contains("Intelligent VPN Monitor"));
        // Without a configuration there is no database: counts are unknown.
        assert!(h.contains("— targets"), "{h}");
        assert!(h.contains("off"));
        let fa = header(None, Lang::Fa);
        assert!(fa.contains("داشبورد"));
    }

    #[test]
    fn uptime_format() {
        assert_eq!(human_uptime(3 * 86_400 + 7200), "3d 2h");
        assert_eq!(human_uptime(3660), "1h 1m");
    }
}
