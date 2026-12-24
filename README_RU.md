<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="100%" alt="IVM — Intelligent VPN Monitor">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/">Живая демоверсия</a></p>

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
    <img src="assets/readme/slogan.webp" width="100%" alt="Не просто следите. Понимайте, что сломалось.">
  </picture>
</p>

<h1 align="center">Максимум производительности.<br>Минимум сложности.</h1>

<p align="center">Не просто следите. Понимайте, что сломалось.</p>

<p align="center">Мониторинг Linux-серверов, сетевых маршрутов, VPN-панелей и конфигураций подписок на вашем собственном сервере. Один подписанный пакет, одна панель управления, никаких облачных аккаунтов.</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <b>Русский</b> · <a href="README_ZH.md">简体中文</a></p>

<p align="center"><a href="#install">Установка</a> · <a href="#capabilities">Возможности</a> · <a href="#benchmarks">Измерения</a> · <a href="#documentation">Документация</a></p>

<a id="install"></a>

## Быстрая установка

Выполните по SSH на сервере, где будет работать панель управления:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

Установщик загружает последний стабильный пакет, проверяет его подпись и контрольные суммы и запускает IVM как службу systemd. Ответьте **Y** на вопрос **Enable Web Panel?**, откройте показанный **Panel URL** и войдите с помощью **Login Code**.

Ubuntu 24.04 (проверено), 22.04 или Debian 12/13 на amd64, с systemd и правами root. [Руководство по установке](docs/INSTALL.md)

> **Важно:** При быстрой настройке подключиться можно с любого адреса, но вход обязателен. Ограничить доступ: `sudo ivm` → **Settings** → **Advanced Web Settings** → **IP Restrictions**. IVM никогда не меняет настройки межсетевого экрана.

<a id="benchmarks"></a>

## Измерено, а не обещано

Измерено одновременно на одной 4-ядерной машине amd64, по 60 секунд на нагрузку, два прохода.

| | v1.0.6 | v1.0.7 |
| --- | --- | --- |
| Память главного сервера | 18.6 MB | **12.6–12.7 MB** |
| Память узла | 17.6–17.7 MB | **11.8–11.9 MB** |
| Размер программы | 21.3 MB | **14.2 MB** |
| ЦП, 106 мониторов каждые 10 с | 0.17–0.18% | **0.42–0.43%** |
| Потеряно результатов при ней | 87–90% | **нет** |

При высокой нагрузке v1.0.7 тратит больше ЦП, потому что выполняет все проверки; прежние версии большинство отбрасывали. ЦП указан в долях одного ядра. За 90 минут память держалась на уровне 13,8 МБ; 72-часовой прогон не проводился. [Методика и все цифры](docs/V1.0.7-RESOURCES.md) (на английском)

<a id="capabilities"></a>

## Что отслеживает IVM

<p align="center"><img src="assets/readme/overview.webp" width="100%" alt="Обзор: открытый инцидент, трафик и состояние служб"></p>

<p align="center"><sub>На всех снимках — настоящая панель управления с демонстрационными данными.</sub></p>

**Серверы.** Процессор, память, диски, трафик, время работы и шлюз по умолчанию. Загрузка канала показывается, только если известна его скорость.

**Сеть.** Проверки Ping, TCP, UDP, DNS, HTTP и HTTPS с задержкой, потерями и историей. На каждом сервере сразу готовы девять стандартных мониторов.

**Распределённые узлы.** Проверяйте одно и то же направление с нескольких серверов. Узел подключается одной командой и сам обращается к главному серверу (Mother); обратных подключений нет.

**VPN-панели.** Пользователи, трафик и состояние узлов при доступе к панели только на чтение.

**Подписки.** Настоящий HTTPS-запрос через каждую конфигурацию, а не просто проверка открытого порта.

**Оповещения и Telegram.** Один инцидент на общую причину, ежедневная сводка и меню состояния только для чтения. [Руководство по Telegram](docs/TELEGRAM.md)

Отсутствующие данные остаются отсутствующими. IVM не проводит линию через пробел и не показывает невыполненную проверку как исправную.

<a id="early-warning"></a>

## До того, как сломается

IVM сравнивает каждый монитор с его собственными обычными значениями и отделяет ранний признак от подтверждённого сбоя.

| Состояние | Что это значит |
| --- | --- |
| **Degraded** | Работает, но с потерями либо с задержкой или джиттером выше обычных. |
| **Outage risk** | Проверки то проходят, то нет. Сбой возможен, но ещё не наступил. |
| **Failing** | Подтверждено: последние проверки не прошли. Инцидент содержит данные, вероятную причину и следующий шаг. |

Как определяется каждое состояние: [мониторинг сети](docs/MONITORING.md) (на английском).

<p align="center"><img src="assets/readme/network-detail.webp" width="100%" alt="История задержки одного монитора"></p>

- **MTU Discovery:** Находит наибольший пакет, который доходит до цели без фрагментации.
- **Route Analysis:** Показывает маршрутизаторы между сервером и целью с потерями и временем ответа.
- **Route Changes:** Проверяет маршрут каждые 30 минут и хранит краткую историю изменений.

<a id="compatibility"></a>

## Панели, подписки, маршрутизаторы

**Панели:** 3X-UI, Alireza X-UI, Marzban, Rebecca, PasarGuard, Marzneshin, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI и универсальный REST-адаптер. Пока испытания проводились на контролируемых серверах; см. [таблицу совместимости](docs/PANEL-COMPATIBILITY.md).

<p align="center"><img src="assets/readme/panels.webp" width="100%" alt="Подключённые VPN-панели"></p>

**Подписки:** VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 и HTTP/HTTPS-прокси, проверка с вашего сервера. [Таблица протоколов](docs/PROTOCOL-COMPATIBILITY.md)

**MikroTik RouterOS v6 и v7 (экспериментально):** ресурсы, интерфейсы, трафик и VPN-сеансы, только чтение через шифрованный API. Проверено лишь на симулированном маршрутизаторе, на реальном — ещё нет. [Настройка](docs/MIKROTIK.md)

<a id="operations"></a>

## Обновление и устранение неполадок

Перед обновлением создаётся и проверяется резервная копия; настройки и история сохраняются, а если новая версия не запустится, вернётся прежняя.

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<details>
<summary><b>Быстрые решения</b></summary>

| Что вы видите | Что делать |
| --- | --- |
| Панель не открывается | Возьмите полный адрес из `sudo ivm web url`, затем проверьте межсетевой экран и ограничения по IP |
| Утерян код входа | `sudo ivm auth reset` |
| Проблема с сертификатом или HTTPS | `sudo ivm tls check` |
| Узел остаётся офлайн | `sudo ivm node status` на самом узле |
| Всё остальное | `sudo ivm diagnose` |

</details>

[Устранение неполадок](docs/TROUBLESHOOTING.md) · [Эксплуатация](docs/OPERATIONS.md) · [Резервное копирование](docs/BACKUP-RESTORE.md)

<a id="security"></a>

## Безопасность и конфиденциальность

- Данные остаются в базе на вашем сервере. Телеметрии в IVM нет.
- Сохранённые учётные данные шифруются, служба работает от непривилегированного пользователя.
- Панели и маршрутизаторы только читаются и никогда не изменяются.
- Релизы подписаны; установщик отклоняет пакет, не прошедший проверку. Отпечаток ключа релизов (SHA-256 открытого ключа в формате DER):<br><code>324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da</code>
- Стандартные мониторы раз в минуту обращаются к Google, Cloudflare, GitHub и публичным DNS. Их можно приостановить или удалить в любой момент.

Сообщить об уязвимости конфиденциально: [политика безопасности](SECURITY.md).

<a id="documentation"></a>

## Документация

Подробная документация — на английском и персидском: [установка](docs/INSTALL.md) · [конфигурация](docs/CONFIGURATION.md) · [мониторинг сети](docs/MONITORING.md) · [архитектура](docs/ARCHITECTURE.md) · [совместимость с Linux](docs/COMPATIBILITY.md) · [журнал изменений](CHANGELOG.md) · [план развития](ROADMAP.md) · [участие в разработке](CONTRIBUTING.md) · [поддержка](SUPPORT.md)

<p align="center">
  <a href="https://t.me/INMLABS"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/inmlabs-still.webp">
    <img src="assets/readme/inmlabs.webp" width="100%" alt="INM LABS × IVM">
  </picture></a>
</p>

**[INM LABS](https://t.me/INMLABS)** — дом проекта IVM: релизы и объявления выходят в его Telegram-канале.

**[INMAPP](https://t.me/inmapp)** — маршруты BGP, сведения об ASN и мониторинг сети прямо в Telegram.

По вопросам спонсорства: [@aqabolbol](https://t.me/aqabolbol)

<a id="license"></a>

## Лицензия

[GNU Affero General Public License, только версия 3.0](LICENSE). Уведомления о стороннем ПО входят в состав пакетов.
