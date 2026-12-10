#!/usr/bin/env python3
"""The downloads popover's fixture (lane downloads): serves 127.0.0.1:8768 with a page of download links.
  /slow.bin    4 MB with a length, 256 KB a second (pause, resume, cancel, the progress rail, the speed and time left)
  /nolength.bin  3 MB, no length, 256 KB a second (the unknown-size rail)
  /fast.txt    a small file at once (a download that starts and ends, the pulse)
  /held.jar    a type Chrome holds back until the user decides (the warning, Discard and Keep)
  /cut.bin     a stream that breaks at 1 MB (interrupted; Retry)
Standard library only."""
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PAGE = b"""<!doctype html><title>downloads fixture</title><body style="font:16px sans-serif;padding:2em">
<p><a href="/slow.bin" download>slow.bin</a> <a href="/nolength.bin" download>nolength.bin</a>
<a href="/fast.txt" download>fast.txt</a> <a href="/held.jar" download>held.jar</a> <a href="/cut.bin" download>cut.bin</a></p>"""

CHUNK, PAUSE = 65536, 0.25


class Files(BaseHTTPRequestHandler):
    def head(self, kind, length=None):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Disposition", f'attachment; filename="{self.path[1:]}"')
        if length is not None:
            self.send_header("Content-Length", str(length))
        self.end_headers()

    def stream(self, total, length=True, cut=None):
        self.head("application/octet-stream", total if length else None)
        sent = 0
        try:
            while sent < total:
                n = min(CHUNK, total - sent)
                self.wfile.write(b"w" * n)
                self.wfile.flush()
                sent += n
                if cut and sent >= cut:
                    self.connection.close()
                    return
                time.sleep(PAUSE)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self):
        if self.path == "/slow.bin":
            self.stream(4 << 20)
        elif self.path == "/nolength.bin":
            self.stream(3 << 20, length=False)
        elif self.path == "/cut.bin":
            self.stream(4 << 20, cut=1 << 20)
        elif self.path == "/fast.txt":
            self.head("text/plain", 12)
            self.wfile.write(b"hello wubble")
        elif self.path == "/held.jar":
            self.head("application/java-archive", 64)
            self.wfile.write(b"PK" + b"\0" * 62)
        else:
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(PAGE)))
            self.end_headers()
            self.wfile.write(PAGE)


ThreadingHTTPServer(("127.0.0.1", 8768), Files).serve_forever()
