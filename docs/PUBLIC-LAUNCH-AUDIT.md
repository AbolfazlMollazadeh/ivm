# Public launch audit (2026-12-19)

Scope: every tracked file on all 12 remote branches and the full history
(74 commits, 2.3 MB of patches), configuration examples, documentation,
test fixtures, screenshots and evidence files, workflows and release
packaging. No secret values are reproduced here.

## Tools
* `detect-secrets` 1.5.0 (Yelp) on the working tree (binary assets and
  `Cargo.lock` excluded). Note: its Telegram plugin tried to verify the
  synthetic canary token online; the sandbox blocked the request.
* Pattern scan over `git log --all -p`: private-key blocks, Telegram bot
  tokens, GitHub classic and fine-grained tokens, AWS keys, `sk-` API keys,
  Slack tokens, JWTs, credentials embedded in URLs, e-mail addresses and
  public IPv4 addresses (documentation, private and loopback ranges
  excluded).
* Manual review of `docs/evidence/**` (screenshots and ACME transcripts).

## Findings
| Finding | Where | Assessment |
|---------|-------|------------|
| Telegram-token-shaped string | `src/redact.rs` (test, since 82b7442) | Synthetic canary (`…synthetic-CANARY…`) used to prove redaction. Not a credential. |
| Credentials in URLs | `src/redact.rs`, `src/runtime/tests.rs`, `src/panels/http.rs`, `src/subs/parse.rs`, `src/proxytest/tests.rs` (tests) | Synthetic values on `example.com`/`example` hosts or `h`. Not credentials. |
| "Secret keyword" hits | `src/subs/formats.rs`, `tests/browser/*.mjs`, `src/panels/mod.rs` | Test fixtures (`lab-only`, `synthetic-…`) and an enum name. |
| Owner e-mail address | Git commit metadata of 11 merge commits made on GitHub | Becomes visible when the repository is public (as on any public repository). Owner decision; GitHub's "keep my email private" setting affects future commits only. |
| Private keys, real tokens, real subscription links, real server addresses | — | None found. Only `1.2.3.4` and documentation ranges appear. |
| Screenshots and evidence | `assets/**`, `docs/evidence/**` | Lab data only: 127.0.0.1, `example.com`, synthetic users; no PINs, cookies or tokens visible. |

## License compliance
* IVM: AGPL-3.0-only (`LICENSE`). `cargo deny check` passes (one documented,
  non-applicable advisory ignore).
* Release packages ship `THIRD-PARTY-LICENSES.html` (cargo-about) and a
  CycloneDX SBOM for IVM, and for the bundled `shoes` engine its MIT
  license, its own third-party notices (its tree also uses WTFPL via `tun`,
  a permissive license) and SBOM.

## Result
No blocking finding. Making the repository public needs only the owner's
decision about the commit e-mail address above.
