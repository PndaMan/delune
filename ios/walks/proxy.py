"""Sits between the app and delune and misbehaves on purpose, so one server can be slow, broken or old.

    python3 proxy.py <state> <listen port> <delune port>

slow     every answer waits, the Library checks longest, as over a poor connection to a busy NAS
failing  the Library checks and the catalogue answer 502 with a web page, as a reverse proxy does when delune is down
older    endpoints newer than the last release answer 404, as a server that wasn't updated does
"""

import http.client
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from socketserver import TCPServer

LIBRARY = ("/api/v1/library/", "/api/v1/music/")
# Added after v0.3.0.
NEWER = ("/api/v1/library/jobs", "/api/v1/library/tidy", "/api/v1/library/health/fix-all",
         "/api/v1/library/splits/fix-all", "/api/v1/library/album/", "/api/v1/hunts/batch", "/api/v1/library/checks",
         "/api/v1/library/fix-all")
HOP = {"connection", "keep-alive", "transfer-encoding", "content-length", "host"}


def one_line(text):
    """A line break in a header would start another one."""
    return text.replace("\r", "").replace("\n", "")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    state = "slow"
    upstream = 0

    def refuse(self, status, body, kind):
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def handle_any(self):
        length = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(length) if length else None
        path = self.path.split("?")[0]
        if self.state == "slow":
            time.sleep(3 if path.startswith(LIBRARY) and "/cover" not in path else 0.4)
        elif self.state == "failing" and path.startswith(LIBRARY):
            return self.refuse(502, b"<html><body>502 Bad Gateway</body></html>", "text/html")
        elif self.state == "older" and path.startswith(NEWER):
            return self.refuse(404, b"", "text/plain")
        connection = http.client.HTTPConnection("127.0.0.1", self.upstream, timeout=600)
        try:
            headers = {k: v for k, v in self.headers.items() if k.lower() not in HOP}
            headers["Host"] = self.headers.get("host", "127.0.0.1")
            connection.request(self.command, self.path, body, headers)
            answer = connection.getresponse()
            self.send_response(answer.status)
            for key, value in answer.getheaders():
                if key.lower() not in HOP:
                    self.send_header(one_line(key), one_line(value))
            # Streamed as it comes (events never end), so the end is the connection's.
            self.send_header("connection", "close")
            self.end_headers()
            while chunk := answer.read1(65536):
                self.wfile.write(chunk)
                self.wfile.flush()
        except (OSError, http.client.HTTPException):
            pass
        finally:
            connection.close()
            self.close_connection = True

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = handle_any

    def log_message(self, format, *args):
        sys.stderr.write(f"{time.strftime('%H:%M:%S')} {self.state} {format % args}\n")


class Server(ThreadingHTTPServer):
    # HTTPServer looks its own address up by name when it starts, which takes a Mac half a minute.
    def server_bind(self):
        TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address


def main():
    Handler.state, listen, Handler.upstream = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    threading.stack_size(512 * 1024)
    Server(("127.0.0.1", listen), Handler).serve_forever()


if __name__ == "__main__":
    main()
