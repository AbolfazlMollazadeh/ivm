//! The configuration card: one active configuration at a time, with buttons
//! to the others. Read-only; buttons carry opaque configuration IDs.

use super::{Lang, Value, btn, nav_keyboard};
use crate::incidents::messages::{duration, sanitize};
use crate::subs::{self, ConfigRow};
use std::collections::HashMap;

const PER_PAGE: usize = 4;
/// Longest name on a button; two buttons share a phone's width.
const SHORT: usize = 21;

/// `VLESS`, not the stored `vless`.
fn protocol(row: &ConfigRow) -> String {
    serde_json::from_value::<subs::parse::Family>(Value::String(row.family.clone()))
        .map_or_else(|_| sanitize(&row.family), |f| f.label().to_string())
}

/// Remarks come from the feed. One that looks like a link, an address with
/// credentials or a key is replaced by the protocol and a short ID.
fn unsafe_name(raw: &str) -> bool {
    let uuid = |w: &str| {
        w.split('-').map(str::len).eq([8, 4, 4, 4, 12])
            && w.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
    };
    let key = |c: char| c.is_ascii_alphanumeric() || "_+/=".contains(c);
    raw.contains("://")
        || raw.contains('@')
        || raw.split_whitespace().any(|w| {
            (w.contains('.') && w.contains('/'))
                || w.split(|c| !key(c)).any(|run| run.len() >= 24)
                || w.split(|c| !(key(c) || c == '-')).any(uuid)
        })
}

fn name(row: &ConfigRow) -> String {
    // Direction overrides and invisible characters could disguise a name.
    let clean: String = sanitize(&row.label)
        .chars()
        .filter(|c| {
            !matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .collect();
    let clean = clean.trim();
    if clean.is_empty() || unsafe_name(&row.label) {
        let id: String = row.id.chars().take(6).collect();
        return format!("{} #{id}", protocol(row));
    }
    clean.to_string()
}

fn short(name: &str) -> String {
    if name.chars().count() <= SHORT + 1 {
        return name.to_string();
    }
    let mut s: String = name.chars().take(SHORT).collect();
    // Do not cut a flag or a joined emoji in half.
    let flag = |c: &char| ('\u{1F1E6}'..='\u{1F1FF}').contains(c);
    if s.chars().rev().take_while(flag).count() % 2 == 1 {
        s.pop();
    }
    format!("{}…", s.trim_end_matches(['\u{200d}', ' ']))
}

/// The ID part that tells apart entries whose buttons would read the same.
fn suffixes(items: &[ConfigRow]) -> HashMap<&str, String> {
    let mut same: HashMap<String, Vec<&str>> = HashMap::new();
    for r in items {
        same.entry(short(&name(r))).or_default().push(&r.id);
    }
    let mut out = HashMap::new();
    for ids in same.into_values().filter(|v| v.len() > 1) {
        let cut = |id: &str, n: usize| id.chars().take(n).collect::<String>();
        let longest = ids.iter().map(|i| i.chars().count()).max().unwrap_or(0);
        let n = (4..longest)
            .find(|n| {
                let set: std::collections::HashSet<_> = ids.iter().map(|i| cut(i, *n)).collect();
                set.len() == ids.len()
            })
            .unwrap_or(longest);
        out.extend(ids.into_iter().map(|i| (i, format!(" · {}", cut(i, n)))));
    }
    out
}

/// Rounded down, so a failed check never disappears into 100%.
fn pct(v: Option<f64>) -> String {
    v.map_or("—".into(), |n| {
        format!("{:.1}%", (n * 10.0 + 1e-6).floor() / 10.0)
    })
}

pub(super) fn card(
    c: &rusqlite::Connection,
    selected: Option<&str>,
    page: usize,
    now: i64,
    lang: Lang,
) -> (String, Value) {
    let t = |en: &'static str, fa: &'static str| if lang == Lang::Fa { fa } else { en };
    let notice = |text: &str| {
        (
            text.to_owned(),
            nav_keyboard(lang, vec![], "m:subs", "m:home"),
        )
    };
    let error = || {
        notice(t(
            "Could not read configuration data.",
            "خواندن اطلاعات کانفیگ‌ها ممکن نشد.",
        ))
    };
    let Ok(items) = subs::configs(c, None, false) else {
        return error();
    };
    let Some(first) = items.first() else {
        return notice(t("No active configurations.", "کانفیگ فعالی وجود ندارد."));
    };
    let Some(row) = selected.map_or(Some(first), |id| items.iter().find(|r| r.id == id)) else {
        return notice(t(
            "This configuration was removed. Press Refresh for the current list.",
            "این کانفیگ حذف شده است. برای دیدن فهرست فعلی، بروزرسانی را بزنید.",
        ));
    };
    let (Ok(h), Ok(newest)) = (
        subs::health(c, &row.id, now, 86_400_000),
        subs::recent_tests(c, &row.id, 1),
    ) else {
        return error();
    };
    // The last success may be older than the 24-hour window.
    let last_ok: Option<(Option<f64>, bool)> = h.last_success_ms.and_then(|ms| {
        c.query_row(
            "SELECT request_ms, cert_unverified = 1 FROM config_tests WHERE config_id = ?1 AND ts_ms = ?2",
            rusqlite::params![row.id, ms],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    });
    let newest = newest.last();

    let failed = |en, fa| (t(en, fa), true);
    let other = |en, fa| (t(en, fa), false);
    let (state, is_failure) = match h.last_outcome.as_deref() {
        Some("verified") => other("🟢 Working", "🟢 سالم"),
        Some("resolve_failed") => failed("🔴 DNS lookup failed", "🔴 خطای DNS"),
        Some("transport_failed") => failed("🔴 Connection failed", "🔴 اتصال برقرار نشد"),
        Some("handshake_failed") => failed("🔴 Handshake failed", "🔴 دست‌دهی ناموفق بود"),
        Some("traffic_failed") => failed("🔴 Test request failed", "🔴 درخواست آزمایشی ناموفق بود"),
        Some("unsupported") => other("⚪ Not supported", "⚪ پشتیبانی نمی‌شود"),
        Some("waiting") => other("⚪ Waiting for a check", "⚪ در انتظار آزمایش"),
        Some("inconclusive") => other("⚪ Inconclusive", "⚪ نتیجه نامشخص"),
        Some(_) => failed("🔴 Check failed", "🔴 آزمایش ناموفق بود"),
        None => other("⚪ No checks in 24 h", "⚪ بدون آزمایش در ۲۴ ساعت گذشته"),
    };
    let ago = |ms: Option<i64>| {
        let Some(ms) = ms else { return "—".into() };
        let s = now.saturating_sub(ms).max(0) / 1000;
        let d = if s < 60 {
            format!("{s} {}", t("s", "ثانیه"))
        } else {
            duration(s, lang)
        };
        format!("{d} {}", t("ago", "پیش"))
    };

    let suffix = suffixes(&items);
    let tail = |r: &ConfigRow| suffix.get(r.id.as_str()).cloned().unwrap_or_default();
    let mut lines = vec![
        format!("{}{}", name(row), tail(row)),
        format!("{} · {}", protocol(row), sanitize(&row.transport)),
        String::new(),
        state.to_string(),
    ];
    if is_failure && let Some(stage) = h.failed_stage {
        let what = match stage {
            2 => t("connect", "اتصال"),
            3 => t("handshake", "دست‌دهی"),
            4 => t("test request", "درخواست آزمایشی"),
            _ => t("preparation", "آماده‌سازی"),
        };
        lines.push(format!(
            "{}: {stage} ({what})",
            t("Failed at stage", "خطا در مرحله")
        ));
    }
    // A check that fails early never sees the certificate: the warning from
    // the last successful one still stands.
    if newest.is_some_and(|n| n.cert_unverified)
        || last_ok.is_some_and(|(_, unverified)| unverified)
    {
        lines.push(t("⚠️ Certificate not verified", "⚠️ گواهی تأیید نشده است").into());
    }
    let latency = last_ok
        .and_then(|(ms, _)| ms)
        .map_or("—".into(), |v| format!("{v:.0} ms"));
    lines.extend([
        String::new(),
        format!(
            "⚡ {}: {latency}",
            t(
                "Request latency (last OK)",
                "زمان پاسخ درخواست (آخرین موفق)"
            )
        ),
        format!(
            "📊 {}: {}",
            t("Successful checks (24 h)", "آزمایش‌های موفق (۲۴ ساعت)"),
            pct(h.availability_pct)
        ),
        format!(
            "{}: {} · {}: {}",
            t("Attempts", "تعداد آزمایش"),
            h.attempts,
            t("Coverage", "پوشش"),
            pct(h.coverage_pct)
        ),
        String::new(),
        format!(
            "{}: {}",
            t("Last check", "آخرین آزمایش"),
            ago(newest.map(|n| n.ts_ms))
        ),
        format!(
            "{}: {}",
            t("Last success", "آخرین موفقیت"),
            ago(h.last_success_ms)
        ),
    ]);

    let pages = (items.len() - 1).div_ceil(PER_PAGE).max(1);
    let page = page.min(pages - 1);
    let others: Vec<_> = items
        .iter()
        .filter(|r| r.id != row.id)
        .skip(page * PER_PAGE)
        .take(PER_PAGE)
        .map(|r| {
            btn(
                &format!("{}{}", short(&name(r)), tail(r)),
                &format!("cfg:{}:{page}", r.id),
            )
        })
        .collect();
    let mut rows: Vec<_> = others.chunks(2).map(<[Value]>::to_vec).collect();
    let key = |i: usize| format!("cfg:{}:{i}", row.id);
    if pages > 1 {
        let mut nav = Vec::new();
        if page > 0 {
            nav.push(btn(t("‹ Previous", "‹ قبلی"), &key(page - 1)));
        }
        if page + 1 < pages {
            nav.push(btn(t("Next ›", "بعدی ›"), &key(page + 1)));
        }
        rows.push(nav);
    }
    (
        lines.join("\n"),
        nav_keyboard(lang, rows, &key(page), "m:home"),
    )
}
