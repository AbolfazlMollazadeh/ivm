<div dir="rtl">

<p align="center">
  <img src="assets/banner-fa.png" alt="IVM، پایشگر سرور، شبکه، پنل VPN و اشتراک‌ها" width="100%">
</p>

<h1 align="center">IVM — پایشگر هوشمند VPN</h1>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?include_prereleases&label=release&color=D4AF37" alt="آخرین نسخه"></a>
  <img src="https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FAbolfazlMollazadeh%2Fivm%2Fmain%2FCargo.toml&query=%24.package%5B%27rust-version%27%5D&label=Rust&prefix=%E2%89%A5%20&color=87621F&logo=rust" alt="حداقل نسخه Rust">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="مجوز"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="سکوها">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?color=F5D98E" alt="ستاره‌ها"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?color=F5D98E&label=downloads" alt="دریافت‌ها"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/commits/main"><img src="https://img.shields.io/github/last-commit/AbolfazlMollazadeh/ivm?color=555" alt="آخرین تغییر"></a>
</p>

**IVM** روی سرور لینوکسی خودت اجرا می‌شود. از یک داشبورد می‌بینی سرور چقدر منابع مصرف می‌کند، کدام مقصد شبکه پاسخ نمی‌دهد، پنل VPN در چه وضعی است و کدام کانفیگ اشتراک واقعاً وصل می‌شود. گزارش قطعی و وصل‌شدن دوباره را هم می‌توانی در تلگرام بگیری.

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#نصب-سریع">نصب سریع</a> ·
  <a href="#شروع-سریع">شروع سریع</a> ·
  <a href="#تصاویر">تصاویر</a> ·
  <a href="#مستندات">مستندات</a> ·
  <a href="https://t.me/INMLABS">کانال تلگرام</a>
</p>

---

## نصب سریع

با SSH به سروری وصل شو که قرار است داشبورد روی آن اجرا شود. **Ubuntu 24.04 LTS روی amd64** مسیر آزموده‌شده است. برای نصب به دسترسی `sudo`، سرویس systemd، حداقل ۱۲۸ مگابایت رم برای IVM، ۲۰۰ مِبی‌بایت فضای خالی و دسترسی HTTPS به GitHub نیاز داری.

</div>

~~~bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
~~~

<div dir="rtl">

نصاب بستهٔ پایدار مناسب سرورت را از GitHub می‌گیرد، امضا و چک‌سامش را بررسی می‌کند و سرویس IVM را راه می‌اندازد. برای نصب این بسته به Rust، Docker یا Node.js نیازی نیست.

برای نصب آفلاین، انتخاب نسخهٔ مشخص یا بررسی نصاب قبل از اجرا، [راهنمای نصب](docs/fa/INSTALL.md) را ببین. بستهٔ فعلی برای Linux amd64 منتشر شده است. وضعیت Debian، نسخه‌های دیگر Ubuntu و arm64 در [جدول سازگاری](docs/fa/COMPATIBILITY.md) آمده است.

<details>
<summary>اثر انگشت کلید انتشار برای بررسی دستی</summary>

اثر انگشت SHA-256 کلید عمومی DER در کادر زیر آمده است. نصاب از این کلید برای بررسی امضا استفاده می‌کند.

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

</details>

## شروع سریع

1. **داشبورد را روشن کن.** وقتی نصاب پرسید **Enable Web Panel?**، گزینهٔ **Y** را بزن. برای فعال‌کردن بعدی، در ترمینال `sudo ivm` را اجرا کن و از **Web Panel** گزینهٔ **Install Web Panel** را بزن.
2. **وارد داشبورد شو.** آدرس کامل **Panel URL** را با پورت و مسیر انتهای آن باز کن. **Login Code** را از خروجی نصب بردار و در صفحهٔ ورود وارد کن. در **Overview** وضعیت کلی و هشدارها را می‌بینی.
3. **یک مورد برای پایش اضافه کن.** اگر می‌خواهی قطعی یک سایت را ببینی، در **Network** یک بررسی HTTPS برای آن بساز. برای پنل یا اشتراک، از جدول زیر استفاده کن.

> **دسترسی به داشبورد**
>
> راه‌اندازی سریع به همهٔ IPها اجازهٔ رسیدن به صفحهٔ ورود را می‌دهد. برای محدودکردن دسترسی، در منوی `sudo ivm` از **Settings** وارد **Advanced Web Settings** و سپس **IP Restrictions** شو. اگر داشبورد باز نمی‌شود، پورت نمایش‌داده‌شده (معمولاً `7780`) و قواعد فایروال را بررسی کن.

نصاب برای HTTPS تلاش می‌کند گواهی Let's Encrypt بگیرد. اگر گرفتن گواهی موفق نشود، داشبورد با گواهی محلی بالا می‌آید. برای اعتبارسنجی HTTP-01 باید پورت `80` از بیرون قابل دسترس باشد. تنظیمات گواهی در بخش **Certificate** منوی پیشرفته است.

### از کدام بخش استفاده کنم؟

| می‌خواهم… | در داشبورد اینجا بروم |
| --- | --- |
| مصرف CPU، رم، دیسک و ترافیک سرور را ببینم | **Server** — پایش سرور میزبان خودکار شروع می‌شود. |
| بفهمم یک میزبان، پورت، DNS یا سایت پاسخ می‌دهد | **Network** — یک بررسی Ping، TCP، DNS، HTTP یا HTTPS اضافه کن. |
| آمار کاربران، ترافیک یا وضعیت نودهای پنل VPN را ببینم | **VPN Panels** ← **Connect Panel** — نوع پنل، آدرس پایهٔ HTTPS و حساب یا توکن موردنیاز را بده و **Test & Connect** را بزن. IVM آمار را از API پنل می‌خواند. |
| بفهمم کدام کانفیگ اشتراک کار می‌کند | **Subscriptions** ← **Add Subscription** — لینک اشتراک یا کانفیگ‌ها را وارد کن، مقصد HTTPS آزمایشی تحت کنترل خودت را تأیید کن و **Test All** را بزن. |
| یک مقصد شبکه را از سرور دیگری بررسی کنم | **Nodes** ← **Connect node** — دستور اتصال تولیدشده را روی سرور دوم اجرا کن و منتظر اولین گزارش وضعیت بمان. سپس همان نود را در **Check from** انتخاب کن. |

نتیجهٔ سبز اشتراک یعنی یک درخواست HTTPS **از سرور آزمایش** از آن کانفیگ عبور کرده است. کاربرانی که از شبکه‌های دیگری وصل می‌شوند ممکن است نتیجهٔ متفاوتی بگیرند.

<details>
<summary>پنل‌ها، پروتکل‌ها و قالب‌های پشتیبانی‌شده</summary>

- **پنل‌ها** شامل 3X-UI، Alireza X-UI، مرزبان، Rebecca، PasarGuard، مرزنشین، Remnawave، Hiddify Manager، S-UI، H-UI، VPN-UI و Generic REST هستند. نسخهٔ قدیمی vaxilu X-UI 0.3.x فقط برای اتصال‌های قبلی در دسترس است. نوع ورود و آمار قابل دریافت بسته به پنل فرق دارد. پوشش فعلی بر پایهٔ تست کنترل‌شده است. [جدول پنل‌ها](docs/fa/PANEL-COMPATIBILITY.md)
- **آزمایش اتصال** برای VLESS، VMess، Trojan، Shadowsocks، Hysteria2، TUIC v5، WireGuard، SOCKS5 و پراکسی HTTP/HTTPS در دسترس است. [جدول پروتکل‌ها و محدودیت ترنسپورت‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md)
- برای **ورودی اشتراک** می‌توانی URL، لینک تکی، base64، JSON سینگ‌باکس یا Xray، YAML کلش یا Mihomo و فایل WireGuard وارد کنی. IVM اشتراک را دوره‌ای تازه می‌کند و اگر تازه‌سازی ناموفق باشد فهرست قبلی را نگه می‌دارد.

</details>

## ربات تلگرام

1. در **@BotFather** ربات بساز و توکنش را بردار.
2. در داشبورد وارد **Telegram Bot** شو، توکن را وارد کن و **Verify bot** را بزن.
3. در گفت‌وگوی خصوصی با ربات **Start** را بزن و در داشبورد با **Yes, this is me — connect** اتصال را تأیید کن.

در **Notifications** زبان فارسی یا انگلیسی را تنظیم کن. خلاصهٔ روزانه و حالت شوخی فارسی اختیاری‌اند. در تلگرام با `/menu` منوی وضعیت باز می‌شود. برای اتصال دستی هم گزینهٔ **Enter the chat ID manually instead** در همان صفحه هست. [راهنمای تلگرام](docs/fa/TELEGRAM.md)

در **Alerts** می‌توانی رخدادها را ببینی، هشدار را موقتاً بی‌صدا کنی و برای بازه‌های نگهداری زمان تعیین کنی.

## نگه‌داری و رفع اشکال

منوی مدیریت را با `sudo ivm` باز کن.

| اگر می‌خواهی… | از اینجا شروع کن |
| --- | --- |
| وضعیت سرویس را ببینی یا آن را راه‌اندازی مجدد کنی | **Service** · برای گزارش تشخیص، `sudo ivm diagnose` را اجرا کن. |
| کد ورود را بازیابی کنی | `sudo ivm auth reset` |
| بکاپ بگیری یا آن را برگردانی | **Backup & Restore** · بکاپ شامل کلیدها و تنظیمات حساس است. [راهنمای بکاپ](docs/fa/BACKUP-RESTORE.md) |
| به‌روزرسانی، تعمیر یا بازگشت به نسخهٔ قبل را انجام بدهی | **Update** · نصاب پیش از به‌روزرسانی بکاپ می‌گیرد و آن را بررسی می‌کند. [راهنمای عملیات](docs/fa/OPERATIONS.md) |
| IVM را حذف کنی | **Uninstall** داده‌ها را به‌صورت پیش‌فرض نگه می‌دارد. حذف داده‌ها تأیید جداگانه می‌خواهد. |

تنظیمات شروع در `/etc/ivm/config.toml` و داده‌ها در `/var/lib/ivm` قرار دارند. اگر اتصال پنل به‌دلیل آدرس خصوصی رد شد، فقط محدوده‌ای را تأیید کن که در اختیار خودت است. اگر آزمایش اشتراک روی **Waiting** مانده، مقصد آزمایشی را در **Subscriptions** تأیید کن. [عیب‌یابی کامل](docs/fa/TROUBLESHOOTING.md)

## مستندات

| موضوع | راهنما |
| --- | --- |
| راه‌اندازی و ادارهٔ سرویس | [نصب](docs/fa/INSTALL.md) · [تنظیمات](docs/fa/CONFIGURATION.md) · [نمونهٔ تنظیمات](docs/fa/CONFIGURATION.md#نمونه-تنظیمات) · [عملیات](docs/fa/OPERATIONS.md) |
| سازگاری و آزمایش | [سیستم‌عامل](docs/fa/COMPATIBILITY.md) · [پنل‌ها](docs/fa/PANEL-COMPATIBILITY.md) · [پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md) · [نتایج آزمایش](docs/fa/ACCEPTANCE.md) |
| امنیت | [سیاست امنیت و گزارش خصوصی مشکلات](docs/fa/SECURITY.md) · [بررسی امنیتی](docs/fa/SECURITY-REVIEW.md) · [مدل تهدید](docs/fa/THREAT-MODEL.md) |
| توسعه و مشارکت | [معماری](docs/fa/ARCHITECTURE.md) · [نقشهٔ راه](docs/fa/ROADMAP.md) · [تغییرات نسخه‌ها](docs/fa/CHANGELOG.md) · [انتشار](docs/fa/RELEASE.md) · [مشارکت](docs/fa/CONTRIBUTING.md) · [اصول رفتاری](docs/fa/CODE_OF_CONDUCT.md) · [پشتیبانی](docs/fa/SUPPORT.md) |

<details>
<summary>تاریخچهٔ داده‌ها، منابع و حامی پروژه</summary>

- نمونه‌های خام ۷ روز، خلاصه‌های پنج‌دقیقه‌ای ۳۰ روز و خلاصه‌های ساعتی ۳۶۵ روز نگه‌داری می‌شوند. جاهای خالی در تاریخچه همان‌طور خالی نمایش داده می‌شوند.
- در اندازه‌گیری کوتاه نسخهٔ آزمایشی `v1.0.0-rc.1`، اوج مصرف حافظه با سه بررسی فعال و داشبورد باز حدود ۳۶ مگابایت بود. با ذخیرهٔ ۲٬۰۰۰ کانفیگ بدون آزمایش آن‌ها به حدود ۴۳ مگابایت رسید.
- بنر [INMAPP](https://t.me/inmapp) در داشبورد اختیاری است و دارایی تصویری آن همراه IVM نصب می‌شود. از **Settings** ← **Advanced** ← **Sponsorship** می‌توانی آن را مدیریت کنی. تماس برای حمایت [@aqabolbol](https://t.me/aqabolbol).

</details>

## مجوز و قدردانی

IVM از خانوادهٔ پروژه‌های INM است و تحت [AGPL-3.0](LICENSE) منتشر می‌شود. بسته‌های انتشار متن مجوز اجزای شخص ثالث را هم دارند.

این پروژه از [Tokio](https://tokio.rs)، [rustls](https://github.com/rustls/rustls)، [SQLite](https://sqlite.org) از طریق rusqlite، [boringtun](https://github.com/cloudflare/boringtun)، [smoltcp](https://github.com/smoltcp-rs/smoltcp)، [quinn](https://github.com/quinn-rs/quinn) و موتور آزمایش اتصال [shoes](https://github.com/cfal/shoes) استفاده می‌کند.

## تصاویر

تصاویر از اجرای IVM با داده‌های آزمایشی گرفته شده‌اند. برای دیدن اندازهٔ کامل، روی تصویر بزن.

<table>
<tr>
<td><a href="assets/screenshots/overview.png"><img src="assets/screenshots/overview.png" alt="صفحه نمای کلی: کاربران آنلاین، پردازنده، حافظه، تأخیر و اتلاف، نمودار ترافیک و سلامت سرویس‌ها"></a></td>
<td><a href="assets/screenshots/network.png"><img src="assets/screenshots/network.png" alt="صفحه شبکه: نمودار منابع، ترافیک و سلامت میزبان"></a></td>
</tr>
<tr>
<td><a href="assets/screenshots/panels.png"><img src="assets/screenshots/panels.png" alt="صفحه پنل‌ها: پنل 3X-UI متصل با کاربران کل، فعال، آنلاین، غیرفعال و منقضی"></a></td>
<td><a href="assets/screenshots/subscriptions.png"><img src="assets/screenshots/subscriptions.png" alt="صفحه اشتراک‌ها: کانفیگ‌ها با پروتکل، وضعیت و مقصد آزمایش"></a></td>
</tr>
<tr>
<td><a href="assets/screenshots/alerts.png"><img src="assets/screenshots/alerts.png" alt="صفحه هشدارها: رخدادها، تاریخچه ارسال و بازه‌های نگهداری"></a></td>
<td><a href="assets/screenshots/settings.png"><img src="assets/screenshots/settings.png" alt="صفحه تنظیمات: تلگرام، آستانه‌های هشدار، حامی و اطلاعات سیستم"></a></td>
</tr>
<tr>
<td><a href="assets/screenshots/terminal.png"><img src="assets/screenshots/terminal.png" alt="منوی ترمینال sudo ivm با سربرگ وضعیت زنده"></a></td>
<td><a href="assets/screenshots/installation.png"><img src="assets/screenshots/installation.png" alt="خروجی نصب‌کننده تک‌خطی: تشخیص سیستم، بررسی امضا و چک‌سام"></a></td>
</tr>
<tr>
<td><a href="assets/screenshots/login.png"><img src="assets/screenshots/login.png" alt="صفحه ورود با صفحه‌کلید کد ورود"></a></td>
<td align="center"><a href="assets/screenshots/mobile.png"><img src="assets/screenshots/mobile.png" alt="نمای کلی روی گوشی" width="45%"></a></td>
</tr>
<tr><td colspan="2" align="center"><a href="assets/screenshots/telegram.png"><img src="assets/screenshots/telegram.png" alt="منوی وضعیت ربات تلگرام IVM" width="300"></a></td></tr>
</table>

</div>
