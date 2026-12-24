<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="800" alt="IVM، پایشگر هوشمند VPN: داشبورد روی دسکتاپ و موبایل">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>دموی زنده</b></a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=CI&amp;labelColor=24262C" alt="CI on main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>فارسی</b> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

<div dir="rtl">

برنامهٔ IVM ابزاری سبک و متن‌باز برای مانیتورینگ سرورهای لینوکس، کیفیت شبکه، پنل‌های VPN، نودها و کانفیگ‌های اشتراک است که روی سرور خودتان نصب می‌شود.

با آن می‌بینید چه چیزی کند شده، چه چیزی قطع است و مشکل از کجا شروع می‌شود. همه‌چیز روی سرور خودتان می‌ماند و به حساب ابری نیازی نیست.

<a id="install"></a>

## 🚀 شروع سریع

این دستور را از طریق SSH روی سروری اجرا کنید که داشبورد روی آن نصب می‌شود:

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

<div dir="rtl">

در پاسخ به <span dir="ltr"><b>Enable Web Panel?</b></span> کلید **Y** را بزنید. سپس آدرس **Panel URL** را باز کنید و با **Login Code** وارد شوید. این کد فقط یک بار نمایش داده می‌شود.

**پیش‌نیازها:** سیستم‌عامل Ubuntu نسخهٔ 22.04 یا 24.04، یا Debian نسخهٔ 12 یا 13، با معماری amd64، سرویس systemd و دسترسی root.

> **دسترسی:** در راه‌اندازی سریع، داشبورد از هر آدرسی باز می‌شود و کد ورود از آن محافظت می‌کند. برای محدودکردن دسترسی به آدرس‌های خودتان، دستور `sudo ivm` را اجرا کنید و به این بخش بروید: <span dir="ltr"><b>Settings → Advanced Web Settings → IP Restrictions</b></span>. برنامه هیچ‌وقت تنظیمات فایروال را تغییر نمی‌دهد.
>
> اگر دامنه نداشته باشید، IVM از گواهی HTTPS خودش استفاده می‌کند و مرورگر هشدار نشان می‌دهد.

برای به‌روزرسانی، دستور زیر را اجرا کنید. ابتدا نسخهٔ پشتیبان گرفته می‌شود و اگر نسخهٔ جدید اجرا نشود، نسخهٔ قبلی برمی‌گردد. همهٔ گزینه‌ها در [راهنمای نصب](docs/fa/INSTALL.md) آمده است.

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<div dir="rtl">

<a id="features"></a>

## ✨ امکانات

**سرورها و نودها**

- مصرف CPU، رم، دیسک و ترافیک و مدت روشن‌بودن هر سرور، همراه با تاریخچه.
- افزودن سرورهای دیگر به‌عنوان نود با یک دستور، برای تست یک مقصد از چند نقطه.
- بررسی گیت‌وی، و نمایش پرشدن ظرفیت لینک وقتی سرعت آن مشخص باشد.

**شبکه**

- مانیتورهای Ping، TCP، UDP، DNS، HTTP و HTTPS با نمایش تأخیر و پکت‌لاس.
- هشدار زودهنگام افت کیفیت و احتمال قطعی، جدا از قطعی تأییدشده.
- تشخیص MTU، تحلیل مسیر و تاریخچهٔ تغییر مسیر.

**سرویس‌های VPN**

- وضعیت کاربران، ترافیک و نودهای پنل، فقط با دسترسی خواندن.
- بررسی سلامت اشتراک‌ها با ارسال یک درخواست واقعی از داخل هر کانفیگ.

**هشدارها و داشبورد**

- اعلان در تلگرام، گزارش روزانه و منوی ربات برای دیدن وضعیت.
- داشبورد سازگار با موبایل و دسکتاپ، با تم تیره و روشن.

## سازگاری

- **پنل‌ها:** <span dir="ltr">3X-UI, Alireza X-UI, Marzban, Marzneshin, PasarGuard, Rebecca, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI</span> و آداپتور عمومی REST. [جزئیات و وضعیت تست](docs/fa/PANEL-COMPATIBILITY.md)
- **پروتکل‌ها:** <span dir="ltr">VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5, HTTP(S) proxy</span>. [حالت‌های پشتیبانی‌شده](docs/fa/PROTOCOL-COMPATIBILITY.md)
- **روتر (آزمایشی، Experimental):** میکروتیک با RouterOS نسخهٔ 6 و 7، فقط خواندنی. این بخش فعلاً فقط با روتر شبیه‌سازی‌شده تست شده است، نه با دستگاه واقعی. [راه‌اندازی](docs/MIKROTIK.md)

## پیش‌نمایش

[دموی زنده](https://abolfazlmollazadeh.github.io/ivm/) همان داشبورد کامل نسخهٔ 1.0.7 با داده‌های نمونه است و نیازی به نصب ندارد. تصاویر بیشتر در [گالری تصاویر](docs/SCREENSHOTS.md) هست.

<p align="center"><img src="assets/readme/network-detail.webp" width="720" alt="تاریخچهٔ تأخیر یک مانیتور با دادهٔ نمونه"></p>

## مصرف منابع

در تست آزمایشگاهی ما، روی سیستمی با ۴ هستهٔ amd64 و بار سبک، مصرف رم در سرور اصلی حدود ۱۳ مگابایت و در نود حدود ۱۲ مگابایت بود. هنگام ورود به داشبورد، این عدد برای لحظه‌ای به حدود ۳۱ مگابایت می‌رسد. حجم برنامه ۱۴٫۲ مگابایت است. نتیجه روی سرور شما ممکن است فرق کند. [روش تست، همهٔ نتایج و محدودیت‌ها](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 مستندات

- [نصب و به‌روزرسانی](docs/fa/INSTALL.md)
- [تنظیمات](docs/fa/CONFIGURATION.md)
- [مانیتورینگ شبکه](docs/MONITORING.md) (انگلیسی)
- [پنل‌های VPN](docs/fa/PANEL-COMPATIBILITY.md)
- [نودها و مدیریت سرویس](docs/fa/OPERATIONS.md)
- [تلگرام](docs/fa/TELEGRAM.md)
- [مصرف منابع](docs/V1.0.7-RESOURCES.md) (انگلیسی)
- [عیب‌یابی](docs/fa/TROUBLESHOOTING.md)
- [تغییرات نسخه‌ها](docs/fa/CHANGELOG.md)

<a id="security"></a>

## 🔒 امنیت

- داده‌ها روی سرور خودتان می‌ماند و IVM هیچ اطلاعاتی برای سازنده نمی‌فرستد.
- اطلاعات ورودِ ذخیره‌شده رمزنگاری می‌شود و سرویس بدون دسترسی root اجرا می‌شود.
- برنامه فقط اطلاعات پنل‌ها و روترها را می‌خواند و چیزی را در آن‌ها تغییر نمی‌دهد.
- مانیتورهای پیش‌فرض هر دقیقه به Google، Cloudflare، GitHub و چند DNS عمومی وصل می‌شوند. می‌توانید آن‌ها را متوقف یا حذف کنید.
- همهٔ نسخه‌ها امضا شده‌اند و اگر بررسی امضا ناموفق باشد، نصب انجام نمی‌شود.

اثر انگشت کلید انتشار (SHA-256 کلید عمومی با فرمت DER):

</div>

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

<div dir="rtl">

آسیب‌پذیری‌های امنیتی را به‌صورت خصوصی و طبق [سیاست امنیتی](docs/fa/SECURITY.md) گزارش دهید.

<a id="community"></a>

## 🤝 جامعهٔ کاربران و مجوز

- کانال [INM LABS](https://t.me/INMLABS): اخبار و نسخه‌های جدید
- ربات [INMAPP](https://t.me/inmapp): ابزارهای BGP، ASN و شبکه در تلگرام
- راهنمایی و همکاری: [پشتیبانی](docs/fa/SUPPORT.md) و [مشارکت در پروژه](docs/fa/CONTRIBUTING.md)
- حمایت مالی: <a href="https://t.me/aqabolbol"><span dir="ltr">@aqabolbol</span></a>

برنامهٔ IVM نرم‌افزاری آزاد با مجوز [AGPL-3.0](LICENSE) است.

</div>

<p align="center"><a href="https://t.me/INMLABS"><img src="assets/readme/inmlabs.webp" width="220" alt="INM LABS"></a></p>
