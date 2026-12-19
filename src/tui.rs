//! Terminal presentation for `sudo ivm`: the gold-on-black IVM identity,
//! width-aware menus for 40-, 60- and 80-column (mobile) terminals, screen
//! refresh between menus, bidi-safe Persian lines, validated prompts and
//! the persistent menu language.
//!
//! Colour follows `NO_COLOR`, `TERM=dumb` and non-terminal output; screens
//! are only cleared on an interactive terminal (`IVM_NO_CLEAR` disables it).

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use crate::cli_i18n::{Lang, normalize_answer};
use crate::console::{Palette, palette};

// ------------------------------------------------------------------ basics

pub fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

pub fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

pub fn unicode() -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .is_some_and(|v| v.to_ascii_uppercase().contains("UTF"))
}

/// Terminal width in columns (COLUMNS, then the tty, else 80), clamped.
pub fn width() -> usize {
    if let Some(c) = std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|c| *c > 0)
    {
        return c.clamp(20, 200);
    }
    let stdout = std::io::stdout();
    if stdout.is_terminal()
        && let Ok(ws) = rustix::termios::tcgetwinsize(&stdout)
        && ws.ws_col > 0
    {
        return usize::from(ws.ws_col).clamp(20, 200);
    }
    80
}

/// Clear the screen before drawing a new one (no scrolling stack of menus).
pub fn clear() {
    if std::io::stdout().is_terminal() && std::env::var_os("IVM_NO_CLEAR").is_none() {
        out("\x1b[H\x1b[2J\x1b[3J");
    }
}

/// Display width of text, ignoring ANSI sequences and bidi controls.
pub fn visible_len(s: &str) -> usize {
    let mut n = 0;
    let mut esc = false;
    for c in s.chars() {
        if esc {
            if c.is_ascii_alphabetic() {
                esc = false;
            }
            continue;
        }
        match c {
            '\x1b' => esc = true,
            '\u{200E}' | '\u{200F}' | '\u{2066}'..='\u{2069}' | '\u{200C}' | '\u{200D}' => {}
            _ => n += 1,
        }
    }
    n
}

fn pad(s: &str, w: usize) -> String {
    let n = visible_len(s);
    if n >= w {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(w - n))
    }
}

/// Wrap right-to-left text so that numbers, URLs and punctuation keep
/// their order inside a left-to-right line (terminals with and without
/// bidi support both render it in one piece).
pub fn rtl(lang: Lang, s: &str) -> String {
    if lang == Lang::Fa {
        format!("\u{2067}{s}\u{2069}")
    } else {
        s.to_string()
    }
}

/// Values (URLs, codes, numbers) are printed as plain ASCII inside the
/// left-to-right line, without invisible marks, so copying them from the
/// terminal gives exactly the value.
pub fn ltr(s: &str) -> String {
    s.to_string()
}

/// Every printed line starts LTR so terminals that guess the paragraph
/// direction from the first strong character do not mirror the layout.
fn line(s: &str) -> String {
    format!("\u{200E}{s}\n")
}

pub fn t(lang: Lang, en: &'static str, fa: &'static str) -> &'static str {
    if lang == Lang::Fa { fa } else { en }
}

// ------------------------------------------------------------------ logo

const LOGO_UNICODE: [&str; 6] = [
    "██╗██╗   ██╗███╗   ███╗",
    "██║██║   ██║████╗ ████║",
    "██║██║   ██║██╔████╔██║",
    "██║╚██╗ ██╔╝██║╚██╔╝██║",
    "██║ ╚████╔╝ ██║ ╚═╝ ██║",
    "╚═╝  ╚═══╝  ╚═╝     ╚═╝",
];
const LOGO_ASCII: [&str; 5] = [
    " ___ __     __ __  __ ",
    "|_ _|\\ \\   / /|  \\/  |",
    " | |  \\ \\ / / | |\\/| |",
    " | |   \\ V /  | |  | |",
    "|___|   \\_/   |_|  |_|",
];

/// Metallic gold: bright highlight to deep gold, top to bottom.
fn shade(p: &Palette, i: usize, n: usize) -> &'static str {
    if p.reset.is_empty() {
        return "";
    }
    let truecolor = matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    );
    const TRUE: [&str; 6] = [
        "\x1b[1;38;2;255;236;160m",
        "\x1b[1;38;2;250;214;110m",
        "\x1b[1;38;2;238;192;72m",
        "\x1b[1;38;2;222;170;48m",
        "\x1b[1;38;2;196;146;36m",
        "\x1b[1;38;2;160;116;28m",
    ];
    const C256: [&str; 6] = [
        "\x1b[1;38;5;229m",
        "\x1b[1;38;5;222m",
        "\x1b[1;38;5;220m",
        "\x1b[1;38;5;214m",
        "\x1b[1;38;5;178m",
        "\x1b[1;38;5;136m",
    ];
    let k = (i * 6 / n.max(1)).min(5);
    if truecolor { TRUE[k] } else { C256[k] }
}

/// Logo, version and tagline; simplified on narrow terminals.
pub fn brand(lang: Lang, w: usize) -> String {
    let p = palette();
    let mut o = String::from("\n");
    if w >= 30 {
        let rows: Vec<&str> = if unicode() {
            LOGO_UNICODE.to_vec()
        } else {
            LOGO_ASCII.to_vec()
        };
        for (i, r) in rows.iter().enumerate() {
            o.push_str(&line(&format!(
                "  {}{r}{}",
                shade(&p, i, rows.len()),
                p.reset
            )));
        }
    } else {
        o.push_str(&line(&format!("  {}{}IVM{}", p.gold, p.bold, p.reset)));
    }
    o.push_str(&line(&format!(
        "  {}{}IVM{} {}v{}{}",
        p.bold,
        p.gold,
        p.reset,
        p.bright,
        env!("CARGO_PKG_VERSION"),
        p.reset
    )));
    o.push_str(&line(&format!(
        "  {}{}{}",
        p.dim,
        rtl(
            lang,
            t(lang, "Intelligent VPN Monitor", "پایشگر هوشمند VPN")
        ),
        p.reset
    )));
    o
}

pub fn separator(w: usize) -> String {
    let p = palette();
    let n = w.saturating_sub(4).clamp(16, 52);
    let ch = if unicode() { "═" } else { "=" };
    line(&format!("  {}{}{}", p.gold, ch.repeat(n), p.reset))
}

/// A section title, e.g. "Web Panel".
pub fn title(lang: Lang, en: &'static str, fa: &'static str) -> String {
    let p = palette();
    format!(
        "\n{}",
        line(&format!(
            "  {}{}{}{}",
            p.gold,
            p.bold,
            rtl(lang, t(lang, en, fa)),
            p.reset
        ))
    )
}

/// Status value colouring.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
    Warn,
    Strong,
}

pub fn tone(v: &str, k: Tone) -> String {
    let p = palette();
    let c = match k {
        Tone::Plain => "",
        Tone::Good => p.green,
        Tone::Bad => p.red,
        Tone::Warn => p.yellow,
        Tone::Strong => p.bold,
    };
    if c.is_empty() {
        v.to_string()
    } else {
        format!("{c}{v}{}", p.reset)
    }
}

/// Key/value rows with aligned keys; long values go on their own line on
/// narrow terminals so URLs stay whole and easy to copy.
pub fn rows(lang: Lang, w: usize, items: &[(&str, &str, String)]) -> String {
    let p = palette();
    let fa = lang == Lang::Fa;
    let kw = items
        .iter()
        .map(|(en, f, _)| visible_len(if fa { f } else { en }))
        .max()
        .unwrap_or(8)
        + 2;
    let mut o = String::new();
    for (en, f, v) in items {
        let key = rtl(lang, if fa { f } else { en });
        if 2 + kw + visible_len(v) > w {
            o.push_str(&line(&format!("  {}{}{}", p.dim, key, p.reset)));
            // No direction mark: the line is only the value, ready to copy.
            o.push_str(&format!("  {v}\n"));
        } else {
            o.push_str(&line(&format!(
                "  {}{}{}{}",
                p.dim,
                pad(&key, kw),
                p.reset,
                v
            )));
        }
    }
    o
}

/// One menu entry: key, English label/description, Persian label/description.
pub struct Item {
    pub key: &'static str,
    pub en: &'static str,
    pub en_desc: &'static str,
    pub fa: &'static str,
    pub fa_desc: &'static str,
}

pub const fn item(
    key: &'static str,
    en: &'static str,
    en_desc: &'static str,
    fa: &'static str,
    fa_desc: &'static str,
) -> Item {
    Item {
        key,
        en,
        en_desc,
        fa,
        fa_desc,
    }
}

/// Gold numbers, bold white labels, muted descriptions. Descriptions are
/// dropped when they would wrap.
pub fn menu(lang: Lang, w: usize, items: &[Item]) -> String {
    let p = palette();
    let fa = lang == Lang::Fa;
    let lw = items
        .iter()
        .map(|i| visible_len(if fa { i.fa } else { i.en }))
        .max()
        .unwrap_or(10)
        + 2;
    // Descriptions are shown for all entries or for none, so the column
    // stays tidy on narrow (mobile) terminals.
    let room = w.saturating_sub(6 + lw);
    let show = items
        .iter()
        .all(|i| visible_len(if fa { i.fa_desc } else { i.en_desc }) <= room);
    let mut o = String::from("\n");
    for i in items {
        let label = if fa { i.fa } else { i.en };
        let desc = if fa { i.fa_desc } else { i.en_desc };
        let head = format!(
            "  {}{:>2}){} {}{}{}",
            p.gold,
            i.key,
            p.reset,
            p.bold,
            if show {
                pad(&rtl(lang, label), lw)
            } else {
                rtl(lang, label)
            },
            p.reset
        );
        if show && !desc.is_empty() {
            o.push_str(&line(&format!(
                "{head}{}{}{}",
                p.dim,
                rtl(lang, desc),
                p.reset
            )));
        } else {
            o.push_str(&line(head.trim_end()));
        }
    }
    o
}

pub fn notice(kind: Tone, msg: &str) -> String {
    let p = palette();
    let (c, mark) = match kind {
        Tone::Good => (p.green, if unicode() { "✓" } else { "ok" }),
        Tone::Bad => (p.red, if unicode() { "✗" } else { "x" }),
        Tone::Warn => (p.yellow, "!"),
        _ => (p.gold, "•"),
    };
    let indent = 3 + visible_len(mark);
    // Persian text arrives as one isolate; isolate each wrapped line.
    let (body, iso) = match msg
        .strip_prefix('\u{2067}')
        .and_then(|m| m.strip_suffix('\u{2069}'))
    {
        Some(inner) => (inner, true),
        None => (msg, false),
    };
    let mut o = String::new();
    for (i, chunk) in wrap(body, width().saturating_sub(indent + 1).max(16))
        .iter()
        .map(|c| {
            if iso {
                format!("\u{2067}{c}\u{2069}")
            } else {
                c.clone()
            }
        })
        .enumerate()
    {
        if i == 0 {
            o.push_str(&line(&format!("  {c}{mark}{} {chunk}", p.reset)));
        } else {
            o.push_str(&line(&format!("{}{chunk}", " ".repeat(indent))));
        }
    }
    o
}

/// Greedy word wrap by display width; words longer than the width (URLs)
/// are kept whole.
pub fn wrap(text: &str, w: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ').filter(|x| !x.is_empty()) {
        if !cur.is_empty() && visible_len(&cur) + 1 + visible_len(word) > w {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

// ------------------------------------------------------------------ input

/// Read one line. `None` at end of input (treated as cancel/back).
pub fn read_line(prompt: &str) -> Option<String> {
    out(prompt);
    let mut s = String::new();
    let n = std::io::stdin().lock().read_line(&mut s).ok()?;
    if n == 0 {
        out("\n");
        return None;
    }
    Some(normalize_answer(&s))
}

pub fn prompt_text(
    lang: Lang,
    en: &'static str,
    fa: &'static str,
    default: Option<&str>,
) -> String {
    let p = palette();
    let base = rtl(lang, t(lang, en, fa));
    match default {
        Some(d) if !d.is_empty() => {
            format!("\n\u{200E}  {}{base}{} [{}]: ", p.bright, p.reset, ltr(d))
        }
        _ => format!("\n\u{200E}  {}{base}{}: ", p.bright, p.reset),
    }
}

/// Menu choice: repeats with a short message until a listed key is typed.
/// Empty input or end of input chooses `0` (back/exit).
pub fn choose(lang: Lang, keys: &[&str]) -> String {
    loop {
        let Some(a) = read_line(&prompt_text(
            lang,
            "Select an option",
            "یک گزینه را انتخاب کنید",
            None,
        )) else {
            return "0".into();
        };
        if a.is_empty() {
            return "0".into();
        }
        if keys.contains(&a.as_str()) {
            return a;
        }
        out(&notice(
            Tone::Warn,
            &rtl(
                lang,
                t(
                    lang,
                    "Unknown option. Type one of the numbers shown.",
                    "گزینه نامعتبر است. یکی از شماره‌های فهرست را وارد کنید.",
                ),
            ),
        ));
    }
}

/// Yes/no question; repeats on anything else. `None` on end of input.
pub fn yes_no(lang: Lang, en: &'static str, fa: &'static str, default_yes: bool) -> Option<bool> {
    let p = palette();
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    loop {
        let a = read_line(&format!(
            "\n\u{200E}  {}{}{} {}: ",
            p.bright,
            rtl(lang, t(lang, en, fa)),
            p.reset,
            ltr(hint)
        ))?;
        match parse_yes_no(&a) {
            Some(v) => return Some(v),
            None if a.is_empty() => return Some(default_yes),
            None => out(&notice(
                Tone::Warn,
                &rtl(
                    lang,
                    t(
                        lang,
                        "Please answer y or n.",
                        "لطفاً y (بله) یا n (خیر) وارد کنید.",
                    ),
                ),
            )),
        }
    }
}

pub fn parse_yes_no(a: &str) -> Option<bool> {
    match a.trim().to_lowercase().as_str() {
        "y" | "yes" | "بله" | "آره" | "ب" => Some(true),
        "n" | "no" | "خیر" | "نه" | "خ" => Some(false),
        _ => None,
    }
}

/// Ask until `parse` accepts the answer; the error is shown briefly and the
/// same question repeats. Empty input takes the default; `None` cancels.
pub fn ask_valid<T>(
    lang: Lang,
    en: &'static str,
    fa: &'static str,
    default: Option<&str>,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Option<T> {
    loop {
        let a = read_line(&prompt_text(lang, en, fa, default))?;
        let a = if a.is_empty() {
            default?.to_string()
        } else {
            a
        };
        match parse(&a) {
            Ok(v) => return Some(v),
            Err(e) => out(&notice(Tone::Warn, &e)),
        }
    }
}

pub fn pause(lang: Lang) {
    let p = palette();
    let _ = read_line(&format!(
        "\n\u{200E}  {}{}{} ",
        p.dim,
        rtl(
            lang,
            t(lang, "Press Enter to continue", "برای ادامه Enter را بزنید")
        ),
        p.reset
    ));
}

// ------------------------------------------------------------------ language

/// Where the menu language is kept: next to the configuration file.
pub fn lang_file(config_path: &Path) -> PathBuf {
    config_path.with_file_name("language")
}

pub fn parse_lang(s: &str) -> Option<Lang> {
    match s.trim().to_ascii_lowercase().as_str() {
        "en" | "english" | "1" => Some(Lang::En),
        "fa" | "persian" | "farsi" | "2" => Some(Lang::Fa),
        _ => None,
    }
}

pub fn saved_lang(config_path: &Path) -> Option<Lang> {
    std::fs::read_to_string(lang_file(config_path))
        .ok()
        .and_then(|s| parse_lang(&s))
}

pub fn save_lang(config_path: &Path, lang: Lang) -> std::io::Result<()> {
    let f = lang_file(config_path);
    let tmp = f.with_extension("tmp");
    std::fs::write(
        &tmp,
        match lang {
            Lang::En => "en\n",
            Lang::Fa => "fa\n",
        },
    )?;
    std::fs::rename(&tmp, &f)
}

/// Explicit `--lang` wins, then the saved choice; the question is asked
/// only when neither exists, and the answer is saved.
pub fn resolve_lang(config_path: &Path, explicit: Option<Lang>) -> Lang {
    if let Some(l) = explicit {
        return l;
    }
    if let Some(l) = saved_lang(config_path) {
        return l;
    }
    if !interactive() {
        return Lang::En;
    }
    let l = ask_lang();
    let _ = save_lang(config_path, l);
    l
}

pub fn ask_lang() -> Lang {
    let p = palette();
    out(&format!(
        "\n{}{}",
        line(&format!("  {}1){} English", p.gold, p.reset)),
        line(&format!(
            "  {}2){} {}",
            p.gold,
            p.reset,
            rtl(Lang::Fa, "فارسی")
        ))
    ));
    loop {
        let Some(a) = read_line(&format!(
            "\n\u{200E}  {}Language{} / {}: ",
            p.bright,
            p.reset,
            rtl(Lang::Fa, "زبان")
        )) else {
            return Lang::En;
        };
        if a.is_empty() {
            return Lang::En;
        }
        if let Some(l) = parse_lang(&a) {
            return l;
        }
        out(&notice(Tone::Warn, "1 / 2"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_length_ignores_escapes_and_isolates() {
        assert_eq!(visible_len("\x1b[1;38;5;220mIVM\x1b[0m"), 3);
        assert_eq!(visible_len(&rtl(Lang::Fa, "وب")), 2);
        assert_eq!(ltr("https://x/"), "https://x/");
        assert_eq!(wrap("aa bb cc", 5), vec!["aa bb", "cc"]);
        assert_eq!(wrap("https://203.0.113.10:7780/abc/", 10).len(), 1);
    }

    #[test]
    fn menus_fit_narrow_terminals() {
        // SAFETY of the assertion: palette is plain when stdout is not a tty
        // (as under cargo test), so widths are exact.
        let items = [
            item(
                "1",
                "Web Panel",
                "Access and settings",
                "پنل وب",
                "دسترسی و تنظیمات",
            ),
            item("0", "Exit", "", "خروج", ""),
        ];
        for w in [40usize, 60, 80] {
            for lang in [Lang::En, Lang::Fa] {
                let m = menu(lang, w, &items);
                for l in m.lines() {
                    assert!(visible_len(l) <= w, "{w} {lang:?}: {l:?}");
                }
            }
        }
        assert!(menu(Lang::En, 80, &items).contains("Access and settings"));
        let b = brand(Lang::En, 28);
        assert!(b.lines().all(|l| visible_len(l) <= 28));
    }

    #[test]
    fn long_values_get_their_own_line() {
        let url = "https://203.0.113.10:7780/K9mPx7Qa2VrN8sLd/".to_string();
        let r = rows(Lang::En, 40, &[("Panel URL", "نشانی پنل", url.clone())]);
        assert!(
            r.lines()
                .any(|l| l.trim_start_matches('\u{200E}').trim() == url)
        );
    }

    #[test]
    fn yes_no_answers() {
        assert_eq!(parse_yes_no("Y"), Some(true));
        assert_eq!(parse_yes_no("بله"), Some(true));
        assert_eq!(parse_yes_no("n"), Some(false));
        assert_eq!(parse_yes_no("203.0.113.1"), None);
    }

    #[test]
    fn language_is_saved_and_explicit_wins() {
        let d = std::env::temp_dir().join(format!("ivm-lang-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let cfg = d.join("config.toml");
        assert_eq!(saved_lang(&cfg), None);
        save_lang(&cfg, Lang::Fa).unwrap();
        assert_eq!(saved_lang(&cfg), Some(Lang::Fa));
        assert_eq!(resolve_lang(&cfg, Some(Lang::En)), Lang::En);
        assert_eq!(resolve_lang(&cfg, None), Lang::Fa);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
