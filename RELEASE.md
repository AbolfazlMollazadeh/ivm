# Releasing IVM

## Artifacts

`packaging/build-release.sh --target amd64 --target arm64 --sign-key KEY`
produces in `dist/release/`:

| File | Content |
|------|---------|
| `ivm-v<version>-linux-amd64.tar.gz` | package directory: binary (glibc ≥ 2.31), protocol test engine `engine/shoes` (MIT) with its license, notices and SBOM, systemd units, package `install.sh`, `uninstall.sh`, bootstrap copy `ivm-install.sh`, example config, manifest, per-package `SHA256SUMS` and `SHA256SUMS.sig`, SBOM, licenses |
| `ivm-v<version>-linux-arm64.tar.gz` | the same for aarch64 |
| `SHA256SUMS`, `SHA256SUMS.sig` | checksums of the tarballs, SBOM and license file, and their Ed25519 signature |
| `SBOM.json` | CycloneDX 1.5 SBOM (cargo-cyclonedx) |
| `THIRD-PARTY-LICENSES.html` | license texts of all crates (cargo-about) |
| `RELEASE-KEY.pub` | public half of the signing key |

## Signing and verification

* The release key is an Ed25519 key generated and kept offline by the
  owner: `packaging/release-key.sh /secure/ivm-release.key`. Its PUBLIC
  half is pinned in the bootstrap installer with
  `packaging/pin-release-key.sh /secure/ivm-release.pub` and committed;
  the bootstrap never trusts a key that is only downloaded with a release. It is
  never committed, never stored on a build runner without being a secret,
  and is not created by any script in this repository.
* Its public key must be published through a second channel (repository
  README and the release page) before the first stable release.
* Operators verify before installing:

  ```sh
  openssl pkeyutl -verify -rawin -pubin -inkey RELEASE-KEY.pub \
    -in SHA256SUMS -sigfile SHA256SUMS.sig
  sha256sum --ignore-missing -c SHA256SUMS
  tar -xzf ivm-v<version>-linux-amd64.tar.gz
  sudo ./ivm-v<version>-linux-amd64/install.sh --trust-root RELEASE-KEY.pub
  ```

  The installer verifies the package's own signature and hashes again and
  refuses to install anything that does not verify.

## Publishing a stable release (owner)

1. Merge the version bump and changelog entry; wait for green CI on `main`.
   CI keeps an unsigned package of that exact commit.
2. On a machine that holds the release key:

   ```sh
   KEY=/secure/ivm-release.key bash packaging/publish-release.sh vX.Y.Z
   ```

The script checks CI, revision, version, hashes and the pinned key, signs
locally, asks once, publishes, then downloads and compares the release. It
never replaces a tag or release. `DRYRUN=1` stops before publishing. The tag
also starts `release.yml`, which fails harmlessly at its key check unless the
key is stored as an Actions secret.

## Reproducibility

The script refuses a modified tree, fixes `SOURCE_DATE_EPOCH` to the commit
time, remaps local paths, uses one codegen unit and writes deterministic
archives (sorted names, fixed owner and mtime, `gzip -n`). Rebuilding the
same commit with the same toolchain (`rustc` version in `manifest.json`) on
the same distribution should give the same binary hash; this has been
checked only on one host so far (see ACCEPTANCE.md).

## Stable release gates (v1.0.0)

| # | Gate | Status |
|---|------|--------|
| 1 | Release-critical requirements implemented or approved as deferred | Implemented; live-only items (#11) are **not** approved as deferred — owner decision |
| 2 | No open critical/high security defects | Met (SECURITY-REVIEW.md, v1.0 polish addendum) |
| 3 | No known data-loss defects | Met (restore keeps previous files as `*.pre-restore`; upgrade from rc.1/rc.2 data checked, see ACCEPTANCE.md) |
| 4 | No known authentication bypass | Met (tests + review; new endpoints require a session, writes require CSRF) |
| 5 | No known false-healthy results | Met: fail-closed tests per family; Overview false-healthy cases covered by `tests/browser/overview.mjs` |
| 6 | Mandatory regression tests pass | Met locally (cargo, 8 browser suites + perf). CI on `main` runs again: every job green except the installer job, which failed only on shellcheck findings — fixed on this branch, **CI re-run pending after merge** |
| 7 | Install, upgrade, backup, restore, rollback evidence | Local/container evidence and CI "development package and installer verification" green; one-line installer CI job pending (see #6); real systemd hosts not exercised here |
| 8 | Artifacts built and verified per architecture | amd64 built and published as rc.1/rc.2; arm64 cross-build + QEMU run green in CI |
| 9 | Documentation matches implementation | Updated for v1.0 polish (this revision) |
| 10 | Compatibility claims backed by evidence | Controlled evidence only (synthetic panels, feeds, loopback Bot API); **no live verification** |
| 11 | Real external integrations verified or deferral approved | **Open**: needs authorized live panels, feeds, Telegram bot, public ACME, Safari/WebKit and real phones |
| 12 | Required CI green or alternative accepted | **Open** until the installer job passes on `main` |
| 13 | Signing and integrity | Met for pre-releases: owner key pinned (fingerprint `324064…abc8da`), rc.2 `SHA256SUMS.sig` verified against it |
| 14 | Final source revision = tested revision | To be checked at tag time |

## Procedure (after owner approval)

1. Owner, on a machine they control: `packaging/release-key.sh /secure/ivm-release.key`
   (once). Share only the **public** key or its fingerprint.
2. Pin it: `packaging/pin-release-key.sh ivm-release.pub`, commit, merge #12.
3. Make the repository public (owner, repository settings).
4. Build unsigned artifacts from the merged `main` commit
   (`packaging/build-release.sh --target amd64`; arm64 when a toolchain is
   available) and attach them to a **draft** release for the tag.
5. Owner signs offline: `packaging/sign-release.sh UNSIGNED_DIR ivm-release.key OUT`
   (verifies every package hash, signs each package's SHA256SUMS, repacks,
   writes and signs the top-level SHA256SUMS), then uploads OUT to the draft:
   `gh release upload <tag> OUT/* --clobber`.
   Alternative: store the key as the `IVM_RELEASE_KEY` Actions secret and
   push the tag; `release.yml` builds, signs, verifies and drafts.
6. Verify the draft assets anonymously after publishing: download,
   `openssl pkeyutl -verify`, `sha256sum -c`, then run the public one-line
   command on a clean Ubuntu 22.04/24.04 and Debian 12 host.
7. Publish (a pre-release while stable gates are open).
