# Telegram bot

## Setup (Settings › Telegram notifications)
1. Create a bot with @BotFather and copy its token.
2. Find your numeric Telegram ID (send a message to an ID bot).
3. Enter both, choose English or Persian, optional Persian Humor Mode,
   healthy milestones and the daily summary hour (UTC), then **Connect and
   send test**. Nothing is stored unless the test message is delivered.
4. Open your bot and send `/start` once.

The token is stored encrypted and never shown again. Turning Telegram off
deletes it.

## Commands (private chat with the configured ID only, read-only)
`/status` overall state · `/server` CPU, memory, disk · `/network` checks ·
`/panels` panel reads and online users · `/subs` subscription health ·
`/alerts` open and recent incidents · `/capacity` capacity advice ·
`/help` · `/start`.

Messages from other users, groups, forwarded, edited or stale messages are
ignored. The bot never runs shell commands.

## Notifications
Incident opened, updated and recovered (with measured value, threshold,
duration and suggested action), healthy milestones, daily summary. A durable
outbox survives restarts; rate limits are respected; a send that timed out
after transmission is marked *uncertain* and not resent, to avoid
duplicates. Planned maintenance suppresses alerts inside the window.

## Evidence
Automated tests use a controlled Telegram API simulation
(`src/telegram/tests.rs`). Live delivery has not been verified from this
environment (no route to api.telegram.org).
