//! Notification wording (N05). Facts first in a professional tone, English
//! or Persian. Persian Humor Mode is opt-in, adds one rotating line on its
//! own, and never replaces measurements or advice.

use super::{Evidence, Payload};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Fa,
}

fn time(ms: i64) -> String {
    // HH:MM UTC
    let s = crate::domain::UnixMillis(ms).to_rfc3339();
    format!("{} UTC", s.get(11..16).unwrap_or(""))
}

pub fn duration(s: i64, lang: Lang) -> String {
    let (d, h, m) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60);
    match lang {
        Lang::En => match (d, h) {
            (0, 0) => format!("{} min", m.max(1)),
            (0, _) => format!("{h} h {m} min"),
            _ => format!("{d} d {h} h"),
        },
        Lang::Fa => match (d, h) {
            (0, 0) => format!("{} دقیقه", m.max(1)),
            (0, _) => format!("{h} ساعت و {m} دقیقه"),
            _ => format!("{d} روز و {h} ساعت"),
        },
    }
}

fn rule_name(rule: &str, lang: Lang) -> &'static str {
    match (rule, lang) {
        ("host_cpu", Lang::En) => "CPU pressure",
        ("host_cpu", Lang::Fa) => "فشار پردازنده",
        ("host_memory", Lang::En) => "Low memory",
        ("host_memory", Lang::Fa) => "کمبود حافظه",
        ("host_disk", Lang::En) => "Disk almost full",
        ("host_disk", Lang::Fa) => "پر شدن دیسک",
        ("host_io", Lang::En) => "Disk I/O pressure",
        ("host_io", Lang::Fa) => "فشار ورودی/خروجی دیسک",
        ("check_failure", Lang::En) => "Target unreachable",
        ("check_failure", Lang::Fa) => "در دسترس نبودن مقصد",
        ("packet_loss", Lang::En) => "Packet loss",
        ("packet_loss", Lang::Fa) => "گم شدن بسته‌ها",
        ("panel_read", Lang::En) => "Panel read failing",
        ("panel_read", Lang::Fa) => "خطا در خواندن پنل",
        ("subscription_refresh", Lang::En) => "Subscription refresh failing",
        ("subscription_refresh", Lang::Fa) => "خطا در به‌روزرسانی اشتراک",
        ("config_failure", Lang::En) => "Configuration failing",
        ("config_failure", Lang::Fa) => "خطا در کانفیگ",
        ("certificate", Lang::En) => "Certificate renewal due",
        ("certificate", Lang::Fa) => "زمان تمدید گواهی",
        ("notification_queue", Lang::En) => "Notification queue stuck",
        ("notification_queue", Lang::Fa) => "توقف صف اعلان‌ها",
        (_, Lang::En) => "Issue",
        (_, Lang::Fa) => "مشکل",
    }
}

fn sev(s: &str, lang: Lang) -> &'static str {
    match (s, lang) {
        ("critical", Lang::En) => "CRITICAL",
        ("critical", Lang::Fa) => "بحرانی",
        ("info", Lang::En) => "INFO",
        ("info", Lang::Fa) => "اطلاع",
        (_, Lang::En) => "WARNING",
        (_, Lang::Fa) => "هشدار",
    }
}

/// Keep labels printable and short; strip anything that looks like markup.
pub fn sanitize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '`' | '*' | '_' | '['))
        .take(80)
        .collect()
}

fn measurement(e: &Evidence, lang: Lang) -> Vec<String> {
    let mut v = Vec::new();
    if !e.detail.is_empty() {
        v.push(sanitize(&e.detail));
    }
    if let Some(x) = e.value {
        let window = if e.window_s > 0 {
            format!(" / {}", duration(e.window_s, lang))
        } else {
            String::new()
        };
        v.push(match lang {
            Lang::En => format!("Value {x} {}{window} (threshold {}).", e.unit, e.threshold),
            Lang::Fa => format!("مقدار {x} {}{window} (آستانه {}).", e.unit, e.threshold),
        });
    }
    if let Some(c) = e.coverage_pct {
        v.push(match lang {
            Lang::En => format!("Coverage {c}%, {} observations.", e.observations),
            Lang::Fa => format!("پوشش {c}٪، {} مشاهده.", e.observations),
        });
    }
    v
}

/// Persian Humor Mode lines (N05). Rotated by incident number.
fn humor_line(rule: &str, kind: &str, n: i64) -> Option<&'static str> {
    let pick = |a: &'static [&'static str]| a[(n.unsigned_abs() as usize) % a.len()];
    if kind == "recover" {
        return Some(pick(&[
            "مهندس، برگشتیم. دمت گرم!",
            "دکتر، همه‌چیز دوباره سر جاشه.",
            "مهندس، اوضاع آروم شد؛ نفس راحت بکش.",
        ]));
    }
    Some(match rule {
        "host_cpu" => pick(&[
            "دکتر، پردازنده درخواست مرخصی داده.",
            "مهندس، CPU داره نفس‌نفس می‌زنه.",
        ]),
        "host_memory" => pick(&[
            "مهندس، حافظه دیگه جای نفس کشیدن نداره.",
            "دکتر، رم دیگه جا نداره حتی یه بایت مهمون کنه.",
        ]),
        "host_disk" => pick(&[
            "دکتر، دیسک پر شده. اینجا انبار نیست!",
            "مهندس، دیسک داره از جاش بیرون می‌زنه.",
        ]),
        "packet_loss" => pick(&[
            "مهندس، چند تا بسته وسط راه گم شدن.",
            "دکتر، بسته‌ها راه رو بلد نیستن انگار.",
        ]),
        "check_failure" => pick(&[
            "مهندس، این مسیر مشکوک می‌زنه. هنوز داریم بررسی می‌کنیم.",
            "دکتر، مقصد جواب نمی‌ده.",
        ]),
        "panel_read" => "مهندس، پنل حتی سلام هم نمی‌کنه.",
        "config_failure" | "subscription_refresh" => "دکتر، این کانفیگ امروز سر کار نیومده.",
        _ => return None,
    })
}

/// The combined CPU+RAM line: only with concurrent sustained CPU AND memory
/// incidents on the same host, in Humor Mode. It is a joke, not an offer.
pub const COMBINED_JOKE: &str = "مهندس، CPU و رم هر دو به نفس‌نفس افتادن. شاید وقت همون سرور ۴۰۰ گیگی افرانت رسیده! (شوخی است، نه پیشنهاد قیمت)";

pub struct Style {
    pub lang: Lang,
    pub humor: bool,
}

/// Render a notification. `combined` is true only when sustained CPU and
/// memory incidents are open at the same time on this host.
pub fn render(p: &Payload, st: &Style, combined: bool) -> String {
    let lang = st.lang;
    let mut lines: Vec<String> = Vec::new();
    let code = p.incident.clone().unwrap_or_default();
    let n: i64 = code.trim_start_matches("INC-").parse().unwrap_or(0);
    match p.kind.as_str() {
        "open" => {
            lines.push(format!(
                "{}  |  {}  |  {code}",
                sev(&p.severity, lang),
                rule_name(&p.rule, lang)
            ));
            lines.push(match lang {
                Lang::En => format!(
                    "{} — observed from {}",
                    sanitize(&p.resource),
                    sanitize(&p.observer)
                ),
                Lang::Fa => format!(
                    "{} — مشاهده از {}",
                    sanitize(&p.resource),
                    sanitize(&p.observer)
                ),
            });
            if let Some(e) = &p.evidence {
                lines.extend(measurement(e, lang));
                if !e.next_check.is_empty() {
                    lines.push(match lang {
                        Lang::En => format!("Next check: {}", sanitize(&e.next_check)),
                        Lang::Fa => format!("بررسی بعدی: {}", sanitize(&e.next_check)),
                    });
                }
            }
            lines.push(match lang {
                Lang::En => format!("Opened {}. The cause is unconfirmed.", time(p.at_ms)),
                Lang::Fa => format!("آغاز {}. علت هنوز تأیید نشده است.", time(p.at_ms)),
            });
        }
        "recover" => {
            let dur = p
                .opened_ms
                .map(|o| duration((p.at_ms - o) / 1000, lang))
                .unwrap_or_default();
            lines.push(match lang {
                Lang::En => format!("RECOVERED  |  {code}  |  {}", time(p.at_ms)),
                Lang::Fa => format!("برطرف شد  |  {code}  |  {}", time(p.at_ms)),
            });
            lines.push(format!(
                "{} — {}",
                rule_name(&p.rule, lang),
                sanitize(&p.resource)
            ));
            if let Some(e) = &p.evidence {
                lines.extend(measurement(e, lang));
            }
            lines.push(match lang {
                Lang::En => format!("Incident duration {dur}."),
                Lang::Fa => format!("مدت رخداد {dur}."),
            });
        }
        "milestone" => {
            let d = duration(p.number.unwrap_or(0), lang);
            let cov = p
                .evidence
                .as_ref()
                .and_then(|e| e.coverage_pct)
                .map_or(String::new(), |c| format!("{c:.1}"));
            lines.push(match lang {
                Lang::En => format!("HEALTHY  |  {d} without an incident"),
                Lang::Fa => format!("سالم  |  {d} بدون رخداد"),
            });
            lines.push(match lang {
                Lang::En => format!("Observed from {}. Data coverage {cov}%. This is not proof of uninterrupted uptime.", sanitize(&p.observer)),
                Lang::Fa => format!("مشاهده از {}. پوشش داده {cov}٪. این اثبات بی‌وقفه بودن سرویس نیست.", sanitize(&p.observer)),
            });
        }
        "summary" => {
            lines.push(match lang {
                Lang::En => "SUMMARY  |  notifications while delivery was unavailable".into(),
                Lang::Fa => "خلاصه  |  اعلان‌های زمان قطع ارسال".into(),
            });
            if let Some(t) = &p.text {
                lines.push(t.clone());
            }
        }
        "digest" => {
            let v: Vec<&str> = p.text.as_deref().unwrap_or("").split('|').collect();
            let g = |i: usize| v.get(i).copied().unwrap_or("?");
            lines.push(match lang {
                Lang::En => format!("DAILY SUMMARY  |  {}", sanitize(&p.observer)),
                Lang::Fa => format!("خلاصه روزانه  |  {}", sanitize(&p.observer)),
            });
            lines.push(match lang {
                Lang::En => format!(
                    "Last 24 h: {} incident(s) opened, {} resolved, {} open now.",
                    g(0),
                    g(1),
                    g(2)
                ),
                Lang::Fa => format!(
                    "۲۴ ساعت گذشته: {} رخداد باز شد، {} برطرف شد، {} هم‌اکنون باز.",
                    g(0),
                    g(1),
                    g(2)
                ),
            });
            lines.push(match lang {
                Lang::En => format!(
                    "Host data coverage {}%. Configurations verified: {} of {} tested.",
                    g(3),
                    g(4),
                    g(5)
                ),
                Lang::Fa => format!(
                    "پوشش داده میزبان {}٪. کانفیگ‌های تأییدشده: {} از {} آزمون‌شده.",
                    g(3),
                    g(4),
                    g(5)
                ),
            });
        }
        "test" => lines.push(match lang {
            Lang::En => format!(
                "IVM test message from {}. Notifications are set up.",
                sanitize(&p.observer)
            ),
            Lang::Fa => format!(
                "پیام آزمایشی IVM از {}. اعلان‌ها فعال شده‌اند.",
                sanitize(&p.observer)
            ),
        }),
        _ => lines.push(sanitize(p.text.as_deref().unwrap_or(""))),
    }
    if st.humor && lang == Lang::Fa {
        let extra = if combined
            && p.kind == "open"
            && matches!(p.rule.as_str(), "host_cpu" | "host_memory")
        {
            Some(COMBINED_JOKE)
        } else {
            humor_line(&p.rule, &p.kind, n)
        };
        if let Some(j) = extra {
            lines.push(String::new());
            lines.push(j.to_string());
        }
    }
    lines.join("\n")
}
