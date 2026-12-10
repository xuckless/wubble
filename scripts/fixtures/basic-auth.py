#!/usr/bin/env python3
"""sheets.html's sign-in (lane sheets): serves 127.0.0.1:8767 behind HTTP Basic authentication (realm "wubble test"),
user "user", password "pass"; signed in, a page that says so. Standard library only."""
import base64
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

GOOD = "Basic " + base64.b64encode(b"user:pass").decode()


class Auth(BaseHTTPRequestHandler):
    def do_GET(self):
        signed_in = self.headers.get("Authorization") == GOOD
        body = (b"<!doctype html><title>signed in</title><h1>Signed in</h1>" if signed_in
                else b"<!doctype html><title>no</title><h1>Not signed in</h1>")
        self.send_response(200 if signed_in else 401)
        if not signed_in:
            self.send_header("WWW-Authenticate", 'Basic realm="wubble test"')
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


ThreadingHTTPServer(("127.0.0.1", 8767), Auth).serve_forever()
