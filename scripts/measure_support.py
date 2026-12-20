"""Local measurement page and throwaway directory lifetime."""
from contextlib import contextmanager
import http.server
import os
from pathlib import Path
import tempfile
import time


def retry_locked(operation):
    # Web view helpers can briefly hold files after the shell exits.
    deadline = time.monotonic() + 30
    while True:
        try:
            return operation()
        except OSError as error:
            if (os.name != "nt" or error.winerror not in (5, 32, 33, 145)
                    or time.monotonic() >= deadline):
                raise
            time.sleep(0.1)


@contextmanager
def temporary_profile(prefix="zephium-perf-"):
    folder = tempfile.TemporaryDirectory(prefix=prefix)
    try:
        yield Path(folder.name)
    finally:
        retry_locked(folder.cleanup)


body = "".join(f"<h2>Part {i}</h2><p>{'A quiet line about walking along the coast in March. ' * 12}</p>" for i in range(60))


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        d = f"<!doctype html><title>Page {self.path}</title><body style='font:17px sans-serif;max-width:70ch;margin:3em auto'>{body}".encode()
        self.send_response(200); self.send_header("content-type", "text/html; charset=utf-8"); self.send_header("content-length", str(len(d))); self.end_headers(); self.wfile.write(d)
    def log_message(self, *a): pass
