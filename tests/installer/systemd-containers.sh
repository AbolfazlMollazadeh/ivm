#!/usr/bin/env bash
# systemd.sh in one container per supported system, all at the same time.
# Optional: IVM_DOCKER_BUILD_ARGS (a proxy, for example), IVM_OLD_DIR (the
# downloaded files of the old release).
# Usage: tests/installer/systemd-containers.sh <unpacked-package-dir> <trust-root.pub> <old-tag> <evidence-dir> [image...]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd); PKG=$(realpath "$1"); TRUST=$(realpath "$2"); OLD=$3; mkdir -p "$4"; EV=$(realpath "$4"); shift 4
[ $# -gt 0 ] || set -- ubuntu:22.04 ubuntu:24.04 debian:12
one() {
  local n=ivm-test-${1//[:.]/-} rc
  # shellcheck disable=SC2086
  docker build -q ${IVM_DOCKER_BUILD_ARGS:-} -t "$n" - >/dev/null <<EOF || return 1
FROM $1
RUN apt-get update -q && DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends systemd systemd-sysv curl ca-certificates openssl python3 iproute2 procps >/dev/null
CMD ["/sbin/init"]
EOF
  docker rm -f "$n" >/dev/null 2>&1
  docker run -d --name "$n" --privileged --cgroupns=private --tmpfs /run --tmpfs /tmp \
    -v "$ROOT:/src:ro" -v "$PKG:/pkg:ro" -v "$TRUST:/trust.pub:ro" ${IVM_OLD_DIR:+-v "$IVM_OLD_DIR:/old:ro"} "$n" >/dev/null || return 1
  for _ in $(seq 60); do case "$(docker exec "$n" systemctl is-system-running 2>/dev/null)" in running|degraded) break ;; esac; sleep 0.5; done
  docker exec ${IVM_OLD_DIR:+-e IVM_OLD_DIR=/old} "$n" bash /src/tests/installer/systemd.sh /pkg /trust.pub "$OLD" /root/ev; rc=$?
  docker cp -q "$n:/root/ev" "$EV/${1//:/-}" 2>/dev/null
  docker rm -f "$n" >/dev/null 2>&1
  return $rc
}
pids=(); for i in "$@"; do (one "$i") >"$EV/${i//:/-}.txt" 2>&1 & pids+=($!); done
bad=0; for p in "${pids[@]}"; do wait "$p" || bad=1; done
for i in "$@"; do echo "== $i"; cat "$EV/${i//:/-}.txt"; done
exit $bad
