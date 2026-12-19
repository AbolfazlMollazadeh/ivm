# Continuation checkpoint

Last updated 2026-12-19 (public launch preparation, 1.0.0-rc.1).

## Repository state
* `main` = 61eefb3. Branch `phase-8/completion` → PR #12 (open, mergeable,
  not merged) holds everything since main.
* Repository is still private; no tag, no release exists.
* GitHub Actions: billing-blocked; jobs were not re-triggered. New jobs
  (`bootstrap-installer`, `wireguard-kernel`) are ready for when Actions runs.

## Done in this round
Root one-line installer (`install.sh`) with pinned-key verification and
update/reinstall/repair/rollback/uninstall/offline; bundled `shoes`
engine (release-critical fix); glibc 2.31 builds via cargo-zigbuild;
auto switch-back on failed start; `sudo ivm` status header and submenus;
`ivm setup`; terminal Telegram setup; complete English and Persian
READMEs; banners and real screenshots; community files; launch audit;
owner key, pin and offline signing scripts; installer acceptance tests.

## Latest results
Rust 182 (185 with test-hooks) passed; clippy/cargo-deny clean; browser
107/107 (before the menu work, web unchanged since); installer 30/30
(twice, including owner-signed artifacts).

## Waiting on the owner
1. Release key: run `packaging/release-key.sh` offline, share the PUBLIC key.
2. Approval of the launch sequence (see the last report).
3. Decision on the commit e-mail visible in history (docs/PUBLIC-LAUNCH-AUDIT.md).

## Still blocked here
arm64 build (no aarch64 std / registry), install tests on real Ubuntu
22.04 / Debian 12 hosts with systemd, live panels/Telegram/Let's Encrypt.

## Next commands after the public key arrives
```sh
packaging/pin-release-key.sh /path/ivm-release.pub && git commit -am "Pin the IVM release key" && git push
PATH=/tmp/tools/bin:$PATH IVM_TOOLS=/tmp/tools/bin packaging/build-release.sh --target amd64 --out dist/unsigned
gh release create v1.0.0-rc.1 --draft --prerelease --target main --title "IVM v1.0.0-rc.1" --notes-file docs/RELEASE-NOTES-v1.0.0.md dist/unsigned/*.tar.gz dist/unsigned/SBOM*.json dist/unsigned/THIRD-PARTY-LICENSES*.html
```
