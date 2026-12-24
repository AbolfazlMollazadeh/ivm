<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="720" alt="IVM، پایشگر هوشمند VPN: داشبورد روی دسکتاپ و سپس روی موبایل">
  </picture></a>
</p>

<p align="center" dir="rtl"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>▶ دموی زنده</b></a><br><sub>با دادهٔ شبیه‌سازی‌شده، بدون نصب</sub></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C" alt="Build status of main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>فارسی</b> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

<div dir="rtl">

برنامهٔ IVM ابزاری سبک و متن‌باز برای مانیتورینگ سرورهای لینوکس، شبکه، پنل‌های VPN و کانفیگ‌های اشتراک است که روی سرور خودتان نصب می‌شود.

<a id="install"></a>

## 🚀 شروع سریع

### نصب

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

<div dir="rtl">

1. دستور نصب را روی سرور اجرا کنید.
2. در پاسخ به <span dir="ltr"><b>Enable Web Panel?</b></span> کلید **Y** را بزنید.
3. آدرس **Panel URL** را باز کنید و **Login Code** را وارد کنید.

### به‌روزرسانی

</div>

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<div dir="rtl">

### بازکردن منوی مدیریت

</div>

```bash
sudo ivm
```

<div dir="rtl">

**سیستم‌عامل‌های پشتیبانی‌شده:** <span dir="ltr">Ubuntu 22.04 / 24.04</span> و <span dir="ltr">Debian 12 / 13</span> با معماری amd64.

> **امنیت:** پنل از هر آدرسی باز می‌شود و کد ورود از آن محافظت می‌کند. می‌توانید [دسترسی را به IPهای خودتان محدود کنید](docs/fa/INSTALL.md#اولین-ورود-به-داشبورد). اگر گواهی عمومی نداشته باشید، مرورگر هشدار نشان می‌دهد.

<a id="features"></a>

## ✨ امکانات

| امکان | توضیح |
| ---: | ---: |
| 🖥️ **مانیتورینگ سرور** | پردازنده، رم، دیسک، ترافیک و آپ‌تایم، همراه با تاریخچه. |
| 🌐 **مانیتورینگ شبکه** | بررسی با <span dir="ltr">ICMP, TCP, UDP, DNS, HTTP, HTTPS</span>. |
| 📡 **نودهای توزیع‌شده** | بررسی یک مقصد از چند نقطهٔ مختلف. |
| 📉 **تشخیص افت کیفیت** | تشخیص تأخیر، جیتر و پکت‌لاس غیرعادی. |
| ⚠️ **تشخیص خطر قطعی** | نمایش نشانه‌های اولیهٔ مشکل احتمالی در اتصال. |
| 🛠️ **عیب‌یابی شبکه** | تشخیص MTU، تحلیل مسیر و تشخیص تغییر مسیر. |
| 🔌 **مانیتورینگ گیت‌وی** | تشخیص مشکل گیت‌وی پیش‌فرض. |
| 📊 **ظرفیت شبکه** | مصرف پهنای باند و پرشدن لینک، وقتی سرعت لینک مشخص باشد. |
| 🛡️ **پنل‌های VPN** | کاربران، ترافیک و سلامت پنل، فقط خواندنی. |
| 🔗 **اشتراک‌ها** | تست هر کانفیگ VPN با یک درخواست واقعی. |
| 📶 **میکروتیک** | مانیتورینگ آزمایشی و فقط‌خواندنی RouterOS نسخهٔ 6 و 7. |
| 🔔 **هشدار هوشمند** | اطلاع‌رسانی هنگام شروع مشکل و پس از رفع آن. |
| ✈️ **ربات تلگرام** | اعلان‌ها، گزارش روزانه و وضعیت فعلی. |
| 🎨 **داشبورد وب** | نمودار زنده روی دسکتاپ و موبایل، با تم تیره و روشن. |
| 💾 **پشتیبان‌گیری و بازیابی** | تهیهٔ نسخهٔ پشتیبان، بازیابی و برگشت از به‌روزرسانی. |

## 🧩 سازگاری

### پنل‌های VPN

| گروه | پنل‌ها |
| ---: | ---: |
| **X-UI** | <span dir="ltr">3X-UI, Alireza X-UI</span> |
| **خانوادهٔ مرزبان** | <span dir="ltr">Marzban, Marzneshin, PasarGuard, Rebecca</span> |
| **پنل‌های دیگر** | <span dir="ltr">Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI</span> |
| **سفارشی** | آداپتور عمومی REST |

### پروتکل‌های VPN

| نوع | پروتکل‌ها |
| ---: | ---: |
| **پروکسی رمزنگاری‌شده** | <span dir="ltr">VLESS, VMess, Trojan, Shadowsocks</span> |
| **QUIC** | <span dir="ltr">Hysteria2, TUIC v5</span> |
| **تونل** | <span dir="ltr">WireGuard</span> |
| **پروکسی معمولی** | <span dir="ltr">SOCKS5, HTTP(S)</span> |

### میکروتیک RouterOS (آزمایشی)

نسخه‌های 6 و 7 سیستم‌عامل RouterOS، فقط خواندنی. این بخش با روتر شبیه‌سازی‌شده تست شده است، نه با دستگاه واقعی.

جزئیات: [پنل‌ها](docs/fa/PANEL-COMPATIBILITY.md) · [پروتکل‌ها](docs/fa/PROTOCOL-COMPATIBILITY.md) · [میکروتیک](docs/MIKROTIK.md)

## 📊 مصرف منابع

| معیار | نتیجه در نسخهٔ 1.0.7 |
| ---: | ---: |
| رم سرور اصلی | **حدود ۱۳ مگابایت** |
| رم نود | **حدود ۱۲ مگابایت** |
| حجم برنامه | **۱۴٫۲ مگابایت** |
| پردازنده زیر بار سنگین | **۰٫۴۲ تا ۰٫۴۳ درصد یک هسته** |
| نتایج ازدست‌رفته زیر بار سنگین | **صفر** |

تست آزمایشگاهی روی سیستمی با ۴ هستهٔ amd64. مصرف رم مربوط به بار سبک است و بار سنگین یعنی ۱۰۶ مانیتور، هر ۱۰ ثانیه. نتیجه روی سرور شما ممکن است فرق کند. [گزارش کامل](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 مستندات

| موضوع | راهنماها |
| ---: | ---: |
| **راه‌اندازی** | [نصب و به‌روزرسانی](docs/fa/INSTALL.md) · [تنظیمات](docs/fa/CONFIGURATION.md) |
| **مانیتورینگ** | [مانیتورینگ شبکه](docs/MONITORING.md) · [پنل‌های VPN](docs/fa/PANEL-COMPATIBILITY.md) · [نودها](docs/fa/OPERATIONS.md#نودهای-سرور) · [تلگرام](docs/fa/TELEGRAM.md) |
| **نگه‌داری** | [پشتیبان‌گیری و بازیابی](docs/fa/BACKUP-RESTORE.md) · [عیب‌یابی](docs/fa/TROUBLESHOOTING.md) |
| **مرجع** | [مصرف منابع](docs/V1.0.7-RESOURCES.md) · [تصاویر](docs/SCREENSHOTS.md) · [تغییرات نسخه‌ها](docs/fa/CHANGELOG.md) |

راهنماهای شبکه، میکروتیک، مصرف منابع و تصاویر فعلاً انگلیسی‌اند.

<a id="security"></a>

## 🔒 امنیت

- روی سرور خودتان اجرا می‌شود و تله‌متری ندارد.
- اطلاعات ورودِ ذخیره‌شده رمزنگاری می‌شود.
- اطلاعات پنل‌ها و روترها فقط خوانده می‌شود و چیزی در آن‌ها تغییر نمی‌کند.
- نسخه‌ها امضا شده‌اند و نصب‌کننده امضا را بررسی می‌کند.
- مانیتورهای پیش‌فرض هر دقیقه به Google، Cloudflare، GitHub و چند DNS عمومی وصل می‌شوند. می‌توانید آن‌ها را متوقف یا حذف کنید.

اثر انگشت کلید انتشار (SHA-256 کلید عمومی با فرمت DER):

</div>

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

<div dir="rtl">

گزارش خصوصی آسیب‌پذیری: [سیاست امنیتی](docs/fa/SECURITY.md).

</div>

<div dir="rtl">

## 🤝 جامعهٔ کاربران و مجوز

</div>

<p align="center" dir="rtl">
  <a href="https://t.me/INMLABS"><b>INM LABS</b></a> · <a href="https://t.me/inmapp"><b>INMAPP</b></a> · <a href="docs/fa/SUPPORT.md">پشتیبانی</a> · <a href="docs/fa/CONTRIBUTING.md">مشارکت در پروژه</a> · <a href="https://t.me/aqabolbol">حمایت مالی</a> · <a href="LICENSE">مجوز AGPL-3.0</a>
</p>
