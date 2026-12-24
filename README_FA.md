<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="100%" alt="IVM — پایشگر هوشمند VPN">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/">دموی زنده</a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img height="28" src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img height="28" src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img height="28" src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=for-the-badge&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Downloads"></a>
  <a href="LICENSE"><img height="28" src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml"><img height="28" src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C&amp;color=3A3D45" alt="CI"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/slogan-still.webp">
    <img src="assets/readme/slogan.webp" width="100%" alt="فقط پایش نکن؛ بفهم چه چیزی خراب شد.">
  </picture>
</p>

<h1 align="center" dir="rtl">بیشترین کارایی.<br>کمترین پیچیدگی.</h1>

<p align="center" dir="rtl">فقط پایش نکن؛ بفهم چه چیزی خراب شد.</p>

<p align="center" dir="rtl">پایش سرورهای لینوکس، مسیرهای شبکه، پنل‌های VPN و کانفیگ‌های اشتراک، روی سرور خودت. یک بستهٔ امضاشده، یک داشبورد، بدون حساب ابری.</p>

<p align="center"><a href="README.md">English</a> · <b>فارسی</b> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

<p align="center" dir="rtl"><a href="#install">نصب</a> · <a href="#capabilities">امکانات</a> · <a href="#benchmarks">اندازه‌گیری‌ها</a> · <a href="#documentation">مستندات</a></p>

<div dir="rtl">

<a id="install"></a>

## نصب سریع

این دستور را با SSH روی سروری اجرا کن که قرار است میزبان داشبورد باشد:

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

<div dir="rtl">

نصاب آخرین بستهٔ پایدار را می‌گیرد، امضا و چک‌سام آن را بررسی می‌کند و IVM را به‌صورت سرویس systemd راه می‌اندازد. در پاسخ به `Enable Web Panel?` گزینهٔ **Y** را بزن، آدرس **Panel URL** را باز کن و با **Login Code** وارد شو.

اوبونتو ۲۴٫۰۴ (آزموده‌شده)، ۲۲٫۰۴ یا دبیان ۱۲ و ۱۳ روی amd64، همراه با systemd و دسترسی root. [راهنمای نصب](docs/fa/INSTALL.md)

> **مهم:** راه‌اندازی سریع از هر آدرسی اتصال می‌پذیرد و ورود با کد لازم است. برای محدودکردن دسترسی به `sudo ivm` ← **Settings** ← **Advanced Web Settings** ← **IP Restrictions** برو. IVM هیچ‌وقت فایروال را تغییر نمی‌دهد.

<a id="benchmarks"></a>

## اندازه‌گیری‌شده، نه وعده

اندازه‌گیری هم‌زمان روی یک ماشین amd64 چهارهسته‌ای، ۶۰ ثانیه برای هر بار کاری، دو دور.

| | v1.0.6 | v1.0.7 |
| --- | --- | --- |
| حافظهٔ سرور مادر | <span dir="ltr">18.6 MB</span> | **<span dir="ltr">12.6–12.7 MB</span>** |
| حافظهٔ نود | <span dir="ltr">17.6–17.7 MB</span> | **<span dir="ltr">11.8–11.9 MB</span>** |
| حجم برنامه | <span dir="ltr">21.3 MB</span> | **<span dir="ltr">14.2 MB</span>** |
| پردازنده، ۱۰۶ مانیتور هر ۱۰ ثانیه | <span dir="ltr">0.17–0.18%</span> | **<span dir="ltr">0.42–0.43%</span>** |
| نتایج ازدست‌رفته در همان بار | <span dir="ltr">87–90%</span> | **<span dir="ltr">هیچ</span>** |

نسخهٔ 1.0.7 در بار سنگین پردازندهٔ بیشتری مصرف می‌کند، چون همهٔ بررسی‌ها را انجام می‌دهد؛ نسخه‌های قبلی بیشترشان را رها می‌کردند. درصد پردازنده سهم از یک هسته است. در اجرای ۹۰ دقیقه‌ای، حافظه روی ۱۳٫۸ مگابایت ثابت ماند؛ آزمایش ۷۲ ساعته انجام نشده است. [روش و همهٔ عددها](docs/V1.0.7-RESOURCES.md) (انگلیسی)

<a id="capabilities"></a>

## IVM چه چیزی را پایش می‌کند

<p align="center"><img src="assets/readme/overview.webp" width="100%" alt="نمای کلی: رخداد باز، ترافیک و سلامت سرویس‌ها"></p>

<p align="center" dir="rtl"><sub>همهٔ تصاویر از داشبورد واقعی و با دادهٔ نمونه گرفته شده‌اند.</sub></p>

**سرورها.** پردازنده، حافظه، دیسک، ترافیک، مدت روشن‌بودن و درگاه پیش‌فرض. مصرف لینک فقط وقتی نمایش داده می‌شود که سرعت آن معلوم باشد.

**شبکه.** بررسی Ping، TCP، UDP، DNS، HTTP و HTTPS همراه با تأخیر، افت بسته و تاریخچه. نه مانیتور آماده روی هر سرور فعال است.

**نودهای توزیع‌شده.** یک مقصد را از چند سرور بررسی کن. هر نود با یک دستور وصل می‌شود و خودش به سرور مادر متصل می‌شود؛ هیچ اتصالی به سمت نود باز نمی‌شود.

**پنل‌های VPN.** کاربران، ترافیک و سلامت نودها با دسترسی فقط‌خواندنی به پنل.

**اشتراک‌ها.** عبور یک درخواست HTTPS واقعی از هر کانفیگ، نه فقط بازبودن پورت.

**هشدارها و تلگرام.** یک رخداد برای هر علت مشترک، خلاصهٔ روزانه و منوی وضعیت فقط‌خواندنی. [راهنمای تلگرام](docs/fa/TELEGRAM.md)

دادهٔ ناموجود، ناموجود می‌ماند. IVM روی جای خالی خط نمی‌کشد و بررسی انجام‌نشده را سالم نشان نمی‌دهد.

<a id="early-warning"></a>

## پیش از خرابی

IVM هر مانیتور را با مقدارهای معمول خودش می‌سنجد و نشانهٔ زودهنگام را از قطعی تأییدشده جدا نگه می‌دارد.

| وضعیت | معنی |
| --- | --- |
| **Degraded** | کار می‌کند، اما با افت بسته یا با تأخیر یا نوسانی بیش از مقدار معمول خودش. |
| **Outage risk** | بررسی‌ها یک‌درمیان ناموفق و موفق می‌شوند. ممکن است قطع شود، اما قطع نیست. |
| **Failing** | تأییدشده: آخرین بررسی‌ها ناموفق بوده‌اند. رخداد شواهد، علت محتمل و گام بعدی را نشان می‌دهد. |

روش تعیین هر وضعیت: [پایش شبکه](docs/MONITORING.md) (انگلیسی).

<p align="center"><img src="assets/readme/network-detail.webp" width="100%" alt="تاریخچهٔ تأخیر یک مانیتور"></p>

- **MTU Discovery:** بزرگ‌ترین بسته‌ای را پیدا می‌کند که بدون تکه‌شدن به مقصد می‌رسد.
- **Route Analysis:** روترهای میان سرور و مقصد را همراه با افت بسته و زمان پاسخ نشان می‌دهد.
- **Route Changes:** هر ۳۰ دقیقه مسیر را بررسی می‌کند و تاریخچهٔ کوتاهی از تغییر آن نگه می‌دارد.

<a id="compatibility"></a>

## پنل‌ها، اشتراک‌ها و روترها

**پنل‌ها:** 3X-UI، Alireza X-UI، Marzban، Rebecca، PasarGuard، Marzneshin، Remnawave، Hiddify Manager، S-UI، H-UI، VPN-UI و یک آداپتور عمومی REST. آزمایش‌ها تا امروز روی سرورهای کنترل‌شده انجام شده‌اند؛ [جدول سازگاری](docs/fa/PANEL-COMPATIBILITY.md) را ببین.

<p align="center"><img src="assets/readme/panels.webp" width="100%" alt="پنل‌های VPN متصل"></p>

**اشتراک‌ها:** VLESS، VMess، Trojan، Shadowsocks، Hysteria2، TUIC v5، WireGuard، SOCKS5 و پراکسی HTTP/HTTPS، با آزمایش از سرور خودت. [جدول پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md)

**MikroTik RouterOS نسخهٔ ۶ و ۷ (آزمایشی):** منابع، رابط‌ها، ترافیک و نشست‌های VPN، فقط‌خواندنی و از راه API رمزگذاری‌شده. تنها با روتر شبیه‌سازی‌شده آزموده شده، نه هنوز با روتر واقعی. [راه‌اندازی](docs/MIKROTIK.md)

<a id="operations"></a>

## به‌روزرسانی و عیب‌یابی

به‌روزرسانی ابتدا یک پشتیبان می‌سازد و بررسی می‌کند، تنظیمات و تاریخچه را نگه می‌دارد و اگر نسخهٔ تازه بالا نیاید به نسخهٔ قبلی برمی‌گردد.

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<div dir="rtl">

<details>
<summary><b>راه‌حل‌های سریع</b></summary>

| آنچه می‌بینی | چه کنی |
| --- | --- |
| داشبورد باز نمی‌شود | آدرس کامل را از `sudo ivm web url` بگیر، سپس فایروال و محدودیت IP را بررسی کن |
| کد ورود گم شده | `sudo ivm auth reset` |
| مشکل گواهی یا HTTPS | `sudo ivm tls check` |
| نود آفلاین می‌ماند | `sudo ivm node status` روی همان نود |
| هر چیز دیگر | `sudo ivm diagnose` |

</details>

[عیب‌یابی](docs/fa/TROUBLESHOOTING.md) · [عملیات](docs/fa/OPERATIONS.md) · [پشتیبان‌گیری و بازیابی](docs/fa/BACKUP-RESTORE.md)

<a id="security"></a>

## امنیت و حریم خصوصی

- داده‌ها در پایگاه دادهٔ سرور خودت می‌مانند. IVM هیچ تله‌متری ندارد.
- اطلاعات ورود ذخیره‌شده رمزگذاری می‌شوند و سرویس با کاربر کم‌دسترسی اجرا می‌شود.
- پنل‌ها و روترها فقط خوانده می‌شوند و هرگز تغییر نمی‌کنند.
- نسخه‌ها امضا می‌شوند و نصاب بستهٔ تأییدنشده را نمی‌پذیرد. اثر انگشت کلید انتشار (SHA-256 کلید عمومی DER):<br><code>324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da</code>
- مانیتورهای آماده هر دقیقه با Google، Cloudflare، GitHub و سرویس‌های DNS عمومی تماس می‌گیرند. هر زمان خواستی متوقف یا حذفشان کن.

گزارش خصوصی آسیب‌پذیری: [سیاست امنیتی](docs/fa/SECURITY.md).

<a id="documentation"></a>

## مستندات

[نصب](docs/fa/INSTALL.md) · [پیکربندی](docs/fa/CONFIGURATION.md) · [پایش شبکه](docs/MONITORING.md) (انگلیسی) · [معماری](docs/fa/ARCHITECTURE.md) · [سازگاری لینوکس](docs/fa/COMPATIBILITY.md) · [تغییرات](docs/fa/CHANGELOG.md) · [نقشهٔ راه](docs/fa/ROADMAP.md) · [مشارکت](docs/fa/CONTRIBUTING.md) · [پشتیبانی](docs/fa/SUPPORT.md)

</div>

<p align="center">
  <a href="https://t.me/INMLABS"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/inmlabs-still.webp">
    <img src="assets/readme/inmlabs.webp" width="100%" alt="INM LABS × IVM">
  </picture></a>
</p>

<div dir="rtl">

**[INM LABS](https://t.me/INMLABS)** خانهٔ IVM است: نسخه‌ها و اطلاعیه‌ها در کانال تلگرام آن منتشر می‌شوند.

**[INMAPP](https://t.me/inmapp)** مسیرهای BGP، اطلاعات ASN و پایش شبکه را به تلگرام می‌آورد.

تماس برای حمایت مالی: [@aqabolbol](https://t.me/aqabolbol)

<a id="license"></a>

## مجوز

[فقط GNU Affero General Public License نسخهٔ 3.0](LICENSE). اعلان‌های نرم‌افزارهای شخص ثالث همراه بسته‌هاست.

</div>
