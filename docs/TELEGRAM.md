# Telegram bot

## Setup (Settings › Telegram notifications)
1. Create a bot with @BotFather and copy its token.
2. Find your numeric Telegram ID (send a message to an ID bot).
3. Enter both, choose English or Persian, optional Persian Humor Mode,
   healthy milestones, the time zone for message times (automatic:
   Asia/Tehran for Persian, UTC for English) and the daily summary hour
   (UTC), then **Connect and
   send test**. Nothing is stored unless the test message is delivered.
4. Open your bot and send `/start` once.

The token is stored encrypted and never shown again. Turning Telegram off
deletes it.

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
