"""More than one window: three starts of the app in the check's own folder, with
pages and proxies that say what reached them, and a look at the disk."""
from contextlib import closing
import base64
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

import check_quit
import start_app

# The names the proxies lead to the check's own pages. Every other name is
# written down and refused, so nothing of the check reaches a real site.
OWN = re.compile(r"[a-z]+\.check\.test")

STATE = b"""<!doctype html><meta charset=utf-8><title>state</title>
<style>body{height:5000px;margin:0;background:#174c42;font:18px system-ui}
a,input,button{position:fixed;left:40px;width:240px;height:48px;box-sizing:border-box;border:0;
border-radius:8px;background:white;color:#174c42;font:18px/48px system-ui;text-align:center}input{text-align:left}</style>
<a style="top:120px" href="?part=two">Next page</a>
<input style="top:200px" id="words" autocomplete="off">
<button style="top:280px" id="ask">Where am I?</button>
<script>
const born = Math.random().toString(36).slice(2, 8)
const part = location.search.includes('part=two') ? 'two' : 'one'
let answers = 0, keys = 0, edits = 0, downs = 0
const words = document.getElementById('words')
const say = () => document.title = `born ${born} part ${part} at ${Math.round(scrollY)}`
  + ` words ${words.value || 'none'} answers ${answers}`
  + ` caret ${Number(document.activeElement === words)} keys ${keys} edits ${edits} downs ${downs}`
const answered = () => { answers += 1; say() }
document.getElementById('ask').onclick = () =>
  navigator.geolocation.getCurrentPosition(answered, answered)
document.getElementById('ask').onmousedown = e => e.preventDefault()
// A second witness if the window never receives the new title. No field text.
const report = () => {
    say()
    if (part === 'two' && downs <= 6 && keys <= 6 && edits <= 6) {
        new Image().src = `/form/${downs}/${keys}/${edits}/${Number(words.value === 'por')}`
    }
}
words.onfocus = report
words.onblur = say
words.onkeydown = () => { keys += 1; report() }
words.oninput = () => { edits += 1; report() }
addEventListener('mousedown', () => { downs += 1; report() }, true)
onscroll = say
onpageshow = say
say()
</script>"""


PIXEL = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
RESOURCES = ("private", "picture.png", "favicon.ico")
PRIVATE = b"""<!doctype html><meta charset=utf-8><title>Loading</title>
<style>body{background:#174c42;color:white;font:20px system-ui;margin:48px}</style>
<link rel=icon type=image/png href="/MARK/favicon.ico">
<h1>Private field notes</h1>
<img src="/MARK/picture.png">
<script>
localStorage.setItem('proof', 'MARK')
document.cookie = 'proof=MARK; Max-Age=86400; Path=/'
onload = () => {
    if ([...document.images].every(i => i.naturalWidth === 1)
        && localStorage.getItem('proof') === 'MARK' && document.cookie.includes('proof=MARK'))
        document.title = 'Private resources loaded'
}
</script>"""


# No one answers here. While the proxies are off, a connection to it can only
# be one that goes past them.
NOWHERE = "192.0.2.1"


def reaching(port):
    """Whether this computer holds a TCP connection to that address."""
    # The system hands some programs an empty list instead of refusing. The two
    # tools don't share that, and the watcher's own try proves one of them.
    for tool, sign in ((["netstat", "-an", "-p", "tcp"], "."), (["nettop", "-m", "tcp", "-n", "-L", "1"], ":")):
        out = subprocess.run(tool, capture_output=True, text=True, timeout=5).stdout
        if re.search(rf"{re.escape(NOWHERE + sign + str(port))}\b", out):
            return True
    return False


class Watch:
    """Looks for connections past the proxies until it is asked what it saw."""

    def __init__(self):
        # First that it would notice one, at a port no page asks for.
        self.works, late = False, time.monotonic() + 10
        while not self.works and time.monotonic() < late:
            with socket.socket() as own:
                own.setblocking(False)
                begun = own.connect_ex((NOWHERE, 81))
                self.works = any(reaching(81) or time.sleep(0.05) for _ in range(20))
                if not self.works:
                    ended = own.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR)
                    print(f"SEEN the watcher's own try answered {begun}, then {ended}", flush=True)
        self.seen = self.looks = 0
        self.over = threading.Event()
        self.thread = threading.Thread(target=self.look, daemon=True)
        self.thread.start()

    def look(self):
        while not self.over.wait(0.1):
            self.seen += reaching(80)
            self.looks += 1

    def end(self):
        # A busy computer looks slowly. The proxies are still off, and a
        # connection no one answers stays listed, so go on until enough looks.
        late = time.monotonic() + 15
        while self.looks <= 20 and time.monotonic() < late:
            time.sleep(0.05)
        self.over.set()
        self.thread.join(6)
        return f"{int(self.works)} {self.looks} {self.seen}"


class World:
    """What reached the pages and the proxies."""

    def __init__(self, folder, mark, token):
        self.folder, self.mark = folder, mark
        self.lock = threading.Lock()
        self.tunnels = {}
        self.routes = {name: [0, 0, 0] for name in RESOURCES}
        self.proxies = []
        self.release = threading.Event()
        self.expired = threading.Event()
        self.public_done = threading.Event()
        self.public_done.set()
        self.direct = 0
        self.watch = None
        self.form = None
        self.token = token
        self.root = folder / f"zephium-check-{token}"
        self.heard = [[], []]
        self.started = threading.Event()
        self.began = time.time()
        self.locked = {}

    def left(self, *, live=False):
        """The kinds of place where something of the private window is left."""
        found = set()
        if any(self.folder.glob("zephium-two-*")):
            found.add("folder")
        # Never inspect the shared system cookie jar.
        home = Path.home() / "Library"
        places = [("check", self.folder)]
        if sys.platform != "win32":
            places += [(kind, home / kind) for kind in ("WebKit", "Caches", "HTTPStorages")]
        if sys.platform == "darwin":
            for name in ("DARWIN_USER_CACHE_DIR", "DARWIN_USER_TEMP_DIR"):
                place = subprocess.check_output(["getconf", name], text=True).strip()
                places.append((name.split("_")[2].lower(), Path(place)))
        marks = [text.encode(codec) for text in (self.mark, "private.check.test", "after.check.test", "public.check.test")
                 for codec in ("ascii", "utf-16-le", "utf-16-be")]
        overlap = max(map(len, marks))
        # Retry the exact paths after shutdown, even if they no longer
        # appear in the walk or now have an older modification time.
        retry = {} if live else self.locked.copy()

        def inspect(kind, file, required=False):
            def match():
                found.add(kind)
                if sys.platform == "win32":
                    relative = str(file.relative_to(self.folder)).replace(self.mark, "[marker]")
                    print(f"SEEN private match {relative!r}", flush=True)
            if self.mark in file.name:
                match()
            try:
                if required:
                    if file.is_symlink() or any(p.is_symlink() for p in file.parents):
                        found.add("unreadable-" + kind)
                        return
                elif file.stat().st_mtime < self.began - 5 or file.parent == self.folder / "app":
                    return
                with file.open("rb") as stream:
                    tail = b""
                    while block := stream.read(256 * 1024):
                        data = tail + block
                        if any(mark in data for mark in marks):
                            match()
                            break
                        tail = data[-overlap:]
            except FileNotFoundError:
                # A journal removed at shutdown leaves nothing behind.
                return
            except OSError as error:
                if sys.platform == "win32":
                    name = file.name.replace(self.mark, "[marker]")
                    print(f"SEEN unreadable {kind} {name!r} {'live' if live else 'after exit'}", flush=True)
                    # The CRT can report a byte-range lock as EACCES without
                    # a Win32 code. Never defer other I/O failures.
                    if live and (getattr(error, "winerror", None) in (32, 33)
                                 or isinstance(error, PermissionError)):
                        if file in self.locked or len(self.locked) < 4096:
                            self.locked[file] = kind
                            return
                found.add("unreadable-" + kind)

        for file, kind in retry.items():
            inspect(kind, file, required=True)
        for kind, place in places:
            for file in self.files(kind, place):
                if file not in retry:
                    inspect(kind, file)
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
            if root.is_symlink():
                continue
            if root.is_file():
                yield root
            def check_error(error):
                if not isinstance(error, FileNotFoundError):
                    raise error
            for folder, _, names in os.walk(root, onerror=check_error):
                for name in names:
                    file = Path(folder) / name
                    if file.is_file() and not file.is_symlink():
                        yield file


def pages(site, world):
    """The check's site with the pages that windows need."""

    class Pages(site):
        timeout = 10

        def do_GET(self):
            at = urlsplit(self.path)
            if at.path.startswith("/check/"):
                if self.headers.get("X-Check") != world.token:
                    return self.send_error(403)
                return self.told(at.path[7:], parse_qs(at.query))
            if match := re.fullmatch(r"/form/([0-6])/([0-6])/([0-6])/([01])", at.path):
                # The requests may arrive in a different order.
                counts = tuple(map(int, match.groups()))
                with world.lock:
                    world.form = max(world.form or counts, counts)
                return self.page(b"")
            with world.lock:
                route = world.tunnels.get(self.client_address[1], 2)
                if route == 2 and at.path == "/broken":
                    world.direct += 1
                name = at.path.removeprefix(f"/{world.mark}/")
                if name in world.routes:
                    world.routes[name][route] += 1
            if name == "private":
                return self.page(PRIVATE.replace(b"MARK", world.mark.encode()))
            if name in RESOURCES:
                self.send_response(200)
                self.send_header("Content-Type", "image/png")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Length", str(len(PIXEL)))
                self.end_headers()
                self.wfile.write(PIXEL)
                return
            if at.path == "/broken":
                return self.page(b"<title>Direct connection</title>")
            if at.path == "/state":
                return self.page(STATE)
            if at.path == "/cookie":
                seen = re.search(r"visits=(\d{1,4})", self.headers.get("Cookie", ""))
                count = int(seen[1]) + 1 if seen else 1
                # A number of its own, so the same count is still a new title.
                title = f"load {secrets.token_hex(3)} visits {count}"
                return self.page(
                    f"""<!doctype html><h1>Visit {count}</h1><script>
                    const old = localStorage.getItem("visits")
                    localStorage.setItem("visits", "{count}")
                    document.title = "{title} stored " + (old === null ? "empty" : old)
                    </script>""".encode(),
                    [("Set-Cookie", f"visits={count}; Max-Age=86400; Path=/")])
            super().do_GET()

        def page(self, data, more=()):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Security-Policy",
                             "default-src 'none'; img-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'")
            self.send_header("Content-Length", str(len(data)))
            for name, value in more:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)

        def told(self, what, query):
            if what == "heard":
                with world.lock:
                    text = "\n".join(world.heard[int(query["proxy"][0])])
            elif what == "hold-public":
                world.public_done.clear()
                text = "held"
            elif what == "end-public":
                world.public_done.set()
                text = "done"
            elif what == "direct":
                with world.lock:
                    text = str(world.direct)
            elif what == "form":
                with world.lock:
                    text = str(world.form)
            elif what == "forget":
                with world.lock:
                    world.heard[0].clear()
                    world.heard[1].clear()
                text = "done"
            elif what == "routes":
                with world.lock:
                    text = " ".join(str(n) for row in world.routes.values() for n in row)
            elif what == "stop":
                n = int(query["proxy"][0])
                server = world.proxies[n]
                server.shutdown()
                server.server_close()
                if sys.platform == "darwin" and not world.watch:
                    world.watch = Watch()
                text = "stopped"
            elif what == "past":
                watch, world.watch = world.watch, None
                text = watch.end() if watch else "0 0 0"
            elif what == "resume":
                n = int(query["proxy"][0])
                address = world.proxies[n].server_address
                world.proxies[n] = proxy(world, n, self.server.server_port, address)
                text = "ready"
            elif what == "hold":
                # Hold just the named profile's product writer until shutdown starts.
                profile = query["profile"][0]
                if not re.fullmatch(r"[a-zA-Z0-9-]{1,64}", profile):
                    return self.send_error(400)
                path = world.root / "product" / f"product-{profile}.sqlite"
                with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=3)) as db:
                    db.execute("BEGIN IMMEDIATE")
                    self.page(b"held")
                    self.connection.shutdown(socket.SHUT_WR)
                    if not world.release.wait(4):
                        world.expired.set()
                    db.rollback()
                return
            elif what == "disk":
                try:
                    text = world.left(live=True)
                except OSError:
                    text = "unreadable"
            elif what == "started":
                text = "done" if world.started.wait(15) else "late"
            else:
                text = "unknown"
            self.page(text.encode())

    return Pages


def proxy(world, number, port, address=("127.0.0.1", 0)):
    """A proxy that writes down the names it is asked for."""

    class Proxy(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        timeout = 10
        upstream = None

        def finish(self):
            if self.upstream is not None:
                with world.lock:
                    world.tunnels.pop(self.upstream, None)
            super().finish()

        def reach(self, host, to):
            with world.lock:
                if host not in world.heard[number] and len(world.heard[number]) < 128:
                    world.heard[number].append(host)
            # Keep the anonymous controller alive until the walk checks its
            # actual engine partition. No upstream TLS connection is made.
            if host == "public.check.test" and to == 443:
                world.public_done.wait(10)
            # HTTPS targets prove CONNECT only. Never feed TLS to the HTTP site.
            if not (to == 80 and (OWN.fullmatch(host) or host == "192.0.2.1")
                    or host == "127.0.0.1" and to == port):
                self.send_error(502)
                return None
            stream = socket.create_connection(("127.0.0.1", port), timeout=10)
            with world.lock:
                self.upstream = stream.getsockname()[1]
                world.tunnels[self.upstream] = number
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
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 <= length <= 8192:
                stream.close()
                return self.send_error(400)
            body = self.rfile.read(length)
            path = at.path + (f"?{at.query}" if at.query else "")
            lines = [f"{self.command} {path} HTTP/1.0"]
            lines += [f"{k}: {v}" for k, v in self.headers.items() if k.lower() != "connection"]
            with stream:
                stream.sendall("\r\n".join(lines).encode() + b"\r\n\r\n" + body)
                while data := stream.recv(65536):
                    self.wfile.write(data)
            self.close_connection = True

        do_GET = do_POST = forward

    server = http.server.ThreadingHTTPServer(address, Proxy)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def away(folder):
    """Moves every window to a screen that is not there, one over the other."""
    path = folder / "meta.sqlite"
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=5)) as db:
        row = db.execute("SELECT value FROM settings WHERE key='session.windows'").fetchone()
        if not row:
            return 0
        windows = json.loads(row[0])
        for window in windows:
            window["screen"] = "00000000-0000-0000-0000-000000000000"
            window["frame"] = [5200.0, -2400.0, 1000.0, 700.0]
        db.execute("UPDATE settings SET value=? WHERE key='session.windows'", (json.dumps(windows),))
        db.commit()
        return len(windows)


FRONT_REQUIRED = "FAIL the check needs the window in front"


def start(binary, part, env, limit, requests, world):
    """Runs one part and returns what it said, following its requests."""
    env = dict(env, ZEPHIUM_CHECK_PART=part)
    log, heard = [], [time.monotonic()]
    quit_at = []
    with subprocess.Popen(start_app.command(binary, "--temporary", "--check-app"), env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as app:
        def drain():
            for raw in iter(lambda: app.stdout.readline(1024), b""):
                heard[0] = time.monotonic()
                line = raw.decode(errors="replace").rstrip("\r\n")
                if len(log) >= 4096:
                    continue
                log.append(line)
                if line == "DRAIN" and part == "first":
                    world.release.set()
                if line == "QUITTING" and not quit_at:
                    quit_at.append(time.monotonic())
                if line.startswith(("PASS ", "FAIL ", "SEEN ", "Browser shutdown incomplete")) \
                        or check_quit.TIMING.fullmatch(line):
                    print(line, flush=True)
                elif line.startswith("view-create: provisional first-load navigation failed before commit"):
                    print("SEEN view retired before first commit", flush=True)
                elif line in ("HARNESS start", "HARNESS address"):
                    threading.Thread(target=requests, args=(line[8:], log), daemon=True).start()
        reader = threading.Thread(target=drain, daemon=True)
        reader.start()
        began = time.monotonic()
        while app.poll() is None:
            if time.monotonic() > min(heard[0] + 130, began + limit, quit_at[0] + 8 if quit_at else float("inf")):
                print(f"SEEN {part} exceeded deadline after {time.monotonic() - began:.2f} seconds", flush=True)
                log.append("FAIL timeout")
                print("FAIL timeout", flush=True)
                app.kill()
            try:
                app.wait(timeout=0.01 if quit_at else 0.05)
            except subprocess.TimeoutExpired:
                pass
        ended = time.monotonic()
        reader.join(timeout=3)
    if log.count("PASS clean quit") != 1:
        print(f"SEEN {part} clean quit count {log.count('PASS clean quit')}", flush=True)
        log.append(f"FAIL {part} drain")
    if part in ("first", "second"):
        elapsed = ended - quit_at[0] if quit_at else None
        ok = elapsed is not None and elapsed <= 8 and app.returncode == 0
        if part == "first":
            ok &= world.release.is_set() and not world.expired.is_set()
        if part == "second" and sys.platform == "darwin" and "PASS system quit received" not in log:
            print("SEEN no quit Apple event at the application delegate", flush=True)
            log.append("FAIL system quit received")
        print(f"SEEN {part} quit seconds {elapsed}, exit {app.returncode}, "
              f"writer hold expired {world.expired.is_set()}", flush=True)
        log.append(("PASS " if ok else "FAIL ") + part + " quit within eight seconds")
    if app.returncode:
        log.append(f"FAIL {part} part exit {abs(app.returncode)}")
        print("SEEN", log[-1], flush=True)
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
    world = World(folder, mark, token)
    log = []
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), pages(site, world)) as server:
        server.daemon_threads = True
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_port
        proxies = [proxy(world, number, port) for number in (0, 1)]
        world.proxies = proxies
        ports = [p.server_port for p in proxies]
        env = dict(os.environ, ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TEMP=str(folder),
                   TMP=str(folder), GPUI_A11Y_ACTIVE="1", ZEPHIUM_CHECK_PORT=str(port),
                   ZEPHIUM_CHECK_OUT=str(out), ZEPHIUM_CHECK_MARK=mark,
                   ZEPHIUM_CHECK_PROXIES=",".join(f"127.0.0.1:{p}" for p in ports))
        for name in ("ZEPHIUM_SEARCH_ORIGIN", "ZEPHIUM_MODEL_ORIGIN"):
            env.pop(name, None)

        def requests(what, log):
            address = [f"http://127.0.0.1:{port}/link"] if what == "address" else []
            try:
                done = subprocess.run(start_app.command(binary, "--temporary", *address), env=env, timeout=15,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                ok = done.returncode == 0
            except subprocess.TimeoutExpired:
                ok = False
            log.append(("PASS " if ok else "FAIL ") + f"second start ends itself {what}")
            print("SEEN second start", what, "success", ok, flush=True)
            if what == "address":
                world.started.set()

        try:
            log += start(binary, "first", env, 600, requests, world)
            if sys.platform == "win32" and FRONT_REQUIRED in log:
                return log
            with world.lock:
                for name, row in world.routes.items():
                    ok = row[0] > 0 and row[1:] == [0, 0]
                    log.append(("PASS " if ok else "FAIL ") + "only proxy for " + name)
                    print(f"SEEN {name} via first, second, direct {row}", flush=True)
            left = world.left()
            log.append(("PASS" if left == "nothing" else "FAIL") + " nothing private after leaving")
            print(f"SEEN after exit {left}", log[-1], flush=True)
            log += start(binary, "second", env, 240, requests, world)
            moved = away(folder / f"zephium-check-{token}")
            print(f"SEEN {moved} saved windows", flush=True)
            log.append(("PASS" if moved == 4 else "FAIL") + " windows moved to a lost screen")
            log += start(binary, "third", env, 240, requests, world)
        except (OSError, sqlite3.Error, ValueError, subprocess.SubprocessError) as error:
            print("SEEN window harness", type(error).__name__, flush=True)
            log.append("FAIL window harness")
        finally:
            world.release.set()
            for p in proxies:
                p.shutdown()
                p.server_close()
            server.shutdown()
            try:
                shutil.rmtree(folder)
            except OSError as error:
                print("SEEN temporary cleanup", type(error).__name__, flush=True)
                log.append("FAIL temporary cleanup")
    return log


# Require positive evidence even when a scene ends early or a child exits silently.
NEEDED = (
    "own workspace", "own words in the field", "own view of it", "note in both",
    "form has the caret", "words in the form", "kept the keyboard", "page asks", "answered",
    "suggestions by the proxy", "search by the proxy", "public card", "public page live", "public card by the proxy",
    "private page by the proxy", "no page without the proxy ordinary address",
    "no page without the proxy private name", "no page without the proxy ordinary name",
    "kept words 1", "kept words 0", "kept at 1", "kept at 0", "answered once",
    "private resources loaded", "private favicon decoded", "page picture and favicon only through proxy",
    "no page without the proxy private address", "nothing sent directly", "nothing left on the disk",
    "nothing private after leaving", "own sign-ins", "original sign-ins intact", "own runs",
    "named profile lock held", "named page stopped", "named profile lock returned", "named profile removed",
    "the work stands in the sidebar", "note unfinished at quit", "windows before leaving", "final edit durable", "private window stays gone",
    "first quit within eight seconds", "second quit within eight seconds", "windows walked",
    *(f"window {n} {field}" for n in range(3)
      for field in ("workspace", "page", "view", "place", "words", "cards")),
)
if sys.platform == "win32":
    NEEDED += ("location waits before move", "band canvas", "band page", "band private")
if sys.platform == "darwin":
    NEEDED += ("address reached through proxy", "address by the proxy",
               "windows before the system leaves", "system quit received", "words of the closed window")


def verdict(log):
    passes = [line[5:] for line in log if line.startswith("PASS ")]
    failures = [line[5:] for line in log if line.startswith("FAIL ")]
    if sys.platform == "win32" and FRONT_REQUIRED in log:
        # The walk never started. Keep its explicit failure and any errors
        # from cleanup without inventing failures for each unrun scene.
        return passes, failures
    for need, count in [(key, 1) for key in NEEDED] + [
        ("form and question intact", 2), ("form edited after move", 2), ("kept history", 2), ("asks where it is", 2),
        ("no longer asks where it was", 2), ("first window", 3), ("live scroll after move", 2), ("surviving window intact", 2),
        ("surviving page editable", 2), ("clean quit", 3)
    ]:
        seen = passes.count(need)
        if seen != count and need not in failures:
            failures.append(f"{seen} of {count} {need}")
            print(f"SEEN {failures[-1]}", flush=True)
    return passes, failures
