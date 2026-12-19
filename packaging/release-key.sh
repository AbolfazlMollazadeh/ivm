#!/bin/sh
# Owner-only: create the IVM release signing key on a machine you control
# (ideally offline). The private key never goes into the repository, chat,
# CI logs or issue trackers.
#
#   packaging/release-key.sh /secure/path/ivm-release.key
#
# Prints the public key and its SHA-256 fingerprint. Then pin the public key
# in the bootstrap installer with:
#   packaging/pin-release-key.sh /secure/path/ivm-release.pub
set -eu
KEY=${1:?usage: release-key.sh /secure/path/ivm-release.key}
[ ! -e "$KEY" ] || { echo "refusing to overwrite $KEY" >&2; exit 1; }
umask 077
openssl genpkey -algorithm ed25519 -out "$KEY"
PUB="${KEY%.key}.pub"
openssl pkey -in "$KEY" -pubout -out "$PUB"
chmod 0644 "$PUB"
echo "Private key: $KEY (mode 0600; back it up offline)"
echo "Public key:  $PUB"
printf 'Fingerprint (SHA-256 of the DER public key): '
openssl pkey -pubin -in "$PUB" -outform DER | sha256sum | cut -d' ' -f1
