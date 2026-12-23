# Telegram bot

## Setup
1. Create a bot with @BotFather and copy its token.
2. In **Telegram Bot**, paste the token and choose **Verify bot**.
3. Open the bot's private chat, press **Start**, then confirm
   **Yes, this is me — connect** in the dashboard.

To pair with a numeric ID, use **Enter the chat ID manually instead**.
Nothing is stored unless the test message is delivered. Language, time zone
(automatic by message language, or any zone you choose), milestones and the
daily summary are under **Notifications**.

The token is stored encrypted and never shown again. Turning Telegram off
deletes it.

## Proxy
If the server cannot reach Telegram, open **Telegram Bot** → **Connection to
Telegram** → **Proxy**, or `sudo ivm` → **Telegram Bot**.

| Type | Telegram's address is looked up by |
| --- | --- |
| SOCKS5h | the proxy (use this where DNS is filtered) |
| SOCKS5 | this server |
| HTTP, HTTPS | the proxy |

* **Test connection** shows the step that failed: proxy not reachable, proxy
  authentication, or Telegram. Nothing is saved by a test.
* Only Telegram traffic uses the proxy. While it is on, IVM never falls back
  to a direct connection; messages wait in the queue instead.
* TLS to Telegram is still verified end to end. The proxy password is stored
  encrypted and never returned by the API.
* A proxy on this server or in a private network is allowed; link-local
  addresses are refused.

## Commands (private chat with the configured ID only, read-only)
`/status` overall state · `/server` CPU, memory, disk · `/network` checks ·
`/panels` panel reads and online users · `/subs` subscription health ·
`/alerts` open and recent incidents · `/capacity` capacity advice ·
`/help` · `/start`.

`/start` or `/menu` opens a button menu (Panels, Nodes, Server, Network,
Subscriptions, Alerts, Today, Settings) in the chosen language. Pressing a
button edits the same message; every screen has Refresh, Back and Home.
`/panels`, `/nodes` and `/today` open those screens directly. Buttons are
accepted only from the configured private chat and are read-only.

Messages from other users, groups, forwarded, edited or stale messages are
ignored. The bot never runs shell commands.

## Notifications
Incident opened, updated and recovered, written for people: a headline,
what is affected (server, panel, node or subscription), the measured value,
duration, a suggestion and the time in the chosen time zone. Raw rule
names, thresholds and keys sit in a collapsed "technical details" block.
Node messages: node down, node recovered and several nodes down; none are
sent while the panel itself is unreachable. Also healthy milestones and a
daily summary. Tokens, credentials, panel paths and subscription URLs
never appear in messages. A durable
outbox survives restarts; rate limits are respected; a send that timed out
after transmission is marked *uncertain* and not resent, to avoid
duplicates. Planned maintenance suppresses alerts inside the window.

## Evidence
Automated tests use a controlled Telegram API simulation
(`src/telegram/tests.rs`). Live delivery has not been verified from this
environment (no route to api.telegram.org).
