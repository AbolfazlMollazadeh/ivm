#!/usr/bin/env bash
# Network lab: client -- router -- server in private network namespaces.
# Checks route tracing and MTU discovery against a known path, once with a
# router that reports the smaller link and once with one that stays silent.
# Needs root and iproute2; touches no interface of the host.
#   usage: sudo tests/lab/run.sh TEST-BINARY
set -euo pipefail
bin="$(readlink -f "${1:?test binary}")"
id="ivmlab$$"
c="$id-c" r="$id-r" s="$id-s"
cleanup() { for n in "$c" "$r" "$s"; do ip netns del "$n" 2>/dev/null || true; done; }
trap cleanup EXIT
for n in "$c" "$r" "$s"; do
  ip netns add "$n"
  ip -n "$n" link set lo up
  # shellcheck disable=SC2016 # expanded by the inner shell
  ip netns exec "$n" sh -c 'echo 0 2147483647 > /proc/sys/net/ipv4/ping_group_range
    for f in /proc/sys/net/ipv6/conf/*/accept_dad; do echo 0 > "$f"; done' 2>/dev/null || true
done
ip -n "$c" link add c0 type veth peer name r0 netns "$r"
ip -n "$r" link add r1 type veth peer name s0 netns "$s"
# namespace interface address mtu
while read -r n i v4 v6 mtu; do
  ip -n "$n" addr add "$v4/24" dev "$i"
  ip -n "$n" -6 addr add "$v6/64" dev "$i" nodad 2>/dev/null || true
  ip -n "$n" link set "$i" mtu "$mtu" up
done <<EOF
$c c0 10.1.0.1 fd01::1 1500
$r r0 10.1.0.254 fd01::fe 1500
$r r1 10.2.0.254 fd02::fe 1300
$s s0 10.2.0.1 fd02::1 1300
EOF
ip -n "$c" route add default via 10.1.0.254
ip -n "$s" route add default via 10.2.0.254
v6=1
ip -n "$c" -6 route add default via fd01::fe 2>/dev/null || v6=0
ip -n "$s" -6 route add default via fd02::fe 2>/dev/null || v6=0
ip netns exec "$r" sh -c 'echo 1 > /proc/sys/net/ipv4/ip_forward
  echo 0 > /proc/sys/net/ipv4/icmp_ratelimit
  echo 1 > /proc/sys/net/ipv6/conf/all/forwarding' 2>/dev/null || true

check() {
  ip netns exec "$c" env IVM_LAB_HOST="$1" IVM_LAB_MTU=1300 ${2:+IVM_LAB_HOLE=1} \
    "$bin" probes::trace::tests::lab_path --ignored --exact --nocapture
}
echo "== router reports the smaller link"
check 10.2.0.1
if [ "$v6" = 1 ]; then check fd02::1; else echo "IPv6 not available here: not tested"; fi
echo "== router stays silent (black hole)"
ip netns exec "$r" iptables -A OUTPUT -p icmp --icmp-type fragmentation-needed -j DROP
ip -n "$c" route flush cache
check 10.2.0.1 hole
if [ "$v6" = 1 ]; then
  ip netns exec "$r" ip6tables -A OUTPUT -p icmpv6 --icmpv6-type packet-too-big -j DROP
  ip -n "$c" -6 route flush cache
  check fd02::1 hole
fi
echo "network lab: ok"
