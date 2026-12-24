#!/bin/bash
# Installer acceptance tests for the root bootstrap installer.
#
#   tests/installer/run.sh RELEASE_DIR TEST_KEY
#
# RELEASE_DIR: output of packaging/build-release.sh signed with TEST_KEY (a
# throwaway Ed25519 key; never a release key). Runs as root in a disposable
# machine or container: it really installs IVM under /usr/local/lib/ivm,
# /etc/ivm and /var/lib/ivm and removes them again. Without systemd the
# service steps use --skip-systemd. Every run goes through process
# substitution, exactly like the public one-line command.
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
REL=$(cd "${1:?release dir}" && pwd); KEY=${2:?test key}
[ "$(id -u)" -eq 0 ] || { echo "run as root in a disposable environment" >&2; exit 2; }
T=$(mktemp -d); PORT=${IVM_TEST_PORT:-18443}; PASS=0; FAIL=0
openssl pkey -in "$KEY" -pubout -out "$T/pub.pem"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 -subj /CN=127.0.0.1 \
  -addext subjectAltName=IP:127.0.0.1 -keyout "$T/s.key" -out "$T/s.pem" 2>/dev/null
export CURL_CA_BUNDLE="$T/s.pem"
export IVM_INSTALL_API="https://127.0.0.1:$PORT/repos/AbolfazlMollazadeh/ivm" IVM_INSTALL_DL="https://127.0.0.1:$PORT/download"
S="$T/state"; mkdir -p "$S/dl"
python3 "$ROOT/tests/installer/mock_github.py" "$PORT" "$T/s.pem" "$T/s.key" "$S" & MOCK=$!
trap 'kill $MOCK 2>/dev/null; rm -rf "$T"' EXIT
sleep 1

TARBALL=$(basename "$(ls "$REL"/ivm-v*-linux-amd64.tar.gz)")
TAG=${TARBALL#ivm-}; TAG=${TAG%-linux-amd64.tar.gz}
publish() { # publish DIR TAG
  mkdir -p "$S/dl/$2"; cp "$1"/ivm-v*-linux-*.tar.gz "$1/SHA256SUMS" "$1/SHA256SUMS.sig" "$S/dl/$2/"; }
publish "$REL" "$TAG"
printf '[{"tag_name":"%s","prerelease":true}]' "$TAG" > "$S/releases.json"
# A copy of the installer with the TEST key pinned (exercises the pinned path).
cp "$ROOT/install.sh" "$T/install.sh"
FP=$(openssl pkey -pubin -in "$T/pub.pem" -outform DER | sha256sum | cut -d' ' -f1)
python3 - "$T/install.sh" "$(cat "$T/pub.pem")" "$FP" <<'PY'
import re, sys
p, pem, fp = sys.argv[1:]
s = open(p).read()
s = re.sub(r'PINNED_KEY_PEM="[^"]*"', 'PINNED_KEY_PEM="' + pem + '"', s, count=1)
s = re.sub(r'PINNED_KEY_SHA256="[^"]*"', 'PINNED_KEY_SHA256="' + fp + '"', s, count=1)
open(p, 'w').write(s)
PY
COMMON=(--lang en --no-setup --skip-systemd)
run() { bash <(cat "$T/install.sh") "${COMMON[@]}" "$@" </dev/null >"$T/out" 2>&1; }
expect() { # expect NAME CODE PATTERN [command...]
  local name=$1 want=$2 pat=$3; shift 3
  "$@"; local got=$?
  if { [ "$want" = 0 ] && [ $got -eq 0 ]; } || { [ "$want" != 0 ] && [ $got -ne 0 ]; }; then
    if grep -Eq -- "$pat" "$T/out"; then PASS=$((PASS+1)); echo "PASS $name"; return; fi
  fi
  FAIL=$((FAIL+1)); echo "FAIL $name (exit $got)"; tail -5 "$T/out" | sed 's/^/     /'
}
installed() { [ -x /usr/local/bin/ivm ]; }

# --- refusals before anything is installed
expect "invalid version" 1 "invalid version" run --version abc
expect "missing release" 1 "not published" run --version v9.9.9
expect "no stable release, no explicit choice" 1 "No stable release" run
expect "unsupported architecture" 1 "unsupported architecture" env IVM_INSTALL_TEST_MACHINE=riscv64 bash -c "$(declare -f run); T=$T; COMMON=(${COMMON[*]}); run --prerelease"
printf 'ID=fedora\nVERSION_ID=41\nPRETTY_NAME="Fedora 41"\n' > "$T/os"
expect "unsupported OS without confirmation" 1 "not a supported target" env IVM_INSTALL_TEST_OS_RELEASE="$T/os" bash -c "$(declare -f run); T=$T; COMMON=(${COMMON[*]}); run --prerelease"
mkdir -p "$T/bin"; for c in bash curl tar gzip sha256sum install useradd awk sed grep df setpriv prlimit cat mktemp chmod id uname date ldd head cut sort tail basename find cp rm mkdir tr du python3 env sleep; do ln -sf "$(command -v $c)" "$T/bin/$c" 2>/dev/null; done
expect "missing utility (openssl)" 1 "missing tools: openssl" env PATH="$T/bin" bash -c "$(declare -f run); T=$T; COMMON=(${COMMON[*]}); run --prerelease"
installed && echo "NOTE: IVM was already installed before the tests"

# --- the sudo re-run leaves no copy of the installer behind (unprivileged
# user, stand-in sudo; nothing runs as root here)
U="$T/unpriv"; mkdir -p "$U/bin" "$U/tmp"; echo keep > "$T/victim"; chmod 755 "$T" "$U" "$U/bin"
cp "$T/install.sh" "$U/install.sh"; chmod 644 "$U/install.sh" "$T/victim"
cat > "$U/bin/sudo" <<'FAKE'
#!/bin/bash
# sudo bash SCRIPT ARGS...
d=$(dirname "$2"); echo "handoff mode=$(stat -c %a "$d") args=${*:3}"
cmp -s "$2" "$IVM_T/unpriv/install.sh" && echo "same script"
case "$FAKE_SUDO" in
  fail) exit 7 ;;
  link) rm -f "$2"; ln -s "$IVM_T/victim" "$2"; ln -s "$IVM_T" "$d/dir"; exit 0 ;;
  int) kill -INT 0; sleep 5 ;;
esac
FAKE
chmod 755 "$U/bin/sudo"; chown -R 65534:65534 "$U/tmp"
handoff() { # handoff MODE: exit code of the unprivileged parent
  env IVM_T="$T" FAKE_SUDO="$1" TMPDIR="$U/tmp" PATH="$U/bin:$PATH" setsid -w \
    setpriv --reuid=65534 --regid=65534 --clear-groups bash "$U/install.sh" --yes --version v1.2.3 </dev/null >"$T/out" 2>&1
}
clean_handoff() { [ -z "$(ls -A "$U/tmp")" ] && [ "$(cat "$T/victim")" = keep ]; }
expect "sudo handoff passes the script and options" 0 "mode=700 args=--yes --version v1.2.3" handoff ok
check() { # check NAME CONDITION...
  local name=$1; shift
  if "$@"; then PASS=$((PASS+1)); echo "PASS $name"; else FAIL=$((FAIL+1)); echo "FAIL $name"; fi
}
same_and_clean() { grep -q "same script" "$T/out" && clean_handoff; }
code_and_clean() { local got=0; handoff "$1" || got=$?; [ "$got" -ne 0 ] && { [ -z "$2" ] || [ "$got" -eq "$2" ]; } && clean_handoff; }
link_and_clean() { handoff link || return 1; clean_handoff && [ -f "$T/install.sh" ]; }
check "sudo success leaves nothing" same_and_clean
check "sudo failure keeps its exit code, leaves nothing" code_and_clean fail 7
check "interruption leaves nothing" code_and_clean int ""
check "substituted links are not followed" link_and_clean

# --- integrity failures change nothing
cp "$S/dl/$TAG/$TARBALL" "$T/good.tgz"
printf 'x' >> "$S/dl/$TAG/$TARBALL"
expect "tampered package" 1 "CHECKSUM MISMATCH" run --prerelease
cp "$T/good.tgz" "$S/dl/$TAG/$TARBALL"
touch "$S/truncate"
expect "interrupted download" 1 "download of .* failed|CHECKSUM MISMATCH" run --prerelease
rm -f "$S/truncate"
mv "$S/dl/$TAG/SHA256SUMS.sig" "$T/sig"
expect "missing signature" 1 "SHA256SUMS.sig is not published" run --prerelease
openssl genpkey -algorithm ed25519 -out "$T/other.key" 2>/dev/null
openssl pkeyutl -sign -rawin -inkey "$T/other.key" -in "$S/dl/$TAG/SHA256SUMS" -out "$S/dl/$TAG/SHA256SUMS.sig"
expect "signature by another key" 1 "SIGNATURE VERIFICATION FAILED" run --prerelease
mv "$T/sig" "$S/dl/$TAG/SHA256SUMS.sig"
# Malicious archive: a symlink entry, correctly signed by the test key.
mkdir -p "$T/evil/ivm-$TAG-linux-amd64"; ln -s /etc/shadow "$T/evil/ivm-$TAG-linux-amd64/ivm"
tar -C "$T/evil" -czf "$T/evil.tgz" "ivm-$TAG-linux-amd64"
EV="$S/dl/v9.0.0-evil"; mkdir -p "$EV"; cp "$T/evil.tgz" "$EV/ivm-v9.0.0-evil-linux-amd64.tar.gz"
( cd "$EV" && sha256sum ivm-v9.0.0-evil-linux-amd64.tar.gz > SHA256SUMS && openssl pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS -out SHA256SUMS.sig )
mkdir -p "$T/evil/ivm-v9.0.0-evil-linux-amd64"; ln -s /etc/shadow "$T/evil/ivm-v9.0.0-evil-linux-amd64/ivm"
tar -C "$T/evil" -czf "$EV/ivm-v9.0.0-evil-linux-amd64.tar.gz" "ivm-v9.0.0-evil-linux-amd64"
( cd "$EV" && sha256sum ivm-v9.0.0-evil-linux-amd64.tar.gz > SHA256SUMS && openssl pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS -out SHA256SUMS.sig )
expect "archive with a symlink" 1 "unsafe archive" run --version v9.0.0-evil
installed && { FAIL=$((FAIL+1)); echo "FAIL something was installed by a refused run"; }

# --- dry run, then a real install through the pinned key
expect "dry run" 0 "Dry run complete" run --prerelease --dry-run
installed && { FAIL=$((FAIL+1)); echo "FAIL dry run installed files"; }
expect "fresh install (release candidate, explicit)" 0 "Installation completed" run --prerelease
expect "binary works" 0 "ivm " sh -c "/usr/local/bin/ivm --version >'$T/out'"
expect "test engine linked" 0 "shoes" sh -c "/usr/lib/ivm/shoes --version >'$T/out' 2>&1"
expect "service account and modes" 0 "ok" sh -c "id ivm >/dev/null && [ \"\$(stat -c %a /etc/ivm/config.toml)\" = 640 ] && [ \"\$(stat -c %U /var/lib/ivm)\" = ivm ] && echo ok >'$T/out'"

# --- configuration and history survive a reinstall; a backup is made first
sed -i 's/^label = .*/label = "Preserved label"/' /etc/ivm/config.toml
/usr/local/bin/ivm --config /etc/ivm/config.toml collect-once >/dev/null 2>&1
expect "reinstall keeps data" 0 "Pre-upgrade backup" run --prerelease --action reinstall
expect "configuration preserved" 0 "Preserved label" sh -c "cat /etc/ivm/config.toml >'$T/out'"
expect "history preserved" 0 "last success +[0-9]" sh -c "/usr/local/bin/ivm --config /etc/ivm/config.toml status >'$T/out' 2>&1; true"
expect "same version is not re-downloaded on update" 0 "already the newest" run --prerelease --action update

# --- downgrade refusal and rollback
OLD=v1.0.0-rc.0; OD="$T/old/ivm-$OLD-linux-amd64"; mkdir -p "$T/old"; tar -xzf "$T/good.tgz" -C "$T/old"
mv "$T/old/ivm-$TAG-linux-amd64" "$OD"; sed -i "s/\"version\": \"[^\"]*\"/\"version\": \"${OLD#v}\"/" "$OD/manifest.json"
( cd "$OD" && sed -i "/manifest.json/d" SHA256SUMS && sha256sum manifest.json >> SHA256SUMS && openssl pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS -out SHA256SUMS.sig )
tar -C "$T/old" -czf "$T/old/ivm-$OLD-linux-amd64.tar.gz" "ivm-$OLD-linux-amd64"
( cd "$T/old" && sha256sum "ivm-$OLD-linux-amd64.tar.gz" > SHA256SUMS && openssl pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS -out SHA256SUMS.sig )
publish "$T/old" "$OLD"
expect "update never downgrades" 1 "refusing to downgrade" run --version "$OLD" --action update
expect "explicit older reinstall" 0 "Installation completed" run --version "$OLD" --action reinstall --yes
expect "two releases installed" 0 "${OLD#v}" sh -c "/usr/local/bin/ivm release list >'$T/out' 2>&1"
expect "rollback to the newer release" 0 "${TAG#v}" sh -c "/usr/local/bin/ivm release rollback ${TAG#v} --yes >'$T/out' 2>&1; /usr/local/bin/ivm release list >>'$T/out' 2>&1"

# --- offline install
mkdir -p "$T/offline"; cp "$S/dl/$TAG/"* "$T/offline/"
expect "offline reinstall from verified files" 0 "Installation completed" run --offline "$T/offline" --action reinstall

# --- uninstall keeps data; purge needs a typed confirmation on a terminal
expect "purge refused without a terminal" 1 "needs a terminal" run --action purge
expect "uninstall keeps data" 0 "Kept /etc/ivm and /var/lib/ivm" run --action uninstall --yes
if [ -f /etc/ivm/config.toml ] && [ -d /var/lib/ivm ]; then PASS=$((PASS+1)); echo "PASS data kept after uninstall"; else FAIL=$((FAIL+1)); echo "FAIL data kept after uninstall"; fi
expect "reinstall over kept data" 0 "Installation completed" run --prerelease
expect "kept configuration reused" 0 "Preserved label" sh -c "cat /etc/ivm/config.toml >'$T/out'"
/usr/local/lib/ivm/uninstall.sh --purge >/dev/null 2>&1

echo "installer tests: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
