<div dir="rtl">

# راهنمای مشارکت

[بازگشت به راهنمای فارسی](../../README_FA.md) · [متن انگلیسی](../../CONTRIBUTING.md)

برای توسعه از Rust 1.89 یا جدیدتر و edition 2024 استفاده کن. کد `unsafe` در پروژه مجاز نیست. پیش از ساخت Pull Request این بررسی‌ها را اجرا کن.

</div>

~~~bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --features test-hooks
cargo deny check
~~~

<div dir="rtl">

- برای آزمون سازگاری پروتکل، `cargo install shoes --version 0.3.2 --locked` را اجرا و مسیر موتور را در `IVM_SHOES` بگذار.
- آزمون مرورگر از `tests/browser/run.sh` با Node، Playwright و Chrome اجرا می‌شود.
- برای مبدل پنل نسخهٔ کد یا مستند upstream را مشخص کن، عملیات مجاز را در فهرست مبدل بیاور و فیلدهای غایب را با `None` ثبت کن. آزمون را با پاسخ ساختگی هم‌قالب API بنویس.
- هیچ رمز، توکن، لینک اشتراک یا دادهٔ واقعی کاربر را commit نکن. برای هر ادعای تأیید، آزمون دقیق را در [دفتر شواهد](../../ACCEPTANCE.md) ثبت کن.
- کد، کامنت، پیام کامیت و رابط وب انگلیسی‌اند. منوی ترمینال و ربات انگلیسی و فارسی دارند.
- با مشارکت، کدت را با مجوز [AGPL-3.0-only](../../LICENSE) ارائه می‌کنی. [اصول رفتاری](CODE_OF_CONDUCT.md)

</div>
