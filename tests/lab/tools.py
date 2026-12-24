#!/usr/bin/env python3
"""The network tools, followed routes and the gateway check, from a Mother and
from a node, against known answers.

Mother, node and destination are three private networks behind one router. The
link to the destination carries packets of up to 1300 bytes. Counters at the
destination show that a tool sent only the kind of packets it is there for.

  sudo unshare -nm tests/lab/tools.py IVM-BINARY   (5 minutes)
"""
import http.cookiejar, json, os, socket, ssl, subprocess, sys, tempfile, time
import urllib.error, urllib.request

BIN = os.path.realpath(sys.argv[1])
W = tempfile.mkdtemp()
BASE, PIN = "/IvmToolsLab0001", "01258947"
MOTHER, GOOD, SILENT = "10.91.0.1", "10.91.2.1", "10.91.2.3"
fails = 0


def sh(*a, **k):
    return subprocess.run(a, check=True, capture_output=True, text=True, **k).stdout


def check(name, good, detail=""):
    global fails
    print(f"{'ok  ' if good else 'FAIL'}  {name}" + ("" if good else f": {str(detail)[:900]}"), flush=True)
    fails += not good


CLASSES = {"icmp": ("-p", "icmp"), "tcp": ("-p", "tcp"), "udp": ("-p", "udp")}


def seen():
    """Which kinds of packets reached the destination since the last call."""
    out = sh(*ns(S), "iptables", "-L", "SEEN", "-v", "-x", "-n", "-Z").splitlines()[2:]
    return {k for k, l in zip(CLASSES, out) if int(l.split()[0])}


# -------------------------------------------------------------------- Mother
def client():
    jar = http.cookiejar.CookieJar()
    o = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(jar),
                                    urllib.request.HTTPSHandler(context=ssl.create_default_context(cafile=f"{W}/m/tls/lab-ca.pem")))
    me = {"csrf": ""}

    def call(method, path, body=None):
        r = urllib.request.Request(f"https://{MOTHER}:20911{BASE}/api/v1/{path}", method=method, data=None if body is None else json.dumps(body).encode(),
                                   headers={"Origin": f"https://{MOTHER}:20911", "Content-Type": "application/json", "X-CSRF-Token": me["csrf"]})
        try:
            x = o.open(r, timeout=20)
            return x.status, json.loads(x.read() or b"null")
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read() or b"null")

    me["csrf"] = call("POST", "auth/login", {"pin": PIN})[1]["csrf"]
    return call


starts = []


def pace():
    """Stay below the limits of the server: they are tested at the end."""
    while len([t for t in starts if t > time.time() - 61]) >= 18:
        time.sleep(1)
    # The monitors that approve the destinations run on the full hour.
    while not 75 < time.time() % 3600 < 3530:
        time.sleep(1)
    starts.append(time.time())


def run(source, tool, target):
    pace()
    seen()
    code, x = users[len(starts) % 2]("POST", "tools", {"source": source, "run": {"tool": tool, "target": target}})
    if code != 202:
        return {"code": code, "message": x.get("message", "")}
    began = time.time()
    while time.time() - began < 90:
        v = api("GET", f"tools/{x['id']}")[1]
        if v["state"] not in ("queued", "running"):
            r = v["report"] or {}
            time.sleep(0.2)
            return {"code": code, "state": v["state"], "error": v["error"], "verdict": r.get("verdict"), "summary": r.get("summary", ""), "path": r.get("path"),
                    "all": json.dumps(r), "seen": seen(), "took": time.time() - began}
        time.sleep(0.3)
    return {"code": code, "state": "no result"}


procs = []
ns = lambda p: ("nsenter", "-t", str(p.pid), "-n")
try:
    R, S, N = (subprocess.Popen(["unshare", "-n", "sleep", "3600"]) for _ in range(3))
    procs += [R, S, N]
    time.sleep(0.5)
    sh("ip", "link", "set", "lo", "up")
    hop = lambda i: f"10.91.{i}.254"
    v6 = os.path.exists("/proc/net/if_inet6")
    for i, end, p, mtu in ((0, "m0", None, 1500), (2, "s0", S, 1300), (3, "n0", N, 1500)):
        x = ns(p) if p else ()
        sh("ip", "link", "add", end, "type", "veth", "peer", "name", f"r{i}")
        sh("ip", "link", "set", f"r{i}", "netns", str(R.pid))
        if p:
            sh("ip", "link", "set", end, "netns", str(p.pid))
        sh(*x, "sh", "-c", "ip link set lo up; echo '0 2147483647' > /proc/sys/net/ipv4/ping_group_range")
        for y, dev, a in ((x, end, 1), (ns(R), f"r{i}", 254)):
            sh(*y, "ip", "addr", "add", f"10.91.{i}.{a}/24", "dev", dev)
            sh(*y, "ip", "link", "set", dev, "mtu", str(mtu), "up")
            if v6:
                sh(*y, "ip", "-6", "addr", "add", f"fd91:{i}::{a:x}/64", "dev", dev, "nodad")
        sh(*x, "ip", "route", "add", "default", "via", hop(i))
        if v6:
            sh(*x, "ip", "-6", "route", "add", "default", "via", f"fd91:{i}::fe")
    sh(*ns(R), "sh", "-c", "echo 1 > /proc/sys/net/ipv4/ip_forward; echo 0 > /proc/sys/net/ipv4/icmp_ratelimit" + ("; echo 1 > /proc/sys/net/ipv6/conf/all/forwarding" if v6 else ""))
    sh(*ns(S), "ip", "addr", "add", f"{SILENT}/24", "dev", "s0")
    sh(*ns(S), "iptables", "-N", "SEEN")
    for a in CLASSES.values():
        sh(*ns(S), "iptables", "-A", "SEEN", *a, "-j", "RETURN")
    for a in (("-j", "SEEN"), ("-d", SILENT, "-j", "DROP")):
        sh(*ns(S), "iptables", "-A", "INPUT", *a)

    m, n = ["--config", f"{W}/m.toml"], ["--config", f"{W}/n.toml"]
    sh(BIN, *m, "init", "--state-dir", f"{W}/m")
    sh("sed", "-i", r"/^\[collection\]/a default_monitors = false", f"{W}/m.toml")  # nothing public here
    sh(BIN, *m, "web", "setup", "--bind", MOTHER, "--port", "20911", "--public-host", MOTHER, "--allow", "10.91.0.0/16", "--tls", "lab", "--panel-path", BASE[1:], "--yes")
    sh("script", "-qec", f"{BIN} --config {W}/m.toml auth reset --custom", "/dev/null", input=f"{PIN}\n{PIN}\n")
    env = dict(os.environ, NO_PROXY="*", no_proxy="*")
    logs = {k: open(f"{W}/{k}.log", "w") for k in "mn"}
    procs.append(subprocess.Popen([BIN, *m, "run"], stderr=logs["m"], env=env))
    for _ in range(50):
        try:
            socket.create_connection((MOTHER, 20911), 1).close()
            break
        except OSError:
            time.sleep(0.2)
    users = [client(), client()]
    api = users[0]
    pair = api("POST", "agents/pair", {"name": "far"})[1]
    sh(BIN, *n, "init", "--state-dir", f"{W}/n")
    sh(*ns(N), "bash", "-c", pair["join"].replace("sudo ivm", f"{BIN} --config {W}/n.toml", 1) + " --code-stdin", input=pair["code"] + "\n", env=env)
    node = subprocess.Popen([*ns(N), BIN, *n, "run"], stderr=logs["n"], env=env)
    procs.append(node)
    for _ in range(40):
        a = api("GET", "agents")[1]["agents"][0]
        if a["state"] == "online":
            break
        time.sleep(1)
    check("the node is online", a["state"] == "online", a)

    r = run(None, "mtu", GOOD)
    check("a private address without a monitor is refused", "private network" in r.get("summary", "") and not r["seen"], r)
    # A monitor of a source approves its destination for the tools of that source.
    for src, hosts in ((None, (GOOD, SILENT)), (a["id"], (GOOD, SILENT))):
        for host in hosts:
            code, x = api("POST", "targets", dict(name=host, group="custom", protocol="tcp", host=host, port=9, path=None, expect=None, families="v4",
                                                  interval_s=3600, timeout_ms=1000, approved=True, agent_id=src))
            if code not in (200, 201):
                check(f"approve {host}", False, x)
    time.sleep(35)  # each monitor checks once, then not for an hour

    for src, who in ((None, "Mother"), (a["id"], "node")):
        def one(what, good, kinds, r):
            check(f"{who}: {what}", r.get("state") == "done" and good(r), r)
            check(f"{who}: {what.split(':')[0]} sends nothing else", r.get("seen", set()) <= kinds, r.get("seen"))

        one("mtu: the known size of the path", lambda r: "1300 bytes" in r["all"] and r["verdict"] in ("warning", "good"), {"icmp"}, run(src, "mtu", GOOD))
        one("mtu: no answer is no result", lambda r: r["verdict"] == "unknown", {"icmp"}, run(src, "mtu", SILENT))
        one("route: both hops", lambda r: r["path"] == [[hop(0 if src is None else 3)], [GOOD]] and r["verdict"] == "good", {"icmp", "udp"}, run(src, "route", GOOD))
        one("route: a silent destination is no outage", lambda r: r["verdict"] in ("unknown", "warning"), {"icmp", "udp"}, run(src, "route", SILENT))
        pace()
        x = api("POST", "tools", {"source": src, "run": {"tool": "route", "target": SILENT}})[1]["id"]
        time.sleep(1)
        check(f"{who}: a running tool can be stopped", api("POST", f"tools/{x}/cancel", {})[1].get("stopped") is True)
        v = api("GET", f"tools/{x}")[1]
        check(f"{who}: it ends at once and says why", v["state"] == "failed" and "stopped" in (v["error"] or ""), v)

    # ---------------------------------------------------------- followed routes
    ids = [api("POST", "routes", {"target": GOOD, "source": src})[1].get("id") for src in (None, a["id"])]

    def followed(good, wait=90):
        end = time.time() + wait
        while True:
            l = api("GET", "routes")[1]["routes"]
            if good(l) or time.time() > end:
                return l
            time.sleep(1)

    l = followed(lambda l: all(w["routes"] for w in l))
    check("both routes are recorded once", [[r["kind"] for r in w["routes"]] for w in l] == [["first"], ["first"]], l)
    # Another router takes over in front of the Mother: one new hop of two.
    sh(*ns(R), "sh", "-c", "ip addr del 10.91.0.254/24 dev r0; ip addr add 10.91.0.253/24 dev r0")
    sh("ip", "route", "replace", "default", "via", "10.91.0.253")
    again = lambda: api("POST", f"routes/{ids[0]}/check", {})
    again()
    l = followed(lambda l: l[0]["unconfirmed"])
    check("one other measurement is only a suspicion", l[0]["unconfirmed"] and len(l[0]["routes"]) == 1, l[0])
    again()
    l = followed(lambda l: len(l[0]["routes"]) == 2)
    check("the second one confirms the change", [r["kind"] for r in l[0]["routes"]] == ["changed", "first"] and "hop 1" in l[0]["routes"][0]["change"], l[0])
    check("the node's route did not change", len(l[1]["routes"]) == 1, l[1])
    check("a removed route is gone with its history", api("DELETE", f"routes/{ids[0]}")[0] == 200 and len(api("GET", "routes")[1]["routes"]) == 1)

    # ----------------------------------------------------------------- gateway
    def gateway(i, want, address=None, wait=135):
        end = time.time() + wait
        while True:
            g = api("GET", "network")[1]["sources"][i]["gateway"]
            if g and g["state"] == want and address in (None, g["address"]) or time.time() > end:
                return g
            time.sleep(1)

    g = [gateway(0, "answers", "10.91.0.253"), gateway(1, "answers")]
    check("both gateways answer", g[0]["address"] == "10.91.0.253" and g[1]["address"] == hop(3) and all(x["state"] == "answers" and x["ms"] >= 0 for x in g), g)
    sh(*ns(R), "iptables", "-A", "INPUT", "-i", "r0", "-p", "icmp", "-j", "DROP")
    g = gateway(0, "silent")
    check("a gateway that ignores ping is present, not down", g["state"] == "silent", g)
    sh(*ns(R), "ip", "link", "set", "r0", "arp", "off")
    sh(*ns(R), "ip", "addr", "del", "10.91.0.253/24", "dev", "r0")
    sh("ip", "neigh", "flush", "dev", "m0")
    g = gateway(0, "gone")
    check("a gateway without any answer is gone", g["state"] == "gone", g)

    node.terminate()
    for _ in range(140):
        s = api("GET", "tools")[1]["sources"][1]
        if not s["ok"]:
            break
        time.sleep(1)
    check("an offline node is offered with the reason", not s["ok"] and s["why"] == "offline", s)
    code, x = api("POST", "tools", {"source": a["id"], "run": {"tool": "mtu", "target": GOOD}})
    check("and a run on it is refused at once", code == 400 and "offline" in x["message"], x)
    text = "".join(open(f"{W}/{k}.log").read() for k in "mn")
    check("no panic in the logs", "panick" not in text, text[-600:])
finally:
    for p in reversed(procs):
        p.kill()
    subprocess.run(["rm", "-rf", W])
print(f"tools lab: {'ok' if not fails else f'{fails} failed'}")
os._exit(fails > 0)
