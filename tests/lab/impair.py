#!/usr/bin/env python3
"""A Mother and a node with a link between them that is made bad on purpose.

Loss, delay, jitter, a link that comes and goes, an outage,
connection resets, DNS and certificate failures, a changed route and a node that loses
its connection: each has its own destination address, so all run at once. The
lab checks that IVM reports each one as what it is, blames nothing else, and
notices the recovery. No packet leaves the private network namespaces.

  sudo unshare -n tests/lab/impair.py IVM-BINARY     (about 20 minutes)
"""
import ctypes, fcntl, http.cookiejar, http.server, json, os, random, socket, ssl, struct
import sqlite3, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request

BIN = os.path.realpath(sys.argv[1])
W = tempfile.mkdtemp()
BASE, PIN = "/IvmImpairLab001", "01258947"
MOTHER = "10.90.0.1"
CLEAN, LOSS, SLOW, JITTER, FLAP, DEAD, SERVICES, NODE, FINE, WELL = (f"10.90.1.{n}" for n in range(1, 11))
FAR, ROUTER_A, ROUTER_B = "10.90.2.1", "10.90.9.1", "10.90.9.2"
random.seed(107)
fails = 0


def sh(*a, **k):
    return subprocess.run(a, check=True, capture_output=True, text=True, **k).stdout


def check(name, good, detail=""):
    global fails
    print(f"{'ok  ' if good else 'FAIL'}  {name}" + ("" if good else f": {detail}"), flush=True)
    fails += not good


# ------------------------------------------------------------- the bad link
bad = {"on": False, "node": False, "router": ROUTER_A}


def tun(name):
    fd = os.open("/dev/net/tun", os.O_RDWR)
    fcntl.ioctl(fd, 0x400454CA, struct.pack("16sH22x", name.encode(), 0x1001))  # TUN, no header
    return fd


def csum(b):
    s = sum(struct.unpack(f">{len(b) // 2}H", b))
    while s >> 16:
        s = (s & 0xFFFF) + (s >> 16)
    return 0xFFFF - s


def relay(src, dst, peer):
    """Move packets from src to dst; the address behind the link picks the fault."""
    slow = []  # delayed packets keep their order per destination

    def later():
        while True:
            now = time.monotonic()
            for x in [x for x in slow if x[0] <= now]:
                slow.remove(x)
                os.write(dst, x[1])
            time.sleep(0.002)

    threading.Thread(target=later, daemon=True).start()
    while True:
        p = os.read(src, 2048)
        if p[0] >> 4 != 4:
            continue
        a = socket.inet_ntoa(p[16:20] if peer == "far" else p[12:16])
        if p[8] <= 1:  # the router in the middle answers
            head = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 56, 0, 0, 64, 1, 0, socket.inet_aton(bad["router"]), p[12:16])
            head = head[:10] + struct.pack(">H", csum(head)) + head[12:]
            body = struct.pack(">BBHI", 11, 0, 0, 0) + p[:28]
            os.write(src, head + body[:2] + struct.pack(">H", csum(body)) + body[4:])
            continue
        h = bytearray(p[:20])
        h[8] -= 1
        h[10:12] = b"\0\0"
        h[10:12] = struct.pack(">H", csum(bytes(h)))
        p = bytes(h) + p[20:]
        now = time.monotonic()
        if a == NODE and bad["node"] or a == FAR and p[9] == 6:  # FAR answers ping, its TCP is filtered
            continue
        if not bad["on"]:
            os.write(dst, p)
        elif a == DEAD or (a == LOSS and random.random() < 0.18):
            continue  # 18% each way: about a third of the round trips
        elif a == FLAP and time.time() % 20 < 11:
            # Gone for every second check. A gap of exactly one interval would
            # let a check that starts in its last second through: the system
            # repeats the connection request after one second.
            continue
        elif a == SLOW:
            slow.append((now + 0.09, p))
        elif a == JITTER:
            slow.append((now + random.choice((0.0, 0.08)), p))
        else:
            os.write(dst, p)


# ------------------------------------------------- services behind the link
def cert(name, ip, ca=None, days="30"):
    key, crt = f"{W}/{name}.key", f"{W}/{name}.pem"
    sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", crt, "-days", days, "-subj",
       f"/CN={name}", *(("-CA", f"{W}/{ca}.pem", "-CAkey", f"{W}/{ca}.key", "-addext", "basicConstraints=critical,CA:FALSE") if ca else ()),
       *(("-addext", f"subjectAltName=IP:{ip}") if ip else ()))


class Web(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", "3")
        self.end_headers()
        self.wfile.write(b"ok\n")

    def handle(self):
        try:
            super().handle()
        except OSError:
            pass

    def log_message(self, *a):
        pass


def web(ip, port, name=None):
    s = http.server.ThreadingHTTPServer((ip, port), Web)
    s.handle_error = lambda *a: None
    if name:
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        c.load_cert_chain(f"{W}/{name}.pem", f"{W}/{name}.key")
        s.socket = c.wrap_socket(s.socket, server_side=True, do_handshake_on_connect=False)
    threading.Thread(target=s.serve_forever, daemon=True).start()


def resetter():
    s = socket.create_server((SERVICES, 8005))
    while True:
        c, _ = s.accept()
        if bad["on"]:
            c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
        else:
            c.settimeout(2)
            try:
                c.recv(2000)
                c.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            except OSError:
                pass
        c.close()


def resolver():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((SERVICES, 53))
    while True:
        q, who = s.recvfrom(2000)
        end = q.index(b"\0", 12) + 5
        if bad["on"]:
            s.sendto(q[:2] + b"\x81\x82" + b"\0\1\0\0\0\0\0\0" + q[12:end], who)
        else:
            s.sendto(q[:2] + b"\x81\x80" + b"\0\1\0\1\0\0\0\0" + q[12:end] + b"\xc0\x0c\0\1\0\1\0\0\0\x3c\0\4\x0a\x5a\1\1", who)


def far_side():
    """This thread, and what it starts, live in the far namespace."""
    # os.setns exists only since Python 3.12.
    if ctypes.CDLL(None, use_errno=True).setns(os.open(f"/proc/{keeper.pid}/ns/net", os.O_RDONLY), 0x40000000):
        raise OSError(ctypes.get_errno(), "setns")
    for ip in (CLEAN, FLAP, SLOW, FINE, WELL):
        web(ip, 80)
    web(SERVICES, 443, "stranger")
    for f in (resetter, resolver):
        threading.Thread(target=f, daemon=True).start()


# ------------------------------------------------------------------- Mother
jar = http.cookiejar.CookieJar()
csrf = ""


def api(method, path, body=None):
    r = urllib.request.Request(f"https://{MOTHER}:20911{BASE}/api/v1/{path}", method=method,
                               data=None if body is None else json.dumps(body).encode(),
                               headers={"Origin": f"https://{MOTHER}:20911", "Content-Type": "application/json", "X-CSRF-Token": csrf})
    try:
        return json.load(web_client.open(r, timeout=20))
    except urllib.error.HTTPError as e:
        sys.exit(f"FAIL  {method} {path}: {e.code} {e.read()[:300]}")


def monitor(name, protocol, host, port=None, agent=None, timeout=2000):
    return api("POST", "targets", dict(name=name, group="custom", protocol=protocol, host=host, port=port, path="/" if protocol == "https" else None, expect=None, families="v4",
                                       interval_s=10, timeout_ms=timeout, approved=True, agent_id=agent))["id"]


def incidents(state):
    # How full the disk or busy the processor of this machine is, is not the lab's.
    return [i["incident"] for i in api("GET", "incidents")["incidents"] if i["incident"]["state"] == state and not i["incident"]["rule"].startswith("host_")]


def state(t):
    """What the monitor list shows for it."""
    x = next(x for x in api("GET", "targets")["targets"] if x["target"]["id"] == t)
    f = x["families"][0]
    if x["source"].get("state", "online") != "online":
        return "source_offline"
    if not f["latest"]:
        return "waiting"
    if not f["fresh"]:
        return "stale"
    return {"ok": x["warning"] or "healthy", "failed": "failed"}.get(f["latest"]["outcome"], "unknown")


def newest(t):
    return next(x for x in api("GET", "targets")["targets"] if x["target"]["id"] == t)["families"][0]["latest"] or {}


def until(name, seconds, f):
    end, got = time.time() + seconds, None
    while time.time() < end:
        got = f()
        if got is True:
            break
        time.sleep(2)
    check(name, got is True, got)


def cause(name):
    """The likely cause that the open incident of a monitor names."""
    return next((i["explanation"]["cause"] for i in incidents("open") if i["resource"].startswith(name) and i["explanation"]), None)


def usual(targets):
    """A usual latency and jitter needs days of results: store those of an
    earlier good time."""
    now = int(time.time() * 1000)
    db = sqlite3.connect(f"{W}/m/ivm.db", timeout=20)
    with db:
        for t in targets:
            db.execute("UPDATE targets SET created_ms = ? WHERE id = ?", (now - 86_400_000, t))
            for i in range(60):
                at = now - 8 * 3_600_000 + i * 60_000
                db.execute("INSERT OR IGNORE INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, rtt_avg_ms, latency_ms, jitter_ms, sent, received)"
                           " VALUES (?, 'v4', ?, ?, 'ok', 'response', ?, ?, 0.3, 10, 10)", (t, at, at, 1 + i % 3 / 10, 1 + i % 3 / 10))
        db.execute("DELETE FROM baselines")
    db.close()


procs = []
try:
    sh("ip", "link", "set", "lo", "up")
    keeper = subprocess.Popen(["unshare", "-n", "sleep", "7200"])
    procs.append(keeper)
    time.sleep(0.5)
    here, there = tun("near"), tun("far")
    sh("ip", "link", "set", "far", "netns", str(keeper.pid))
    sh("ip", "addr", "add", f"{MOTHER}/32", "dev", "near")
    sh("ip", "link", "set", "near", "up")
    sh("ip", "route", "add", "10.90.0.0/16", "dev", "near", "src", MOTHER)
    ns = ("nsenter", "-t", str(keeper.pid), "-n")
    sh(*ns, "ip", "link", "set", "lo", "up")
    sh(*ns, "ip", "link", "set", "far", "up")
    for ip in (CLEAN, LOSS, SLOW, JITTER, FLAP, DEAD, SERVICES, NODE, FAR, FINE, WELL):
        sh(*ns, "ip", "addr", "add", f"{ip}/32", "dev", "far")
    sh(*ns, "ip", "route", "add", f"{MOTHER}/32", "dev", "far", "src", NODE)
    for x in ((), ns):
        sh(*x, "sh", "-c", "echo '0 2147483647' > /proc/sys/net/ipv4/ping_group_range")
    for a in ((here, there, "far"), (there, here, "near")):
        threading.Thread(target=relay, args=a, daemon=True).start()
    cert("stranger", SERVICES)
    t = threading.Thread(target=far_side)
    t.start()
    t.join()

    m, n = ["--config", f"{W}/m.toml"], ["--config", f"{W}/n.toml"]
    sh(BIN, *m, "init", "--state-dir", f"{W}/m")
    sh("sed", "-i", r"/^\[collection\]/a default_monitors = false", f"{W}/m.toml")  # nothing public here
    sh(BIN, *m, "web", "setup", "--bind", MOTHER, "--port", "20911", "--public-host", MOTHER, "--allow", "10.90.0.0/16", "--tls", "lab",
       "--panel-path", BASE[1:], "--yes")
    sh("script", "-qec", f"{BIN} --config {W}/m.toml auth reset --custom", "/dev/null", input=f"{PIN}\n{PIN}\n")
    ca = f"{W}/m/tls/lab-ca.pem"
    env = dict(os.environ, NO_PROXY="*", no_proxy="*")
    logs = {k: open(f"{W}/{k}.log", "w") for k in "mn"}
    procs.append(subprocess.Popen([BIN, *m, "run"], stderr=logs["m"], env=env))
    web_client = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(jar),
                                             urllib.request.HTTPSHandler(context=ssl.create_default_context(cafile=ca)))
    for _ in range(50):
        try:
            socket.create_connection((MOTHER, 20911), 1).close()
            break
        except OSError:
            time.sleep(0.2)
    csrf = api("POST", "auth/login", {"pin": PIN})["csrf"]
    pair = api("POST", "agents/pair", {"name": "far"})
    sh(BIN, *n, "init", "--state-dir", f"{W}/n")
    join = pair["join"].replace("sudo ivm", f"{BIN} --config {W}/n.toml", 1)
    sh(*ns, "bash", "-c", f"{join} --code-stdin", input=pair["code"] + "\n", env=env)
    procs.append(subprocess.Popen([*ns, BIN, *n, "run"], stderr=logs["n"], env=env))
    agent = lambda: api("GET", "agents")["agents"][0]
    until("the node is online", 40, lambda: agent()["state"] == "online" or agent()["state"])

    T = {
        "clean": monitor("clean", "http", CLEAN, 80), "clean ping": monitor("clean ping", "icmp", CLEAN),
        # Most destinations are well, so a loss is one of its own path.
        "fine": monitor("fine", "tcp", FINE, 80), "well": monitor("well", "tcp", WELL, 80),
        "loss": monitor("loss", "icmp", LOSS), "flap": monitor("flap", "tcp", FLAP, 80), "dead": monitor("dead", "icmp", DEAD),
        "slow": monitor("slow", "tcp", SLOW, 80), "jitter": monitor("jitter", "icmp", JITTER),
        "reset": monitor("reset", "http", SERVICES, 8005), "dns": monitor("dns", "dns", f"lab.example@{SERVICES}"),
        "node": monitor("node", "http", CLEAN, 80, agent=agent()["id"]),
    }
    until("all monitors are healthy on a good link", 90, lambda: all(state(t) == "healthy" for t in T.values()) or {k: state(t) for k, t in T.items()})
    T["tls"] = monitor("tls", "https", SERVICES, 443)
    usual((T["slow"], T["jitter"]))
    far = monitor("far", "tcp", FAR, 80)
    route = api("POST", "routes", {"target": FAR})["id"]
    paths = lambda: next(w for w in api("GET", "routes")["routes"] if w["id"] == route)
    until("a route is recorded with the router in the middle", 60, lambda: any([ROUTER_A] in x["hops"] for x in paths()["routes"]) or paths())
    until("a filtered port is a timeout, not a refusal", 30, lambda: newest(far).get("reason") == "timeout" or newest(far))

    bad.update(on=True, node=True, router=ROUTER_B)
    began = time.time()
    api("POST", f"routes/{route}/check", {})
    until("another router is a suspicion first", 60, lambda: paths()["unconfirmed"] and len(paths()["routes"]) == 1 or paths())
    api("POST", f"routes/{route}/check", {})
    until("a second measurement confirms the changed route", 60, lambda: paths()["routes"][0]["kind"] == "changed" or paths())
    api("DELETE", f"routes/{route}")
    api("DELETE", f"targets/{far}")

    seen = {"lost packets": ("loss", "packet_loss"), "a slow path": ("slow", "latency"), "uneven delay": ("jitter", ("jitter", "latency")),
            "a link that comes and goes": ("flap", "outage_risk"), "an outage": ("dead", "check_failure"),
            "connection resets": ("reset", "check_failure"), "a failing DNS server": ("dns", "check_failure"),
            "an untrusted certificate": ("tls", "check_failure")}
    opened = lambda name, rule: any(i["rule"] in rule and i["resource"].startswith(name) for i in incidents("open")) or [
        (i["rule"], i["resource"]) for i in incidents("open")]
    for what, (name, rule) in seen.items():
        until(f"{what}: incident {rule}", max(20, 540 - (time.time() - began)), lambda: opened(name, (rule,) if isinstance(rule, str) else rule))
        s = state(T[name])
        check(f"{what}: not shown as healthy", s in ("degraded", "risk", "failed"), s)
    for name, why in (("dead", "no_replies"), ("reset", "reset"), ("dns", "servfail"), ("tls", "cert_untrusted")):
        got = newest(T[name]).get("reason")
        check(f"the reason given for {name} is {why}", got == why, got)
    for name, why in (("dead", "no_packets"), ("reset", "connection_cut"), ("loss", "loss_single"), ("flap", "unstable")):
        check(f"the likely cause of {name} is {why}", cause(name) == why, cause(name))
    until("the disconnected node: one incident", 260, lambda: any(i["rule"] == "agent_offline" for i in incidents("open")) or "none")
    check("its monitor is not called healthy or failed", state(T["node"]) == "source_offline", state(T["node"]))
    check("undisturbed destinations stay healthy", all(state(T[x]) == "healthy" for x in ("clean", "clean ping", "fine", "well")), {x: state(T[x]) for x in T})
    want = {(r, v[0]) for v in seen.values() for r in ((v[1],) if isinstance(v[1], str) else v[1])} | {("agent_offline", "Server node")}
    extra = [(i["rule"], i["resource"]) for i in incidents("open") if not any(i["rule"] == a and i["resource"].startswith(b) for a, b in want)]
    check("nothing else has an incident", not extra, extra)
    count = [i["resource"] for i in incidents("open")]
    check("each monitor has one incident", len(count) == len(set(count)), count)

    bad.update(on=False, node=False)
    healed = time.time()
    until("the node reconnects by itself", 100, lambda: agent()["state"] == "online" or agent()["state"])
    time.sleep(5)
    db = sqlite3.connect(f"file:{W}/m/ivm.db?mode=ro", uri=True)
    n = db.execute("SELECT COUNT(*) FROM check_results WHERE target_id = ? AND ts_ms BETWEEN ? AND ?", (T["node"], began * 1000, healed * 1000)).fetchone()[0]
    check("its results from the time without connection arrive", n >= (healed - began) / 10 - 3, f"{n} in {healed - began:.0f} s")
    api("DELETE", f"targets/{T.pop('tls')}")
    until("every incident closes after the recovery", 780, lambda: not incidents("open") or [(i["rule"], i["resource"]) for i in incidents("open")])
    until("every monitor is healthy again", 420, lambda: all(state(t) == "healthy" for t in T.values()) or {k: state(t) for k, t in T.items()})
    text = "".join(open(f"{W}/{k}.log").read() for k in "mn")
    check("no panic in the logs", "panick" not in text, text[-600:])
finally:
    for p in reversed(procs):
        p.kill()
    subprocess.run(["rm", "-rf", W])
print(f"impaired network lab: {'ok' if not fails else f'{fails} failed'}")
os._exit(fails > 0)
