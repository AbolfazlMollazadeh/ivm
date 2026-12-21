#!/usr/bin/env bash
set -euo pipefail
umask 077
R=AbolfazlMollazadeh/ivm
T=v1.0.3
SRC=90c619265a27db3ca095416e984ee31024cf996f
STG=2a9564a3360a209c3b466720bd5947f909746ac4
K=$HOME/ivm-secure/ivm-release.key
P=ivm-v1.0.3-linux-amd64
FP=324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da
for c in gh openssl sha256sum base64 tar gzip; do command -v "$c" >/dev/null; done
gh auth status
test -f "$K" || { echo "Missing $K"; exit 1; }
W=$(mktemp -d "$HOME/ivm-v1.0.3.XXXXXXXX")
echo "Work directory $W"
cd "$W"
mkdir unsigned signed verify public
checktag(){
 if gh api "repos/$R/git/refs/tags/$T" --silent 2>/dev/null; then test "$(gh api "repos/$R/git/refs/tags/$T" --jq .object.sha)" = "$SRC"; else test "$(gh api "repos/$R/commits/main" --jq .sha)" = "$SRC"; fi || { echo "Tag changed"; exit 1; }
}
checktag
test "$(gh api "repos/$R/git/commits/$STG" --jq '.parents[0].sha')" = "$SRC"
if gh api "repos/$R/releases?per_page=100" --jq '.[].tag_name' >releases; then
 if grep -Fxq "$T" releases; then echo "Release or draft already exists. Stopping."; exit 1; fi
else exit 1; fi
get(){
 gh api "repos/$R/contents/$1?ref=$2" --jq '.content' | base64 -d
}
get packaging/sign-release.sh "$SRC" >sign.sh
echo '21a08c14552edaef089caf3d109f153c7882cd2e906ef4281f65be19ea0944da  sign.sh'|sha256sum -c -
for f in SHA256SUMS SBOM.json SBOM-shoes.json THIRD-PARTY-LICENSES.html THIRD-PARTY-LICENSES-shoes.html; do get "release-staging/unsigned/$f" "$STG" >"unsigned/$f"; done
echo '85b89adcd9652176eee0eb6426ad794b41ce6ea39ebb29e457cfdcc79f77a343  unsigned/SHA256SUMS'|sha256sum -c -
for i in {00..27}; do
 echo "Downloading part $i of 00-27" >&2
 get "release-staging/unsigned/chunks/part$i" "$STG"
done >"unsigned/$P.tar.gz"
(cd unsigned && sha256sum --strict -c SHA256SUMS)
sh sign.sh unsigned "$K" signed
test "$(openssl pkey -pubin -in signed/RELEASE-KEY.pub -outform DER | sha256sum | cut -d' ' -f1)" = "$FP" || { echo "Wrong signing key"; exit 1; }
verify(){
 openssl pkeyutl -verify -rawin -inkey signed/RELEASE-KEY.pub -pubin -in "$1/SHA256SUMS" -sigfile "$1/SHA256SUMS.sig"
 (cd "$1" && sha256sum --strict -c SHA256SUMS)
}
verify signed
tar -xzf "signed/$P.tar.gz" -C verify
verify "verify/$P"
grep -Fq '"version": "1.0.3"' "verify/$P/manifest.json"
grep -Fq "\"git_revision\": \"$SRC\"" "verify/$P/manifest.json"
grep -Fq "$(sed -n 2p signed/RELEASE-KEY.pub)" "verify/$P/ivm-install.sh"
echo "Verified signed files in $W/signed"
read -r -p "Type v1.0.3 to publish publicly, or Enter to stop: " ok
[ "$ok" = "$T" ] || exit 0
checktag
ID=$(gh api -X POST "repos/$R/releases" -f tag_name="$T" -f target_commitish="$SRC" -f name="IVM $T" -f body="IVM 1.0.3 for Linux amd64. Node heartbeat history, network diagnostics, neutral focus indicators, API token only for Remnawave and bilingual illustrated guides. Signed with the IVM release key." -F draft=true -F prerelease=false --jq .id)
for f in signed/*; do
 gh api -X POST "https://uploads.github.com/repos/$R/releases/$ID/assets?name=${f##*/}" -H "Content-Type: application/octet-stream" --input "$f" --silent
done
gh api "repos/$R/releases/$ID/assets" --jq '.[] | [.id,.name] | @tsv' >assets
while read -r aid name; do
 [[ "$name" != */* && -f "signed/$name" ]]
 gh api -H 'Accept: application/octet-stream' "repos/$R/releases/assets/$aid" >"public/$name"
done <assets
diff -qr signed public
verify public
checktag
gh api -X PATCH "repos/$R/releases/$ID" -F draft=false -F prerelease=false -f make_latest=true --jq .html_url
gh api "repos/$R/releases/tags/$T" --jq '.html_url'
test "$(gh api "repos/$R/git/refs/tags/$T" --jq .object.sha)" = "$SRC"
