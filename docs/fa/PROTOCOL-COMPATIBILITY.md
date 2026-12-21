<div dir="rtl">

# سازگاری پروتکل‌ها و ورودی اشتراک

[بازگشت به راهنمای فارسی](../../README_FA.md) · [متن انگلیسی](../PROTOCOL-COMPATIBILITY.md)

IVM وقتی یک کانفیگ را سالم اعلام می‌کند که درخواست HTTPS آزمایشی از تونل عبور کند و پاسخ معتبر بگیرد. خواندن فایل یا تکمیل handshake به‌تنهایی نتیجهٔ سالم ایجاد نمی‌کند. تست ناموفق به مسیر مستقیم تغییر نمی‌کند.

| پروتکل | ورودی | آزمایش کنترل‌شده | حالت‌های پشتیبانی‌نشده |
| --- | --- | --- | --- |
| VLESS | URI، sing-box، Xray، Clash | TCP+TLS. موتور REALITY و Vision را می‌پذیرد، ولی در این مجموعهٔ آزمون پوشش ندارند. | gRPC، XHTTP، H2، VLESS encryption |
| VMess | URI، sing-box، Xray، Clash | TCP و WebSocket | `alterId > 0` در حالت قدیمی |
| Trojan | URI، sing-box، Xray، Clash | TCP+TLS | gRPC |
| Shadowsocks | SIP002، URI قدیمی، sing-box، Xray، Clash | aes-256-gcm. حالت‌های 2022 خوانده می‌شوند. | افزونه‌ها |
| Hysteria2 | URI، sing-box، Clash | احراز هویت و TLS | obfuscation و port hopping |
| TUIC | URI، sing-box، Clash | v5 | v4 مبتنی بر توکن |
| WireGuard | URI، ‎.conf، sing-box، Xray، Clash | handshake، HTTPS در تونل و PSK | بایت‌های `reserved` در WARP |
| SOCKS5 | URI، sing-box، Xray، Clash | نام کاربری و رمز | SOCKS4/4a و SOCKS5 روی TLS |
| HTTP(S) proxy | URI، sing-box، Xray، Clash | HTTP CONNECT با احراز هویت | پراکسی HTTPS خوانده می‌شود، اما در آزمون کنترل‌شده پوشش ندارد |

آزمایش کنترل‌شده روی سرورهای مستقل یا پاسخ‌دهندهٔ WireGuard در محیط آزمون انجام شده است. سرورهای واقعی مشتریان در این مجموعه بررسی نشده‌اند. Hysteria v1، AnyTLS، NaiveProxy، ShadowTLS، Snell، OpenVPN و SSH فعلاً در فهرست ورودی‌های قابل آزمایش نیستند.

ورودی می‌تواند لینک اشتراک، متن، لینک‌های تکی یا فهرست ترکیبی، base64 استاندارد و URL-safe، JSON سینگ‌باکس یا Xray، YAML کلش یا Mihomo و فایل WireGuard باشد. محدودیت‌ها ۲ مِبی‌بایت برای فید، ۵۱۲ کیبی‌بایت برای متن و ۲٬۰۰۰ رکوردند. موارد تکراری ادغام می‌شوند و شکست تازه‌سازی، فهرست قبلی را پاک نمی‌کند.

مسیرهای شکست شامل رمز یا کلید نادرست، پورت بسته، مقصد در دسترس نبودن، گواهی نامعتبر، ترنسپورت پشتیبانی‌نشده، خطای موتور و پایان مهلت است. [شواهد آزمایش](ACCEPTANCE.md)

</div>
