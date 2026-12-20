# Approved IVM-UI integration — evidence

Synthetic data only (loopback fake panel, seeded configurations, lab TLS).

- `compare/<page>-<theme>.jpg`: prototype (left) and integrated app (right) at
  320, 375, 390, 393, 430, 768, 1024 and 1440 px, first viewport of each page.
  Differences in values are real data (fresh instance, loopback traffic).
- `*.jpg`, `node-24h-phone.png`: integrated screenshots.
- `recordings/*.mp4`: login, page transitions, panel connect, Telegram pairing
  (loopback fake Bot API), subscription import, monitor creation, live chart,
  chart inspection, theme switching, INMAPP banner (desktop and phone).

Width sweep: 144 renders (8 widths × 9 pages × 2 themes), 0 horizontal
overflows; subscriptions are two columns at 375–430 px.
