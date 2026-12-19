## What and why

## How it was tested
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test` (and `--features test-hooks` where relevant)
- [ ] Browser or installer tests if the dashboard or installer changed
- [ ] Docs and ACCEPTANCE.md updated with real evidence

## Checklist
- [ ] No secrets, real credentials, subscription links or customer data
- [ ] Unavailable data stays unavailable (never shown as zero)
- [ ] New panel operations are read-only and listed in the adapter allowlist
