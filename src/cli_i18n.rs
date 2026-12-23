//! Strings of the root SSH menu and recovery prompts. The command line runs
//! in English only; the second language is kept for Telegram, not offered here.

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Lang {
    En,
    Fa,
}

pub fn tr(lang: Lang, key: &str) -> &'static str {
    let en = match key {
        "menu.title" => "IVM — Intelligent VPN Monitor",
        "menu.1" => "Install / configure web panel",
        "menu.2" => "Change / reset access PIN",
        "menu.3" => "Manage TLS certificate (show expiry, renew or replace)",
        "menu.4" => "Service status, start, stop, restart and redacted logs",
        "menu.5" => "Run diagnostics",
        "menu.6" => "Update / rollback",
        "menu.7" => "Backup / restore",
        "menu.8" => "Uninstall (optional data purge with confirmation)",
        "menu.9" => "Health, status and version",
        "menu.10" => "Monitoring interval (server sampling)",
        "mon.intro" => {
            "Server resources are sampled every {cur} s. Targets, panels and subscriptions have their own intervals in the dashboard."
        }
        "mon.ask" => "New interval in seconds (2-3600)",
        "mon.invalid" => "Enter a whole number of seconds between 2 and 3600.",
        "mon.saved" => "Saved. The new interval applies after a service restart.",
        "mon.restart" => "Restart the service now?",
        "menu.0" => "Exit",
        "menu.choose" => "Choose an option",
        "menu.invalid" => "Unknown option. Enter a number from the list.",
        "menu.unavailable" => {
            "Not available in this build yet. It will be enabled once it is implemented and tested (Phase 8)."
        }
        "menu.root" => "Run this menu as root: sudo ivm",
        "menu.tty" => {
            "The interactive menu needs a terminal. For automation use `ivm status --json`."
        }
        "menu.back" => "0 = back",
        "menu.continue" => "Press Enter to continue",
        "yes_no" => "[y/N]",
        "confirm" => "Type YES to confirm",
        "cancelled" => "Cancelled. Nothing was changed.",
        "pin.mode" => {
            "1 = generate a random login code (recommended), 2 = enter a custom password, 0 = back"
        }
        "pin.new" => "New password (10+ characters or 8+ digits, hidden): ",
        "pin.again" => "Repeat it (hidden): ",
        "pin.mismatch" => "The two entries differ. Nothing was changed.",
        "pin.policy" => {
            "Rejected. Use 10+ characters, or 8+ digits that are not repeated, sequential or common. Nothing was changed."
        }
        "pin.generated" => "New login code (shown once, it will not be displayed again):",
        "pin.custom_set" => "The login password was changed.",
        "pin.effects" => "All web sessions were signed out and the login lockout was cleared.",
        "pin.tty" => "A login code can only be shown or entered in an interactive terminal.",
        "web.intro" => "The web panel is optional. IVM keeps monitoring without it.",
        "web.bind" => "Interface address to listen on (an address of this server)",
        "web.port" => "Port",
        "web.host" => "Public IP address or domain name in the URL",
        "web.sources" => "Allowed source networks, comma separated CIDR (e.g. 203.0.113.0/24)",
        "web.internet_warn" => {
            "WARNING: 0.0.0.0/0 or ::/0 lets anyone on the Internet try to sign in. Rate limits slow guessing but cannot prevent it. A private network or your own address range is strongly recommended."
        }
        "web.internet_confirm" => "Accept Internet exposure?",
        "web.tls" => {
            "Certificate: 1 = import an existing certificate and key, 2 = restricted lab CA (you install its CA on your devices)"
        }
        "web.acme_note" => {
            "Automatic public certificates (Let's Encrypt) are not available in this build yet; import one or use a lab CA."
        }
        "web.cert" => "Path to the certificate chain (PEM)",
        "web.key" => "Path to the private key (PEM)",
        "web.port_busy" => {
            "The port is already in use. Choose another port; IVM will not stop other services."
        }
        "web.changes" => "Planned changes:",
        "web.apply" => "Apply these changes?",
        "web.applied" => "Configuration saved.",
        "web.restart" => "Restarting ivm.service…",
        "web.no_systemd" => {
            "ivm.service is not installed under systemd here. Restart your supervised `ivm run` to apply."
        }
        "web.firewall" => {
            "IVM does not change the firewall. Allow TCP {port} from your sources if needed."
        }
        "web.local_ok" => {
            "Local HTTPS check passed. This only proves the local path; test from an allowed outside network."
        }
        "web.local_fail" => "Local HTTPS check failed",
        "web.external" => {
            "External check: not verified by IVM. Open the URL from an allowed device."
        }
        "web.lab_ca" => "Install this CA certificate on each device that will open the panel:",
        "tls.none" => "No valid web certificate is configured.",
        "tls.menu" => {
            "1 = show certificate, 2 = re-issue lab certificate, 3 = import replacement, 0 = back"
        }
        "svc.menu" => {
            "1 = status, 2 = start, 3 = stop, 4 = restart, 5 = last 50 log lines, 6 = start at boot, 7 = do not start at boot, 0 = back"
        }
        "diag.title" => "Diagnostics",
        "uninstall.keep" => {
            "IVM services and binaries will be removed. Configuration and data are kept unless you also confirm the purge."
        }
        "uninstall.missing" => {
            "Uninstaller not found at /usr/local/lib/ivm/uninstall.sh (was IVM installed with the installer?)."
        }
        _ => "",
    };
    if lang == Lang::En {
        return en;
    }
    let fa = match key {
        "menu.title" => "IVM — پایشگر هوشمند VPN",
        "menu.1" => "نصب / پیکربندی پنل وب",
        "menu.2" => "تغییر / بازنشانی کد دسترسی",
        "menu.3" => "مدیریت گواهی TLS (نمایش انقضا، تمدید یا جایگزینی)",
        "menu.4" => "وضعیت سرویس، شروع، توقف، راه‌اندازی دوباره و گزارش‌های پالایش‌شده",
        "menu.5" => "اجرای عیب‌یابی",
        "menu.6" => "به‌روزرسانی / بازگشت به نسخه قبل",
        "menu.7" => "پشتیبان‌گیری / بازیابی",
        "menu.8" => "حذف نصب (پاک‌کردن داده‌ها فقط با تأیید)",
        "menu.9" => "سلامت، وضعیت و نسخه",
        "menu.10" => "بازه پایش (نمونه‌برداری از سرور)",
        "mon.intro" => {
            "منابع سرور هر {cur} ثانیه نمونه‌برداری می‌شوند. اهداف، پنل‌ها و اشتراک‌ها بازه خود را در داشبورد دارند."
        }
        "mon.ask" => "بازه جدید به ثانیه (۲ تا ۳۶۰۰)",
        "mon.invalid" => "یک عدد صحیح بین ۲ و ۳۶۰۰ ثانیه وارد کنید.",
        "mon.saved" => "ذخیره شد. بازه جدید پس از راه‌اندازی دوباره سرویس اعمال می‌شود.",
        "mon.restart" => "سرویس اکنون دوباره راه‌اندازی شود؟",
        "menu.0" => "خروج",
        "menu.choose" => "یک گزینه را انتخاب کنید",
        "menu.invalid" => "گزینه نامعتبر است. شماره‌ای از فهرست وارد کنید.",
        "menu.unavailable" => {
            "این گزینه هنوز در این نسخه در دسترس نیست و پس از پیاده‌سازی و آزمون فعال می‌شود (فاز ۸)."
        }
        "menu.root" => "این منو را با دسترسی ریشه اجرا کنید: sudo ivm",
        "menu.tty" => {
            "منوی تعاملی به ترمینال نیاز دارد. برای خودکارسازی از ivm status --json استفاده کنید."
        }
        "menu.back" => "۰ = بازگشت",
        "menu.continue" => "برای ادامه Enter را بزنید",
        "yes_no" => "[y/N]",
        "confirm" => "برای تأیید YES را تایپ کنید",
        "cancelled" => "لغو شد. هیچ تغییری اعمال نشد.",
        "pin.mode" => "۱ = ساخت کد ورود تصادفی (پیشنهادی)، ۲ = وارد کردن رمز دلخواه، ۰ = بازگشت",
        "pin.new" => "رمز جدید (دست‌کم ۱۰ نویسه یا ۸ رقم، پنهان): ",
        "pin.again" => "تکرار کد (پنهان): ",
        "pin.mismatch" => "دو ورودی یکسان نیستند. هیچ تغییری اعمال نشد.",
        "pin.policy" => {
            "پذیرفته نشد. دست‌کم ۱۰ نویسه، یا ۸ رقم غیرتکراری و غیرپشت‌سرهم به کار ببرید. هیچ تغییری اعمال نشد."
        }
        "pin.generated" => "کد ورود جدید (فقط یک بار نمایش داده می‌شود):",
        "pin.custom_set" => "رمز ورود تغییر کرد.",
        "pin.effects" => "همه نشست‌های وب خارج شدند و قفل ورود برداشته شد.",
        "pin.tty" => "کد فقط در ترمینال تعاملی نمایش داده یا وارد می‌شود.",
        "web.intro" => "پنل وب اختیاری است. IVM بدون آن هم به پایش ادامه می‌دهد.",
        "web.bind" => "نشانی رابطی که گوش می‌دهد (یکی از نشانی‌های همین سرور)",
        "web.port" => "درگاه",
        "web.host" => "نشانی IP عمومی یا نام دامنه در URL",
        "web.sources" => "شبکه‌های مبدأ مجاز، با ویرگول جدا شده به صورت CIDR (مثلاً 203.0.113.0/24)",
        "web.internet_warn" => {
            "هشدار: 0.0.0.0/0 یا ::/0 به هر کسی در اینترنت اجازه می‌دهد برای ورود تلاش کند. محدودیت تلاش، حدس‌زدن را کند می‌کند اما جلوی آن را نمی‌گیرد. استفاده از شبکه خصوصی یا محدوده نشانی خودتان به‌شدت توصیه می‌شود."
        }
        "web.internet_confirm" => "دسترسی از اینترنت را می‌پذیرید؟",
        "web.tls" => {
            "گواهی: ۱ = وارد کردن گواهی و کلید موجود، ۲ = مرجع آزمایشگاهی محدود (گواهی CA را روی دستگاه‌هایتان نصب می‌کنید)"
        }
        "web.acme_note" => {
            "گواهی عمومی خودکار (Let's Encrypt) هنوز در این نسخه در دسترس نیست؛ گواهی وارد کنید یا از مرجع آزمایشگاهی استفاده کنید."
        }
        "web.cert" => "مسیر زنجیره گواهی (PEM)",
        "web.key" => "مسیر کلید خصوصی (PEM)",
        "web.port_busy" => {
            "این درگاه در حال استفاده است. درگاه دیگری انتخاب کنید؛ IVM سرویس دیگری را متوقف نمی‌کند."
        }
        "web.changes" => "تغییرات برنامه‌ریزی‌شده:",
        "web.apply" => "این تغییرات اعمال شوند؟",
        "web.applied" => "پیکربندی ذخیره شد.",
        "web.restart" => "در حال راه‌اندازی دوباره ivm.service…",
        "web.no_systemd" => {
            "systemd در اینجا اجرا نمی‌شود. برای اعمال تغییرات، ivm run را خودتان دوباره اجرا کنید."
        }
        "web.firewall" => {
            "IVM دیوار آتش را تغییر نمی‌دهد. در صورت نیاز درگاه TCP {port} را برای مبدأهای خود باز کنید."
        }
        "web.local_ok" => {
            "بررسی محلی HTTPS موفق بود. این فقط مسیر محلی را تأیید می‌کند؛ از یک شبکه بیرونی مجاز هم آزمایش کنید."
        }
        "web.local_fail" => "بررسی محلی HTTPS ناموفق بود",
        "web.external" => {
            "بررسی بیرونی: توسط IVM تأیید نشده است. نشانی را از یک دستگاه مجاز باز کنید."
        }
        "web.lab_ca" => "این گواهی CA را روی هر دستگاهی که پنل را باز می‌کند نصب کنید:",
        "tls.none" => "هیچ گواهی وب معتبری پیکربندی نشده است.",
        "tls.menu" => {
            "۱ = نمایش گواهی، ۲ = صدور دوباره گواهی آزمایشگاهی، ۳ = وارد کردن گواهی جایگزین، ۰ = بازگشت"
        }
        "svc.menu" => {
            "۱ = وضعیت، ۲ = شروع، ۳ = توقف، ۴ = راه‌اندازی دوباره، ۵ = ۵۰ خط آخر گزارش، ۶ = شروع خودکار هنگام بوت، ۷ = بدون شروع خودکار، ۰ = بازگشت"
        }
        "diag.title" => "عیب‌یابی",
        "uninstall.keep" => {
            "سرویس‌ها و فایل‌های اجرایی IVM حذف می‌شوند. پیکربندی و داده‌ها نگه داشته می‌شوند مگر اینکه پاک‌سازی کامل را هم تأیید کنید."
        }
        "uninstall.missing" => {
            "حذف‌کننده در /usr/local/lib/ivm/uninstall.sh پیدا نشد (آیا IVM با نصب‌کننده نصب شده است؟)."
        }
        _ => "",
    };
    if fa.is_empty() { en } else { fa }
}

/// Map Persian and Arabic-Indic digits in a menu answer to ASCII.
pub fn normalize_answer(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| crate::auth::pin::normalize_digit(c).unwrap_or(c))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_english_key_has_persian() {
        let keys = [
            "menu.title",
            "menu.1",
            "menu.2",
            "menu.3",
            "menu.4",
            "menu.5",
            "menu.6",
            "menu.7",
            "menu.8",
            "menu.9",
            "menu.10",
            "mon.intro",
            "mon.ask",
            "mon.invalid",
            "mon.saved",
            "mon.restart",
            "menu.0",
            "menu.choose",
            "menu.invalid",
            "menu.unavailable",
            "pin.mode",
            "pin.new",
            "pin.again",
            "pin.mismatch",
            "pin.policy",
            "pin.generated",
            "pin.effects",
            "web.intro",
            "web.internet_warn",
            "web.tls",
            "web.acme_note",
            "web.local_ok",
            "web.external",
            "uninstall.keep",
            "svc.menu",
            "tls.menu",
        ];
        for k in keys {
            let en = tr(Lang::En, k);
            let fa = tr(Lang::Fa, k);
            assert!(!en.is_empty(), "{k}");
            assert!(!fa.is_empty() && fa != en, "missing Persian for {k}");
        }
        assert_eq!(normalize_answer(" ۲ "), "2");
    }
}
