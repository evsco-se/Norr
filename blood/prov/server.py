"""Local test server for proof c. Writes every path that reaches it to the log file."""
import http.server
import pathlib
import sys

pages, log = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
FILES = {
    "/": ("text/html; charset=utf-8", (pages / "meddelanden.html").read_bytes()),
    "/tillaten.js": ("text/javascript", b"window.tillaten = true\n"),
    "/annons.js": ("text/javascript", b"window.annons = true\n"),
    "/annons-script.js": ("text/javascript", b"window.annonsScript = true\n"),
}


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with log.open("a", encoding="utf-8") as out:
            out.write(self.path + "\n")
        kind, body = FILES.get(self.path, ("text/plain", b""))
        self.send_response(200 if self.path in FILES else 404)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
print(server.server_port, flush=True)
server.serve_forever()
