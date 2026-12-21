<div dir="rtl">

<p align="center">
  <img src="assets/banner-fa.png" alt="IVM، پایشگر سرور، شبکه، پنل VPN و اشتراک‌ها" width="100%">
</p>

<h1 align="center">IVM — پایشگر هوشمند VPN</h1>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?label=release&color=D4AF37" alt="آخرین نسخه"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="مجوز"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="سکوها">
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/INM%20LABS-Telegram-1689ce?logo=telegram&amp;logoColor=white" alt="INM LABS on Telegram"></a>
</p>

**IVM** روی سرور لینوکسی خودت اجرا می‌شود. از یک داشبورد می‌بینی سرور چقدر منابع مصرف می‌کند، کدام مقصد شبکه پاسخ نمی‌دهد، پنل VPN در چه وضعی است و کدام کانفیگ اشتراک واقعاً وصل می‌شود. گزارش قطعی و وصل‌شدن دوباره را هم می‌توانی در تلگرام بگیری.

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#نصب-سریع">نصب سریع</a> ·
  <a href="#شروع-سریع">شروع سریع</a> ·
  <a href="#tour">تصاویر</a> ·
  <a href="#مستندات">مستندات</a> ·
  <a href="https://t.me/INMLABS">تلگرام INM LABS</a>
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

<details>
<summary>تصاویر نصب، منوی ترمینال و ورود</summary>

<p align="center"><a href="assets/screenshots/installation.png"><img src="assets/screenshots/installation.png" alt="Installer" width="100%"></a></p>

<p align="center"><a href="assets/screenshots/terminal.png"><img src="assets/screenshots/terminal.png" alt="IVM menu" width="100%"></a></p>

<p align="center"><a href="assets/screenshots/login.png"><img src="assets/screenshots/login.png" alt="Sign in" width="100%"></a></p>

</details>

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

<a id="tour"></a>

## راهنمای تصویری داشبورد

تصاویر با داده‌های آزمایشی گرفته شده‌اند. برای دیدن جزئیات روی عکس بزنید.

### نمای کلی در اولین اجرا

از وضعیت سرور مادر شروع کنید. برای محاسبهٔ نرخ ترافیک دو نمونه لازم است. از **Overview source** یک پنل را انتخاب کنید یا با **All panels** به نمای تجمیعی برگردید.

<p align="center"><a href="assets/guide/home.png"><img src="assets/guide/home.png" alt="نمای کلی در اولین اجرا" width="100%"></a></p>

### شبکه و مقایسهٔ دو مسیر

در **Network → Add monitor** از قسمت **Check from** مبدأ را انتخاب کنید. برای مقایسه، یک نشانی HTTPS را یک بار از سرور مادر و بار دیگر از نود ایران بررسی کنید. نام‌ها را متفاوت و فاصلهٔ بررسی‌ها را یکسان بگذارید. سپس تأخیر و خطاها را در یک بازهٔ زمانی مقایسه کنید.

<p align="center"><a href="assets/guide/network.png"><img src="assets/guide/network.png" alt="شبکه و مقایسهٔ دو مسیر" width="100%"></a></p>

### نودها و بررسی قطع ارتباط

۱. در **Nodes → Connect node** نام نود را بنویسید. IP خروجی مورد انتظار نود (IPv4 یا IPv6) را هم وارد کنید.

۲. **Create join command** و سپس **Copy** را بزنید. دستور کامل را با کاربر root روی نود اجرا کنید و آن را خصوصی نگه دارید. تا پیش از اتصال می‌توانید در همان تب از **Waiting to join** دوباره دستور را ببینید.

۳. منتظر اولین گزارش بمانید. بخش **Connection log** زمان آخرین گزارش، آستانهٔ آفلاین شدن و فاصله‌های بین نمونه‌های ثبت‌شده را نشان می‌دهد. از نرسیدن گزارش به‌تنهایی نمی‌شود علت قطعی را تشخیص داد.

<p align="center"><a href="assets/guide/nodes.png"><img src="assets/guide/nodes.png" alt="نودها و بررسی قطع ارتباط" width="100%"></a></p>

روی خود نود، زمان خطاهای سرویس را با بازهٔ قطع گزارش مقایسه کنید.

~~~bash
sudo ivm node status
sudo journalctl -u ivm -n 50 --no-pager
~~~

### جزئیات مانیتور و تفسیر نتیجه

**Waiting** یعنی هنوز نتیجه‌ای نرسیده است. مبدأ و آخرین گزارش نود را بررسی کنید. اگر نمودار خالی است، بازه را بزرگ‌تر کنید. نبود داده به معنی موفقیت تست نیست. خطاهای ثبت‌شده را در **Event history** ببینید.

<p align="center"><a href="assets/guide/waiting.png"><img src="assets/guide/waiting.png" alt="جزئیات مانیتور و تفسیر نتیجه" width="100%"></a></p>

### اتصال پنل‌ها

برای **Remnawave** آدرس اصلی را بدون `/auth/login` وارد کنید. فقط توکن API با دسترسی خواندن آمار و نودها پذیرفته می‌شود. اتصال قبلی با رمز را به توکن تغییر دهید. برای **PasarGuard** بخش `/dashboard/#/` را حذف کنید. برای **3X-UI** مسیر تنظیم‌شدهٔ پنل را فقط یک بار وارد کنید. پس از اتصال، تعداد نودهای شناسایی‌شده را بررسی کنید.

<p align="center"><a href="assets/screenshots/panels.png"><img src="assets/screenshots/panels.png" alt="اتصال پنل‌ها" width="100%"></a></p>

### منابع سرور

زمان جهش تأخیر را با مصرف پردازنده، حافظه، سواپ و دیسک تطبیق دهید. در هر دو نمودار یک بازهٔ یکسان انتخاب کنید.

<p align="center"><a href="assets/guide/server.png"><img src="assets/guide/server.png" alt="منابع سرور" width="100%"></a></p>

### اشتراک‌ها و وضعیت کانفیگ‌ها

لینک خصوصی اشتراک را اضافه کنید. یک کانفیگ را باز کنید و آخرین نتیجه را با سابقهٔ آن مقایسه کنید. لینک اشتراک و مشخصات اتصال را در گزارش عمومی قرار ندهید.

<p align="center"><a href="assets/screenshots/subscriptions.png"><img src="assets/screenshots/subscriptions.png" alt="اشتراک‌ها و وضعیت کانفیگ‌ها" width="100%"></a></p>

## ربات تلگرام

1. در **@BotFather** ربات بساز و توکنش را بردار.
2. در داشبورد وارد **Telegram Bot** شو، توکن را وارد کن و **Verify bot** را بزن.
3. در گفت‌وگوی خصوصی با ربات **Start** را بزن و در داشبورد با **Yes, this is me — connect** اتصال را تأیید کن.

در **Notifications** زبان فارسی یا انگلیسی را تنظیم کن. خلاصهٔ روزانه و حالت شوخی فارسی اختیاری‌اند. در تلگرام با `/menu` منوی وضعیت باز می‌شود. برای اتصال دستی هم گزینهٔ **Enter the chat ID manually instead** در همان صفحه هست. [راهنمای تلگرام](docs/fa/TELEGRAM.md)

در **Alerts** می‌توانی رخدادها را ببینی، هشدار را موقتاً بی‌صدا کنی و برای بازه‌های نگهداری زمان تعیین کنی.

<p align="center"><a href="assets/guide/bot.png"><img src="assets/guide/bot.png" alt="اتصال ربات تلگرام" width="100%"></a></p>

### هشدارها و پیگیری رخداد

منبع درگیر و زمان شروع را بررسی کنید. با تأیید هشدار مشخص کنید که پیگیری آغاز شده است. برای تعمیرات برنامه‌ریزی‌شده، بازهٔ نگه‌داری تعریف کنید.

<p align="center"><a href="assets/screenshots/alerts.png"><img src="assets/screenshots/alerts.png" alt="هشدارها و پیگیری رخداد" width="100%"></a></p>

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

### تنظیمات و به‌روزرسانی

پیش از ارتقا نسخهٔ پشتیبان بگیرید. برای نصب آخرین نسخهٔ پایدار از گزینهٔ **Update** در `sudo ivm` یا دستور زیر روی سرور استفاده کنید.

~~~bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
~~~

<p align="center"><a href="assets/guide/settings.png"><img src="assets/guide/settings.png" alt="تنظیمات و به‌روزرسانی" width="100%"></a></p>

## مستندات

| موضوع | راهنما |
| --- | --- |
| راه‌اندازی و ادارهٔ سرویس | [نصب](docs/fa/INSTALL.md) · [تنظیمات](docs/fa/CONFIGURATION.md) · [نمونهٔ تنظیمات](docs/fa/CONFIGURATION.md#نمونه-تنظیمات) · [عملیات](docs/fa/OPERATIONS.md) |
| سازگاری و آزمایش | [سیستم‌عامل](docs/fa/COMPATIBILITY.md) · [پنل‌ها](docs/fa/PANEL-COMPATIBILITY.md) · [پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md) · [نتایج آزمایش](docs/fa/ACCEPTANCE.md) |
| امنیت | [سیاست امنیت و گزارش خصوصی مشکلات](docs/fa/SECURITY.md) · [بررسی امنیتی](docs/fa/SECURITY-REVIEW.md) · [مدل تهدید](docs/fa/THREAT-MODEL.md) |
| توسعه و مشارکت | [معماری](docs/fa/ARCHITECTURE.md) · [نقشهٔ راه](docs/fa/ROADMAP.md) · [تغییرات نسخه‌ها](docs/fa/CHANGELOG.md) · [انتشار](docs/fa/RELEASE.md) · [مشارکت](docs/fa/CONTRIBUTING.md) · [اصول رفتاری](docs/fa/CODE_OF_CONDUCT.md) · [پشتیبانی](docs/fa/SUPPORT.md) |

<details>
<summary>تاریخچهٔ داده‌ها و منابع</summary>

- نمونه‌های خام ۷ روز، خلاصه‌های پنج‌دقیقه‌ای ۳۰ روز و خلاصه‌های ساعتی ۳۶۵ روز نگه‌داری می‌شوند. جاهای خالی در تاریخچه همان‌طور خالی نمایش داده می‌شوند.
- در اندازه‌گیری کوتاه نسخهٔ آزمایشی `v1.0.0-rc.1`، اوج مصرف حافظه با سه بررسی فعال و داشبورد باز حدود ۳۶ مگابایت بود. با ذخیرهٔ ۲٬۰۰۰ کانفیگ بدون آزمایش آن‌ها به حدود ۴۳ مگابایت رسید.

</details>

## مجوز و قدردانی

IVM از خانوادهٔ پروژه‌های INM است و تحت [AGPL-3.0](LICENSE) منتشر می‌شود. بسته‌های انتشار متن مجوز اجزای شخص ثالث را هم دارند.

این پروژه از [Tokio](https://tokio.rs)، [rustls](https://github.com/rustls/rustls)، [SQLite](https://sqlite.org) از طریق rusqlite، [boringtun](https://github.com/cloudflare/boringtun)، [smoltcp](https://github.com/smoltcp-rs/smoltcp)، [quinn](https://github.com/quinn-rs/quinn) و موتور آزمایش اتصال [shoes](https://github.com/cfal/shoes) استفاده می‌کند.

---

**پیگیری اخبار IVM** · [کانال تلگرام INM LABS](https://t.me/INMLABS) · [تاریخچهٔ تغییرات](docs/fa/CHANGELOG.md)

</div>
