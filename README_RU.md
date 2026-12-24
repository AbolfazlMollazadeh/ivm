<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="720" alt="IVM, Intelligent VPN Monitor: панель на компьютере, затем на телефоне">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>▶ Живая демоверсия</b></a><br><sub>имитированные данные, без установки</sub></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C" alt="Build status of main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <b>Русский</b> · <a href="README_ZH.md">简体中文</a></p>

IVM — лёгкая система мониторинга с открытым кодом для серверов Linux, сетей, VPN-панелей и конфигураций подписок. Она работает на вашем собственном сервере.

<a id="install"></a>

## 🚀 Быстрый старт

### Установка

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

1. Выполните команду установки на сервере.
2. На вопрос **Enable Web Panel?** ответьте **Y**.
3. Откройте **Panel URL** и введите **Login Code**.

### Обновление

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

### Открыть меню управления

```bash
sudo ivm
```

**Поддерживаемые системы:** Ubuntu 22.04 / 24.04 и Debian 12 / 13, amd64.

> **Безопасность:** панель принимает подключения с любых адресов, вход защищён кодом. Доступ можно [ограничить по IP](docs/INSTALL.md#after-installing). Без публичного сертификата браузер покажет предупреждение.

<a id="features"></a>

## ✨ Возможности

| Функция | Описание |
| :--- | :--- |
| 🖥️ **Серверы** | Процессор, память, диск, трафик и время работы с историей. |
| 🌐 **Сеть** | Проверки ICMP, TCP, UDP, DNS, HTTP и HTTPS. |
| 📡 **Удалённые узлы** | Проверка одного адреса из разных мест. |
| 📉 **Ухудшение связи** | Выявляет необычные задержки, джиттер и потери пакетов. |
| ⚠️ **Риск сбоя** | Показывает ранние признаки возможных проблем со связью. |
| 🛠️ **Диагностика сети** | Определение MTU, анализ маршрута и его изменений. |
| 🔌 **Шлюз** | Обнаруживает проблемы со шлюзом по умолчанию. |
| 📊 **Загрузка канала** | Использование и насыщение канала, если известна его скорость. |
| 🛡️ **VPN-панели** | Пользователи, трафик и состояние панели, только чтение. |
| 🔗 **Подписки** | Проверка каждой VPN-конфигурации реальным запросом. |
| 📶 **MikroTik** | RouterOS v6 и v7, только чтение (эксперимент). |
| 🔔 **Умные оповещения** | Сообщает о начале сбоя и о восстановлении. |
| ✈️ **Telegram-бот** | Уведомления, ежедневная сводка и текущее состояние. |
| 🎨 **Веб-панель** | Живые графики на компьютере и телефоне, тёмная и светлая темы. |
| 💾 **Резервные копии** | Копирование, восстановление и откат обновлений. |

## 🧩 Совместимость

### VPN-панели

| Группа | Панели |
| :--- | :--- |
| **X-UI** | 3X-UI, Alireza X-UI |
| **Семейство Marzban** | Marzban, Marzneshin, PasarGuard, Rebecca |
| **Другие панели** | Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI |
| **Своя панель** | Универсальный адаптер REST |

### VPN-протоколы

| Тип | Протоколы |
| :--- | :--- |
| **Прокси с защитой** | VLESS, VMess, Trojan, Shadowsocks |
| **QUIC** | Hysteria2, TUIC v5 |
| **Туннель** | WireGuard |
| **Обычный прокси** | SOCKS5, HTTP(S) |

### MikroTik RouterOS (экспериментально)

RouterOS v6 и v7, только чтение. Проверено на имитации маршрутизаторов, но не на реальных устройствах RouterOS.

Подробнее: [панели](docs/PANEL-COMPATIBILITY.md) · [протоколы](docs/PROTOCOL-COMPATIBILITY.md) · [MikroTik](docs/MIKROTIK.md)

## 📊 Производительность

| Показатель | Измерено в v1.0.7 |
| :--- | :--- |
| Память главного сервера | **Около 13 МБ** |
| Память узла | **Около 12 МБ** |
| Размер программы | **14,2 МБ** |
| Процессор при высокой нагрузке | **0,42–0,43% одного ядра** |
| Пропущенные результаты при высокой нагрузке | **0** |

Лабораторный тест на 4-ядерной машине amd64. Память указана для небольшой нагрузки; высокая нагрузка — 106 мониторов каждые 10 секунд. Ваши результаты могут отличаться. [Полный отчёт](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 Документация

| Тема | Руководства |
| :--- | :--- |
| **Начало работы** | [Установка и обновление](docs/INSTALL.md) · [Настройка](docs/CONFIGURATION.md) |
| **Мониторинг** | [Мониторинг сети](docs/MONITORING.md) · [VPN-панели](docs/PANEL-COMPATIBILITY.md) · [Узлы](docs/OPERATIONS.md#server-nodes) · [Telegram](docs/TELEGRAM.md) |
| **Работа** | [Резервные копии](docs/BACKUP-RESTORE.md) · [Решение проблем](docs/TROUBLESHOOTING.md) |
| **Справка** | [Измерения](docs/V1.0.7-RESOURCES.md) · [Снимки экрана](docs/SCREENSHOTS.md) · [История изменений](CHANGELOG.md) |

Подробные руководства доступны на английском языке.

<a id="security"></a>

## 🔒 Безопасность

- Работает на вашем сервере, без телеметрии.
- Сохранённые учётные данные шифруются.
- Данные панелей и маршрутизаторов только читаются и не изменяются.
- Релизы подписаны, установщик проверяет подпись.
- Стандартные мониторы раз в минуту обращаются к Google, Cloudflare, GitHub и публичным DNS. Их можно приостановить или удалить.

Отпечаток ключа релизов (SHA-256 открытого ключа в формате DER):

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

Сообщить об уязвимости конфиденциально: [политика безопасности](SECURITY.md).

## 🤝 Сообщество и лицензия

<p align="center">
  <a href="https://t.me/INMLABS"><b>INM LABS</b></a> · <a href="https://t.me/inmapp"><b>INMAPP</b></a> · <a href="SUPPORT.md">Поддержка</a> · <a href="CONTRIBUTING.md">Участие в проекте</a> · <a href="https://t.me/aqabolbol">Спонсорство</a> · <a href="LICENSE">Лицензия AGPL-3.0</a>
</p>
