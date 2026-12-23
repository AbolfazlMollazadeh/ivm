#!/usr/bin/env python3
"""Every network tool, from a Mother and from a node, against known answers.

Mother, node and destination are three private networks behind one router. The
link to the destination carries packets of up to 1300 bytes. Each tool runs
once where it must succeed and once where it must fail, and counters at the
destination show that it sent only the kind of packets it is there for.

  sudo unshare -nm tests/lab/tools.py IVM-BINARY LIB-TEST-BINARY   (4 minutes)
"""
import http.cookiejar, json, os, re, socket, ssl, struct, subprocess, sys, tempfile, threading, time
import ctypes, urllib.error, urllib.request

BIN, LIB = (os.path.realpath(x) for x in sys.argv[1:3])
W = tempfile.mkdtemp()
BASE, PIN = "/IvmToolsLab0001", "01258947"
MOTHER, NODE, GOOD, NO_ICMP, SILENT = "10.91.0.1", "10.91.3.1", "10.91.2.1", "10.91.2.2", "10.91.2.3"
fails = 0


def sh(*a, **k):
    return subprocess.run(a, check=True, capture_output=True, text=True, **k).stdout


def check(name, good, detail=""):
    global fails
    print(f"{'ok  ' if good else 'FAIL'}  {name}" + ("" if good else f": {str(detail)[:900]}"), flush=True)
    fails += not good


def cert(name, names, ca=None):
    sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", f"{W}/{name}.key", "-out", f"{W}/{name}.pem", "-days", "30",
       "-subj", f"/CN={name}", *(("-CA", f"{W}/{ca}.pem", "-CAkey", f"{W}/{ca}.key", "-addext", "basicConstraints=critical,CA:FALSE",
                                  "-addext", "subjectAltName=" + ",".join("DNS:" + n for n in names)) if ca else ()))


# ------------------------------------------------- services at the destination
def tcp(family, ip, port, name=None):
    s = socket.create_server((ip, port), family=family)
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER) if name else None
    if c:
        c.load_cert_chain(f"{W}/{name}.pem", f"{W}/{name}.key")

    def serve(x):
        try:
            x.settimeout(5)
            if c:
                x = c.wrap_socket(x, server_side=True)
            x.recv(100)
        except OSError:
            pass
        x.close()

    while True:
        threading.Thread(target=serve, args=(s.accept()[0],), daemon=True).start()


def dns():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((GOOD, 53))
    while True:
        q, who = s.recvfrom(2000)
        end = q.index(b"\0", 12) + 5
        if b"silent" in q:
            continue
        code = 2 if b"broken" in q else 3 if b"absent" in q else 0
        ok = code == 0 and q[end - 3] == 1  # only A records exist
        s.sendto(q[:2] + bytes([0x81, 0x80 | code]) + struct.pack(">HHHH", 1, ok, 0, 0) + q[12:end]
                 + (b"\xc0\x0c\0\1\0\1\0\0\0\x3c\0\4" + socket.inet_aton(GOOD) if ok else b""), who)


def destination():
    if ctypes.CDLL(None, use_errno=True).setns(os.open(f"/proc/{S.pid}/ns/net", os.O_RDONLY), 0x40000000):
        raise OSError(ctypes.get_errno(), "setns")
    for a in ((socket.AF_INET, GOOD, 443, "good"), (socket.AF_INET, GOOD, 444, "stranger"), (socket.AF_INET, NO_ICMP, 80)) + (
            ((socket.AF_INET6, "fd91:2::1", 443, "good"),) if v6 else ()):
        threading.Thread(target=tcp, args=a, daemon=True).start()
    threading.Thread(target=dns, daemon=True).start()


CLASSES = {"icmp": ("-p", "icmp"), "tcp": ("-p", "tcp"), "dns": ("-p", "udp", "--dport", "53"), "quic": ("-p", "udp", "--dport", "443"), "udp": ("-p", "udp")}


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


def run(source, tool, target, **o):
    pace()
    seen()
    code, x = users[len(starts) % 2]("POST", "tools", {"source": source, "run": dict(tool=tool, target=target, **o)})
    if code != 202:
        return {"code": code, "message": x.get("message", "")}
    began = time.time()
    while time.time() - began < 90:
        v = api("GET", f"diagnose/{x['id']}")[1]
        if v["state"] not in ("queued", "running"):
            r = v["report"] or {}
            time.sleep(0.2)
            return {"code": code, "id": x["id"], "state": v["state"], "error": v["error"], "verdict": r.get("verdict"), "problem": r.get("problem", ""), "steps": r.get("steps", []),
                    "all": json.dumps(r), "seen": seen(), "took": time.time() - began}
        time.sleep(0.3)
    return {"code": code, "state": "no result"}


procs = []
ns = lambda p: ("nsenter", "-t", str(p.pid), "-n")
try:
    cert("ca", [])
    cert("good", ["good.example", "both.example", "bad6.example"], "ca")
    cert("stranger", [])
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
    for ip in (NO_ICMP, SILENT):
        sh(*ns(S), "ip", "addr", "add", f"{ip}/24", "dev", "s0")
    sh(*ns(S), "iptables", "-N", "SEEN")
    for a in CLASSES.values():
        sh(*ns(S), "iptables", "-A", "SEEN", *a, "-j", "RETURN")
    for a in (("-j", "SEEN"), ("-d", NO_ICMP, "-p", "icmp", "-j", "DROP"), ("-d", SILENT, "-j", "DROP")):
        sh(*ns(S), "iptables", "-A", "INPUT", *a)
    names = f"127.0.0.1 localhost\n{GOOD} good.example both.example bad6.example\nfd91:2::1 both.example\nfd91:2::9 bad6.example\n"
    for path, text in (("/etc/hosts", names), ("/etc/resolv.conf", f"nameserver {GOOD}\noptions timeout:1 attempts:1\n")):
        f = f"{W}/{os.path.basename(path)}"
        open(f, "w").write(text)
        sh("mount", "--bind", f, path)
    t = threading.Thread(target=destination)
    t.start()
    t.join()
    procs.append(subprocess.Popen([*ns(S), LIB, "probes::protocol_tests::lab_quic", "--ignored", "--exact"], stdout=subprocess.DEVNULL,
                                  env=dict(os.environ, IVM_LAB_CERT=f"{W}/good.pem", IVM_LAB_KEY=f"{W}/good.key", IVM_LAB_ADDR=f"{GOOD}:443")))

    m, n = ["--config", f"{W}/m.toml"], ["--config", f"{W}/n.toml"]
    sh(BIN, *m, "init", "--state-dir", f"{W}/m")
    sh(BIN, *m, "web", "setup", "--bind", MOTHER, "--port", "20911", "--public-host", MOTHER, "--allow", "10.91.0.0/16", "--tls", "lab", "--panel-path", BASE[1:], "--yes")
    sh("script", "-qec", f"{BIN} --config {W}/m.toml auth reset --custom", "/dev/null", input=f"{PIN}\n{PIN}\n")
    env = dict(os.environ, NO_PROXY="*", no_proxy="*", SSL_CERT_FILE=f"{W}/ca.pem")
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

    r = run(None, "tcp", GOOD)
    check("a private address without a monitor is refused", "private network" in r.get("problem", "") and not r["seen"], r)
    # A monitor of a source approves its destination for the tools of that source.
    for src in (None, a["id"]):
        for host in (GOOD, "good.example", "both.example", "bad6.example", f"good.example@{GOOD}", *(() if src else (NO_ICMP,)), SILENT):
            code, x = api("POST", "targets", dict(name=host, group="custom", protocol="dns" if "@" in host else "tcp", host=host, port=None if "@" in host else 9, path=None,
                                                  expect=None, families="v4", interval_s=3600, timeout_ms=1000, approved=True, agent_id=src))
            if code != 201 and code != 200:
                check(f"approve {host}", False, x)
    time.sleep(40)  # each monitor checks once, then not for an hour

    for src, who in ((None, "Mother"), (a["id"], "node")):
        def one(what, good, kinds, r):
            check(f"{who}: {what}", r.get("state") == "done" and good(r), r)
            check(f"{who}: {what.split(':')[0]} sends nothing else", r.get("seen", set()) - {"udp"} <= kinds and len(r.get("steps", [])) <= 1, r.get("seen"))

        ok = lambda *w: lambda r: r["verdict"] == "good" and all(re.search(x, r["all"]) for x in w)
        no = lambda v, *w: lambda r: r["verdict"] == v and all(re.search(x, r["all"]) for x in w)
        one("ping: answered", ok("ICMP echo", "10 of 10"), {"icmp"}, run(src, "ping", GOOD))
        one("ping: a silent host is not called loss", no("unknown", "cannot be measured"), {"icmp", "tcp"}, run(src, "ping", SILENT, port=80, count=3))
        one("mtu: the known size of the path", lambda r: "1300 bytes" in r["all"] and r["verdict"] in ("warning", "good"), {"icmp"}, run(src, "mtu", GOOD))
        one("mtu: no answer is no result", no("unknown"), {"icmp"}, run(src, "mtu", SILENT))
        one("dns: found", ok("NOERROR", GOOD), {"dns"}, run(src, "dns", "good.example", resolver=GOOD))
        one("dns: the server fails", no("bad", "servfail"), {"dns"}, run(src, "dns", "broken.example", resolver=GOOD))
        one("dns: no such name", no("bad", "does not exist"), {"dns"}, run(src, "dns", "absent.example", resolver=GOOD))
        one("dns: silence", no("bad", "did not answer"), {"dns"}, run(src, "dns", "silent.example", resolver=GOOD))
        one("route: both hops", lambda r: hop(0 if src is None else 3) in r["all"] and GOOD in r["all"] and r["verdict"] == "good", {"icmp", "udp"}, run(src, "route", GOOD))
        one("tcp: open port", ok("3 of 3"), {"tcp"}, run(src, "tcp", GOOD, port=443))
        one("tcp: closed port", no("bad", "refused"), {"tcp"}, run(src, "tcp", GOOD, port=81))
        one("tcp: filtered port", no("bad", "timeout", "cannot tell them apart"), {"tcp"}, run(src, "tcp", SILENT, port=443, count=1))
        one("tls: valid name", ok("valid for good.example"), {"tcp"}, run(src, "tls", "good.example"))
        one("tls: wrong server name", no("bad", "cert"), {"tcp"}, run(src, "tls", GOOD, sni="wrong.example", count=1))
        one("tls: untrusted certificate", no("bad", "cert"), {"tcp"}, run(src, "tls", "good.example", port=444, count=1))
        one("quic: handshake", ok("QUIC handshake completes"), {"quic"}, run(src, "quic", "good.example"))
        one("quic: blocked, TCP works", no("bad", "TCP works on the same port"), {"udp", "tcp"}, run(src, "quic", "good.example", port=444, count=1))
        if v6:
            one("compare: both families", ok("IPv4", "IPv6", "fd91:2::1"), {"icmp", "tcp"}, run(src, "compare", "both.example"))
            one("compare: IPv6 is broken", lambda r: r["verdict"] in ("warning", "bad") and "IPv6" in r["problem"], {"icmp", "tcp"}, run(src, "compare", "bad6.example", count=1))
        one("compare: only one family", lambda r: r["verdict"] == "warning" and "Only IPv4" in r["problem"], {"icmp", "tcp"}, run(src, "compare", "good.example"))

    r = run(None, "ping", NO_ICMP, port=80, count=5)
    check("ping is blocked: the TCP substitute is named as such", "instead of ICMP" in r.get("all", "") and "not packet loss" in r["all"] and "Packet loss" not in r["all"], r)
    r = run(a["id"], "tcp", NO_ICMP, port=80)
    check("a node does not use what only the Mother approved", "private network" in r.get("problem", "") and not r["seen"], r)
    r = run(None, "dns", "good.example", resolver="10.91.2.200")
    check("a DNS server nobody approved is refused", r["code"] == 400, r)

    for src, who in ((None, "Mother"), (a["id"], "node")):
        pace()
        x = api("POST", "tools", {"source": src, "run": {"tool": "route", "target": SILENT, "count": 20}})[1]["id"]
        time.sleep(1.5)
        began = time.time()
        check(f"{who}: a running tool can be stopped", api("POST", f"diagnose/{x}/cancel", {})[1].get("stopped") is True)
        v = api("GET", f"diagnose/{x}")[1]
        check(f"{who}: it ends at once and says why", v["state"] == "failed" and "stopped" in (v["error"] or "") and time.time() - began < 3, v)
        r = run(src, "tcp", GOOD)
        check(f"{who}: the next tool runs", r.get("verdict") == "good" and r["took"] < 25, r)

    runs = api("GET", "runs?kind=tool&since=0")[1]
    check("history lists the runs", len(runs["runs"]) == 20 and runs["more"], runs)
    v = api("GET", f"diagnose/{runs['runs'][0]['id']}")[1]
    check("an earlier run opens again", v["report"]["steps"], v)

    node.terminate()
    for _ in range(140):
        s = api("GET", "tools")[1]["sources"][1]
        if not s["ok"]:
            break
        time.sleep(1)
    check("an offline node is offered with the reason", not s["ok"] and s["why"] == "offline", s)
    code, x = api("POST", "tools", {"source": a["id"], "run": {"tool": "ping", "target": GOOD}})
    check("and a run on it is refused at once", code == 400 and "offline" in x["message"], x)
    time.sleep(61)
    got = [api("POST", "tools", {"source": None, "run": {"tool": "dns", "target": "good.example"}})[0] for _ in range(11)]
    check("the eleventh start in a minute is refused", got == [202] * 10 + [429], got)
    text = "".join(open(f"{W}/{k}.log").read() for k in "mn")
    check("no panic in the logs", "panick" not in text, text[-600:])
    if not v6:
        print("skip  IPv6 is not available here")
finally:
    for p in reversed(procs):
        p.kill()
    subprocess.run(["rm", "-rf", W])
print(f"tools lab: {'ok' if not fails else f'{fails} failed'}")
os._exit(fails > 0)
