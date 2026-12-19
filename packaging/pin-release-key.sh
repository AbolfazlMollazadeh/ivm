#!/bin/sh
# Pin a release PUBLIC key in the bootstrap installer (install.sh).
#   packaging/pin-release-key.sh ivm-release.pub
set -eu
PUB=${1:?usage: pin-release-key.sh ivm-release.pub}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
openssl pkey -pubin -in "$PUB" -noout 2>/dev/null || { echo "not a public key: $PUB" >&2; exit 1; }
grep -q PRIVATE "$PUB" && { echo "this is a PRIVATE key; pin only the public key" >&2; exit 1; }
FP=$(openssl pkey -pubin -in "$PUB" -outform DER | sha256sum | cut -d' ' -f1)
PEM=$(openssl pkey -pubin -in "$PUB")
python3 - "$ROOT/install.sh" "$PEM" "$FP" <<'PY'
import re, sys
p, pem, fp = sys.argv[1], sys.argv[2], sys.argv[3]
s = open(p).read()
s = re.sub(r'PINNED_KEY_PEM="[^"]*"', 'PINNED_KEY_PEM="' + pem + '"', s, count=1)
s = re.sub(r'PINNED_KEY_SHA256="[^"]*"', 'PINNED_KEY_SHA256="' + fp + '"', s, count=1)
open(p, 'w').write(s)
PY
echo "Pinned key $FP in install.sh. Publish the same fingerprint in README.md and on the release page."
