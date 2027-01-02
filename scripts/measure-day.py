"""A day in one throwaway window. Run from a checkout with the app build."""
import argparse
from collections import defaultdict, deque
from contextlib import contextmanager, ExitStack
import ctypes
import http.server
import json
import math
import os
from pathlib import Path
import queue
import re
import runpy
import secrets
from statistics import median
import subprocess
import sys
import tempfile
import threading
import time

from check_pages import Failure, require
from measure_support import body, temporary_profile
import start_app

ROOT = Path(__file__).resolve().parents[1]
MOVIE = ROOT / "crates/zephium-shell/tests/overlay/movie.py"
CLOCK = time.monotonic
NOTES = (
    "Each run uses one new profile. cards_here counts pages in the current workspace. "
    "Resident includes hidden views across workspaces."
    + ("" if sys.platform == "win32" else " Suspension state is not measured."),
    "Eligible hidden pages can suspend immediately. "
    "Discard uses real hidden time, normally 15 min (5 or 60 min in other memory modes). "
    "Pressure and the ten-view limit can evict earlier. A short rest misses timed discard.",
    "Settled means less than 1% memory variation over five seconds.",
    "Motion is 15 s scrolling then 15 s zooming. Frame is the interval between presentations "
    "during animation. Draw is window draw time. scroll_frame and scroll_draw isolate scrolling.",
    "Process rows within each kind are ordered by creation time at each step. "
    "Identities are PID and birth time. A dash means not measured or absent.",
    "Cost is normal minus the named variant within each run. Positive means normal costs more.",
)

VIDEO = """<video muted autoplay loop playsinline src="/motion.mp4" style="width:95%"></video>
<script>
const video = document.querySelector("video");
let prior = 0, loops = 0;
function frame(now, data) {
    if (video.error || video.paused || !video.muted || !video.loop) return;
    if (data.mediaTime < prior) loops++;
    prior = data.mediaTime;
    if (loops >= 8 && data.presentedFrames > 60) ready();
    else video.requestVideoFrameCallback(frame);
}
video.addEventListener("playing", () => video.requestVideoFrameCallback(frame), {once:true});
</script>"""
PICTURES = "".join(f'<img width="240" height="160" src="/picture/{n}">' for n in range(60))
ANIMATION = """<style>@keyframes drift { to { transform:translateX(65vw) } }
section { width:25vw;height:60vh;background:#356e67;animation:drift 2s infinite alternate }
</style><section></section>
<script>document.querySelector("section").onanimationstart = ready</script>"""
TIMERS = """<output></output><script>
let tick = 0;
setInterval(() => {
    document.querySelector("output").value = ++tick;
    if (tick === 3) ready();
}, 125);
setInterval(() => document.body.style.paddingLeft = (tick % 20) + "px", 750);
</script>"""


PAGE_CONTENT = dict(text=body, pictures=PICTURES, animation=ANIMATION, timers=TIMERS, video=VIDEO)


def page_kind(n):
    return ("text", "pictures", "animation", "timers", "text")[n % 5] if n < 38 else "video"


def page(n):
    kind = page_kind(n)
    content = PAGE_CONTENT[kind]
    if sys.platform == "win32" and kind == "pictures":
        content += """<script>onload = () => {
            const count = [...document.images].filter(img => img.naturalWidth).length;
            if (document.images.length === 60 && count === 60) ready();
            else document.title = "Pictures " + count;
        }</script>"""
    elif kind in ("text", "pictures"):
        content += """<script>onload = () => {
            if ([...document.images].every(img => img.naturalWidth)) ready();
        }</script>"""
    return (f"<!doctype html><meta charset=utf-8><title>Loading</title>"
            f"<script>function ready() {{ document.title = 'Ready {n}'; }}</script>"
            f"<body style='font:18px system-ui'><h1>Coastal notes</h1>{content}").encode()


def search(origin, query):
    items = [dict(id=str(n), kind="web", title=f"{query} near mile {n}",
                  url=f"{origin}/page/{n}", site=dict(name="Coastal notes"),
                  text="A field guide to the shore and the walk from the ferry.",
                  facts=[], keep="session") for n in range(12)]
    events = [("start", dict(search="local", expect=["web"])),
              ("items", dict(part="web", items=items)), ("done", dict(cost={}))]
    return "".join(f"event: {key}\ndata: {json.dumps(value)}\n\n"
                   for key, value in events).encode()


class Site(http.server.ThreadingHTTPServer):
    if sys.platform == "win32":
        request_queue_size = max(24, http.server.ThreadingHTTPServer.request_queue_size)

    def __init__(self, beside=None):
        self.beside = beside
        self.rejected = 0
        self.slots = threading.BoundedSemaphore(24)
        super().__init__(("127.0.0.1", 0), Local)

    def process_request(self, request, address):
        if not self.slots.acquire(blocking=False):
            self.rejected += 1
            return self.shutdown_request(request)
        try:
            super().process_request(request, address)
        except Exception:
            self.slots.release()
            raise

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.slots.release()

    def handle_error(self, request, address):
        # A page may cancel an outstanding range on navigation.
        if not isinstance(sys.exc_info()[1], ConnectionError):
            self.failed.set()


class Local(http.server.BaseHTTPRequestHandler):
    timeout = 5
    if sys.platform == "win32":
        # Reuse connections for the sixty pictures on a page.
        protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def reply(self, mime, data):
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        policy = ("default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; "
                  "img-src 'self'; media-src 'self'; frame-ancestors 'none'")
        if self.server.beside and self.path == "/page/0":
            policy += "; connect-src 'self'"
        self.send_header("Content-Security-Policy", policy)
        if sys.platform == "win32" and mime != "image/svg+xml":
            self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if self.path == "/input" and self.server.beside:
                if (self.headers.get("Origin") != self.server.origin or not 0 < size <= 64
                        or not self.server.beside.receive(self.rfile.read(size))):
                    return self.send_error(400)
                return self.reply("text/plain", b"")
            if self.path != "/v1/search" or not 0 < size <= 8192:
                return self.send_error(400)
            query = json.loads(self.rfile.read(size))["query"]
            if query not in ("coastal walks", "island ferries", "sandstone cliffs"):
                return self.send_error(400)
        except (ValueError, KeyError, TypeError, RecursionError):
            return self.send_error(400)
        return self.reply("text/event-stream", search(self.server.origin, query))

    def do_GET(self):
        if self.server.beside and self.path == "/page/0":
            return self.reply("text/html; charset=utf-8", self.server.beside.page())
        if self.path == "/motion.mp4" and self.server.movie is not None:
            return self.video()
        if match := re.fullmatch(r"/page/([0-9]{1,2})", self.path):
            if (n := int(match[1])) <= 38:
                return self.reply("text/html; charset=utf-8", page(n))
        if match := re.fullmatch(r"/picture/([0-9]{1,2})", self.path):
            n = int(match[1])
            svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="480" height="320">'
                   f'<rect width="480" height="320" fill="#bad5db"/>'
                   f'<circle cx="{50 + n * 6}" cy="90" r="44" fill="#fae6ab"/>'
                   f'<path d="M0 180Q200 {n * 3} 480 210V320H0Z" fill="#34645d"/></svg>')
            return self.reply("image/svg+xml", svg.encode())
        self.send_error(404)

    def video(self):
        size = self.server.movie.stat().st_size
        start, end = 0, size - 1
        requested = self.headers.get("Range")
        if requested is not None:
            match = re.fullmatch(r"bytes=([0-9]{1,8})-([0-9]{0,8})", requested)
            if match:
                start, end = int(match[1]), min(end, int(match[2] or end))
            if not match or start > end:
                return self.send_error(416)
        self.send_response(206 if requested else 200)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Type", "video/mp4")
        self.send_header("Content-Length", str(end - start + 1))
        if sys.platform == "win32":
            self.send_header("Connection", "close")
        if requested:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        with self.server.movie.open("rb") as file:
            file.seek(start)
            while start <= end:
                chunk = file.read(min(65536, end - start + 1))
                if not chunk:
                    break
                self.wfile.write(chunk)
                start += len(chunk)


@contextmanager
def local_site(folder, platform, beside=None, sleep_only=False):
    movie = folder / "motion.mp4"
    if not beside and not sleep_only:
        runpy.run_path(str(MOVIE))["write_movie"](movie)
    with Site(beside) as site:
        site.failed = threading.Event()
        site.movie = None if beside or sleep_only else movie
        site.origin = f"http://127.0.0.1:{site.server_port}"
        clean = {k: v for k, v in os.environ.items()
                 if not k.upper().startswith(("ZEPHIUM_", "GPUI_", *platform.STRIP))
                 and k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY")}
        env = dict(clean, TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder),
                   NO_PROXY="127.0.0.1", ZEPHIUM_CHECK_ONLY="day", ZEPHIUM_CHECK_PART="day",
                   ZEPHIUM_CHECK_OUT=str(folder), ZEPHIUM_CHECK_PORT=str(site.server_port),
                   ZEPHIUM_CHECK_NO_CAMERA="1", ZEPHIUM_SEARCH_ORIGIN=site.origin)
        thread = threading.Thread(target=site.serve_forever, daemon=True)
        thread.start()
        try:
            yield env, site
            require(not site.failed.is_set(), "local site failed")
        finally:
            site.shutdown()
            thread.join(3)
            if sys.platform == "win32" and thread.is_alive():
                raise Failure(f"site: stopped=false rejected={site.rejected}")


class Mac:
    BINARY = "zephium-shell"
    STRIP = ()
    NOTES = ("macOS measures the shell and renderer PIDs supplied by its surfaces. "
             "Other helpers, private bytes, handles, GUI objects, GPU, context switches, "
             "tray icon and post-quit helper count are not measured. Close means windowless.",)

    @staticmethod
    def options(parser):
        pass

    @staticmethod
    def variants(args):
        return ["normal"]

    @staticmethod
    @contextmanager
    def launch(command, env):
        app = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
        try:
            yield Mac(app)
        finally:
            if app.poll() is None:
                app.kill()
            app.wait(timeout=5)
            app.stdin.close()

    def __init__(self, app):
        self.app = app
        self.lib = ctypes.CDLL(None)
        scale = (ctypes.c_uint32 * 2)()
        require(not self.lib.mach_timebase_info(ctypes.byref(scale)), "clock scale")
        self.scale = scale[0] / scale[1] / 1e9
        self.root = self.usage(app.pid)[0]
        self.renderers = {}

    def usage(self, pid):
        info = (ctypes.c_uint64 * 12)()
        require(not self.lib.proc_pid_rusage(pid, 0, ctypes.byref(info)), "process usage")
        return (pid, info[10]), (info[2] + info[3]) * self.scale, info[8], info[9]

    def snapshot(self, renderers):
        rows = []
        groups = {}
        self.renderers = {}
        for pid in {self.app.pid, *renderers}:
            key, _, rss, footprint = self.usage(pid)
            role = "shell" if pid == self.app.pid else "renderer"
            require(key[1] >= self.root[1] and (role != "shell" or key == self.root), "PID changed")
            self.renderers[key] = role
            row = dict(count=1, resident_bytes=rss, footprint_bytes=footprint)
            rows.append((key, role, row))
            totals = groups.setdefault(role, defaultdict(int))
            for metric, value in row.items():
                totals[metric] += value
        return groups, rows

    def commit(self):
        key, _, _, footprint = self.usage(self.app.pid)
        require(key == self.root, "shell changed")
        return footprint

    def interval(self, stack):
        self.start = CLOCK()
        self.before = {}
        for key in self.renderers:
            current, cpu, _, _ = self.usage(key[0])
            require(key == current, "PID changed")
            self.before[key] = cpu
        return self

    def finish(self):
        elapsed = CLOCK() - self.start
        groups, rows = {}, []
        for key, role in self.renderers.items():
            try:
                current, cpu, _, _ = self.usage(key[0])
            except Failure:
                current = None
            value = (cpu - self.before[key]) * 100 / elapsed if current == key else None
            rows.append((key, role, dict(cpu_pct=value)))
            old = groups.setdefault(role, dict(cpu_pct=0))["cpu_pct"]
            groups[role]["cpu_pct"] = None if None in (old, value) else old + value
        return elapsed, (groups, rows)

    def survivors(self):
        return None

    def check(self):
        require(self.app.poll() is None, "shell exited")

    def front(self, active):
        self.check()

    def window(self, visible):
        self.check()

    def tick(self):
        self.check()

    def verify_motion(self, result, variant, variants):
        require(variant == "normal", "unknown variant")

    def backdrop(self, variant):
        require(variant == "normal", "unknown variant")


class Day:
    def __init__(self, job):
        self.job = job
        self.app = job.app
        self.events = queue.Queue(8)
        self.traces = queue.Queue(78)
        self.native = {}
        self.offset = 0
        self.page_count = 39
        self.passive = False
        self.trace_probe = False
        self.all_traces = False
        self.failed = threading.Event()
        self.reason = ""
        self.waiting = ""
        self.clean = threading.Event()
        self.data = {}
        self.processes = {}
        self.timeline = []
        self.stage = "startup"
        self.action = "ready"
        self.reader = threading.Thread(target=self.drain, daemon=True)
        self.reader.start()

    def drain(self):
        with self.app.stdout as stream:
            for raw in iter(lambda: stream.readline(4096), b""):
                if not raw.endswith(b"\n"):
                    while raw and not raw.endswith(b"\n"):
                        raw = stream.readline(4096)
                    continue
                line = raw.rstrip()
                if line.startswith((b"FAIL ", b"Browser shutdown incomplete", b"page not shown:")) \
                        or b"panicked at" in line:
                    if sys.platform == "win32":
                        reason = "window failure"
                        if line.startswith(b"FAIL day "):
                            reason = self.diagnostic(line)
                        elif line.startswith(b"page not shown:"):
                            reason = "page not shown"
                        elif b"panicked at" in line:
                            reason = "window panic"
                    else:
                        reason = line.decode("utf-8", "replace")[:300]
                    self.reason = self.reason or reason
                    self.failed.set()
                if sys.platform == "win32" and line.startswith(b"WAIT day "):
                    self.waiting = self.diagnostic(line)
                if line == b"PASS clean quit":
                    self.clean.set()
                if sys.platform == "win32" and line.startswith(b"TRACE day "):
                    try:
                        self.traces.put_nowait(line[10:])
                    except queue.Full:
                        self.reason = self.reason or "trace queue full"
                        self.failed.set()
                if line.startswith(b"DAY "):
                    try:
                        self.events.put_nowait(line[4:])
                    except queue.Full:
                        self.reason = self.reason or "reply queue full"
                        self.failed.set()

    @staticmethod
    def diagnostic(line):
        if (re.fullmatch(rb"[\w =.,:()\[\]?/><+-]{1,768}", line)
                and not re.search(rb"://|\d+\.\d+\.\d+\.\d+|[A-Za-z]:/", line)):
            return line.decode("ascii")
        return "window failure"

    def check(self):
        require(not self.failed.is_set(), "window check failed: " + self.reason)
        require(self.app.poll() is None, "early exit")
        self.job.check()

    def send(self, word):
        self.action = word
        self.waiting = ""
        self.check()
        self.app.stdin.write((word + "\n").encode())
        self.app.stdin.flush()

    def wait(self, seconds, *, word=None, interval=None, rest=False):
        end = CLOCK() + seconds
        next_tick = CLOCK() + 1
        while True:
            self.check()
            if word:
                try:
                    line = self.events.get_nowait()
                    name, _, data = line.partition(b" ")
                    require(name == word.encode(), "unexpected reply")
                    return json.loads(data or b"{}")
                except queue.Empty:
                    pass
            if CLOCK() >= end:
                if word and sys.platform == "win32":
                    raise Failure(f"{word}: reply=false seconds={seconds} queued={self.events.qsize()} "
                                  f"reader={self.reader.is_alive()} running={self.app.poll() is None} {self.waiting}")
                require(word is None, "timed out waiting for " + (word or ""))
                return
            if interval and CLOCK() >= next_tick and end - CLOCK() > 0.25:
                members = interval.tick()
                if rest and CLOCK() - interval.start >= 30 * (len(self.timeline) + 1):
                    self.rest_sample(interval, members, CLOCK())
                next_tick += 1
            time.sleep(min(0.05, max(0, end - CLOCK())))

    def step(self, word, limit=30):
        self.send(word)
        return self.wait(limit, word=word)

    def read_traces(self, sleep):
        traced = {row[0] for row in sleep
                  if self.all_traces or row[2] is not True or row[0] in (36, 37)}
        rings = defaultdict(list)
        while True:
            try:
                page, events = json.loads(self.traces.get_nowait())
            except queue.Empty:
                break
            require(type(page) is int and page + self.offset in traced
                    and isinstance(events, list) and len(events) <= 32
                    and (events or self.all_traces and page + self.offset not in rings), "trace page")
            ring = rings[page + self.offset]
            for ms, call, method, result in events:
                require(type(ms) is int and 0 <= ms < 1 << 64 and type(call) is int and 0 <= call < 1 << 64
                        and re.fullmatch(r"[A-Za-z]+(?:\.[A-Za-z]+)?", method) and len(method) <= 64
                        and re.fullmatch(r"[a-z-]{1,40}", result), "native event")
                ring.append([ms, call, method, result])
            require(len(ring) <= 64, "trace length")
        if self.trace_probe:
            require(all(row[0] in rings for row in sleep
                        if row[0] in traced and row[1] != "unknown"), "missing native trace")
        for page, ring in rings.items():
            saved = self.native.setdefault(page, [])
            if not saved or saved[-1]["events"] != ring:
                sample = 0 if self.action == "initial" else len(self.timeline) + 1
                saved[1:] = [dict(sample=sample, events=ring)]

    def rest_state(self, initial=False):
        if self.rest_probe:
            self.send("")
            self.action = "initial" if initial else "rest"
            state = self.wait(5, word="rest")
            for row in state["sleep"]:
                require(isinstance(row, list) and len(row) in (3, 4, 8, 9)
                        and type(row[0]) is int and 0 <= row[0] < self.page_count
                        and (row[2] is None or type(row[2]) is bool), "sleep row")
                row[0] += self.offset
                capture = row.pop() if len(row) == 9 else "unavailable"
                require(capture in (None, "unavailable") or (
                    isinstance(capture, list) and len(capture) == 2 and isinstance(capture[0], str)
                    and re.fullmatch(r"[a-z-]{1,40}", capture[0])
                    and type(capture[1]) is int and 0 <= capture[1] < 1 << 64), "pending capture")
                # Older check builds lack the native visibility readings.
                row.extend([None] * (8 - len(row)))
                kind = page_kind(row[0])
                row.extend((kind, kind == "animation", "unavailable" if row[1] == "unknown" else capture))
            self.read_traces(state["sleep"])
        else:
            state = self.step("state")
        self.action = "idle"
        return state

    def rest_sample(self, interval, members, now, final=False):
        sample = interval.rest(members, now)
        window = self.job.rest_window()
        state = self.rest_state() if final or not self.passive else {}
        values = dict(elapsed_s=sample["elapsed_s"], interval_s=sample["interval_s"], **window,
                      resident=state.get("resident"), presented=state.get("presented"))
        for role, counters in sample["roles"].items():
            for name, value in counters.items():
                values[f"{role}/{name}"] = value
        # Share the column names across a long rest.
        if not self.timeline:
            self.columns = [*values, "sleep"]
        self.timeline.append([*values.values(), state.get("sleep")])

    def settled(self):
        history = deque()
        start = CLOCK()
        while CLOCK() - start < 60:
            now = CLOCK()
            history.append((now, self.job.commit()))
            while len(history) > 1 and history[1][0] <= now - 5:
                history.popleft()
            values = [value for _, value in history]
            if now - history[0][0] >= 5 and 100 * (max(values) - min(values)) < min(values):
                return
            self.wait(0.5)
        if sys.platform != "win32":
            raise Failure("memory did not settle")
        raise Failure(f"memory did not settle: samples={len(values)} span={now - history[0][0]:.2f}s "
                      f"low={min(values)} high={max(values)} limit=1%")

    def record(self, prefix, sample):
        groups, rows = sample
        for kind, values in groups.items():
            for metric, value in values.items():
                self.data[f"{prefix}/{kind}/{metric}"] = value
        ordinal = defaultdict(int)
        for (pid, birth), role, values in sorted(rows, key=lambda row: row[0][1]):
            ordinal[role] += 1
            key = f"{prefix}/{role}-{ordinal[role]:02}"
            self.processes[key] = [pid, birth]
            for metric, value in values.items():
                self.data[f"{key}/{metric}"] = value

    def point(self, name, cards, live=None):
        state = self.step("state") if cards is not None else {}
        if cards is None and self.storage_probe:
            state = self.step("storage")
        renderers = state.pop("renderers", [])
        if cards is not None:
            require(state.get("cards_here") == cards, "workspace page count" if sys.platform != "win32"
                    else f"cards={state.get('cards_here')} expected={cards}")
            require(live is None or state.get("presented") == live, "live page count" if sys.platform != "win32"
                    else f"presented={state.get('presented')} expected={live} resident={state.get('resident')}")
        for key, value in state.items():
            self.data[f"{name}/pages/{key}"] = value
        self.record(name, self.job.snapshot(renderers))

    def measure(self, name, seconds, motion=False):
        with ExitStack() as stack:
            interval = self.job.interval(stack)
            if motion:
                self.send("motion")
            rest = sys.platform == "win32" and not motion
            result = self.wait(seconds, word="motion" if motion else None, interval=interval, rest=rest)
            elapsed, sample = interval.finish()
            if rest:
                self.rest_sample(interval, interval.final_members, interval.start + elapsed, final=True)
            self.data[f"{name}/interval/s"] = elapsed
            self.record(name, sample)
            return result

    def board(self, order):
        self.step("short-board" if self.offset else "arrange")
        if len(order) > 1:
            self.job.backdrop("normal")
        for variant in order:
            self.stage = "canvas " + variant
            self.step(variant)
            self.wait(1)
            if len(order) > 1:
                self.job.backdrop(variant)
            self.point(f"d/{variant}/start", 8, 2)
            result = self.measure(f"d/{variant}/moving", 45, True)
            self.job.verify_motion(result, variant, order)
            for name in ("frame", "draw", "scroll_frame", "scroll_draw"):
                require(result[name]["count"] > 0, "empty frame sample")
                for metric, value in result[name].items():
                    self.data[f"d/{variant}/{name}/{metric}"] = value
            for key in ("refresh_hz", "field_intersections", "scroll_samples", "scroll_missing",
                        "zoom_samples", "zoom_missing"):
                if key in result:
                    self.data[f"d/{variant}/moving/{key}"] = result[key]
            for phase in ("scroll", "zoom"):
                for counter in ("bounds", "hidden_bounds", "scales", "clips", "transforms"):
                    key = f"{phase}_{counter}"
                    if key in result:
                        self.data[f"d/{variant}/moving/{key}"] = result[key]
            self.point(f"d/{variant}/end", 8, 2)
        self.step("restore")
        for variant in set(order) - {"normal"}:
            for key, value in list(self.data.items()):
                if key.startswith("d/normal/"):
                    tail = key[len("d/normal/"):]
                    if not tail.startswith(("frame/", "draw/", "scroll_", "moving/tree/", "moving/shell/")):
                        continue
                    off = self.data.get(f"d/{variant}/{tail}")
                    if None not in (off, value):
                        self.data[f"d/cost-{variant}/{tail}"] = value - off

    def renderer_rates(self):
        rates = {tuple(identity): self.data[key + "/switches_s"]
                 for key, identity in self.processes.items() if key.startswith("g.rest/idle/renderer-")}
        for key, identity in self.processes.items():
            if key.startswith("g.rest/page-"):
                self.data[key + "/switches_s"] = rates.get(tuple(identity))

    def video_and_switches(self):
        self.stage = "looping video"
        self.step("short-page" if self.offset else "page", 35)
        self.point("e.video", 9, 1)
        self.step("leave")
        self.stage = "workspace changes"
        for room in ["first", "second"] * 4 + ["first"]:
            self.step(room)
            self.wait(1)

    def sleep_only(self, args):
        ready = self.wait(155, word="ready")
        self.rest_probe = ready.get("rest", False)
        self.trace_probe = ready.get("trace", False)
        self.all_traces = ready.get("all_traces", False)
        self.passive = not args.probe_rest
        require(not args.moving or ready.get("moving"), "this check has no short motion walk")
        require(self.passive or self.rest_probe, "this check has no rest probes")
        self.job.front(True)
        if args.no_previews:
            require(self.trace_probe, "this check cannot omit previews")
            self.step("omit-previews")
        # Pages 0..7 have the same fixtures, in order, as 30..37.
        self.offset = 30
        self.page_count = 9 if args.moving else 8
        for n in range(8):
            self.stage = f"canvas page {n + self.offset}"
            self.step("short-page" if args.moving else "page")
            self.wait(3 if args.moving else 1)
        self.stage = "eight cards"
        self.step("leave")
        arranged = ready.get("short_board", False) and not args.keep_layout
        if args.moving:
            self.board(["normal"])
            self.video_and_switches()
            self.point("f.switched", 0, 0)
        else:
            if arranged:
                self.step("short-board")
            self.wait(1)
            self.point("d.canvas", 8, 2 if arranged else None)
            self.stage = "workspace change"
            self.step("first")
            self.wait(1)
        self.stage = "rest"
        initial = None
        if not self.passive:
            self.job.rest_renderers(self)
            initial = self.rest_state(initial=True)["sleep"]
        self.action = "idle"
        self.measure("g.rest/idle", args.rest)
        if self.passive and self.rest_probe:
            self.job.rest_renderers(self)
        self.renderer_rates()
        self.point("g.rest", 0, 0)
        final = self.timeline[-1][-1]
        awake = [row for row in final if row[2] is False] if final is not None else None
        if final is not None:
            self.data["g.rest/pages/awake"] = len(awake)
            self.data["g.rest/pages/unknown"] = sum(row[2] is None for row in final)
        self.quit()
        layout = "moving" if args.moving else "arranged" if arranged else "default"
        return dict(order=[layout, "passive" if self.passive else "probed",
                           "no-previews" if args.no_previews else "previews"],
                    values=self.data, processes=self.processes, awake=awake, native=self.native,
                    timeline=dict(columns=self.columns, rows=self.timeline, initial_sleep=initial))

    def run(self, order, rest):
        ready = self.wait(155, word="ready")
        self.rest_probe = ready.get("rest", False)
        self.trace_probe = ready.get("trace", False)
        self.all_traces = ready.get("all_traces", False)
        self.storage_probe = ready.get("storage", False)
        self.job.front(True)
        self.stage = "empty"
        self.settled()
        self.point("a.empty", 0, 0)
        self.stage = "local searches"
        for _ in range(3):
            self.step("search")
            self.wait(3)
        self.point("b.search", 0)
        self.stage = "first workspace"
        self.step("first")
        for n in range(38):
            if n == 30:
                self.step("leave")
                self.point("c.pages", 30)
                self.step("second")
            self.stage = f"page {n + 1}"
            self.step("page")
            self.wait(3)
        self.step("leave")
        self.stage = "eight cards"
        self.board(order)
        self.video_and_switches()
        self.point("f.switched", 30)
        self.stage = "rest"
        self.action = "idle"
        initial = None
        if self.rest_probe:
            self.job.rest_renderers(self)
            initial = self.rest_state(initial=True)["sleep"]
        self.measure("g.rest/idle", rest)
        if self.rest_probe:
            self.renderer_rates()
        self.point("g.rest", 30)
        self.stage = "windowless"
        self.job.front(False)
        self.step("close")
        self.job.window(False)
        self.settled()
        self.job.window(False)
        self.point("h.closed", None)
        self.stage = "reopen"
        self.step("reopen", 125)
        self.job.front(True)
        self.job.window(True)
        self.settled()
        self.point("h.reopened", 30)
        self.quit()
        result = dict(order=order, values=self.data, processes=self.processes)
        if self.timeline:
            result["timeline"] = dict(columns=self.columns, rows=self.timeline, initial_sleep=initial)
            result["native"] = self.native
        return result

    def quit(self):
        self.stage = "quit"
        self.job.front(False)
        self.send("quit")
        self.app.stdin.close()
        try:
            status = self.app.wait(timeout=45)
        except subprocess.TimeoutExpired:
            if sys.platform != "win32":
                raise
            raise Failure(f"quit: exited=false clean={self.clean.is_set()} queued={self.events.qsize()}") from None
        require(status == 0, f"exit={status}" if sys.platform == "win32" else "nonzero exit")
        survivors = self.job.survivors()
        self.reader.join(2)
        if sys.platform == "win32":
            require(not self.reader.is_alive(), f"quit: reader=true clean={self.clean.is_set()} "
                    f"queued={self.events.qsize()} survivors={survivors}")
            require(self.clean.is_set() and not self.failed.is_set(),
                    f"quit: clean={self.clean.is_set()} failed={self.failed.is_set()} {self.reason}")
            try:
                require(self.events.get(timeout=1) == b"quit", "unexpected quit receipt")
            except queue.Empty:
                raise Failure(f"quit: receipt=false reader={self.reader.is_alive()} survivors={survivors}") from None
        else:
            require(self.clean.is_set() and not self.failed.is_set(), "missing clean quit")
            require(self.events.get(timeout=1) == b"quit", "missing quit receipt")
        self.data["i.quit/tree/alive_after_10s"] = survivors


def number(value):
    if value is None:
        return "-"
    return str(value) if isinstance(value, int) else f"{value:.5f}"


def stats(values):
    known = [v for v in values if v is not None]
    return [median(known), min(known), max(known)] if known else [None] * 3


def summaries(runs):
    for key in sorted(set().union(*(run["values"] for run in runs))):
        values = [run["values"].get(key) for run in runs]
        yield key, dict(zip(("median", "min", "max"), stats(values)))


def table(report):
    runs = report["runs"]
    if "requested" in report:
        yield (f"{'VALID' if report['valid'] else 'INVALID'}. "
               f"{len(runs)} of {report['requested']} runs complete.")
        if "failure" in report:
            yield report["failure"]
    yield from report["notes"]
    yield "Rest in seconds " + str(report["rest"])
    for i, run in enumerate(runs, 1):
        yield f"Run {i} order " + ", ".join(run["order"])
    yield "\t".join(["measurement", *(f"run {i + 1}" for i in range(len(runs))), "median", "min", "max"])
    for key, summary in report["summary"].items():
        values = [run["values"].get(key) for run in runs]
        yield "\t".join([key, *map(number, values), *map(number, summary.values())])
    for key in sorted(set().union(*(run["processes"] for run in runs))):
        ids = [run["processes"].get(key) for run in runs]
        yield "\t".join([key + "/identity", *(f"{v[0]}@{v[1]}" if v else "-" for v in ids)])
    for i, run in enumerate(runs, 1):
        if not run.get("timeline"):
            continue
        yield f"Run {i} rest"
        timeline = run["timeline"]
        yield "Initial sleep " + json.dumps(timeline["initial_sleep"])
        yield "\t".join(timeline["columns"])
        for row in timeline["rows"]:
            yield "\t".join([*map(number, row[:-1]), json.dumps(row[-1], separators=(",", ":"))])
        if "awake" in run:
            yield "Awake " + json.dumps(run["awake"])
        for page, samples in run.get("native", {}).items():
            for sample in samples:
                yield f"Page {page} native at sample {sample['sample']}"
                for event in sample["events"]:
                    yield "\t".join(map(str, event))


def read(path):
    with path.open("rb") as file:
        raw = file.read((64 << 20) + 1)
    require(len(raw) <= 64 << 20, "report size")
    report = json.loads(raw)
    require(report["format"] == 1 and report["valid"] is True and 1 <= len(report["runs"]) <= 30,
            "invalid report")
    if "requested" in report:
        require(report["requested"] == report["completed"] == len(report["runs"]), "incomplete set")
    for run in report["runs"]:
        for key, value in run["values"].items():
            require(re.fullmatch(r"[a-z0-9._/-]{1,120}", key)
                    and (value is None or type(value) in (float, int) and math.isfinite(value)),
                    "bad report row")
    return report


def compare(before, after):
    a, b = read(before), read(after)
    require(a["platform"] == b["platform"] and a["rest"] == b["rest"], "different platform or rest")
    print("measurement\tbefore median\tafter median\tafter - before")
    for key in sorted(set().union(*(run["values"] for run in a["runs"] + b["runs"]))):
        old, new = [stats([run["values"].get(key) for run in group["runs"]])[0] for group in (a, b)]
        delta = new - old if None not in (new, old) else None
        print(key, number(old), number(new), number(delta), sep="\t")


def checkpoint(args, runs, notes, failure=None):
    complete = len(runs) == args.repeat and failure is None
    report = dict(format=1, valid=complete, requested=args.repeat, completed=len(runs),
                  platform=sys.platform, rest=args.rest, notes=notes, runs=runs,
                  summary=dict(summaries(runs)))
    if failure:
        report["failure"] = failure
    # Replace each file only after the new copy is complete.
    with tempfile.TemporaryDirectory(dir=args.out) as folder:
        for name in ("day.json", "day.tsv"):
            path = Path(folder) / name
            with path.open("x", encoding="utf-8") as file:
                if name == "day.json":
                    json.dump(report, file, allow_nan=False, separators=(",", ":"))
                else:
                    for line in table(report):
                        print(line, file=file)
            os.replace(path, args.out / name)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--compare", nargs=2, type=Path, metavar=("BEFORE", "AFTER"))
    parser.add_argument("--rest", type=int)
    parser.add_argument("--repeat", type=int, default=3)
    platform = Mac
    if sys.platform == "win32":
        import day_windows as platform
    platform.options(parser)
    args = parser.parse_args()
    beside = getattr(args, "beside_search", False)
    sleep_only = getattr(args, "sleep_only", False)
    if sleep_only:
        if beside or args.compare or args.no_cut or args.no_acrylic or args.rest not in (None, 45):
            parser.error("--sleep-only is a separate 45 second walk")
        if args.moving and args.keep_layout:
            parser.error("--moving requires the arranged canvas")
        args.rest = 45
    elif sys.platform == "win32" and (args.moving or args.keep_layout or args.probe_rest or args.no_previews):
        parser.error("--moving, --keep-layout, --probe-rest and --no-previews require --sleep-only")
    elif args.rest is None:
        args.rest = 90
    if beside and (args.compare or args.no_cut or args.no_acrylic):
        parser.error("--beside-search is a separate walk")
    if args.compare:
        compare(*args.compare)
        return 0
    if sys.platform not in ("win32", "darwin") or not args.out:
        parser.error("run on Windows or macOS with --out DIR")
    if not 1 <= args.repeat <= 30 or not 1 <= args.rest <= 86400:
        parser.error("use 1 to 30 repeats and 1 to 86400 seconds of rest")
    binary = ROOT / "target/app" / platform.BINARY
    if getattr(args, "exe", None):
        binary = args.exe.absolute()
        require(binary.is_relative_to(ROOT) and binary.suffix.lower() == ".exe",
                "choose a check executable in this checkout")
    require(binary.is_file() and binary.resolve() == binary, "build the checkout app first")
    args.out.mkdir(parents=True, exist_ok=True)
    table_path, json_path = args.out / "day.tsv", args.out / "day.json"
    if beside:
        args.repeat = 1
        json_path = args.out / "beside-search.json"
    require((beside or not table_path.exists()) and not json_path.exists(), "choose a fresh output folder")
    save = sys.platform == "win32" and not beside
    if save:
        for path in (json_path, table_path):
            path.touch(exist_ok=False)
    order = platform.variants(args)
    notes = NOTES + platform.NOTES
    if sleep_only:
        notes = (NOTES[0], "Eight canvas pages numbered as in the day. Moving adds the day video and switches. "
                 "Passive runs read page state only after the interval. Null awake means unavailable.") + platform.NOTES
    offset = secrets.randbelow(len(order))
    runs = []
    for i in range(args.repeat):
        cycle = (i + offset) % len(order)
        sequence = order[cycle:] + order[:cycle]
        day = None
        site = None
        print(f"Run {i + 1} of {args.repeat}. Keep the window in front.", flush=True)
        try:
            walk = platform.Beside() if beside else None
            skip_video = sleep_only and not args.moving
            with temporary_profile("zd-") as folder, local_site(folder, platform, walk, skip_video) as (env, site):
                with platform.launch(start_app.command(binary, "--temporary", "--check-app"), env) as job:
                    day = Day(job)
                    if beside:
                        day.wait(155, word="ready")
                        job.front(True)
                        walk.run(day)
                        day.quit()
                    elif sleep_only:
                        result = day.sleep_only(args)
                    else:
                        result = day.run(sequence, args.rest)
            if beside:
                with json_path.open("x", encoding="utf-8") as file:
                    json.dump(dict(valid=True, link=True, field=True, word="coast"), file)
                print("PASS beside search. The page reported the link and the word.")
                return 0
            runs.append(result)
            if save:
                report = checkpoint(args, runs, notes)
                if sleep_only:
                    rates = " ".join(f"{role}={number(day.data[f'g.rest/idle/{role}/switches_s'])}"
                                     for role in ("tree", *platform.KINDS))
                    print(f"Switches/s {rates} awake={json.dumps(result['awake'])}", flush=True)
        except (Exception, KeyboardInterrupt) as exc:
            stage = f"{day.stage} ({day.action})" if day else "launch"
            reason = str(exc) if isinstance(exc, Failure) else type(exc).__name__
            message = f"INVALID. NOT DONE at {stage}. {reason}"
            if sys.platform == "win32" and site is not None:
                message += f" site_failed={site.failed.is_set()} rejected={site.rejected}"
            print(message, file=sys.stderr)
            if save:
                checkpoint(args, runs, notes, message)
                print(f"{len(runs)} of {args.repeat} runs complete.", file=sys.stderr)
                return 1
            with json_path.open("x", encoding="utf-8") as file:
                json.dump(dict(format=1, valid=False, failure=message), file)
            return 1
    if save:
        for line in table(report):
            print(line)
        return 0
    report = dict(format=1, valid=True, platform=sys.platform, rest=args.rest,
                  notes=NOTES + platform.NOTES, runs=runs, summary=dict(summaries(runs)))
    with table_path.open("x", encoding="utf-8") as file:
        for line in table(report):
            print(line, file=file)
            print(line)
    with json_path.open("x", encoding="utf-8") as file:
        json.dump(report, file, indent=2, allow_nan=False)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Failure as error:
        sys.exit(f"INVALID. {error}")
    except (OSError, ValueError, TypeError, KeyError, OverflowError, RecursionError) as error:
        sys.exit(f"INVALID. {type(error).__name__}")
