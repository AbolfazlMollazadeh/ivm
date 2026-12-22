# Security policy

## Reporting a vulnerability
Please report privately: open a GitHub security advisory on
`AbolfazlMollazadeh/ivm` ("Report a vulnerability") or contact the
maintainer on Telegram (@aqabolbol). Do not open a public issue for an
unfixed vulnerability. Include the version (`ivm --version`), what you did,
and what you observed. You will get an acknowledgement within a week.

## Supported versions
The latest release and the latest release candidate receive fixes.

## Design summary
* Unprivileged service account; no inbound port unless the dashboard is
  enabled; source-address allowlist; HTTPS only, except for the
  temporary access an operator can switch on (`ivm web http`, 127.0.0.1 for an
  SSH tunnel by default, ends by itself).
* Six-digit PIN hashed with Argon2id, persistent rate limits and lockout,
  SSH-based recovery (`sudo ivm auth reset`), short sessions, CSRF tokens,
  Origin checks, strict Content Security Policy.
* Secrets sealed with XChaCha20-Poly1305; redaction of credentials and feed
  URLs in logs and API answers.
* Outbound requests restricted by an address policy (metadata always
  refused; private ranges only with owner approval); panels read through
  per-adapter allowlists without redirects.
* Signed packages verified before installation.

Full review and residual risks: [docs/SECURITY-REVIEW.md](docs/SECURITY-REVIEW.md);
threat model: [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md).
