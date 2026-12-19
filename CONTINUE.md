# Continuation checkpoint

Last updated 2026-12-19 (release candidate 1.0.0-rc.1).

## Repository state
* `main` = 61eefb3 (PRs #9, #10, #11 merged by the owner).
* Working branch `phase-8/completion` → PR #12 (open, not merged). It
  contains everything since main; merging #12 alone is sufficient.
* GitHub Actions: blocked by account billing. Do not re-trigger jobs.
  Workflows are preserved: `ci.yml` (now with `wireguard-kernel`) and the
  tag-only `release.yml` (draft releases).

## Done in this round
WireGuard tester (boringtun + smoltcp) and its pump fix; adapters for all
13 panel targets; sing-box/Xray JSON, Clash YAML, WireGuard file and pasted
imports; per-route body limits; sponsor system; Settings › System; menu
items 9/10 and boot start; checkbox and hidden-fieldset UI fixes; release
tooling (reproducible build, SBOM, license notices, signing path); docs;
acceptance matrix (`ACCEPTANCE.md` + `acceptance.json`).

## Latest results (this sandbox)
179 Rust tests (182 with test-hooks), 107/107 browser checks, cargo-deny
clean, repeats 10/10 (interop, WireGuard, panic safety idle and loaded,
dashboard). Resource figures in ACCEPTANCE.md.

## Blockers needing the owner or other infrastructure
1. Authorized read-only accounts on real panels (live verification 0/13).
2. A real Telegram bot token + chat for one live delivery.
3. A public host/DNS name for live Let's Encrypt issuance.
4. GitHub Actions billing (CI, arm64 build, kernel WireGuard, installer on
   22.04/Debian 12), or approval of the local evidence as an alternative.
5. An offline Ed25519 release key and its published fingerprint.
6. Approval to defer items 1-3 for v1.0.0, or time to verify them.

## Next commands
```sh
cd ivm && git checkout phase-8/completion
IVM_SHOES=/path/to/shoes cargo test && cargo test --features test-hooks
NODE_PATH=$(npm root -g) IVM_SHOES=/path/to/shoes tests/browser/run.sh /tmp/evidence
IVM_TOOLS=~/.cargo/bin packaging/build-release.sh --target amd64 --target arm64 --sign-key /secure/ivm-release.key
```
After the owner approves the release: merge #12, tag `v1.0.0` after
setting the version, let `release.yml` create the draft, verify the
downloads on clean hosts, publish.
