#!/usr/bin/env bash
# Owner-only: sign and publish the current main as a stable release.
#
#   KEY=/secure/ivm-release.key bash packaging/publish-release.sh v1.0.4
#
# Takes the unsigned package that CI built from the exact main commit, checks
# it, signs it on this machine (openssl asks for the passphrase), checks the
# signed files, asks once more, publishes and downloads everything again to
# compare. Stops at the first failed check. An existing tag or release is
# never touched. DRYRUN=1 stops before publishing.
# Needs: gh (signed in as the owner), git, openssl, sha256sum, tar, gzip.
set -euo pipefail
REPO=${REPO:-AbolfazlMollazadeh/ivm}
TAG=${1:?usage: publish-release.sh vX.Y.Z}
KEY=${KEY:-$HOME/ivm-secure/ivm-release.key}
WORK=${WORK:-$HOME/ivm-release-$TAG}
BRANCH=${BRANCH:-main}
VERSION=${TAG#v}
PKG=ivm-$TAG-linux-amd64
die() { echo "STOP: $*" >&2; exit 1; }
ok() { echo "ok  $*"; }

[[ $TAG =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "$TAG is not a stable version tag"
[ "$BRANCH" = main ] || [ -n "${DRYRUN:-}" ] || die "only main is published"
for c in gh git openssl sha256sum tar gzip; do command -v "$c" >/dev/null || die "$c is missing"; done
[ -f "$KEY" ] || die "signing key not found at $KEY (set KEY=/path/to/key)"
[ ! -e "$WORK" ] || die "$WORK already exists; move it away and run again"

# A request that fails for any other reason than "not found" is not "unused".
unused() {
  local out
  if out=$(gh api "$1" 2>&1); then die "$2 already exists"; fi
  case $out in *"HTTP 404"*) ;; *) die "cannot check $2: $out" ;; esac
}
unused "repos/$REPO/git/ref/tags/$TAG" "tag $TAG"
unused "repos/$REPO/releases/tags/$TAG" "release $TAG"
ok "$TAG is unused"

SHA=$(gh api "repos/$REPO/commits/$BRANCH" --jq .sha)
RUN=$(gh api "repos/$REPO/actions/workflows/ci.yml/runs?head_sha=$SHA&event=push&status=success&per_page=1" --jq '.workflow_runs[0].id // empty')
[ -n "$RUN" ] || die "CI has not finished successfully for $BRANCH ($SHA)"
ART=$(gh api "repos/$REPO/actions/runs/$RUN/artifacts" --jq '[.artifacts[] | select(.name == "unsigned-release" and .expired == false)][0].id // empty')
[ -n "$ART" ] || die "CI run $RUN has no unsigned package; run it again"
ok "CI passed for $SHA"

umask 077
mkdir -p "$WORK/unsigned"; cd "$WORK"
gh api "repos/$REPO/actions/artifacts/$ART/zip" > unsigned.zip
if command -v unzip >/dev/null; then unzip -q unsigned.zip -d unsigned; else python3 -m zipfile -e unsigned.zip unsigned; fi
[ -f "unsigned/$PKG.tar.gz" ] || die "the package is not version $VERSION; is the version bump merged?"
for f in install.sh packaging/sign-release.sh CHANGELOG.md; do
  gh api -H "Accept: application/vnd.github.raw" "repos/$REPO/contents/$f?ref=$SHA" > "$(basename "$f")"
done
PINNED=$(sed -n 's/^PINNED_KEY_SHA256="\([0-9a-f]*\)"/\1/p' install.sh)
[ -n "$PINNED" ] || die "no pinned key in install.sh"

sh sign-release.sh unsigned "$KEY" signed
[ "$(openssl pkey -pubin -in signed/RELEASE-KEY.pub -outform DER | sha256sum | cut -d' ' -f1)" = "$PINNED" ] || die "this is not the pinned release key"
verify() { # verify DIR: signature and hashes of a set of release files
  openssl pkeyutl -verify -rawin -pubin -inkey signed/RELEASE-KEY.pub -in "$1/SHA256SUMS" -sigfile "$1/SHA256SUMS.sig" >/dev/null || die "signature in $1"
  (cd "$1" && sha256sum --strict -c SHA256SUMS >/dev/null) || die "hashes in $1"
}
verify signed
mkdir check; tar -xzf "signed/$PKG.tar.gz" -C check
verify "check/$PKG"
grep -q "\"version\": \"$VERSION\"" "check/$PKG/manifest.json" || die "manifest version"
grep -q "\"git_revision\": \"$SHA\"" "check/$PKG/manifest.json" || die "the package was not built from $SHA"
for f in LICENSE THIRD-PARTY-LICENSES.html SBOM.json engine/LICENSE-shoes engine/THIRD-PARTY-LICENSES-shoes.html engine/SBOM-shoes.json; do
  [ -s "check/$PKG/$f" ] || die "missing $f"
done
if [ "$(uname -m)" = x86_64 ]; then
  [ "$("check/$PKG/ivm" --version)" = "ivm $VERSION" ] || die "binary version"
fi
ok "signed with the pinned key; package, revision, SBOM and licenses checked"
awk -v h="## [$VERSION]" 'index($0, h) == 1 {f = 1; next} f && /^## / {exit} f {print}' CHANGELOG.md > notes.md
[ -s notes.md ] || die "CHANGELOG.md has no entry for $VERSION"
if [ -n "${DRYRUN:-}" ]; then echo "DRYRUN: nothing published. Signed files: $WORK/signed"; exit 0; fi

read -r -p "Publish IVM $TAG from $SHA as the latest stable release? [y/N] " a
[ "$a" = y ] || die "nothing published"
[ "$(gh api "repos/$REPO/commits/$BRANCH" --jq .sha)" = "$SHA" ] || die "$BRANCH moved meanwhile; run again"
gh release create "$TAG" signed/* --repo "$REPO" --target "$SHA" --latest --title "IVM $TAG" --notes-file notes.md

[ "$(gh api "repos/$REPO/commits/$TAG" --jq .sha)" = "$SHA" ] || die "the tag does not point at $SHA"
mkdir published; gh release download "$TAG" --repo "$REPO" --dir published
verify published
diff <(cd signed && sha256sum ./* | sort) <(cd published && sha256sum ./* | sort) >/dev/null || die "published files differ from the signed ones"
[ "$(gh api "repos/$REPO/releases/latest" --jq .tag_name)" = "$TAG" ] || die "$TAG is not the latest release"
echo "PUBLISHED and verified: https://github.com/$REPO/releases/tag/$TAG"
