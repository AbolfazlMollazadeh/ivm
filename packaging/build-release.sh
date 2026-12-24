#!/bin/sh
# Build IVM release artifacts for one or more Linux targets.
#
#   packaging/build-release.sh [--target amd64|arm64]... [--out DIR]
#                              [--sign-key FILE]
#
# Produces, in OUT (default dist/release):
#   ivm-v<VERSION>-linux-<arch>.tar.gz   package directory (binary, unit
#                                        files, installer, manifest, its own
#                                        SHA256SUMS[.sig], licenses, SBOM)
#   SHA256SUMS                           checksums of the tarballs, SBOMs, licenses
#   SHA256SUMS.sig                       Ed25519 signature (only with --sign-key)
#   SBOM.json                            CycloneDX SBOM (cargo-cyclonedx)
#   THIRD-PARTY-LICENSES.html            license texts (cargo-about)
#
# Binaries are linked against GLIBC 2.31 (cargo-zigbuild) so one build runs
# on Ubuntu 22.04/24.04 and Debian 12/13. The protocol test engine `shoes`
# 0.3.2 (MIT) is built from its crates.io source, checked against the
# pinned crate checksum below, and shipped in engine/ with its license.
#
# Signing: the release key is an Ed25519 private key kept OUTSIDE this
# repository (an offline file or a CI secret). Without --sign-key nothing is
# signed and the artifacts are marked unsigned; the installer refuses to
# install an unsigned package. This script never creates a release key.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="$ROOT/dist/release"
TARGETS=""
KEY=""
while [ $# -gt 0 ]; do
  case "$1" in
    --target) TARGETS="$TARGETS ${2:?}"; shift 2 ;;
    --out) OUT=${2:?}; shift 2 ;;
    --sign-key) KEY=${2:?}; shift 2 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done
[ -n "$TARGETS" ] || TARGETS=" amd64"
cd "$ROOT"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
REV=$(git rev-parse HEAD 2>/dev/null || echo unknown)
DIRTY=$(git status --porcelain 2>/dev/null | grep -v '^??' | head -1 || true)
[ -z "$DIRTY" ] || { echo "refusing to build a release from a modified tree" >&2; exit 1; }
# Reproducibility: fixed timestamps and no local paths in the binary.
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || date +%s)}
export SOURCE_DATE_EPOCH
export RUSTFLAGS="${RUSTFLAGS:-} --cfg curve25519_dalek_backend=\"serial\" --remap-path-prefix=$ROOT=. --remap-path-prefix=$HOME/.cargo=cargo"
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
TOOLS=${IVM_TOOLS:-}
cyclonedx() { if [ -n "$TOOLS" ]; then "$TOOLS/cargo-cyclonedx" cyclonedx "$@"; else cargo cyclonedx "$@"; fi; }
about() { if [ -n "$TOOLS" ]; then "$TOOLS/cargo-about" "$@"; else cargo about "$@"; fi; }
GLIBC_FLOOR=${IVM_GLIBC_FLOOR:-2.31}
SHOES_VERSION=0.3.2
SHOES_CRATE_SHA256=6347e7681d9dd3b3b432f750a5742ecf97bb7e09dac81940443b81f19fb20b31
if command -v cargo-zigbuild >/dev/null 2>&1; then ZIG=1; else
  ZIG=0; echo "WARNING: cargo-zigbuild not found; binaries will need this host's GLIBC" >&2; fi
build() { # build DIR TRIPLE
  if [ "$ZIG" -eq 1 ]; then (cd "$1" && cargo zigbuild --release --locked --target "$2.$GLIBC_FLOOR")
  else (cd "$1" && cargo build --release --locked --target "$2"); fi
}
SHOES_DIR="$OUT/.shoes-src/shoes-$SHOES_VERSION"
if [ ! -d "$SHOES_DIR" ]; then
  mkdir -p "$OUT/.shoes-src"
  curl -fsSL --proto '=https' -o "$OUT/.shoes-src/shoes.crate" "https://static.crates.io/crates/shoes/shoes-$SHOES_VERSION.crate"
  echo "$SHOES_CRATE_SHA256  $OUT/.shoes-src/shoes.crate" | sha256sum -c - >/dev/null \
    || { echo "shoes crate checksum mismatch" >&2; exit 1; }
  tar -xzf "$OUT/.shoes-src/shoes.crate" -C "$OUT/.shoes-src"
fi
cp packaging/about-shoes.toml "$SHOES_DIR/about.toml"
( cd "$SHOES_DIR" && about generate --fail "$ROOT/packaging/about.hbs" ) > "$OUT/THIRD-PARTY-LICENSES-shoes.html"
( cd "$SHOES_DIR" && cyclonedx --format json --spec-version 1.5 --override-filename shoes-sbom >/dev/null && mv shoes-sbom.json "$OUT/SBOM-shoes.json" )


# SBOM and license notices describe the locked dependency graph.
cyclonedx --format json --spec-version 1.5 --override-filename ivm-sbom >/dev/null
mv ivm-sbom.json "$OUT/SBOM.json"
about generate --fail packaging/about.hbs > "$OUT/THIRD-PARTY-LICENSES.html"

for T in $TARGETS; do
  case "$T" in
    amd64) TRIPLE=x86_64-unknown-linux-gnu; UNAME=x86_64 ;;
    arm64) TRIPLE=aarch64-unknown-linux-gnu; UNAME=aarch64
           export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="${CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER:-aarch64-linux-gnu-gcc}"
           export CC_aarch64_unknown_linux_gnu="${CC_aarch64_unknown_linux_gnu:-aarch64-linux-gnu-gcc}" ;;
    *) echo "unknown target $T (amd64 or arm64)" >&2; exit 2 ;;
  esac
  build "$ROOT" "$TRIPLE"
  build "$SHOES_DIR" "$TRIPLE"
  NAME="ivm-v$VERSION-linux-$T"
  STAGE="$OUT/$NAME"
  rm -rf "$STAGE"; mkdir -p "$STAGE"
  BIN="target/$TRIPLE/release/ivm"
  # The interactive preview (tests/preview) and its sample data never ship.
  if grep -aqE 'IVMPreview|Synthetic preview' "$BIN"; then echo "the binary contains the preview" >&2; exit 1; fi
  install -m 0755 "$BIN" "$STAGE/ivm"
  for f in ivm.service ivm-renew.service ivm-renew.timer; do install -m 0644 "packaging/systemd/$f" "$STAGE/$f"; done
  install -m 0755 packaging/install.sh "$STAGE/install.sh"
  install -m 0755 packaging/uninstall.sh "$STAGE/uninstall.sh"
  install -m 0755 install.sh "$STAGE/ivm-install.sh"
  install -d -m 0755 "$STAGE/engine"
  install -m 0755 "$SHOES_DIR/target/$TRIPLE/release/shoes" "$STAGE/engine/shoes"
  install -m 0644 "$SHOES_DIR/LICENSE" "$STAGE/engine/LICENSE-shoes"
  install -m 0644 "$OUT/THIRD-PARTY-LICENSES-shoes.html" "$OUT/SBOM-shoes.json" "$STAGE/engine/"
  install -m 0644 config/ivm.example.toml "$STAGE/ivm.example.toml"
  install -m 0644 README.md README_FA.md LICENSE CHANGELOG.md "$STAGE/"
  install -m 0644 "$OUT/SBOM.json" "$OUT/THIRD-PARTY-LICENSES.html" "$STAGE/"
  GLIBC=$(objdump -T "$STAGE/ivm" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)
  cat > "$STAGE/manifest.json" <<JSON
{
  "name": "ivm",
  "version": "$VERSION",
  "arch": "$UNAME",
  "glibc_min": "${GLIBC:-unknown}",
  "channel": "release",
  "built_at": "$(date -u -d "@$SOURCE_DATE_EPOCH" +%Y-%m-%dT%H:%M:%SZ)",
  "git_revision": "$REV",
  "rustc": "$(rustc --version)",
  "engine": "shoes $SHOES_VERSION"
}
JSON
  ( cd "$STAGE" && sha256sum ivm ivm.service ivm-renew.service ivm-renew.timer install.sh uninstall.sh \
      ivm-install.sh engine/shoes engine/LICENSE-shoes engine/THIRD-PARTY-LICENSES-shoes.html \
      engine/SBOM-shoes.json ivm.example.toml manifest.json LICENSE \
      README.md README_FA.md CHANGELOG.md SBOM.json THIRD-PARTY-LICENSES.html > SHA256SUMS )
  if [ -n "$KEY" ]; then
    openssl pkeyutl -sign -rawin -inkey "$KEY" -in "$STAGE/SHA256SUMS" -out "$STAGE/SHA256SUMS.sig"
  fi
  # Deterministic archive: sorted names, fixed owner and mtime.
  tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
      -C "$OUT" -cf - "$NAME" | gzip -n > "$OUT/$NAME.tar.gz"
done

( cd "$OUT" && sha256sum ivm-v"$VERSION"-linux-*.tar.gz SBOM.json SBOM-shoes.json THIRD-PARTY-LICENSES.html THIRD-PARTY-LICENSES-shoes.html > SHA256SUMS )
if [ -n "$KEY" ]; then
  openssl pkeyutl -sign -rawin -inkey "$KEY" -in "$OUT/SHA256SUMS" -out "$OUT/SHA256SUMS.sig"
  openssl pkey -in "$KEY" -pubout -out "$OUT/RELEASE-KEY.pub"
  echo "Signed with $(openssl pkey -in "$KEY" -pubout | sha256sum | cut -c1-16)…"
else
  echo "UNSIGNED build: no --sign-key given. Not publishable."
fi
cat "$OUT/SHA256SUMS"
