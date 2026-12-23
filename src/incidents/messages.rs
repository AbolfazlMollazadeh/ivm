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

/// Local clock time, HH:MM, at a fixed UTC offset in minutes.
fn time_at(ms: i64, tz_min: i32) -> String {
    let local = ms + i64::from(tz_min) * 60_000;
    let s = crate::domain::UnixMillis(local).to_rfc3339();
    let hm = s.get(11..16).unwrap_or("").to_string();
    if tz_min == 0 { format!("{hm} UTC") } else { hm }
}

/// Fixed UTC offset (minutes) for a time zone name or `+HH:MM`. Only zones
/// without daylight saving are accepted, so the offset is always right.
pub fn tz_offset(name: &str) -> Option<i32> {
    let n = name.trim();
    let fixed = [
        ("UTC", 0),
        ("Etc/UTC", 0),
        ("Asia/Tehran", 210),
        ("Asia/Dubai", 240),
        ("Asia/Kabul", 270),
        ("Asia/Baku", 240),
        ("Asia/Yerevan", 240),
        ("Europe/Istanbul", 180),
        ("Europe/Moscow", 180),
        ("Asia/Riyadh", 180),
        ("Asia/Baghdad", 180),
        ("Asia/Qatar", 180),
        ("Asia/Karachi", 300),
        ("Asia/Tashkent", 300),
        ("Asia/Kolkata", 330),
    ];
    if let Some((_, o)) = fixed.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)) {
        return Some(*o);
    }
    let (sign, rest) = match n.as_bytes().first()? {
        b'+' => (1, &n[1..]),
        b'-' => (-1, &n[1..]),
        _ => return None,
    };
    let (h, m) = rest.split_once(':').unwrap_or((rest, "0"));
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 14 && (m == 0 || m == 30 || m == 45)).then_some(sign * (h * 60 + m))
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

/// Wording of the resource and quality rules: rule, short name (English,
/// Persian), advice (English, Persian).
const MORE: &[(&str, &str, &str, &str, &str)] = &[
    (
        "agent_offline",
        "Server node offline",
        "نود سرور آفلاین است",
        "Check the node server and its connection to this server.",
        "سرور نود و اتصال آن به این سرور را بررسی کنید.",
    ),
    (
        "source_network",
        "Most destinations unreachable",
        "بیشتر مقصدها در دسترس نیستند",
        "Check the source server's own connection first.",
        "ابتدا اتصال خود سرور مبدأ را بررسی کنید.",
    ),
    (
        "check_unstable",
        "Destination answers only sometimes",
        "مقصد فقط گاهی پاسخ می‌دهد",
        "Compare the failure times with other monitors.",
        "زمان خطاها را با مانیتورهای دیگر مقایسه کنید.",
    ),
    (
        "latency",
        "Latency above usual",
        "تأخیر بیشتر از حد معمول",
        "Compare with other destinations and the server's load.",
        "با مقصدهای دیگر و بار سرور مقایسه کنید.",
    ),
    (
        "jitter",
        "Jitter above usual",
        "نوسان تأخیر بیشتر از حد معمول",
        "Compare with other destinations and the server's load.",
        "با مقصدهای دیگر و بار سرور مقایسه کنید.",
    ),
    (
        "target_certificate",
        "Certificate expires soon",
        "گواهی مقصد به‌زودی منقضی می‌شود",
        "Renew the certificate on the destination.",
        "گواهی را روی سرور مقصد تمدید کنید.",
    ),
    (
        "host_steal",
        "CPU taken by the hypervisor",
        "پردازنده در اختیار میزبان مجازی است",
        "Ask the provider about the load of the physical host.",
        "از ارائه‌دهنده درباره بار سرور فیزیکی بپرسید.",
    ),
    (
        "host_inodes",
        "Inodes almost used up",
        "اینودهای دیسک رو به اتمام است",
        "Find the directory with very many small files.",
        "پوشه‌ای را که فایل‌های کوچک زیادی دارد پیدا کنید.",
    ),
    (
        "host_disk_latency",
        "Slow disk",
        "دیسک کند است",
        "Check which processes load the disk and the kernel log.",
        "پردازه‌های پرمصرف دیسک و لاگ کرنل را بررسی کنید.",
    ),
    (
        "host_bandwidth",
        "Network link near its limit",
        "ظرفیت لینک شبکه رو به اتمام است",
        "Check which service causes the traffic.",
        "بررسی کنید کدام سرویس این ترافیک را ایجاد می‌کند.",
    ),
    (
        "host_net_errors",
        "Network interface errors",
        "خطای کارت شبکه",
        "Look at the interface counters or ask the provider.",
        "شمارنده‌های کارت شبکه را ببینید یا از ارائه‌دهنده بپرسید.",
    ),
    (
        "host_net_drops",
        "Interface drops packets",
        "کارت شبکه بسته‌ها را دور می‌اندازد",
        "Compare with CPU load and packet rate.",
        "با بار پردازنده و نرخ بسته‌ها مقایسه کنید.",
    ),
    (
        "host_retrans",
        "Many TCP retransmissions",
        "ارسال دوباره TCP زیاد است",
        "Compare with packet loss of this server's monitors.",
        "با افت بسته در مانیتورهای همین سرور مقایسه کنید.",
    ),
    (
        "host_listen_drops",
        "Incoming connections dropped",
        "اتصال‌های ورودی رد می‌شوند",
        "Find the service whose accept queue is full.",
        "سرویسی را که صف پذیرش آن پر است پیدا کنید.",
    ),
    (
        "host_udp_errors",
        "UDP packets lost in the server",
        "بسته‌های UDP در خود سرور گم می‌شوند",
        "Check the load of UDP services.",
        "بار سرویس‌های UDP را بررسی کنید.",
    ),
    (
        "host_conntrack",
        "Connection table almost full",
        "جدول اتصال‌ها رو به پر شدن است",
        "Check what opens so many connections.",
        "بررسی کنید چه چیزی این همه اتصال باز می‌کند.",
    ),
    (
        "host_ports",
        "Local ports almost used up",
        "پورت‌های محلی رو به اتمام است",
        "Check which service opens most connections.",
        "بررسی کنید کدام سرویس بیشترین اتصال را باز می‌کند.",
    ),
    (
        "host_tcp_memory",
        "TCP memory almost used up",
        "حافظه TCP رو به اتمام است",
        "Check the number of connections.",
        "تعداد اتصال‌ها را بررسی کنید.",
    ),
    (
        "host_files",
        "Open files near the limit",
        "تعداد فایل‌های باز نزدیک سقف است",
        "Find the process with the most open files.",
        "پردازه‌ای را که بیشترین فایل باز را دارد پیدا کنید.",
    ),
    (
        "host_gateway",
        "Default gateway does not answer",
        "دروازه شبکه پاسخ نمی‌دهد",
        "Check the interface, then ask the provider.",
        "کارت شبکه را بررسی کنید و سپس از ارائه‌دهنده بپرسید.",
    ),
    (
        "host_link",
        "Network interface is down",
        "کارت شبکه قطع است",
        "Check the interface and the provider's console.",
        "کارت شبکه و کنسول ارائه‌دهنده را بررسی کنید.",
    ),
    (
        "host_oom",
        "Process killed for lack of memory",
        "پردازه‌ای به‌دلیل کمبود حافظه بسته شد",
        "Check the kernel log and that all services run.",
        "لاگ کرنل و روشن بودن سرویس‌ها را بررسی کنید.",
    ),
    (
        "host_reboot",
        "Server restarted",
        "سرور دوباره راه‌اندازی شد",
        "Check why it restarted and that all services run.",
        "علت راه‌اندازی دوباره و روشن بودن سرویس‌ها را بررسی کنید.",
    ),
];

fn more(
    rule: &str,
) -> Option<&'static (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    MORE.iter().find(|m| m.0 == rule)
}

fn rule_name(rule: &str, lang: Lang) -> &'static str {
    if let Some(m) = more(rule) {
        return if lang == Lang::Fa { m.2 } else { m.1 };
    }
    match (rule, lang) {
        ("host_cpu", Lang::En) => "CPU pressure",
        ("host_cpu", Lang::Fa) => "فشار پردازنده",
        ("host_memory", Lang::En) => "Low memory",
        ("host_memory", Lang::Fa) => "کمبود حافظه",
        ("host_disk", Lang::En) => "Disk almost full",
        ("host_disk", Lang::Fa) => "پر شدن دیسک",
        ("host_io", Lang::En) => "Disk I/O pressure",
        ("host_io", Lang::Fa) => "فشار ورودی/خروجی دیسک",
        ("check_failure", Lang::En) => "Destination unreachable",
        ("check_failure", Lang::Fa) => "در دسترس نبودن مقصد",
        ("packet_loss", Lang::En) => "Packet loss",
        ("packet_loss", Lang::Fa) => "گم شدن بسته‌ها",
        ("node_down", Lang::En) => "Node disconnected",
        ("node_traffic", Lang::En) => "Node traffic drop",
        ("node_traffic", Lang::Fa) => "افت ترافیک نود",
        ("node_down", Lang::Fa) => "قطع ارتباط نود",
        ("nodes_multi", Lang::En) => "Several nodes down",
        ("nodes_multi", Lang::Fa) => "قطعی هم‌زمان نودها",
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

/// Keep labels printable and short; strip anything that looks like markup.
pub fn sanitize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '`' | '*' | '_' | '['))
        .take(80)
        .collect()
}

/// One line of an explanation: redacted, printable and short. Underscores
/// and stars stay, since messages are sent as escaped HTML.
fn clean(s: &str, max: usize) -> String {
    crate::redact::redact(s)
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// Which server measured it: a node by its name, or this server.
fn source_line(p: &Payload, lang: Lang) -> String {
    let fa = lang == Lang::Fa;
    match &p.source {
        Some(n) => format!("🖥 {}: {}", if fa { "نود" } else { "Node" }, sanitize(n)),
        None => format!(
            "🖥 {}: {}",
            if fa { "سرور" } else { "Server" },
            sanitize(&p.observer)
        ),
    }
}

/// Rules of the panel and of IVM itself have no measuring server to name.
fn has_source(rule: &str) -> bool {
    !matches!(
        rule,
        "panel_read"
            | "node_down"
            | "nodes_multi"
            | "node_traffic"
            | "subscription_refresh"
            | "config_failure"
            | "certificate"
            | "notification_queue"
    )
}

/// Headline of an alert: what happened, in plain words.
fn headline(rule: &str, kind: &str, lang: Lang) -> String {
    let fa = lang == Lang::Fa;
    let t = |en: &str, f: &str| if fa { f.to_string() } else { en.to_string() };
    if kind == "ended" {
        return format!(
            "⚪ {}: {}",
            t("Monitoring ended", "پایش پایان یافت"),
            rule_name(rule, lang)
        );
    }
    if kind == "recover" {
        return match rule {
            "agent_offline" => t(
                "🟢 Server node is back online",
                "🟢 نود سرور دوباره آنلاین شد",
            ),
            "source_network" => t("🟢 Connection restored", "🟢 اتصال دوباره برقرار شد"),
            "node_down" => t("🟢 Node is back online", "🟢 نود دوباره متصل شد"),
            "node_traffic" => t(
                "🟢 Node traffic is back to normal",
                "🟢 ترافیک نود به حالت عادی برگشت",
            ),
            "nodes_multi" => t("🟢 Nodes are back online", "🟢 نودها دوباره متصل شدند"),
            "panel_read" => t("🟢 Panel connection restored", "🟢 ارتباط با پنل برقرار شد"),
            "check_failure" => t(
                "🟢 Destination reachable again",
                "🟢 مقصد دوباره در دسترس است",
            ),
            "packet_loss" => t("🟢 Packet loss is over", "🟢 گم شدن بسته‌ها برطرف شد"),
            "config_failure" => t("🟢 Configuration works again", "🟢 کانفیگ دوباره کار می‌کند"),
            _ => format!(
                "✅ {}: {}",
                t("Resolved", "برطرف شد"),
                rule_name(rule, lang)
            ),
        };
    }
    match rule {
        "host_disk" => t(
            "⚠️ Disk space is running out",
            "⚠️ فضای دیسک رو به اتمام است",
        ),
        "host_cpu" => t(
            "🔥 CPU under sustained load",
            "🔥 پردازنده زیر فشار مداوم است",
        ),
        "host_memory" => t("⚠️ Memory is running out", "⚠️ حافظه سرور رو به اتمام است"),
        "host_io" => t("⚠️ Disk is overloaded", "⚠️ دیسک زیر فشار سنگین است"),
        "check_failure" => t("🔴 Destination unreachable", "🔴 مقصد در دسترس نیست"),
        "packet_loss" => t("🟠 Packet loss detected", "🟠 بسته‌ها در مسیر گم می‌شوند"),
        "panel_read" => t("🔴 Panel connection lost", "🔴 ارتباط با پنل قطع شد"),
        "node_down" => t("🔴 Node disconnected", "🔴 ارتباط نود قطع شد"),
        "node_traffic" => t("📉 Node traffic dropped", "📉 ترافیک نود افت کرد"),
        "nodes_multi" => t("🚨 Several nodes are down", "🚨 چند نود هم‌زمان قطع شده‌اند"),
        "subscription_refresh" => t(
            "🟠 Subscription refresh failing",
            "🟠 به‌روزرسانی اشتراک ناموفق است",
        ),
        "config_failure" => t("🔴 Configuration not working", "🔴 کانفیگ کار نمی‌کند"),
        "certificate" => t(
            "🔐 Certificate renewal due",
            "🔐 زمان تمدید گواهی رسیده است",
        ),
        "agent_offline" => t("🔴 Server node is offline", "🔴 نود سرور آفلاین است"),
        "source_network" => t(
            "🚨 Most destinations are unreachable",
            "🚨 بیشتر مقصدها در دسترس نیستند",
        ),
        "notification_queue" => t("📭 Notifications are stuck", "📭 صف اعلان‌ها متوقف شده است"),
        _ => format!("⚠️ {}", rule_name(rule, lang)),
    }
}

/// What the operator can do next.
fn advice(rule: &str, lang: Lang) -> Option<&'static str> {
    let fa = lang == Lang::Fa;
    if let Some(m) = more(rule) {
        return Some(if fa { m.4 } else { m.3 });
    }
    Some(match rule {
        "host_disk" if fa => "فایل‌های حجیم و لاگ‌های سرور را بررسی کنید.",
        "host_disk" => "Check large files and server logs.",
        "host_cpu" if fa => "پردازه‌های پرمصرف را بررسی کنید (مثلاً با top).",
        "host_cpu" => "Check which processes use the CPU (for example with top).",
        "host_memory" if fa => "پردازه‌های پرمصرف حافظه را بررسی کنید.",
        "host_memory" => "Check which processes use the most memory.",
        "host_io" if fa => "پردازه‌هایی که زیاد روی دیسک می‌نویسند را بررسی کنید.",
        "host_io" => "Check which processes write heavily to disk.",
        "check_failure" | "packet_loss" if fa => "مسیر شبکه و وضعیت مقصد را بررسی کنید.",
        "check_failure" | "packet_loss" => "Check the network path and the destination.",
        "panel_read" if fa => "در صفحه پنل‌ها، علت و راه‌حل را ببینید.",
        "panel_read" => "Open the VPN Panels page to see the cause.",
        "node_traffic" if fa => {
            "تعداد کاربران آنلاین و بررسی‌های خود نود را مقایسه کنید. افت ترافیک به‌تنهایی نشانه محدودسازی نیست."
        }
        "node_traffic" => {
            "Compare online users and the node's own checks. A traffic drop alone does not show throttling."
        }
        "node_down" if fa => "سرور نود و اتصال آن به پنل را بررسی کنید.",
        "node_down" => "Check the node server and its link to the panel.",
        "nodes_multi" if fa => "قطعی هم‌زمان معمولاً به سرور پنل یا مسیر مشترک شبکه برمی‌گردد.",
        "nodes_multi" => "Simultaneous outages usually point at the panel host or a shared path.",
        "config_failure" if fa => "کانفیگ را در صفحه اشتراک‌ها آزمایش کنید.",
        "config_failure" => "Test the configuration on the Subscriptions page.",
        "subscription_refresh" if fa => "بررسی کنید لینک اشتراک هنوز کار می‌کند.",
        "subscription_refresh" => "Check that the subscription link still works.",
        "certificate" if fa => "گواهی را از منوی Web Panel تمدید کنید.",
        "certificate" => "Renew the certificate from the Web Panel menu.",
        _ => return None,
    })
}

/// Human labels for the resource: `Node X · Panel`, `Panel X`, or other.
fn subject_lines(resource: &str, lang: Lang) -> Vec<String> {
    let fa = lang == Lang::Fa;
    let r = sanitize(resource);
    if let Some(rest) = r.strip_prefix("Node ")
        && let Some((node, panel)) = rest.split_once(" · ")
    {
        return vec![
            format!("🖥 {}: {node}", if fa { "نود" } else { "Node" }),
            format!("📡 {}: {panel}", if fa { "پنل" } else { "Panel" }),
        ];
    }
    if let Some(p) = r.strip_prefix("Panel ") {
        return vec![format!("📡 {}: {p}", if fa { "پنل" } else { "Panel" })];
    }
    if let Some(c) = r.strip_prefix("Subscription ") {
        return vec![format!(
            "📦 {}: {c}",
            if fa { "اشتراک" } else { "Subscription" }
        )];
    }
    vec![format!("🎯 {}: {r}", if fa { "مورد" } else { "Item" })]
}

fn value_line(rule: &str, e: &Evidence, lang: Lang) -> Option<String> {
    let x = e.value?;
    let fa = lang == Lang::Fa;
    let (icon, en, f) = match rule {
        "host_disk" => ("💾", "Disk used", "فضای مصرف‌شده"),
        "host_cpu" => ("⚙️", "CPU usage", "مصرف پردازنده"),
        "host_memory" => ("🧠", "Memory available", "حافظه آزاد"),
        "host_io" => ("💽", "Disk busy", "مشغولی دیسک"),
        "packet_loss" => ("📉", "Packet loss", "گم شدن بسته"),
        "latency" => ("⏳", "Latency", "تأخیر"),
        "jitter" => ("〰️", "Jitter", "نوسان تأخیر"),
        "target_certificate" => {
            return Some(if fa {
                format!("🔐 روزهای باقی‌مانده: {x}")
            } else {
                format!("🔐 Days left: {x}")
            });
        }
        _ => ("📊", "Measured", "مقدار"),
    };
    let unit = match rule {
        "latency" | "jitter" => " ms".into(),
        _ if more(rule).is_some() => format!(" {}", e.unit),
        _ => e.unit.split_whitespace().next().unwrap_or("").to_string(),
    };
    Some(format!(
        "{icon} {}: {x}{}",
        if fa { f } else { en },
        unit.replace(" %", "% ").trim_end()
    ))
}

fn tech_lines(p: &Payload, lang: Lang) -> Vec<String> {
    let mut v = Vec::new();
    let fa = lang == Lang::Fa;
    if let Some(e) = &p.evidence {
        if !e.detail.is_empty() {
            v.push(sanitize(&e.detail));
        }
        if !e.threshold.is_empty() {
            v.push(format!(
                "{} {} {}",
                if fa { "آستانه" } else { "Threshold" },
                e.threshold,
                e.unit
            ));
        }
        if let Some(c) = e.coverage_pct {
            v.push(if fa {
                format!("پوشش {c}٪، {} مشاهده", e.observations)
            } else {
                format!("Coverage {c}%, {} observations", e.observations)
            });
        }
    }
    let level = p.explanation.as_ref().and_then(|e| e.confidence);
    if let Some(e) = &p.explanation {
        use crate::autopsy::cause_text;
        let bullets = |v: &mut Vec<String>, title: &str, list: &[String], n: usize| {
            if !list.is_empty() {
                v.push(format!("{title}:"));
                v.extend(list.iter().take(n).map(|x| format!("• {}", clean(x, 200))));
            }
        };
        let cause = match cause_text(&e.cause, fa) {
            Some(c) => c.to_string(),
            None => clean(&e.likely_cause, 200),
        };
        if !cause.is_empty() {
            v.push(format!(
                "{}: {cause}",
                if fa {
                    "علت احتمالی"
                } else {
                    "Likely cause"
                }
            ));
        }
        bullets(
            &mut v,
            if fa { "شواهد" } else { "Evidence" },
            &e.evidence,
            4,
        );
        bullets(
            &mut v,
            if fa {
                "احتمال‌های دیگر"
            } else {
                "Other explanations"
            },
            &e.alternatives,
            2,
        );
        bullets(
            &mut v,
            if fa {
                "گام‌های بعدی"
            } else {
                "Next steps"
            },
            &e.steps,
            3,
        );
        // Commands that name a destination stay in the panel.
        if more(&p.rule).is_some_and(|_| p.rule.starts_with("host_") || p.rule == "agent_offline") {
            bullets(
                &mut v,
                if fa { "فرمان‌ها" } else { "Commands" },
                &e.commands,
                2,
            );
        }
    }
    use crate::autopsy::Confidence;
    v.push(format!(
        "{} {} · {}",
        p.incident.clone().unwrap_or_default(),
        sanitize(&p.observer),
        match (level, fa) {
            (Some(Confidence::High), false) => "high confidence",
            (Some(Confidence::Medium), false) => "medium confidence",
            (Some(Confidence::Low), false) => "low confidence",
            (Some(Confidence::High), true) => "اطمینان بالا",
            (Some(Confidence::Medium), true) => "اطمینان متوسط",
            (Some(Confidence::Low), true) => "اطمینان کم",
            (None, true) => "علت هنوز تأیید نشده",
            (None, false) => "cause unconfirmed",
        }
    ));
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

#[derive(Debug, Clone, Default)]
pub struct Style {
    pub lang: Lang,
    pub humor: bool,
    /// Display time zone as a fixed UTC offset in minutes.
    pub tz_min: i32,
}

/// Render a notification as plain text (technical details last).
pub fn render(p: &Payload, st: &Style, combined: bool) -> String {
    let (main, tech) = render_parts(p, st, combined);
    match tech {
        Some(t) => format!("{main}\n\n{t}"),
        None => main,
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render for Telegram's HTML mode: technical details go into a collapsed
/// quote the reader can expand.
pub fn render_html(p: &Payload, st: &Style, combined: bool) -> String {
    let (main, tech) = render_parts(p, st, combined);
    match tech {
        Some(t) => format!(
            "{}\n\n<blockquote expandable>{}</blockquote>",
            esc(&main),
            esc(&t)
        ),
        None => esc(&main),
    }
}

/// Render a notification. `combined` is true only when sustained CPU and
/// memory incidents are open at the same time on this host.
fn render_parts(p: &Payload, st: &Style, combined: bool) -> (String, Option<String>) {
    let lang = st.lang;
    let fa = lang == Lang::Fa;
    let mut lines: Vec<String> = Vec::new();
    let mut tech = None;
    let code = p.incident.clone().unwrap_or_default();
    let n: i64 = code.trim_start_matches("INC-").parse().unwrap_or(0);
    match p.kind.as_str() {
        "open" => {
            lines.push(headline(&p.rule, "open", lang));
            lines.push(String::new());
            if has_source(&p.rule) {
                lines.push(source_line(p, lang));
            }
            if p.rule != "agent_offline" {
                lines.extend(subject_lines(&p.resource, lang));
            }
            if let Some(e) = &p.evidence {
                if let Some(v) = value_line(&p.rule, e, lang) {
                    lines.push(v);
                } else if !e.detail.is_empty() && !p.rule.starts_with("host_") {
                    lines.push(format!("ℹ️ {}", sanitize(&e.detail)));
                }
                if e.window_s > 0 {
                    lines.push(format!(
                        "⏱ {}: {}",
                        if fa { "مدت هشدار" } else { "Lasting" },
                        duration(e.window_s, lang)
                    ));
                }
            }
            lines.push(format!(
                "🕐 {}: {}",
                if fa { "شروع مشکل" } else { "Started" },
                time_at(p.opened_ms.unwrap_or(p.at_ms), st.tz_min)
            ));
            let tip = advice(&p.rule, lang).map(str::to_string).or_else(|| {
                p.evidence
                    .as_ref()
                    .filter(|e| !e.next_check.is_empty())
                    .map(|e| sanitize(&e.next_check))
            });
            if let Some(a) = tip {
                lines.push(String::new());
                lines.push(format!(
                    "{}: {a}",
                    if fa { "پیشنهاد" } else { "Suggestion" }
                ));
            }
            tech = Some(tech_lines(p, lang).join("\n"));
        }
        "recover" => {
            let dur = p
                .opened_ms
                .map(|o| duration((p.at_ms - o) / 1000, lang))
                .unwrap_or_default();
            lines.push(headline(&p.rule, "recover", lang));
            lines.push(String::new());
            if has_source(&p.rule) {
                lines.push(source_line(p, lang));
            }
            if p.rule != "agent_offline" {
                lines.extend(subject_lines(&p.resource, lang));
            }
            if !dur.is_empty() {
                lines.push(format!(
                    "⏱ {}: {dur}",
                    if fa {
                        "مدت مشکل"
                    } else {
                        "Problem lasted"
                    }
                ));
            }
            lines.push(format!(
                "🕐 {}: {}",
                if fa {
                    "زمان رفع"
                } else {
                    "Recovered at"
                },
                time_at(p.at_ms, st.tz_min)
            ));
            tech = Some(format!("{code} · {}", sanitize(&p.observer)));
        }
        "ended" => {
            lines.push(headline(&p.rule, "ended", lang));
            lines.push(String::new());
            if has_source(&p.rule) {
                lines.push(source_line(p, lang));
            }
            lines.extend(subject_lines(&p.resource, lang));
            lines.push(if fa {
                "ℹ️ دیگر چیزی این مورد را اندازه نمی‌گیرد؛ این به معنی رفع مشکل نیست.".into()
            } else {
                format!(
                    "ℹ️ Closed because {}. This is not a recovery.",
                    sanitize(
                        p.evidence
                            .as_ref()
                            .map_or("it is no longer measured", |e| &e.detail)
                    )
                )
            });
            tech = Some(format!("{code} · {}", sanitize(&p.observer)));
        }
        "milestone" => {
            let d = duration(p.number.unwrap_or(0), lang);
            let cov = p
                .evidence
                .as_ref()
                .and_then(|e| e.coverage_pct)
                .map_or(String::new(), |c| format!("{c:.1}"));
            lines.push(if fa {
                format!("🏆 {d} بدون هیچ رخدادی")
            } else {
                format!("🏆 {d} without an incident")
            });
            lines.push(format!("🖥 {}", sanitize(&p.observer)));
            tech = Some(if fa {
                format!("پوشش داده {cov}٪. این اثبات بی‌وقفه بودن سرویس نیست.")
            } else {
                format!("Data coverage {cov}%. This is not proof of uninterrupted uptime.")
            });
        }
        "summary" => {
            lines.push(if fa {
                "📬 هشدارهای ارسال‌شده با تأخیر\n".into()
            } else {
                "📬 Delayed alerts\n".into()
            });
            if let Some(t) = &p.text {
                lines.push(t.clone());
            }
        }
        "digest" => {
            let v: Vec<&str> = p.text.as_deref().unwrap_or("").split('|').collect();
            let g = |i: usize| v.get(i).copied().unwrap_or("?");
            lines.push(if fa {
                "📈 گزارش روزانه".into()
            } else {
                "📈 Daily summary".into()
            });
            lines.push(format!("🖥 {}", sanitize(&p.observer)));
            lines.push(String::new());
            if fa {
                lines.push(format!("🔔 رخدادهای جدید: {}", g(0)));
                lines.push(format!("✅ برطرف‌شده: {}", g(1)));
                lines.push(format!("🔴 باز در حال حاضر: {}", g(2)));
                lines.push(format!("🟢 کانفیگ‌های سالم: {} از {}", g(4), g(5)));
            } else {
                lines.push(format!("🔔 New incidents: {}", g(0)));
                lines.push(format!("✅ Resolved: {}", g(1)));
                lines.push(format!("🔴 Open now: {}", g(2)));
                lines.push(format!("🟢 Working configurations: {} of {}", g(4), g(5)));
            }
            tech = Some(if fa {
                format!("پوشش داده میزبان {}٪", g(3))
            } else {
                format!("Host data coverage {}%", g(3))
            });
        }
        "test" => lines.push(if fa {
            format!(
                "✅ پیام آزمایشی IVM از {}. اعلان‌ها فعال شده‌اند.",
                sanitize(&p.observer)
            )
        } else {
            format!(
                "✅ IVM test message from {}. Notifications are set up.",
                sanitize(&p.observer)
            )
        }),
        _ => lines.push(sanitize(p.text.as_deref().unwrap_or(""))),
    }
    if st.humor && fa {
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
    (lines.join("\n"), tech)
}

/// Delayed incident messages, grouped by event type and recovery state: the
/// heading once with a count, then one short row per incident, in the
/// original order. Takes as many items from the start as fit into
/// `max_utf16` (Telegram counts UTF-16 units) and returns that number.
pub(crate) fn backlog(items: &[Payload], lang: Lang, max_utf16: usize) -> (String, usize) {
    let clip = |s: &str| {
        if s.chars().count() > 48 {
            format!("{}…", s.chars().take(47).collect::<String>())
        } else {
            s.to_string()
        }
    };
    let mut groups: Vec<((&str, &str), Vec<String>)> = vec![];
    let (mut size, mut taken) = (0, 0);
    for p in items {
        let raw = p.resource.strip_prefix("Node ").unwrap_or(&p.resource);
        let mut parts: Vec<String> = raw.splitn(2, " · ").map(|s| clip(&sanitize(s))).collect();
        parts.extend(p.source.as_deref().map(|s| clip(&sanitize(s))));
        parts.extend(p.incident.as_deref().map(sanitize));
        parts.retain(|s| !s.trim().is_empty());
        let row = format!("• {}", parts.join(" · "));
        let key = (p.rule.as_str(), p.kind.as_str());
        let at = groups.iter().position(|(k, _)| *k == key);
        size += row.encode_utf16().count() + 1;
        if at.is_none() {
            // Heading, count and the blank line between groups.
            size += headline(key.0, key.1, lang).encode_utf16().count() + 10;
        }
        if size > max_utf16 && taken > 0 {
            break;
        }
        taken += 1;
        match at {
            Some(i) => groups[i].1.push(row),
            None => groups.push((key, vec![row])),
        }
    }
    let text = groups
        .iter()
        .map(|((rule, kind), rows)| {
            format!(
                "{} × {}\n{}",
                headline(rule, kind, lang),
                rows.len(),
                rows.join("\n")
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    (text, taken)
}
