#!/usr/bin/env python3
"""HTTPS echo endpoint for the kernel WireGuard CI job: replies
"ivm-ok <nonce>" where <nonce> is the ivm-test query value.
Usage: wg-echo.py <bind-ip> <port> <cert.pem> <key.pem>"""
import http.server, ssl, sys, urllib.parse

class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        q = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query)
        body = ("ivm-ok " + q.get("ivm-test", [""])[0]).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a):
        pass

srv = http.server.HTTPServer((sys.argv[1], int(sys.argv[2])), H)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[3], sys.argv[4])
srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
srv.serve_forever()
