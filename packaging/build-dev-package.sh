#!/bin/sh
# Build a local DEVELOPMENT package of IVM: release binary, installer files,
# manifest, SHA256SUMS and an Ed25519 signature made with a DEVELOPMENT key.
#
# The development key is a local trust root for testing the verification
# path only. It is not a release key and must never sign a published build.
# Release signing (Phase 8) uses a key kept outside this repository.
#
# Usage: packaging/build-dev-package.sh [OUT_DIR]   (default: dist/)
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-"$ROOT/dist"}
KEYDIR=${IVM_DEV_KEY_DIR:-"$HOME/.config/ivm-dev-signing"}

cd "$ROOT"
cargo build --release --locked
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(uname -m)
NAME="ivm-$VERSION-linux-$ARCH"
STAGE="$OUT/$NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE"

install -m 0755 target/release/ivm "$STAGE/ivm"
install -m 0644 packaging/systemd/ivm.service "$STAGE/ivm.service"
install -m 0644 packaging/systemd/ivm-renew.service "$STAGE/ivm-renew.service"
install -m 0644 packaging/systemd/ivm-renew.timer "$STAGE/ivm-renew.timer"
install -m 0755 packaging/install.sh "$STAGE/install.sh"
install -m 0755 packaging/uninstall.sh "$STAGE/uninstall.sh"
install -m 0644 config/ivm.example.toml "$STAGE/ivm.example.toml"
install -m 0644 README.md "$STAGE/README.md"
[ -f README.fa.md ] && install -m 0644 README.fa.md "$STAGE/README.fa.md"
install -m 0644 LICENSE "$STAGE/LICENSE"

# Highest GLIBC symbol version the binary needs.
GLIBC=$(objdump -T "$STAGE/ivm" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)
cat > "$STAGE/manifest.json" <<EOF
{
  "name": "ivm",
  "version": "$VERSION",
  "arch": "$ARCH",
  "glibc_min": "${GLIBC:-unknown}",
  "channel": "development",
  "built_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "git_revision": "$(git rev-parse --short HEAD 2>/dev/null || echo unknown)",
  "rustc": "$(rustc --version)"
}
EOF

( cd "$STAGE" && sha256sum ivm ivm.service ivm-renew.service ivm-renew.timer install.sh uninstall.sh ivm.example.toml manifest.json LICENSE README.md > SHA256SUMS )

if [ ! -f "$KEYDIR/dev-signing.key" ]; then
  mkdir -p "$KEYDIR"
  chmod 700 "$KEYDIR"
  openssl genpkey -algorithm ed25519 -out "$KEYDIR/dev-signing.key"
  chmod 600 "$KEYDIR/dev-signing.key"
fi
openssl pkey -in "$KEYDIR/dev-signing.key" -pubout -out "$STAGE/DEV-TRUST-ROOT.pub"
openssl pkeyutl -sign -rawin -inkey "$KEYDIR/dev-signing.key" -in "$STAGE/SHA256SUMS" -out "$STAGE/SHA256SUMS.sig"

tar -C "$OUT" -czf "$OUT/$NAME.tar.gz" "$NAME"
( cd "$OUT" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )
echo "Built $OUT/$NAME.tar.gz (DEVELOPMENT signature; not a release)"
cat "$OUT/$NAME.tar.gz.sha256"
