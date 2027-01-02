"""The Windows read check. Only the authenticated shell advances a case."""
from contextlib import contextmanager
import queue
import shutil
import tempfile
import threading
import time
from dataclasses import dataclass

import check_windows

CASES = ("two", "stop", "failed", "quit")
LIMIT = 2.0
CREATE, DESTROY, SHOW, FOCUS, FOREGROUND = 0x8000, 0x8001, 0x8002, 0x8005, 3


class Failure(Exception):
    """Fixed labels only. Never copy a page or process message to the report."""


class NotInFront(Failure):
    """The check never acquired the keyboard."""


class Disturbed(Failure):
    """Another process took the foreground during a case."""


def require(ok, label):
    if not ok:
        raise Failure(label)


@dataclass(frozen=True)
class Top:
    visible: bool
    owned: bool
    styles: int
    cloaked: bool

    def eligible(self):
        tool, app = self.styles & 0x80, self.styles & 0x40000
        return self.visible and not self.cloaked and bool(app or not (tool or self.owned))


@dataclass(frozen=True)
class Host:
    visible: bool
    rect: tuple
    region: int
    bridge: bool = False

    def exposed(self, content, shown=False):
        # NULLREGION clips everything. No custom region leaves the whole child.
        x, y, right, bottom = self.rect
        a, b, c, d = content
        return ((shown or self.visible) and self.region != 1
                and max(x, a) < min(right, c) and max(y, b) < min(bottom, d))


def window_state(row):
    if isinstance(row, Top):
        return (f"top visible={row.visible} owned={row.owned} cloaked={row.cloaked}"
                f" taskbar={row.eligible()}")
    if isinstance(row, Host):
        return (f"{'bridge' if row.bridge else 'host'} visible={row.visible}"
                f" bounds={row.rect} region={row.region}")
    return "unknown"


def fault(error):
    # Exception messages, arguments and source paths can contain page data.
    trace = error.__traceback__
    while trace and trace.tb_next:
        trace = trace.tb_next
    where = f"{trace.tb_frame.f_code.co_name}:{trace.tb_lineno}" if trace else "unknown"
    code = getattr(error, "winerror", None)
    return f"{type(error).__name__} at {where}" + (f" winerror={code}" if isinstance(code, int) else "")


class Evidence:
    def __init__(self):
        self.control = set()
        self.case = None
        self.quitting = False
        self.main = None
        self.live = set()
        self.created = self.destroyed = 0
        self.samples = 0

    def begin(self, case, main, tops, hosts):
        require(not self.live, "previous host still present")
        require(main in tops and tops[main].visible, "missing foreground window")
        self.main = main
        self.baseline = set(hosts)
        self.visible = {k for k, row in tops.items() if row.visible}
        self.taskbar = {k for k, row in tops.items() if row.eligible()}
        self.created = self.destroyed = self.samples = 0
        self.case = case

    def event(self, event, key, row, content):
        if not self.case:
            if event == DESTROY:
                self.control.discard(key)
            elif event == SHOW and isinstance(row, Host) and row.bridge and row.exposed(content, True):
                self.control.add(key)
            return
        if event in (FOREGROUND, FOCUS):
            require(key == self.main, "foreground or focus moved")
        elif event == DESTROY:
            self.visible.discard(key)
            self.taskbar.discard(key)
            self.baseline.discard(key)
            if key in self.live:
                self.live.remove(key)
                self.destroyed += 1
        elif isinstance(row, Top):
            require(key in self.visible or not (row.visible or event == SHOW), "window shown")
            require(key in self.taskbar or not row.eligible(), "taskbar entry")
        elif isinstance(row, Host):
            if event == CREATE and not row.bridge:
                require(key not in self.live, "duplicate host creation")
                self.live.add(key)
                self.created += 1
            require(not row.exposed(content, event == SHOW), "page exposed")

    def sample(self, tops, hosts, content, focused):
        if not self.case:
            return
        self.samples += 1
        closing = self.quitting and (self.main not in tops or not tops[self.main].visible)
        require(focused or closing, "field lost native focus")
        for key, row in tops.items():
            require(not row.eligible() or key in self.taskbar, "taskbar entry")
            require(not row.visible or key in self.visible, "visible window")
        for row in hosts.values():
            require(not row.exposed(content), "visible page")

    def gone(self, hosts):
        expected = 2 if self.case == "two" else 1
        return (self.samples > 0 and self.created == self.destroyed == expected
                and not self.live and not hosts.keys() - self.baseline)


class Site:
    def __init__(self):
        self.commands = queue.Queue(8)
        self.lock = threading.Lock()
        self.release = threading.Event()
        self.case = None
        self.requests = set()
        self.expired = False
        self.closed_at = None
        self.idle = True

    @contextmanager
    def directory(self):
        folder = tempfile.mkdtemp(prefix="zn-")
        try:
            yield folder
        finally:
            if self.idle:
                shutil.rmtree(folder)
            else:
                print("Temporary profile left in place because exit was not confirmed")

    def start(self, case):
        with self.lock:
            self.case = case
            self.requests.clear()

    def reached(self, case):
        with self.lock:
            want = {1, 2} if case == "two" else {1}
            return self.case == case and self.requests == want and not self.expired

    def handler(self, site, world):
        state = self

        class Pages(check_windows.pages(site, world)):
            def told(self, what, query):
                if state.release.is_set():
                    return self.page(b"failed")
                if what.startswith("pages-closed-"):
                    state.closed_at = time.monotonic()
                reply = queue.Queue(1)
                try:
                    state.commands.put_nowait((what, reply))
                    return self.page(reply.get(timeout=16))
                except (queue.Empty, queue.Full):
                    return self.send_error(408)

            def do_GET(self):
                if self.path == "/window":
                    return self.page(b"<title>Walking map</title><main>Coastal path</main>")
                if self.path not in ("/a7c-ii", "/a7-iii"):
                    if self.path.startswith("/check/"):
                        return super().do_GET()
                    return self.send_error(404)
                n = 1 if self.path == "/a7c-ii" else 2
                with state.lock:
                    case = state.case
                    state.requests.add(n)
                if case in ("stop", "quit"):
                    if not state.release.wait(60):
                        state.expired = True
                    self.close_connection = True
                    return
                if case != "two":
                    # Close before sending even the status line.
                    self.close_connection = True
                    return
                rock = "sandstone" if n == 1 else "limestone"
                text = "".join(
                    f"<p>At marker {i} the path crosses {rock} along the valley floor. "
                    "Walk up from the river to the ridge for a view of the old quarry.</p>"
                    for i in range(18))
                return self.page(f"<main><h1>Walking notes</h1>{text}</main>".encode())

        return Pages


def supervise(app, tree, watch, site):
    seen = set()

    def drain():
        with app.stdout as stream:
            for raw in iter(lambda: stream.readline(4096), b""):
                line = raw.rstrip()
                if line in (b"PASS scripted sessions", b"PASS clean quit", b"PASS native complete"):
                    if line in seen:
                        seen.add(b"failed")
                    seen.add(line)
                if line.startswith((b"FAIL ", b"Browser shutdown incomplete")):
                    seen.add(b"failed")

    reader = threading.Thread(target=drain, daemon=True)
    reader.start()
    proof = watch.proof
    clock = time.monotonic
    deadline = clock() + 240

    def poll():
        require(clock() < deadline, "journey timeout")
        time.sleep(0.008)
        watch.pump()
        return watch.sample()

    def command(expected):
        watch.step = expected
        while True:
            poll()
            require(app.poll() is None, "early exit")
            try:
                name, reply = site.commands.get_nowait()
            except queue.Empty:
                continue
            if name == "pages-not-in-front" and not proof.case:
                reply.put(b"failed")
                raise NotInFront
            require(name == expected or (expected == "pages-closed" and name.startswith("pages-closed-")),
                    "unexpected step")
            return name, reply

    _, reply = command("pages-control")
    require(b"PASS scripted sessions" in seen, "scripted host missing")
    proof.control.clear()
    reply.put(b"ok")
    _, reply = command("pages-shown")
    watch.step = "control show"
    until = clock() + 2
    while True:
        _, hosts, _ = poll()
        if any(row.bridge and row.visible and key in proof.control for key, row in hosts.items()):
            break
        require(clock() < until, "missing control show event")
    print("PASS normal page show event")
    reply.put(b"ok")
    for case in CASES:
        _, reply = command("pages-" + case)
        # The shell has focused its field. Wait for the native keyboard too.
        until = clock() + 4
        tops, hosts, main = poll()
        while not proof.case and not watch.ready:
            if clock() >= until:
                reply.put(b"failed")
                raise NotInFront
            tops, hosts, main = poll()
        proof.begin(case, main, tops, hosts)
        watch.step = "begin"
        site.start(case)
        poll()
        reply.put(b"ok")
        if case in ("stop", "quit"):
            _, reply = command("pages-loading")
            watch.step = "loading"
            until = clock() + 14
            while True:
                _, hosts, _ = poll()
                if site.reached(case) and proof.live.intersection(hosts):
                    break
                require(clock() < until, "loading page missing")
            require(proof.created == 1 and not proof.destroyed, "loading host lost")
            proof.quitting = case == "quit"
            reply.put(b"ok")
            if proof.quitting:
                break
        name, reply = command("pages-closed")
        watch.step = "cleanup"
        elapsed = name.removeprefix("pages-closed-")
        require(elapsed.isdecimal() and len(elapsed) <= 10, "missing close time")
        end = site.closed_at - int(elapsed) / 1_000_000
        require(site.reached(case), "fixture request missing")
        while True:
            _, hosts, _ = poll()
            duration = clock() - end
            require(duration <= LIMIT, f"cleanup still unconfirmed after {duration * 1000:.1f} ms (limit 2 s)")
            if proof.gone(hosts):
                break
        print(f"PASS {case} hosts and controllers gone in {duration * 1000:.1f} ms (limit 2 s)")
        reply.put(b"ok")

    watch.step = "quit"
    deadline = min(deadline, clock() + 30)
    while app.poll() is None:
        poll()
    watch.pump()
    require(app.returncode == 0 and tree.empty(), "unclean exit or surviving process")
    require(tree.browser_seen, "browser process not observed")
    reader.join(2)
    require(not reader.is_alive() and seen == {
        b"PASS scripted sessions", b"PASS clean quit", b"PASS native complete"},
            "missing clean quit")
    print("PASS quit during load, no processes left")


def run(binary, env, site):
    import pages_windows
    for key in list(env):
        if key.startswith("ZEPHIUM_CHECK_") and key not in (
                "ZEPHIUM_CHECK_ONLY", "ZEPHIUM_CHECK_OUT", "ZEPHIUM_CHECK_PORT", "ZEPHIUM_CHECK_OTHER_PORT"):
            del env[key]
    env.pop("ZEPHIUM_QUIT_WITH", None)
    try:
        site.idle = False
        with pages_windows.observe(binary, dict(env, ZEPHIUM_CHECK_PART="pages")) as (app, tree, watch):
            try:
                supervise(app, tree, watch, site)
            except Exception as error:
                # Take the snapshot before teardown can change the evidence.
                print("SEEN", fault(error), watch.report())
                raise
            finally:
                # Refuse the next step so the shell takes its own quit path.
                site.release.set()
                until = time.monotonic() + 45
                while app.poll() is None and time.monotonic() < until:
                    try:
                        _, reply = site.commands.get(timeout=0.1)
                        reply.put_nowait(b"failed")
                    except (queue.Empty, queue.Full):
                        pass
                site.idle = tree.empty()
    except NotInFront:
        print("SEEN not in front, nothing measured")
        return 1
    except Disturbed:
        print("SEEN foreground went to a process outside our tree")
        print("FAIL native pages", site.case, "disturbed")
        return 1
    except Failure as error:
        print("FAIL native pages", site.case or "control", error)
        return 1
    except Exception as error:
        print("FAIL native pages observation", site.case or "control", fault(error))
        return 1
    finally:
        site.release.set()
    return 0
