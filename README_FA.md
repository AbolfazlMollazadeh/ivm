<p align="center">
  <img src="assets/banner-fa.png" alt="IVM، پایشگر سرور، شبکه، پنل VPN و اشتراک‌ها" width="100%">
</p>

<h1 align="center">IVM — پایشگر هوشمند VPN</h1>

<p align="center" dir="rtl">پایش سرورهای لینوکس، مسیرهای شبکه، پنل‌های VPN و کانفیگ‌های اشتراک، روی سرور خودت.<br>یک داشبورد، تاریخچهٔ واقعی و هشدار در تلگرام.</p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?label=release&color=D4AF37" alt="آخرین نسخه"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?label=Downloads&color=D4AF37" alt="Downloads (release files)"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="مجوز"></a>
  <a href="#supported-systems"><img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="سکو: Linux amd64"></a>
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/Telegram-INM%20LABS-1689ce?logo=telegram&amp;logoColor=white" alt="کانال تلگرام INM LABS"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>فارسی</b>
</p>

<p align="center" dir="rtl">
  کانال رسمی تلگرام: <a href="https://t.me/INMLABS"><b>t.me/INMLABS</b></a>
</p>

<p align="center">
  <a href="assets/screenshots/overview.png"><img src="assets/screenshots/overview.png" alt="نمای کلی IVM با منو، رخداد باز، ترافیک شبکه و سلامت سرویس‌ها" width="100%"></a>
</p>

<p align="center" dir="rtl"><sub>همهٔ تصاویر از داشبورد واقعی و با دادهٔ نمونه گرفته شده‌اند.</sub></p>

<p align="center" dir="rtl">
  <a href="#quick-installation">نصب</a> ·
  <a href="#key-features">امکانات</a> ·
  <a href="#troubleshooting">عیب‌یابی</a> ·
  <a href="#documentation">مستندات</a>
</p>

<div dir="rtl">

<a id="quick-installation"></a>

## نصب سریع

این دستور را با SSH روی سروری اجرا کن که قرار است میزبان داشبورد باشد:

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

<div dir="rtl">

نصاب آخرین بستهٔ پایدار را می‌گیرد، امضا و چک‌سام آن را بررسی می‌کند و IVM را به‌صورت سرویس systemd راه می‌اندازد. به Rust، Docker یا Node.js نیازی نیست.

1. در پاسخ به **Enable Web Panel?** گزینهٔ **Y** را بزن. بعداً هم می‌توانی از `sudo ivm` ← **Web Panel** آن را فعال کنی.
2. آدرس **Panel URL** را کامل، همراه با پورت و مسیر، باز کن.
3. با **Login Code** چاپ‌شده وارد شو.

<p align="center"><a href="assets/screenshots/login.png"><img src="assets/screenshots/login.png" alt="صفحهٔ ورود" width="80%"></a></p>

> **مهم:** راه‌اندازی سریع از هر آدرسی اتصال می‌پذیرد و ورود با کد لازم است. برای محدودکردن دسترسی به `sudo ivm` ← **Settings** ← **Advanced Web Settings** ← **IP Restrictions** برو. IVM هیچ‌وقت فایروال را تغییر نمی‌دهد.

<details>
<summary>گزینه‌های نصاب و بررسی آن پیش از اجرا</summary>

| گزینه | کاربرد |
| --- | --- |
| <code dir="ltr">--version vX.Y.Z</code> | نصب همین نسخه |
| <code dir="ltr">--prerelease</code> | اجازهٔ نصب نسخهٔ پیش‌انتشار |
| <code dir="ltr">--action A</code> | یکی از `install`، `update`، `reinstall`، `repair`، `rollback`، `uninstall` یا `purge` |
| <code dir="ltr">--no-setup</code> | رد کردن راهنمای راه‌اندازی |
| <code dir="ltr">--node</code> | نصب به‌عنوان نود سرور و بدون داشبورد |
| <code dir="ltr">--offline DIR</code> | نصب از فایل‌های محلی تأییدشده |
| <code dir="ltr">--dry-run</code> | بررسی کامل بدون هیچ تغییر |

<div dir="ltr">

```bash
curl -fsSLo ivm-install.sh https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh
less ivm-install.sh
sudo bash ivm-install.sh --dry-run
```

</div>

بررسی دستی امضا و نصب آفلاین در [راهنمای نصب](docs/fa/INSTALL.md) آمده است. اثر انگشت کلید انتشار (SHA-256 کلید عمومی DER):
`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

</details>

<a id="key-features"></a>

## امکانات اصلی

| بخش | امکانات |
| --- | --- |
| **سرور** | پردازنده، حافظه، سواپ، دیسک‌ها، ترافیک، مدت روشن‌بودن و توصیهٔ ظرفیت |
| **شبکه** | بررسی Ping، TCP، UDP، DNS، HTTP و HTTPS همراه با تأخیر، افت بسته و رویدادها |
| **نودها** | بررسی یک مقصد از چند سرور؛ اتصال هر نود با یک دستور |
| **پنل‌های VPN** | کاربران، ترافیک و سلامت نودها از API فقط‌خواندنی پنل |
| **اشتراک‌ها** | عبور درخواست HTTPS واقعی از هر کانفیگ، نه فقط بازبودن پورت |
| **هشدارها** | رخداد با شرط جداگانه برای شروع و بازیابی، بی‌صداکردن و بازهٔ نگه‌داری |
| **تلگرام** | هشدار، خلاصهٔ روزانه و منوی وضعیت فقط‌خواندنی، در صورت نیاز از راه پراکسی |

جای خالی، خالی می‌ماند: IVM روی دادهٔ ناموجود خط نمی‌کشد و بررسی انجام‌نشده را موفق حساب نمی‌کند.

<a id="architecture-and-deployment"></a>

## معماری و روش‌های استقرار

IVM یک سرویس Rust با پایگاه دادهٔ SQLite و داشبورد داخلی است.

</div>

```text
                        ┌────────────────────────────┐
  Browser ── HTTPS ───▶ │  Mother server (IVM)       │ ── HTTPS ─▶ VPN panel APIs
                        │  dashboard · checks · data │ ── tests ─▶ subscription configurations
  Server nodes ─ HTTPS ▶│  alerts                    │ ── HTTPS ─▶ Telegram (direct or proxy)
                        └────────────────────────────┘
```

<div dir="rtl">

- **یک سرور:** IVM را نصب کن و همان سرور، مقصدها و پنل‌هایت را پایش کن.
- **همراه با نود:** سرورهای لینوکسی دیگر را به‌عنوان نقطهٔ دید اضافه کن. نودها به سرور مادر وصل می‌شوند و سرور مادر هیچ اتصالی به آن‌ها باز نمی‌کند.
- **بدون داشبورد:** موتور پایش و تلگرام بدون پنل وب هم کار می‌کنند.

توضیح بیشتر در [معماری](docs/fa/ARCHITECTURE.md).

<a id="server-monitoring"></a>

## پایش سرور

بخش **Server** خودکار شروع به کار می‌کند. برای دیدن تاریخچه هر کارت را باز کن و زمان جهش تأخیر را در همان بازه با پردازنده، حافظه، دیسک و ترافیک مقایسه کن.

<p align="center"><a href="assets/screenshots/server.png"><img src="assets/screenshots/server.png" alt="صفحهٔ سرور با منابع و ترافیک" width="100%"></a></p>

<a id="network-monitoring"></a>

## پایش شبکه

در **Network** ← **Add monitor** پروتکل، مقصد و سروری را که بررسی از آن انجام می‌شود انتخاب کن. جست‌وجو، فیلتر، ویرایش، توقف و آزمایش مانیتورها در همان فهرست انجام می‌شود.

<p align="center"><a href="assets/screenshots/network.png"><img src="assets/screenshots/network.png" alt="مانیتورهای شبکه با وضعیت، تأخیر و روند" width="100%"></a></p>

برای دیدن تاریخچهٔ تأخیر، رویدادها و دلیل آخرین خطا، مانیتور را باز کن. **Waiting** یعنی هنوز نتیجه‌ای نرسیده است.

<p align="center"><a href="assets/screenshots/network-detail.png"><img src="assets/screenshots/network-detail.png" alt="تاریخچهٔ تأخیر یک مانیتور" width="100%"></a></p>

<a id="remote-server-nodes"></a>

## نودهای سرور

<p align="center"><a href="assets/screenshots/nodes.png"><img src="assets/screenshots/nodes.png" alt="سرور مادر، نودهای سرور و نودهای پنل VPN" width="100%"></a></p>

1. در **Nodes** ← **Connect node** نام و آدرس خروجی نود را وارد کن.
2. دستور را کپی کن و با کاربر root روی سرور دیگر اجرا کن. اگر IVM نصب نباشد، نصب می‌شود و نود وصل می‌شود. کد فقط یک بار کار می‌کند و منقضی می‌شود.
3. داشبورد هر مرحله را تا رسیدن اولین گزارش نشان می‌دهد.

<p align="center"><a href="assets/screenshots/pairing.png"><img src="assets/screenshots/pairing.png" alt="اتصال نود در انتظار سرور دوم" width="100%"></a></p>

اگر گزارش نودی قطع شد، این‌ها را روی همان نود اجرا کن:

</div>

```bash
sudo ivm node status    # pairing and last heartbeat
sudo ivm node logs      # connection log
sudo ivm node repair    # fix ownership of the pairing files and restart
```

<div dir="rtl">

<a id="vpn-panel-monitoring"></a>

## پایش پنل‌های VPN

در **VPN Panels** ← **Connect Panel** نوع پنل را انتخاب کن و آدرس HTTPS و توکن API یا حساب موردپشتیبانی همان پنل را بده. **Test & Connect** پیش از ذخیرهٔ هر چیز، اتصال را بررسی می‌کند.

<p align="center"><a href="assets/screenshots/panels.png"><img src="assets/screenshots/panels.png" alt="پنل‌های VPN متصل" width="100%"></a></p>

هر نود پنل، تاریخچهٔ ترافیک، پردازنده، حافظه و قطعی خودش را دارد.

<p align="center"><a href="assets/screenshots/panel-node.png"><img src="assets/screenshots/panel-node.png" alt="تاریخچهٔ ترافیک یک نود پنل همراه با قطعی" width="100%"></a></p>

**پشتیبانی‌شده:** 3X-UI، Alireza X-UI، مرزبان، Rebecca، PasarGuard، مرزنشین، Remnawave، Hiddify Manager، S-UI، H-UI، VPN-UI و آداپتور قابل‌تنظیم Generic REST. **Remnawave** فقط توکن API می‌پذیرد. [جدول سازگاری](docs/fa/PANEL-COMPATIBILITY.md) داده‌های هر پنل، روش ورود و موارد آزمایش‌شده را نشان می‌دهد؛ آزمایش‌ها تاکنون روی سرورهای کنترل‌شده بوده‌اند.

<a id="subscription-monitoring"></a>

## پایش اشتراک‌ها

لینک اشتراک را اضافه کن یا کانفیگ‌ها را بچسبان. نتیجهٔ موفق یعنی یک درخواست HTTPS **از سرور خودت** از کانفیگ عبور کرده است؛ کاربران شبکه‌های دیگر ممکن است نتیجهٔ متفاوتی بگیرند.

<p align="center"><a href="assets/screenshots/subscriptions.png"><img src="assets/screenshots/subscriptions.png" alt="کانفیگ‌های اشتراک با تأخیر و دسترس‌پذیری" width="100%"></a></p>

- **آزمایش:** VLESS، VMess، Trojan، Shadowsocks، Hysteria2، TUIC v5، WireGuard، SOCKS5 و پراکسی HTTP/HTTPS. ترنسپورت‌ها و محدودیت‌ها در [جدول پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md) آمده‌اند.
- **ورودی:** لینک اشتراک، لینک تکی، base64، JSON سینگ‌باکس یا Xray، YAML کلش یا Mihomo و فایل WireGuard.

<a id="telegram-bot"></a>

## ربات تلگرام

1. در **@BotFather** ربات بساز و توکنش را کپی کن.
2. در **Telegram Bot** توکن را وارد کن و **Verify bot** را بزن.
3. در گفت‌وگوی خصوصی ربات **Start** را بزن و در داشبورد تأیید کن.

پیام‌ها به فارسی و انگلیسی در دسترس‌اند. با `/menu` منوی وضعیت فقط‌خواندنی باز می‌شود. ربات فقط به گفت‌وگوی خصوصی متصل‌شده پاسخ می‌دهد. [راهنمای تلگرام](docs/fa/TELEGRAM.md)

<p align="center"><a href="assets/screenshots/telegram.png"><img src="assets/screenshots/telegram.png" alt="ربات تلگرام متصل و پیش‌نمایش پیام" width="100%"></a></p>

<a id="telegram-proxy"></a>

## پراکسی تلگرام

اگر سرور به تلگرام دسترسی ندارد، به **Telegram Bot** ← **Connection to Telegram** ← **Proxy** برو. پراکسی‌های SOCKS5h، SOCKS5، HTTP و HTTPS پشتیبانی می‌شوند. همین تنظیمات در `sudo ivm` ← **Telegram Bot** هم هست.

- فقط ترافیک تلگرام از پراکسی عبور می‌کند.
- تا وقتی پراکسی روشن است، IVM هرگز به اتصال مستقیم برنمی‌گردد.
- رمز به‌صورت رمزنگاری‌شده ذخیره می‌شود و دیگر نمایش داده نمی‌شود.

<p align="center"><a href="assets/screenshots/proxy.png"><img src="assets/screenshots/proxy.png" alt="تنظیمات پراکسی تلگرام" width="100%"></a></p>

<a id="alerts-and-incidents"></a>

## هشدارها و رخدادها

**Alerts** رخدادهای باز و برطرف‌شده را با منبع درگیر، دلیل و قدم بعدی نشان می‌دهد. می‌توانی رخداد را تأیید کنی، یک ساعت بی‌صدا کنی یا بازهٔ نگه‌داری تعیین کنی. آستانه‌ها قابل‌تنظیم‌اند.

<p align="center"><a href="assets/screenshots/alerts.png"><img src="assets/screenshots/alerts.png" alt="رخدادهای باز" width="100%"></a></p>

> **توجه:** سروری که خاموش یا قطع است نمی‌تواند هشدار خودش را بفرستد. پس از برگشتن، فاصلهٔ قطعی در تاریخچه دیده می‌شود.

<a id="dashboard-settings"></a>

## تنظیمات داشبورد

پوسته (سیستم، روشن یا تیره)، منطقهٔ زمانی، کد ورود، بکاپ، آستانه‌های هشدار، بازه‌های نگه‌داری و دادهٔ مکان در **Settings** هستند.

<p align="center"><a href="assets/screenshots/settings.png"><img src="assets/screenshots/settings.png" alt="تنظیمات داشبورد" width="100%"></a></p>

داشبورد برای موبایل هم طراحی شده است:

<p align="center">
  <img src="assets/screenshots/mobile-overview.png" alt="نمای کلی در موبایل" width="24%">
  <img src="assets/screenshots/mobile-network.png" alt="شبکه در موبایل" width="24%">
  <img src="assets/screenshots/mobile-nodes.png" alt="نودها در موبایل" width="24%">
  <img src="assets/screenshots/mobile-subscriptions.png" alt="اشتراک‌ها در موبایل" width="24%">
</p>

<a id="https-and-certificates"></a>

## HTTPS و گواهی

داشبورد فقط با HTTPS باز می‌شود. راه‌اندازی سریع از Let's Encrypt گواهی می‌گیرد و آن را خودکار تمدید می‌کند؛ برای این کار پورت ورودی `80` لازم است. اگر گرفتن گواهی ناموفق باشد، IVM گواهی محلی به کار می‌برد و این را اعلام می‌کند؛ در این حالت مرورگر هشدار می‌دهد. برای واردکردن گواهی خودت یا درخواست گواهی تازه به `sudo ivm` ← **Settings** ← **Advanced Web Settings** ← **Certificate** برو. دیدن گواهی فعلی:

</div>

```bash
sudo ivm tls show
```

<div dir="rtl">

<a id="backup-and-restore"></a>

## بکاپ و بازیابی

</div>

```bash
sudo ivm backup create
sudo ivm backup verify FILE
sudo systemctl stop ivm
sudo ivm backup restore FILE --yes
sudo systemctl start ivm
```

<div dir="rtl">

بکاپ شامل پایگاه داده، تنظیمات، گواهی و **کلید اصلی** است. مثل رمز عبور از آن نگه‌داری کن. [راهنمای بکاپ](docs/fa/BACKUP-RESTORE.md)

<a id="update-and-rollback"></a>

## به‌روزرسانی و بازگشت

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<div dir="rtl">

به‌روزرسانی اول بکاپ می‌گیرد و آن را بررسی می‌کند، تنظیمات و تاریخچه را نگه می‌دارد و اگر نسخهٔ تازه اجرا نشود به نسخهٔ قبل برمی‌گردد. برای بازگشت در زمان دیگر:

</div>

```bash
sudo ivm release list
sudo ivm release rollback VERSION
```

<div dir="rtl">

نودهای سرور هم با همان دستور به‌روزرسانی، روی خود نود، به‌روز می‌شوند. [راهنمای عملیات](docs/fa/OPERATIONS.md)

<a id="troubleshooting"></a>

## عیب‌یابی

| مشکل | راه‌حل |
| --- | --- |
| داشبورد باز نمی‌شود | آدرس کامل را با `sudo ivm web url` بگیر، بعد فایروال و محدودیت IP را بررسی کن |
| کد ورود گم شده است | `sudo ivm auth reset` |
| سرویس مشکل دارد | `sudo ivm diagnose` یا `sudo journalctl -u ivm -n 50` |
| نود آفلاین مانده است | روی نود `sudo ivm node status` و `sudo ivm node logs` |
| آدرس پنل رد می‌شود | آدرس خصوصی به تأیید تو نیاز دارد؛ فقط محدودهٔ تحت کنترل خودت را تأیید کن |
| تلگرام در دسترس نیست | در **Telegram Bot** ← **Connection to Telegram** یک پراکسی آزمایش کن |

[راه‌حل‌های بیشتر](docs/fa/TROUBLESHOOTING.md)

<a id="supported-systems"></a>

## سیستم‌های پشتیبانی‌شده

| سیستم | amd64 | arm64 |
| --- | --- | --- |
| Ubuntu 24.04 LTS | آزمایش‌شده | هنوز بسته ندارد |
| Ubuntu 22.04، Debian 12/13 | شواهد محدود | هنوز بسته ندارد |

بسته‌ها برای glibc 2.31 یا تازه‌تر ساخته می‌شوند. شواهد هر ردیف در [جدول سازگاری](docs/fa/COMPATIBILITY.md) آمده است.

<a id="resource-requirements"></a>

## منابع موردنیاز

- systemd و دسترسی root برای نصب
- ۲۰۰ مِبی‌بایت فضای خالی برای نصب، به‌اضافهٔ فضای تاریخچه
- دسترسی HTTPS به GitHub برای نصب و به‌روزرسانی

نمونه‌های خام ۷ روز، خلاصه‌های پنج‌دقیقه‌ای ۳۰ روز و خلاصه‌های ساعتی ۳۶۵ روز نگه‌داری می‌شوند. مصرف حافظه به تعداد بررسی‌ها، پنل‌ها و کانفیگ‌ها بستگی دارد و واحد systemd آن را به ۲۵۶ مگابایت محدود می‌کند.

<a id="security"></a>

## امنیت

- سرویس با کاربر بدون دسترسی ویژه اجرا می‌شود؛ اطلاعات ورود رمزنگاری‌شده ذخیره و از لاگ‌ها حذف می‌شوند.
- داشبورد به کد ورود نیاز دارد، تلاش‌های ورود را محدود می‌کند و مسیر خصوصی دارد.
- دسترسی به پنل‌ها فقط‌خواندنی است و مقصدهای شبکهٔ خصوصی به تأیید نیاز دارند.
- بسته‌ها امضا می‌شوند و نصاب بستهٔ تأییدنشده را نمی‌پذیرد.

گزارش خصوصی آسیب‌پذیری در [سیاست امنیت](docs/fa/SECURITY.md) توضیح داده شده است. مطالعهٔ بیشتر: [بررسی امنیتی](docs/fa/SECURITY-REVIEW.md) و [مدل تهدید](docs/fa/THREAT-MODEL.md).

<a id="development-and-testing"></a>

## توسعه و آزمایش

برای ساخت به Rust 1.89 یا تازه‌تر نیاز است.

</div>

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
tests/browser/run.sh     # Node.js with Playwright and Chromium
```

<div dir="rtl">

[راهنمای مشارکت](docs/fa/CONTRIBUTING.md) و [نتایج آزمایش](docs/fa/ACCEPTANCE.md) را هم ببین.

<a id="documentation"></a>

## مستندات

| موضوع | راهنما |
| --- | --- |
| استفاده | [نصب](docs/fa/INSTALL.md) · [تنظیمات](docs/fa/CONFIGURATION.md) · [عملیات](docs/fa/OPERATIONS.md) · [تلگرام](docs/fa/TELEGRAM.md) · [بکاپ](docs/fa/BACKUP-RESTORE.md) · [عیب‌یابی](docs/fa/TROUBLESHOOTING.md) |
| سازگاری | [لینوکس](docs/fa/COMPATIBILITY.md) · [پنل‌های VPN](docs/fa/PANEL-COMPATIBILITY.md) · [پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md) |
| پروژه | [معماری](docs/fa/ARCHITECTURE.md) · [تغییرات](docs/fa/CHANGELOG.md) · [نقشهٔ راه](docs/fa/ROADMAP.md) · [انتشار](docs/fa/RELEASE.md) · [اصول رفتاری](docs/fa/CODE_OF_CONDUCT.md) · [پشتیبانی](docs/fa/SUPPORT.md) |

<a id="license-and-credits"></a>

## مجوز و قدردانی

IVM فقط تحت [GNU Affero General Public License نسخهٔ ۳](LICENSE) منتشر می‌شود. بسته‌ها متن مجوز اجزای دیگر را هم دارند.

IVM از خانوادهٔ پروژه‌های INM است و از [Tokio](https://tokio.rs)، [rustls](https://github.com/rustls/rustls)، [SQLite](https://sqlite.org) از طریق rusqlite، [boringtun](https://github.com/cloudflare/boringtun)، [smoltcp](https://github.com/smoltcp-rs/smoltcp)، [quinn](https://github.com/quinn-rs/quinn) و موتور آزمایش [shoes](https://github.com/cfal/shoes) استفاده می‌کند.

<a id="community"></a>

## جامعهٔ کاربران

خبرها، نسخه‌های تازه و اطلاعیه‌ها در کانال رسمی تلگرام منتشر می‌شوند.

</div>

<p align="center">
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/Join%20INM%20LABS%20on%20Telegram-1689ce?style=for-the-badge&amp;logo=telegram&amp;logoColor=white" alt="عضویت در کانال INM LABS"></a>
</p>
