<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="800" alt="IVM, Intelligent VPN Monitor: панель на компьютере и на телефоне">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>Живая демоверсия →</b></a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=CI&amp;labelColor=24262C" alt="CI on main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <b>Русский</b> · <a href="README_ZH.md">简体中文</a></p>

IVM — лёгкая система мониторинга с открытым кодом, которую вы размещаете на своём сервере. Она следит за серверами Linux, качеством сети, VPN-панелями, удалёнными узлами и конфигурациями подписок.

IVM показывает, что тормозит, что не работает и где начинается проблема. Всё работает на вашем сервере, облачная учётная запись не нужна.

<a id="install"></a>

## 🚀 Быстрый старт

Выполните по SSH на сервере, где будет работать панель управления:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

На вопрос **Enable Web Panel?** ответьте **Y**, откройте показанный адрес **Panel URL** и войдите с кодом **Login Code**. Код показывается только один раз.

**Требования:** Ubuntu 22.04 или 24.04 либо Debian 12 или 13, архитектура amd64, systemd и права root.

> **Доступ:** при быстрой настройке панель принимает подключения с любых адресов, вход защищён кодом. Чтобы разрешить только свои адреса, запустите `sudo ivm` и откройте **Settings → Advanced Web Settings → IP Restrictions**. IVM никогда не меняет настройки межсетевого экрана.
>
> Без домена IVM использует собственный сертификат HTTPS, поэтому браузер покажет предупреждение.

Для обновления выполните команду ниже. Сначала создаётся резервная копия; если новая версия не запустится, вернётся прежняя. Все параметры описаны в [руководстве по установке](docs/INSTALL.md).

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<a id="features"></a>

## ✨ Возможности

**Серверы и узлы**

- Процессор, память, диски, трафик и время работы каждого сервера с историей.
- Другие серверы подключаются как узлы одной командой, чтобы проверять один адрес из разных мест.
- Проверка шлюза и загрузка канала, если известна его скорость.

**Сеть**

- Проверки Ping, TCP, UDP, DNS, HTTP и HTTPS с задержкой и потерями пакетов.
- Ранние признаки ухудшения связи и риска сбоя отдельно от подтверждённого сбоя.
- Определение MTU, анализ маршрута и история его изменений.

**VPN-сервисы**

- Пользователи, трафик и состояние узлов VPN-панелей, только чтение.
- Проверка подписок реальным запросом через каждую конфигурацию.

**Оповещения и панель управления**

- Уведомления в Telegram, ежедневная сводка и меню бота только для просмотра.
- Адаптивный интерфейс с тёмной и светлой темой.

## Совместимость

- **Панели:** 3X-UI, Alireza X-UI, Marzban, Marzneshin, PasarGuard, Rebecca, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI и универсальный адаптер REST. [Подробности и статус проверки](docs/PANEL-COMPATIBILITY.md)
- **Протоколы:** VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 и HTTP(S)-прокси. [Поддерживаемые варианты](docs/PROTOCOL-COMPATIBILITY.md)
- **Маршрутизаторы (экспериментально, Experimental):** MikroTik RouterOS v6 и v7, только чтение. Проверено лишь на имитации маршрутизатора, не на реальном устройстве. [Настройка](docs/MIKROTIK.md)

## Как это выглядит

[Живая демоверсия](https://abolfazlmollazadeh.github.io/ivm/) — это полный интерфейс v1.0.7 с демонстрационными данными, установка не нужна. Другие снимки есть в [галерее](docs/SCREENSHOTS.md).

<p align="center"><img src="assets/readme/network-detail.webp" width="720" alt="История задержки одного монитора, демонстрационные данные"></p>

## Производительность

В нашей лаборатории на 4-ядерной машине amd64 при небольшой нагрузке IVM занимал около 13 МБ памяти на главном сервере и 12 МБ на узле. При входе в панель потребление кратковременно растёт примерно до 31 МБ. Размер программы — 14,2 МБ. Ваши результаты могут отличаться. [Методика, все результаты и ограничения](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 Документация

Подробные руководства доступны на английском языке.

- [Установка и обновление](docs/INSTALL.md)
- [Настройка](docs/CONFIGURATION.md)
- [Мониторинг сети](docs/MONITORING.md)
- [VPN-панели](docs/PANEL-COMPATIBILITY.md)
- [Узлы, эксплуатация и резервные копии](docs/OPERATIONS.md)
- [Telegram](docs/TELEGRAM.md)
- [Производительность](docs/V1.0.7-RESOURCES.md)
- [Устранение неполадок](docs/TROUBLESHOOTING.md)
- [История изменений](CHANGELOG.md)

<a id="security"></a>

## 🔒 Безопасность

- Данные остаются на вашем сервере. Телеметрии в IVM нет.
- Сохранённые учётные данные шифруются, служба работает без прав root.
- IVM только читает данные панелей и маршрутизаторов и ничего в них не меняет.
- Стандартные мониторы раз в минуту обращаются к Google, Cloudflare, GitHub и публичным DNS. Их можно приостановить или удалить.
- Каждый релиз подписан; установщик отклоняет пакет, не прошедший проверку.

Отпечаток ключа релизов (SHA-256 открытого ключа в формате DER):

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

Об уязвимостях сообщайте конфиденциально, как описано в [политике безопасности](SECURITY.md).

<a id="community"></a>

## 🤝 Сообщество и лицензия

- [INM LABS](https://t.me/INMLABS): новости и релизы
- [INMAPP](https://t.me/inmapp): BGP, ASN и сетевые инструменты в Telegram
- Помощь и участие: [поддержка](SUPPORT.md), [как внести вклад](CONTRIBUTING.md)
- Спонсорство: [@aqabolbol](https://t.me/aqabolbol)

IVM — свободное ПО под [лицензией AGPL-3.0](LICENSE).

<p align="center"><a href="https://t.me/INMLABS"><img src="assets/readme/inmlabs.webp" width="220" alt="INM LABS"></a></p>
