#!/usr/bin/env python3
"""Local HTTPS stand-in for the GitHub API and release downloads, used only
by tests/installer/run.sh. Behaviour is controlled by files in STATE_DIR:
  latest.json      body for /releases/latest (absent = 404, no stable)
  releases.json    body for /releases
  dl/<tag>/<file>  release assets (absent = 404)
  truncate         if present, downloads stop half way (Content-Length lies)
Usage: mock_github.py PORT CERT KEY STATE_DIR"""
import http.server, os, ssl, sys

port, cert, key, state = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]

class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def send(self, code, body=b"", ctype="application/json"):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        p = self.path.split("?")[0]
        if p.endswith("/releases/latest"):
            f = os.path.join(state, "latest.json")
            return self.send(200, open(f, "rb").read()) if os.path.exists(f) else self.send(404, b'{"message":"Not Found"}')
        if p.endswith("/releases"):
            f = os.path.join(state, "releases.json")
            return self.send(200, open(f, "rb").read() if os.path.exists(f) else b"[]")
        if p.startswith("/download/"):
            f = os.path.join(state, "dl", p[len("/download/"):])
            if ".." in p or not os.path.isfile(f):
                return self.send(404, b"Not Found", "text/plain")
            data = open(f, "rb").read()
            if os.path.exists(os.path.join(state, "truncate")) and f.endswith(".tar.gz"):
                self.send_response(200)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data[: len(data) // 2])
                self.wfile.flush()
                self.connection.close()
                return
            return self.send(200, data, "application/octet-stream")
        self.send(404, b"{}")

srv = http.server.ThreadingHTTPServer(("127.0.0.1", port), H)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(cert, key)
srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
srv.serve_forever()
