"""More than one window: three starts of the app in the check's own folder, with
pages and proxies that say what reached them, and a look at the disk."""
import http.server
import json
import os
from pathlib import Path
import re
import secrets
import select
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit

# The names the proxies lead to the check's own pages. Every other name is
# written down and refused, so nothing of the check reaches a real site.
OWN = re.compile(r"[a-z]+\.check\.test")

STATE = b"""<!doctype html><meta charset=utf-8><title>state</title>
<style>body{height:5000px;margin:0;background:linear-gradient(#174c42,#e5efeb);font:18px system-ui}
a,input,button{position:fixed;left:40px;width:240px;height:48px;box-sizing:border-box;border:0;
border-radius:8px;background:white;color:#174c42;font:18px/48px system-ui;text-align:center}</style>
<a style="top:120px" href="?part=two">Next page</a>
<input style="top:200px" id="words" autocomplete="off">
<button style="top:280px" id="ask">Where am I?</button>
<script>
const born = Math.random().toString(36).slice(2, 8)
const part = location.search.includes('part=two') ? 'two' : 'one'
let answers = 0
const words = document.getElementById('words')
const say = () => document.title = `born ${born} part ${part} at ${Math.round(scrollY)}`
  + ` words ${words.value || 'none'} answers ${answers}`
const answered = () => { answers += 1; say() }
document.getElementById('ask').onclick = () =>
  navigator.geolocation.getCurrentPosition(answered, answered)
words.oninput = say
onscroll = say
onpageshow = say
say()
</script>"""


class World:
    """What reached the pages and the proxies."""

    def __init__(self, folder, mark):
        self.folder, self.mark = folder, mark
        self.lock = threading.Lock()
        self.tunnels = set()
        self.direct = []
        self.heard = [[], []]
        self.started = threading.Event()
        self.began = time.time()

    def left(self):
        """The kinds of place where something of the private window is left."""
        found = set()
        if any(self.folder.glob("zephium-two-*")):
            found.add("folder")
        # The system keeps ~/Library/Cookies from other programs, this one too.
        home = Path.home() / "Library"
        places = [("check", self.folder)]
        places += [(kind, home / kind) for kind in ("WebKit", "Caches", "HTTPStorages")]
        if sys.platform == "darwin":
            for name in ("DARWIN_USER_CACHE_DIR", "DARWIN_USER_TEMP_DIR"):
                place = subprocess.check_output(["getconf", name], text=True).strip()
                places.append((name.split("_")[2].lower(), Path(place)))
        marks = [m for text in (self.mark, "after.check.test", "public.check.test")
                 for m in (text.encode(), text.encode("utf-16-le"))]
        for kind, place in places:
            for file in self.files(kind, place):
                try:
                    if file.stat().st_mtime < self.began - 5 or file.stat().st_size > 64 << 20:
                        continue
                    data = file.read_bytes()
                except OSError:
                    continue
                if any(mark in data for mark in marks):
                    found.add(kind)
        return " ".join(sorted(found)) or "nothing"

    @staticmethod
    def files(kind, place):
        if not place.is_dir():
            return
        # Outside its own folder, only what belongs to this very program.
        roots = [place] if kind == "check" else [
            p for p in place.iterdir()
            if p.name == "zephium-shell"
            or p.name.endswith(("+zephium-shell", "+zephium_shell"))]
        for root in roots:
            if root.is_file():
                yield root
            for folder, _, names in os.walk(root, onerror=lambda _: None):
                for name in names:
                    file = Path(folder) / name
                    if file.is_file() and not file.is_symlink():
                        yield file


def pages(site, world):
    """The check's site with the pages that windows need."""

    class Pages(site):
        def do_GET(self):
            at = urlsplit(self.path)
            if at.path.startswith("/check/"):
                return self.told(at.path[7:], parse_qs(at.query))
            with world.lock:
                if self.client_address[1] not in world.tunnels:
                    world.direct.append(at.path)
            if at.path == "/state":
                return self.page(STATE)
            if at.path == "/cookie":
                seen = re.search(r"visits=(\d{1,4})", self.headers.get("Cookie", ""))
                count = int(seen[1]) + 1 if seen else 1
                # A number of its own, so the same count is still a new title.
                title = f"load {secrets.token_hex(3)} visits {count}"
                return self.page(
                    f"<!doctype html><title>{title}</title><h1>Visit {count}</h1>".encode(),
                    [("Set-Cookie", f"visits={count}; Max-Age=86400; Path=/")])
            super().do_GET()

        def page(self, data, more=()):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Security-Policy",
                             "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'")
            self.send_header("Content-Length", str(len(data)))
            for name, value in more:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)

        def told(self, what, query):
            if what == "heard":
                with world.lock:
                    text = "\n".join(world.heard[int(query["proxy"][0])])
            elif what == "direct":
                with world.lock:
                    text = str(sum(query["path"][0] in path for path in world.direct))
            elif what == "forget":
                with world.lock:
                    world.heard[0].clear()
                    world.heard[1].clear()
                text = "done"
            elif what == "disk":
                text = world.left()
            elif what == "started":
                text = "done" if world.started.wait(15) else "late"
            else:
                text = "unknown"
            self.page(text.encode())

    return Pages


def proxy(world, number, port):
    """A proxy that writes down the names it is asked for."""

    class Proxy(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reach(self, host, to):
            with world.lock:
                if host not in world.heard[number]:
                    world.heard[number].append(host)
            if not (OWN.fullmatch(host) or host == "127.0.0.1" and to == port):
                self.send_error(502)
                return None
            stream = socket.create_connection(("127.0.0.1", port), timeout=10)
            with world.lock:
                world.tunnels.add(stream.getsockname()[1])
            return stream

        def do_CONNECT(self):
            host, _, to = self.path.rpartition(":")
            stream = self.reach(host, int(to) if to.isdigit() else 0)
            if stream is None:
                return
            with stream:
                self.send_response(200)
                self.end_headers()
                both = [self.connection, stream]
                while True:
                    ready, _, _ = select.select(both, [], [], 60)
                    if not ready:
                        return
                    for end in ready:
                        data = end.recv(65536)
                        if not data:
                            return
                        both[end is self.connection].sendall(data)

        def forward(self):
            at = urlsplit(self.path)
            stream = self.reach(at.hostname or "", at.port or 80)
            if stream is None:
                return
            body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            path = at.path + (f"?{at.query}" if at.query else "")
            lines = [f"{self.command} {path} HTTP/1.0"]
            lines += [f"{k}: {v}" for k, v in self.headers.items() if k.lower() != "connection"]
            with stream:
                stream.sendall("\r\n".join(lines).encode() + b"\r\n\r\n" + body)
                while data := stream.recv(65536):
                    self.wfile.write(data)
            self.close_connection = True

        do_GET = do_POST = forward

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Proxy)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def nobody():
    """A port nobody answers at."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def away(folder):
    """Moves every window to a screen that is not there, one over the other."""
    moved = 0
    for file in folder.rglob("*"):
        try:
            if not file.is_file() or file.open("rb").read(16) != b"SQLite format 3\0":
                continue
            with sqlite3.connect(file, timeout=5) as db:
                tables = db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()
                for (table,) in tables:
                    names = [row[1] for row in db.execute(f'PRAGMA table_info("{table}")')]
                    if "key" not in names or "value" not in names:
                        continue
                    row = db.execute(
                        f'SELECT value FROM "{table}" WHERE key=?', ("session.windows",)).fetchone()
                    if not row:
                        continue
                    windows = json.loads(row[0])
                    for window in windows:
                        window["screen"] = "00000000-0000-0000-0000-000000000000"
                        window["frame"] = [5200.0, -2400.0, 1000.0, 700.0]
                    db.execute(f'UPDATE "{table}" SET value=? WHERE key=?',
                               (json.dumps(windows), "session.windows"))
                    moved = len(windows)
        except (OSError, sqlite3.Error, ValueError):
            continue
    return moved


def start(binary, part, env, limit, requests):
    """Runs one part and returns what it said, following its requests."""
    env = dict(env, ZEPHIUM_CHECK_PART=part)
    log, heard = [], [time.monotonic()]
    with subprocess.Popen([binary, "--temporary", "--check-app"], env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as app:
        def drain():
            for raw in app.stdout:
                heard[0] = time.monotonic()
                line = raw[:512].decode(errors="replace").rstrip("\n")
                log.append(line)
                if line.startswith(("PASS ", "FAIL ", "SEEN ", "SCENE ")) or "panicked" in line:
                    print(line, flush=True)
                elif line.startswith("HARNESS "):
                    threading.Thread(target=requests, args=(line[8:], log), daemon=True).start()
        reader = threading.Thread(target=drain, daemon=True)
        reader.start()
        began = time.monotonic()
        while app.poll() is None:
            if time.monotonic() > min(heard[0] + 130, began + limit):
                log.append("FAIL timeout")
                print("FAIL timeout", flush=True)
                app.kill()
            time.sleep(0.2)
        reader.join(timeout=3)
    if app.returncode:
        log.append(f"FAIL {part} part exit {abs(app.returncode)}")
        print(log[-1], flush=True)
    return log


def run(binary, out, site):
    mark = "quiet" + secrets.token_hex(8)
    token = secrets.token_hex(16)
    # Short, because a socket has its path in it.
    folder = Path(tempfile.mkdtemp(prefix="zc-", dir="/private/tmp" if sys.platform == "darwin" else None))
    (folder / f"zephium-check-{token}").mkdir(mode=0o700)
    # A copy of its own, so a build meanwhile doesn't change what runs.
    if sys.platform == "darwin":
        (folder / "app").mkdir()
        subprocess.run(["cp", "-c", binary, folder / "app" / binary.name], check=True)
        binary = folder / "app" / binary.name
    world = World(folder, mark)
    log = []
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), pages(site, world)) as server:
        server.daemon_threads = True
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_port
        proxies = [proxy(world, number, port) for number in (0, 1)]
        ports = [p.server_port for p in proxies] + [nobody()]
        env = dict(os.environ, ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TEMP=str(folder),
                   TMP=str(folder), GPUI_A11Y_ACTIVE="1", ZEPHIUM_CHECK_PORT=str(port),
                   ZEPHIUM_CHECK_OUT=str(out), ZEPHIUM_CHECK_MARK=mark,
                   ZEPHIUM_CHECK_PROXIES=",".join(f"127.0.0.1:{p}" for p in ports))
        for name in ("ZEPHIUM_SEARCH_ORIGIN", "ZEPHIUM_MODEL_ORIGIN"):
            env.pop(name, None)

        def requests(what, log):
            address = [f"http://127.0.0.1:{port}/link"] if what == "address" else []
            try:
                done = subprocess.run([binary, "--temporary", *address], env=env, timeout=15,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                ok = done.returncode == 0
            except subprocess.TimeoutExpired:
                ok = False
            log.append(("PASS " if ok else "FAIL ") + f"second start ends itself {what}")
            print(log[-1], flush=True)
            if what == "address":
                world.started.set()

        try:
            log += start(binary, "first", env, 600, requests)
            left = world.left()
            log.append(("PASS" if left == "nothing" else "FAIL") + " nothing private after leaving")
            print(log[-1], left, flush=True)
            log += start(binary, "second", env, 240, requests)
            moved = away(folder / f"zephium-check-{token}")
            log.append(("PASS" if moved == 4 else "FAIL") + " windows moved to a lost screen")
            log += start(binary, "third", env, 240, requests)
        finally:
            for p in proxies:
                p.shutdown()
            server.shutdown()
            shutil.rmtree(folder, ignore_errors=True)
    return log


# Each must have been said by the app; three of them leave in order.
NEEDED = ("first window", "windows before leaving", "nothing left on the disk", "own runs",
          "windows before the system leaves", "windows walked")


def verdict(log):
    passes = [line[5:] for line in log if line.startswith("PASS ")]
    failures = [line[5:] for line in log if line.startswith("FAIL ")]
    failures += [f"missing {need}" for need in NEEDED if need not in passes and need not in failures]
    if passes.count("clean quit") != 3:
        failures.append(f"{passes.count('clean quit')} of 3 clean quits")
    return passes, failures
