# Roadmap

Plans, not promises. Each item moves to "done" only with evidence in ACCEPTANCE.md.

## Next
- Live verification of each panel adapter with authorized read-only accounts.
- arm64 release packages (build and install verification on real hardware).
- CI on GitHub-hosted runners for every release (amd64, arm64, Ubuntu 22.04/24.04, Debian 12).
- Debian 13 install verification.

## Later
- More transports for subscription tests (gRPC, XHTTP) once a maintained engine supports them.
- Hysteria2 obfuscation and port hopping in IVM's QUIC client.
- Optional additional observation points (a second IVM reporting to the first).
- Paging for very large subscription lists in the API and dashboard.
- Per-panel history charts and node-level detail where panels expose it.

## Not planned
- Changing anything on VPN panels or nodes (IVM stays read-only).
- Remote shell or command execution through the Telegram bot.
