#!/usr/bin/env bash
# IVM — Intelligent VPN Monitor: bootstrap installer.
#
#   bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
#
# Finds the right signed release on GitHub, verifies it with the release key
# pinned below, and runs the verified package installer. Run it again to
# update, reinstall, repair, roll back or uninstall.
#
# Options:
#   --version vX.Y.Z      install this exact release (stable or pre-release)
#   --prerelease          allow the newest pre-release when no stable exists
#   --offline DIR         install from verified local files (tarball,
#                         SHA256SUMS, SHA256SUMS.sig) without downloading
#   --trust-root FILE     use this Ed25519 public key instead of the pinned one
#                         (its fingerprint is shown and must be confirmed)
#   --action ACTION       install | update | reinstall | repair | rollback |
#                         uninstall | purge   (default: ask when installed)
#   --lang en|fa          installer language (default: ask)
#   --yes                 answer yes to confirmations (never to purge)
#   --no-setup            do not offer the setup wizard
#   --skip-systemd        install files only (hosts without systemd)
#   --dry-run             check and verify everything, change nothing
#   -h, --help            this help
set -Eeuo pipefail
umask 077

REPO="AbolfazlMollazadeh/ivm"
API="${IVM_INSTALL_API:-https://api.github.com/repos/$REPO}"
DL="${IVM_INSTALL_DL:-https://github.com/$REPO/releases/download}"
RAW_INSTALLER="https://raw.githubusercontent.com/$REPO/main/install.sh"
PREFIX=/usr/local/lib/ivm
BIN=/usr/local/bin/ivm

# ---------------------------------------------------------------------------
# Pinned release key (Ed25519, PEM). The private half is kept offline by the
# project owner. A key downloaded next to a release is never trusted by
# itself: it must match this one (or a key given with --trust-root).
# Empty until the owner publishes the first signed release.
PINNED_KEY_PEM="-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAw4q+6h2pJKx3KLi1wsYm8R3qdmtN2tK/Exah3XQXoZM=
-----END PUBLIC KEY-----"
PINNED_KEY_SHA256="324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da"
# ---------------------------------------------------------------------------

HELP=0 VERSION_REQ="" ALLOW_PRE=0 OFFLINE="" TRUST="" ACTION="" LANG_SEL="" YES=0
NO_SETUP=0 SKIP_SYSTEMD=0 DRY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION_REQ="${2:-}"; shift 2 ;;
    --prerelease|--rc) ALLOW_PRE=1; shift ;;
    --offline) OFFLINE="${2:-}"; shift 2 ;;
    --trust-root) TRUST="${2:-}"; shift 2 ;;
    --action) ACTION="${2:-}"; shift 2 ;;
    --lang) LANG_SEL="${2:-}"; shift 2 ;;
    --yes|-y) YES=1; shift ;;
    --no-setup) NO_SETUP=1; shift ;;
    --skip-systemd) SKIP_SYSTEMD=1; shift ;;
    --dry-run) DRY=1; shift ;;
    -h|--help) HELP=1; shift ;;
    *) echo "ivm-install: unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done

if [ "$HELP" -eq 1 ]; then
  cat <<'USAGE'
IVM installer: bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) [options]
  --version vX.Y.Z   install this exact release      --prerelease   allow a release candidate
  --offline DIR      install from verified local files (tarball, SHA256SUMS, SHA256SUMS.sig)
  --trust-root FILE  use this Ed25519 public key (fingerprint shown, confirmation needed)
  --action A         install|update|reinstall|repair|rollback|uninstall|purge
  --lang en|fa       language          --yes          confirm (never purge)
  --no-setup         skip the setup wizard            --skip-systemd install files only
  --dry-run          verify everything, change nothing
USAGE
  exit 0
fi

# ------------------------------------------------------------------ terminal
TTY=""
if [ -r /dev/tty ] && [ -w /dev/tty ] && (exec </dev/tty) 2>/dev/null; then TTY=/dev/tty; fi
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
  if [ "${COLORTERM:-}" = truecolor ] || [ "${COLORTERM:-}" = 24bit ]; then
    GOLD=$'\e[38;2;212;175;55m' BRIGHT=$'\e[38;2;255;191;36m' CHAMP=$'\e[38;2;245;217;142m'
  else
    GOLD=$'\e[38;5;178m' BRIGHT=$'\e[38;5;220m' CHAMP=$'\e[38;5;223m'
  fi
  GREEN=$'\e[32m' RED=$'\e[31m' YELLOW=$'\e[33m' DIM=$'\e[2m' BOLD=$'\e[1m' NC=$'\e[0m'
else
  GOLD="" BRIGHT="" CHAMP="" GREEN="" RED="" YELLOW="" DIM="" BOLD="" NC=""
fi
case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
  *UTF-8*|*utf8*|*UTF8*) OK="✓" BAD="✗" WRN="!" DOT="•" LINE="────────────────────────────────────────" ;;
  *) OK="ok" BAD="x" WRN="!" DOT="-" LINE="----------------------------------------" ;;
esac

L=en
t() { # t KEY -> message in the selected language
  local k="$1"
  if [ "$L" = fa ]; then
    case "$k" in
      title) echo "نصب‌کننده IVM" ;;
      os) echo "شناسایی سیستم‌عامل" ;; arch) echo "بررسی معماری پردازنده" ;;
      req) echo "بررسی پیش‌نیازهای سیستم" ;; find) echo "یافتن آخرین نسخه" ;;
      dl) echo "دریافت IVM" ;; sig) echo "بررسی امضای نسخه" ;; sum) echo "بررسی چک‌سام‌ها" ;;
      ext) echo "باز کردن امن بسته" ;; inst) echo "نصب اجزای اجرایی و سرویس‌ها" ;;
      health) echo "بررسی سلامت سرویس" ;; finished) echo "نصب کامل شد" ;;
      root) echo "این نصب به دسترسی root نیاز دارد." ;;
      installed) echo "IVM از قبل نصب است" ;; choose) echo "یک گزینه را انتخاب کنید" ;;
      menu) echo "۱ به‌روزرسانی  ۲ نصب دوباره  ۳ تعمیر  ۴ بازگشت به نسخه قبل  ۵ حذف نصب  ۰ لغو" ;;
      setup) echo "راه‌انداز اولیه اکنون اجرا شود؟" ;;
      cancel) echo "لغو شد. چیزی تغییر نکرد." ;;
      nostable) echo "هنوز هیچ نسخه پایدار منتشر نشده است." ;;
      usepre) echo "نسخه پیش‌انتشار (نامزد انتشار) نصب شود؟ این نسخه پایدار نیست." ;;
      purgeq) echo "برای حذف دائمی پیکربندی و همه داده‌ها عبارت DELETE را بنویسید" ;;
      *) echo "$k" ;;
    esac
  else
    case "$k" in
      title) echo "IVM installer" ;;
      os) echo "Detecting operating system" ;; arch) echo "Checking architecture" ;;
      req) echo "Checking system requirements" ;; find) echo "Finding the release" ;;
      dl) echo "Downloading IVM" ;; sig) echo "Verifying release signature" ;; sum) echo "Verifying checksums" ;;
      ext) echo "Extracting the verified package" ;; inst) echo "Installing runtime components and services" ;;
      health) echo "Checking service health" ;; finished) echo "Installation completed" ;;
      root) echo "Installing IVM needs root." ;;
      installed) echo "IVM is already installed" ;; choose) echo "Choose an option" ;;
      menu) echo "1 Update  2 Reinstall  3 Repair  4 Roll back  5 Uninstall  0 Cancel" ;;
      setup) echo "Run the setup wizard now?" ;;
      cancel) echo "Cancelled. Nothing was changed." ;;
      nostable) echo "No stable release has been published yet." ;;
      usepre) echo "Install the newest pre-release (release candidate)? It is not a stable release." ;;
      purgeq) echo "Type DELETE to permanently remove the configuration and all monitoring data" ;;
      *) echo "$k" ;;
    esac
  fi
}

STEP_NO=0
step() { STEP_NO=$((STEP_NO + 1)); printf '%s %s%2d%s %s … ' "${GOLD}${DOT}${NC}" "$DIM" "$STEP_NO" "$NC" "$1"; }
ok() { printf '%s%s%s%s\n' "$GREEN" "$OK" "${1:+ $1}" "$NC"; }
warn() { printf '%s%s %s%s\n' "$YELLOW" "$WRN" "$*" "$NC" >&2; }
die() { printf '\n%s%s %s%s\n' "$RED" "$BAD" "$*" "$NC" >&2; exit 1; }
info() { printf '  %s\n' "$*"; }

ask() { # ask PROMPT DEFAULT -> answer (default when no terminal)
  local a=""
  if [ -n "$TTY" ]; then printf '%s%s%s [%s]: ' "$BRIGHT" "$1" "$NC" "$2" >"$TTY"; IFS= read -r a <"$TTY" || a=""; fi
  printf '%s' "${a:-$2}"
}
confirm_explicit() { # like confirm, but --yes does not answer it (unstable releases)
  [ -z "$TTY" ] && return 1
  case "$(ask "$1 (y/n)" n)" in y|Y|yes|YES|بله|آره) return 0 ;; *) return 1 ;; esac
}
confirm() { # confirm PROMPT -> 0 when yes
  [ "$YES" -eq 1 ] && return 0
  [ -z "$TTY" ] && return 1
  case "$(ask "$1 (y/n)" n)" in y|Y|yes|YES|بله|آره) return 0 ;; *) return 1 ;; esac
}

banner() {
  printf '\n%s' "$GOLD"
  cat <<'ART'
   ___ __   __ __  __
  |_ _|\ \ / /|  \/  |
   | |  \ V / | |\/| |
  |___|  \_/  |_|  |_|
ART
  printf '%s%s  INTELLIGENT VPN MONITOR%s\n' "$NC" "$CHAMP$BOLD" "$NC"
  printf '%s  %s%s\n\n' "$GOLD" "$LINE" "$NC"
}

# ------------------------------------------------------------- temp & cleanup
WORK=""
cleanup() { [ -n "$WORK" ] && rm -rf -- "$WORK"; }
trap cleanup EXIT
trap 'die "interrupted; nothing was installed beyond the steps shown"' INT TERM

# ------------------------------------------------------------------ privileges
if [ "$(id -u)" -ne 0 ]; then
  command -v sudo >/dev/null 2>&1 || die "$(t root) Run: sudo bash <(curl -fsSL $RAW_INSTALLER)"
  # Under process substitution there is no file to re-run: fetch a copy and
  # re-run it with sudo, passing the same options.
  self=$(mktemp)
  if [ -f "${BASH_SOURCE[0]:-}" ] && [ "${BASH_SOURCE[0]}" != /dev/stdin ] && [[ "${BASH_SOURCE[0]}" != /dev/fd/* ]] && [[ "${BASH_SOURCE[0]}" != /proc/* ]]; then
    cp -- "${BASH_SOURCE[0]}" "$self"
  else
    curl -fsSL --proto '=https' --retry 3 --connect-timeout 15 "$RAW_INSTALLER" -o "$self" || die "could not fetch the installer for sudo"
  fi
  chmod 0644 "$self"
  exec sudo bash "$self" "$@"
fi

# ------------------------------------------------------------------ language
# Asked once: an existing installation keeps the language saved by `ivm`.
SAVED_LANG=$(sed -n '1s/^\(en\|fa\)$/\1/p' /etc/ivm/language 2>/dev/null || true)
if [ -n "$LANG_SEL" ]; then L="$LANG_SEL"
elif [ -n "$SAVED_LANG" ]; then L="$SAVED_LANG"
elif [ -n "$TTY" ]; then
  printf '%s1%s English   %s2%s فارسی\n' "$BRIGHT" "$NC" "$BRIGHT" "$NC" >"$TTY"
  case "$(ask "Language / زبان" 1)" in 2|۲|fa) L=fa ;; *) L=en ;; esac
fi
banner
printf '%s%s%s\n\n' "$BOLD" "$(t title)" "$NC"

# ------------------------------------------------------------------ system
step "$(t os)"
[ "$(uname -s)" = Linux ] || die "IVM runs on Linux only."
OS_RELEASE="${IVM_INSTALL_TEST_OS_RELEASE:-/etc/os-release}"   # test hook
[ -r "$OS_RELEASE" ] || die "cannot read /etc/os-release"
# shellcheck disable=SC1090
. "$OS_RELEASE"
OS_ID="${ID:-unknown}" OS_VER="${VERSION_ID:-unknown}"
case "$OS_ID:$OS_VER" in
  ubuntu:22.04|ubuntu:24.04|debian:12) ok "${PRETTY_NAME:-$OS_ID $OS_VER}" ;;
  debian:13) ok "${PRETTY_NAME:-Debian 13}"; warn "Debian 13 is expected to work but is not yet verified." ;;
  *) ok "${PRETTY_NAME:-$OS_ID $OS_VER}"
     warn "This system is not a supported target (Ubuntu 22.04/24.04, Debian 12)."
     confirm "Continue anyway?" || die "$(t cancel)" ;;
esac

step "$(t arch)"
case "${IVM_INSTALL_TEST_MACHINE:-$(uname -m)}" in
  x86_64|amd64) ARCH=amd64 ;;
  aarch64|arm64) ARCH=arm64 ;;
  *) die "unsupported architecture ${IVM_INSTALL_TEST_MACHINE:-$(uname -m)}; IVM builds exist for amd64 and arm64" ;;
esac
ok "$ARCH"

step "$(t req)"
missing=""
for c in curl tar gzip sha256sum openssl install useradd awk sed grep df setpriv prlimit; do
  command -v "$c" >/dev/null 2>&1 || missing="$missing $c"
done
if [ -n "$missing" ]; then
  printf '\n'
  warn "missing tools:$missing"
  if command -v apt-get >/dev/null 2>&1 && confirm "Install them with apt-get (curl, tar, gzip, coreutils, openssl, passwd, util-linux)?"; then
    [ "$DRY" -eq 1 ] && die "dry run: required tools are missing"
    if ! { DEBIAN_FRONTEND=noninteractive apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl tar gzip coreutils openssl passwd util-linux >/dev/null; }; then
      die "apt-get could not install the missing tools"
    fi
  else
    die "install the missing tools and run the installer again"
  fi
fi
if [ "$SKIP_SYSTEMD" -eq 0 ] && [ ! -d /run/systemd/system ]; then
  die "systemd is not running. Use --skip-systemd to install files only and supervise 'ivm run' yourself."
fi
for d in /usr/local /var/lib /tmp; do
  free=$(df -Pk "$d" | awk 'NR==2 {print $4}')
  [ "${free:-0}" -ge 204800 ] || die "less than 200 MiB free on $d"
done
HOST_GLIBC=$(ldd --version 2>/dev/null | head -1 | grep -o '[0-9]\+\.[0-9]\+$' || true)
[ "$(date -u +%Y)" -ge 2025 ] || die "the system clock looks wrong ($(date -u)); fix it first"
ok "glibc ${HOST_GLIBC:-unknown}"

CUR=""
if [ -x "$BIN" ]; then CUR=$("$BIN" --version 2>/dev/null | awk '{print $2}' || true); fi

# semver comparison: prints -1, 0 or 1 (pre-releases sort before releases)
vercmp() {
  local a="${1#v}" b="${2#v}" ac bc ap bp
  ac="${a%%-*}" bc="${b%%-*}"; ap=""; bp=""
  [ "$a" != "$ac" ] && ap="${a#*-}"; [ "$b" != "$bc" ] && bp="${b#*-}"
  if [ "$ac" != "$bc" ]; then
    [ "$(printf '%s\n%s\n' "$ac" "$bc" | sort -V | head -1)" = "$ac" ] && echo -1 || echo 1; return
  fi
  if [ "$ap" = "$bp" ]; then echo 0; elif [ -z "$ap" ]; then echo 1; elif [ -z "$bp" ]; then echo -1
  else [ "$(printf '%s\n%s\n' "$ap" "$bp" | sort -V | head -1)" = "$ap" ] && echo -1 || echo 1; fi
}

# ------------------------------------------------------------------ existing
if [ -n "$CUR" ] && [ -z "$ACTION" ]; then
  printf '\n%s%s: %s%s\n' "$BOLD" "$(t installed)" "$CUR" "$NC"
  if [ -z "$TTY" ] && [ "$YES" -eq 0 ]; then die "no terminal to ask; pass --action update|reinstall|repair|rollback|uninstall"; fi
  printf '  %s\n' "$(t menu)"
  case "$(ask "$(t choose)" 1)" in
    1|۱) ACTION=update ;; 2|۲) ACTION=reinstall ;; 3|۳) ACTION=repair ;;
    4|۴) ACTION=rollback ;; 5|۵) ACTION=uninstall ;; *) info "$(t cancel)"; exit 0 ;;
  esac
fi
[ -n "$ACTION" ] || ACTION=install

case "$ACTION" in
  rollback)
    [ -n "$CUR" ] || die "IVM is not installed"
    "$BIN" release list || true
    target=$(ask "Version to roll back to" "")
    [ -n "$target" ] || die "$(t cancel)"
    [ "$DRY" -eq 1 ] && { info "dry run: would roll back to $target"; exit 0; }
    exec "$BIN" release rollback "$target" ;;
  uninstall|purge)
    [ -x "$PREFIX/uninstall.sh" ] || die "uninstaller not found at $PREFIX/uninstall.sh"
    if [ "$ACTION" = purge ]; then
      [ -n "$TTY" ] || die "purging needs a terminal for the confirmation"
      [ "$(ask "$(t purgeq)" "")" = DELETE ] || die "$(t cancel)"
      [ "$DRY" -eq 1 ] && { info "dry run: would uninstall and purge"; exit 0; }
      exec "$PREFIX/uninstall.sh" --purge
    fi
    confirm "Uninstall IVM? Configuration and monitoring data are kept." || die "$(t cancel)"
    [ "$DRY" -eq 1 ] && { info "dry run: would uninstall"; exit 0; }
    exec "$PREFIX/uninstall.sh" ;;
  install|update|reinstall|repair) ;;
  *) die "unknown action $ACTION" ;;
esac

WORK=$(mktemp -d /tmp/ivm-install.XXXXXXXX)
chmod 0700 "$WORK"

fetch() { # fetch URL OUT -> bounded retries, HTTPS only, fails on HTTP errors
  curl -fSL --proto '=https' --tlsv1.2 --retry 3 --retry-delay 2 --retry-connrefused \
       --connect-timeout 15 --max-time 900 -o "$2" "$1" 2>"$WORK/curl.err"
}

# ------------------------------------------------------------------ release
step "$(t find)"
TAG=""
if [ -n "$OFFLINE" ]; then
  [ -d "$OFFLINE" ] || die "offline directory not found: $OFFLINE"
  TAR=$(find "$OFFLINE" -maxdepth 1 -name "ivm-v*-linux-$ARCH.tar.gz" | sort -V | tail -1)
  [ -n "$TAR" ] || die "no ivm-v*-linux-$ARCH.tar.gz in $OFFLINE"
  TAG=$(basename "$TAR" | sed "s/^ivm-\(v[^/]*\)-linux-$ARCH\.tar\.gz$/\1/")
  ok "$TAG (offline)"
elif [ -n "$VERSION_REQ" ]; then
  TAG="v${VERSION_REQ#v}"
  case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) die "invalid version '$VERSION_REQ' (expected vX.Y.Z or vX.Y.Z-rc.N)";; esac
  ok "$TAG (requested)"
else
  if fetch "$API/releases/latest" "$WORK/latest.json"; then
    TAG=$(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$WORK/latest.json" | head -1)
  elif grep -q ' 404' "$WORK/curl.err"; then
    TAG=""
  else
    # API limit or outage: the release page redirect names the latest stable tag.
    loc=$(curl -fsSI --proto '=https' --max-time 30 "https://github.com/$REPO/releases/latest" 2>/dev/null | tr -d '\r' | sed -n 's/^[Ll]ocation: .*\/tag\/\(.*\)$/\1/p' | tail -1 || true)
    TAG="$loc"
  fi
  if [ -z "$TAG" ]; then
    printf '\n'; warn "$(t nostable)"
    fetch "$API/releases?per_page=20" "$WORK/all.json" || die "could not read the release list ($(tail -1 "$WORK/curl.err"))"
    PRE=$(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$WORK/all.json" | head -1)
    [ -n "$PRE" ] || die "no IVM release has been published yet. See https://github.com/$REPO/releases"
    if [ "$ALLOW_PRE" -eq 1 ] || confirm_explicit "$(t usepre) ($PRE)"; then TAG="$PRE"; else die "$(t cancel) To choose explicitly: --prerelease or --version $PRE"; fi
  fi
  ok "$TAG"
fi
VER="${TAG#v}"
case "$VER" in *-*) [ "$ALLOW_PRE" -eq 1 ] || [ -n "$VERSION_REQ" ] || [ -n "$OFFLINE" ] || confirm_explicit "$(t usepre)" || die "$(t cancel)" ;; esac

if [ -n "$CUR" ]; then
  c=$(vercmp "$VER" "$CUR")
  if [ "$ACTION" = update ] && [ "$c" = 0 ]; then info "IVM $CUR is already the newest release."; exit 0; fi
  if [ "$c" = -1 ]; then
    warn "$TAG is older than the installed $CUR."
    [ "$ACTION" = install ] || [ "$ACTION" = update ] && die "refusing to downgrade; use --action rollback or --action reinstall --version $TAG"
    confirm "Install the older release $TAG over $CUR?" || die "$(t cancel)"
  fi
fi

# ------------------------------------------------------------------ download
NAME="ivm-$TAG-linux-$ARCH"
if [ -n "$OFFLINE" ]; then
  step "$(t dl)"
  for f in "$NAME.tar.gz" SHA256SUMS SHA256SUMS.sig; do
    [ -f "$OFFLINE/$f" ] || die "missing $f in $OFFLINE"; cp -- "$OFFLINE/$f" "$WORK/$f"
  done
  ok "local files"
else
  step "$(t dl)"
  for f in SHA256SUMS SHA256SUMS.sig "$NAME.tar.gz"; do
    fetch "$DL/$TAG/$f" "$WORK/$f" || {
      if grep -q ' 404' "$WORK/curl.err"; then die "$f is not published for $TAG (is $ARCH built for this release?)"; fi
      die "download of $f failed after retries: $(tail -1 "$WORK/curl.err")"; }
  done
  ok "$(du -h "$WORK/$NAME.tar.gz" | cut -f1)"
fi

# ------------------------------------------------------------------ verify
step "$(t sig)"
KEY="$WORK/trusted.pub"
if [ -n "$TRUST" ]; then
  [ -f "$TRUST" ] || die "trust root not found: $TRUST"
  cp -- "$TRUST" "$KEY"
  fp=$(openssl pkey -pubin -in "$KEY" -outform DER 2>/dev/null | sha256sum | cut -d' ' -f1) || die "not a public key: $TRUST"
  printf '\n'; info "Trust root fingerprint (SHA-256): $fp"
  [ "$fp" = "$PINNED_KEY_SHA256" ] || confirm "This key is not the pinned IVM release key. Trust it?" || die "$(t cancel)"
elif [ -n "$PINNED_KEY_PEM" ]; then
  printf '%s\n' "$PINNED_KEY_PEM" > "$KEY"
  fp=$(openssl pkey -pubin -in "$KEY" -outform DER | sha256sum | cut -d' ' -f1)
  [ "$fp" = "$PINNED_KEY_SHA256" ] || die "the pinned key in this installer is inconsistent; refusing"
else
  die "this installer has no pinned release key yet, so no release can be verified. Use --trust-root with the key fingerprint published by the project owner."
fi
openssl pkeyutl -verify -rawin -pubin -inkey "$KEY" -in "$WORK/SHA256SUMS" -sigfile "$WORK/SHA256SUMS.sig" >/dev/null 2>&1 \
  || die "SIGNATURE VERIFICATION FAILED for SHA256SUMS. Nothing was installed."
ok

step "$(t sum)"
line=$(grep -E "^[0-9a-f]{64}  $NAME\.tar\.gz$" "$WORK/SHA256SUMS" || true)
[ -n "$line" ] || die "SHA256SUMS does not list $NAME.tar.gz"
( cd "$WORK" && printf '%s\n' "$line" | sha256sum --strict -c - >/dev/null 2>&1 ) \
  || die "CHECKSUM MISMATCH for $NAME.tar.gz (incomplete or modified download). Nothing was installed."
ok

step "$(t ext)"
# Only plain files and directories inside one top directory; no links,
# devices, absolute paths or '..'.
tar -tvzf "$WORK/$NAME.tar.gz" > "$WORK/list" 2>/dev/null || die "the archive is damaged"
awk -v top="$NAME" '
  { t = substr($1,1,1); p = $NF
    if (t != "-" && t != "d") { print "entry type " t " for " p; bad=1 }
    if (p ~ /^\// || p ~ /(^|\/)\.\.(\/|$)/) { print "unsafe path " p; bad=1 }
    if (p != top && p != top "/" && index(p, top "/") != 1) { print "outside " top ": " p; bad=1 } }
  END { exit bad }' "$WORK/list" >"$WORK/tarcheck" || die "unsafe archive: $(head -1 "$WORK/tarcheck")"
mkdir -p "$WORK/x"
tar -xzf "$WORK/$NAME.tar.gz" -C "$WORK/x" --no-same-owner --no-overwrite-dir
PKG="$WORK/x/$NAME"
if [ ! -f "$PKG/install.sh" ] || [ ! -f "$PKG/manifest.json" ]; then die "the package is incomplete"; fi
ok

if [ "$DRY" -eq 1 ]; then
  dargs=(--trust-root "$KEY" --dry-run)
  [ "$SKIP_SYSTEMD" -eq 1 ] && dargs+=(--skip-systemd)
  bash "$PKG/install.sh" "${dargs[@]}" || die "package checks failed"
  info "Dry run complete: $TAG for $ARCH verified. Nothing was changed."
  exit 0
fi

# ------------------------------------------------------------------ install
step "$(t inst)"
printf '\n'
args=(--trust-root "$KEY")
[ "$SKIP_SYSTEMD" -eq 1 ] && args+=(--skip-systemd)
# pipefail: a failure of the package installer fails this pipeline.
bash "$PKG/install.sh" "${args[@]}" 2>&1 | sed 's/^/    /' \
  || die "the package installer reported an error (see above). The previous installation is unchanged or was restored."
# Keep a verified copy of this bootstrap installer for `ivm` updates.
install -m 0755 "$PKG/ivm-install.sh" "$PREFIX/ivm-install.sh" 2>/dev/null || true

if [ "$SKIP_SYSTEMD" -eq 0 ]; then
  step "$(t health)"
  for _ in 1 2 3 4 5; do systemctl is-active --quiet ivm.service && break; sleep 1; done
  systemctl is-active --quiet ivm.service || die "ivm.service is not running: systemctl status ivm"
  "$BIN" status >/dev/null 2>&1 || true
  ok "ivm.service active"
fi

# Remember the language for `sudo ivm` (never asked again).
"$BIN" language "$L" >/dev/null 2>&1 || true

printf '\n%s%s %s — IVM %s%s\n' "$GREEN$BOLD" "$OK" "$(t finished)" "$VER" "$NC"

# Fresh installations offer the web panel (public address, secret path,
# login code and HTTPS are configured automatically). Updates keep the
# existing panel settings untouched.
if [ "$NO_SETUP" -eq 0 ] && [ -n "$TTY" ] && [ "$ACTION" = install ] && [ "$SKIP_SYSTEMD" -eq 0 ]; then
  eargs=(--lang "$L" web enable --install)
  [ "$YES" -eq 1 ] && eargs+=(--yes)
  # The setup wizard talks to the operator's terminal: reading and writing it is intended.
  # shellcheck disable=SC2094
  "$BIN" "${eargs[@]}" <"$TTY" >"$TTY" 2>&1 || warn "the web panel was not enabled; open sudo ivm > Web Panel to retry"
else
  PANEL_URL=$("$BIN" web url 2>/dev/null || true)
  printf '%s  %s%s\n' "$GOLD" "$LINE" "$NC"
  info "Management:     sudo ivm"
  if [ -n "$PANEL_URL" ]; then info "Web panel:      $PANEL_URL"; else info "Web panel:      sudo ivm > Web Panel"; fi
  info "Logs:           journalctl -u ivm -f"
fi
printf '\n'
