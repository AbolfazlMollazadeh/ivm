<div dir="rtl">

# تنظیمات IVM

[بازگشت به راهنمای فارسی](../../README_FA.md) · [متن انگلیسی](../CONFIGURATION.md)

## تنظیمات شروع سرویس

فایل `/etc/ivm/config.toml` تنظیمات لازم پیش از بازشدن پایگاه داده را دارد. کلید ناشناخته خطا می‌دهد. برای اعتبارسنجی فایل و وضعیت سرویس، `sudo ivm diagnose` را اجرا کن.

| بخش | کلیدها | کاربرد و پیش‌فرض |
| --- | --- | --- |
| `observer` | `id`، `label` | شناسه و نام سرور در داشبورد و هشدارها. پیش‌فرض `mother` و `Mother server`. |
| `paths` | `state_dir` | پایگاه داده، کلیدها، گواهی و بکاپ‌ها. پیش‌فرض `/var/lib/ivm`. |
| `collection` | `default_monitors` | افزودن یک‌بارهٔ نه مانیتور آماده به هر سرور. پیش‌فرض `true`. |
| `collection` | `host_interval_secs`، `host_deadline_ms` | فاصلهٔ نمونه‌گیری ۱۰ ثانیه با بازهٔ ۱ تا ۳۶۰۰ ثانیه. مهلت پیش‌فرض هر نمونه ۲۰۰۰ میلی‌ثانیه و کوتاه‌تر از فاصلهٔ نمونه‌گیری است. |
| `runtime` | `max_inflight_light`، `shutdown_grace_ms` | حداکثر ۴ کار سبک همزمان و ۵۰۰۰ میلی‌ثانیه مهلت توقف. |
| `logging` | `level`، `format` | پیش‌فرض `info` و `text`. متغیر `IVM_LOG` سطح لاگ را تغییر می‌دهد. |
| `web` | `enabled`، `bind`، `port`، `public_host` | نشانی و پورت شنود داشبورد. داشبورد در نمونهٔ تنظیمات خاموش است. `Host` و `Origin` باید با نشانی تنظیم‌شده سازگار باشند. |
| `web` | `allowed_sources`، `allow_internet` | شبکه‌های مجاز به‌صورت CIDR. برای دسترسی از همهٔ IPها، `allow_internet` باید فعال باشد. |
| `web` | `panel_path` | بخش تولیدشدهٔ نشانی داشبورد. در صورت تنظیم، سایر مسیرها پاسخ ۴۰۴ می‌گیرند. |
| `web` | `tls_mode`، `cert_path`، `key_path` | حالت‌های `acme` (Let's Encrypt)، `import` (گواهی واردشده) و `lab` (گواهی محلی). |

برای تنظیم پنل وب از `sudo ivm` یا `sudo ivm web setup --help` استفاده کن.

## تنظیمات داخل داشبورد

- **Network** برای مقصدها، گروه‌بندی و زمان‌بندی بررسی Ping، TCP، DNS و HTTP/HTTPS است. محدوده‌های داخلی به تأیید مالک نیاز دارند.
- **VPN Panels** اتصال آزمایشی، فاصلهٔ تازه‌سازی، توقف پایش و حذف اتصال را در اختیار می‌گذارد.
- **Subscriptions** منبع اشتراک، مقصد HTTPS آزمایشی و فاصلهٔ تازه‌سازی و آزمایش را نگه می‌دارد.
- **Alerts** برای تأیید، بی‌صداکردن یا تعیین بازهٔ نگهداری است. **Telegram Bot** اعلان‌ها و **Settings** آستانه‌ها و تنظیمات نمایش را مدیریت می‌کنند.

نمونه‌های خام ۷ روز، خلاصه‌های پنج‌دقیقه‌ای ۳۰ روز و خلاصه‌های ساعتی ۳۶۵ روز نگه‌داری می‌شوند. نتیجهٔ مستقل بررسی‌ها، پنل‌ها و کانفیگ‌ها ۳۰ روز نگه‌داری می‌شود. حذف یک مورد، تاریخچهٔ آن را قبل از اتمام این دوره پاک نمی‌کند.

## نمونه تنظیمات

نمونهٔ قابل کپی را در زیر می‌بینی. [فایل نمونهٔ اصلی](../../config/ivm.example.toml) توضیحات داخل فایل را هم دارد.

</div>

~~~toml
[observer]
id = "mother"
label = "Mother server"

[paths]
state_dir = "/var/lib/ivm"
proc_root = "/proc"

[collection]
host_interval_secs = 10
host_deadline_ms = 2000

[runtime]
max_inflight_light = 4
shutdown_grace_ms = 5000

[logging]
level = "info"
format = "text"

[web]
enabled = false
bind = "127.0.0.1"
port = 7780
public_host = "127.0.0.1"
allowed_sources = ["127.0.0.1/32"]
allow_internet = false
tls_mode = "lab"
cert_path = "/var/lib/ivm/tls/server.pem"
key_path = "/var/lib/ivm/tls/server.key"
~~~
