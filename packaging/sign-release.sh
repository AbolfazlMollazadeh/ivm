#!/bin/sh
# Owner-only: sign unsigned release artifacts on your own machine.
# Needs only openssl, tar, gzip and sha256sum (no Rust toolchain).
#
#   packaging/sign-release.sh UNSIGNED_DIR /secure/ivm-release.key OUT_DIR
#
# UNSIGNED_DIR holds the files from an unsigned build (build-release.sh
# without --sign-key): ivm-v*-linux-*.tar.gz, SBOM*.json,
# THIRD-PARTY-LICENSES*.html. For each package the script verifies the
# package's own SHA256SUMS, signs it, repacks the tarball deterministically,
# then writes and signs the top-level SHA256SUMS. Upload everything in
# OUT_DIR to the draft release. The private key never leaves your machine.
set -eu
IN=$(cd "${1:?unsigned dir}" && pwd); KEY=${2:?private key}; OUT=${3:?output dir}
[ -f "$KEY" ] || { echo "key not found" >&2; exit 1; }
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
for t in "$IN"/ivm-v*-linux-*.tar.gz; do
  n=$(basename "$t" .tar.gz)
  tar -xzf "$t" -C "$W"
  ( cd "$W/$n" && sha256sum --strict -c SHA256SUMS >/dev/null ) || { echo "hash mismatch inside $n" >&2; exit 1; }
  openssl pkeyutl -sign -rawin -inkey "$KEY" -in "$W/$n/SHA256SUMS" -out "$W/$n/SHA256SUMS.sig"
  mtime=$(stat -c %Y "$W/$n/manifest.json")
  tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime" -C "$W" -cf - "$n" | gzip -n > "$OUT/$n.tar.gz"
  echo "signed $n"
done
for f in "$IN"/SBOM*.json "$IN"/THIRD-PARTY-LICENSES*.html; do [ -f "$f" ] && cp "$f" "$OUT/"; done
( cd "$OUT" && sha256sum ivm-v*-linux-*.tar.gz SBOM.json SBOM-shoes.json THIRD-PARTY-LICENSES.html THIRD-PARTY-LICENSES-shoes.html > SHA256SUMS )
openssl pkeyutl -sign -rawin -inkey "$KEY" -in "$OUT/SHA256SUMS" -out "$OUT/SHA256SUMS.sig"
openssl pkey -in "$KEY" -pubout -out "$OUT/RELEASE-KEY.pub"
openssl pkeyutl -verify -rawin -pubin -inkey "$OUT/RELEASE-KEY.pub" -in "$OUT/SHA256SUMS" -sigfile "$OUT/SHA256SUMS.sig"
printf 'Key fingerprint: '; openssl pkey -pubin -in "$OUT/RELEASE-KEY.pub" -outform DER | sha256sum | cut -d' ' -f1
echo "Upload: gh release upload <tag> $OUT/* --clobber"
