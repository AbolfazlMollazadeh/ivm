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

## Stable release gates

Every stable release needs all of these. The evidence of each version is in
[ACCEPTANCE.md](ACCEPTANCE.md); the state of the version being prepared is in
[docs/V1.0.7-CHECKLIST.md](docs/V1.0.7-CHECKLIST.md).

| # | Gate |
|---|------|
| 1 | No known unresolved defect in what is shipped, and no known false-healthy result |
| 2 | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo test --features test-hooks`, `cargo deny check`, shellcheck, Rust 1.89 |
| 3 | Every CI job green on the exact commit that is released |
| 4 | Install, upgrade from the previous release, backup, restore and rollback |
| 5 | amd64 and arm64 packages built, checked and signed with the pinned key |
| 6 | Documentation matches the implementation |
| 7 | Items that need live systems are verified, or named as not verified and accepted by the owner |

Not verified by the project so far, for any release: production VPN panels and
feeds, Safari on real devices, and arm64 on real hardware. The Let's Encrypt
flow is tested against the Pebble test CA.

## Manual procedure (when publish-release.sh cannot be used)

1. Owner, on a machine they control: `packaging/release-key.sh /secure/ivm-release.key`
   (once). Share only the **public** key or its fingerprint.
2. Pin it: `packaging/pin-release-key.sh ivm-release.pub`, commit, merge (done
   for the current key).
3. Build unsigned artifacts from the merged `main` commit
   (`packaging/build-release.sh --target amd64`; arm64 when a toolchain is
   available) and attach them to a **draft** release for the tag.
4. Owner signs offline: `packaging/sign-release.sh UNSIGNED_DIR ivm-release.key OUT`
   (verifies every package hash, signs each package's SHA256SUMS, repacks,
   writes and signs the top-level SHA256SUMS), then uploads OUT to the draft:
   `gh release upload <tag> OUT/* --clobber`.
   Alternative: store the key as the `IVM_RELEASE_KEY` Actions secret and
   push the tag; `release.yml` builds, signs, verifies and drafts.
5. Verify the draft assets anonymously after publishing: download,
   `openssl pkeyutl -verify`, `sha256sum -c`, then run the public one-line
   command on a clean Ubuntu 22.04/24.04 and Debian 12 host.
6. Publish (a pre-release while stable gates are open).
