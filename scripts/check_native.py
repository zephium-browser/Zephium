"""Short Windows journeys. Only the checkout binary and a fresh local site."""
from pathlib import Path
import secrets
import tempfile
import time

import check_quit
import check_windows
import start_app

QUIT = ("nothing", "one", "twelve", "loading", "download", "early")
STEPS = {
    "band": ("band sidebar shown", "band sidebar hidden", "band page", "band maximized",
             "band page beside agent", "band private"),
    "resume": ("minimised during edits", "moved card on return", "setting on return",
               "new card on return", "new note on return", "note on return"),
    "private": ("private ready", "private refused notifications", "private closed", "private disk clean"),
    "notices": ("notification question", "notification allowed", "activation delegate invoked", "activation returned to page",
                "dismiss reached page", "silence blocked next"),
    "limits": ("extensions open", "Windows limits visible"),
}
STEPS["banner"] = tuple("toast submitted" if name == "activation delegate invoked" else name
                        for name in STEPS["notices"])


def verdict(part, log):
    missing = [step for step in (*STEPS[part], "native complete", "clean quit")
               if "PASS " + step not in log]
    return [*missing, *(line for line in log if line.startswith("FAIL "))]


def quit_ok(result, remaining):
    return (not result.hung and not result.failures() and result.seconds is not None
            and 0 < result.seconds < 1 and remaining == 0
            and (result.kind != "early" or result.elapsed - result.seconds < 10))


def fixtures(site, world):
    class Local(check_windows.pages(site, world)):
        def told(self, what, query):
            if what in ("resident-page", "resident-open", "resident-quit") and hasattr(world, "resident"):
                return self.page(b"ok" if world.resident(what) else b"failed")
            if what == "notify":
                world.release.set()
                return self.page(b"ready")
            return super().told(what, query)

        def do_GET(self):
            if self.path == "/wait-for-background":
                if not world.release.wait(20):
                    return self.send_error(408)
                return self.page(b"ready")
            if self.path == "/" + world.mark:
                return self.page(b"""<title>MARK</title><button style="width:300px;height:120px"
                    onclick="ask()">Send</button><script>
                    async function ask() {
                      const permission = await Notification.requestPermission();
                      if (permission === 'granted') new Notification('MARK');
                      document.title = 'MARK ' + permission;
                    }</script>""".replace(b"MARK", world.mark.encode()))
            if self.path == "/workflow":
                return self.page(b"""<title>Coastal path</title><style>body{background:#174c42}</style>
                    <button style="width:300px;height:120px" onclick="ask()">Send</button>
                    <script>
                    let count = 0;
                    async function ask() {
                      if (!count) {
                        const state = [document.hasFocus(), navigator.userActivation.isActive,
                                       !document.hidden, document.readyState === 'complete'].map(Number).join('');
                        try {
                          const request = Notification.requestPermission();
                          document.title = 'Request ' + state;
                          const answer = await request;
                          if (answer !== 'granted') {
                            document.title = (answer === 'denied' ? 'Denied ' : 'Default ') + state;
                            return;
                          }
                        } catch {
                          document.title = 'Exception ' + state; return;
                        }
                      }
                      const n = ++count;
                      if (n === 1) {
                        document.title = 'Allowed';
                        await new Promise(resolve => {
                          const gate = new Image();
                          gate.onerror = resolve;
                          gate.src = '/wait-for-background';
                        });
                      }
                      const message = new Notification('Walk ' + n, {body: 'Coastal path'});
                      let clicked = false;
                      message.onclick = () => { clicked = true; document.title = 'Clicked ' + n };
                      message.onclose = () => { if (!clicked) document.title = 'Closed ' + n };
                      message.onerror = () => { document.title = 'Failed ' + n };
                    }</script>""")
            super().do_GET()
    return Local


def reopen_site(site):
    class Local(site):
        def do_GET(self):
            # Restoring the first page must not start a second attachment.
            if self.path == "/workflow":
                if getattr(self.server, "journal_requested", False):
                    self.server.slow_journal = False
                self.server.journal_requested = True
            return super().do_GET()
    return Local


def stopped(root, out, restart=None):
    from contextlib import closing
    import sqlite3

    files = list(root.glob("profile-*.sqlite"))
    if len(files) != 1 or any(out.glob("journal*.txt")):
        return False
    with closing(sqlite3.connect(files[0].as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        rows = db.execute("""
            SELECT terminal, json_extract(payload, '$.state'), json_extract(payload, '$.identity'),
                   json_extract(payload, '$.restart')
            FROM downloads WHERE json_extract(payload, '$.filename') = 'journal.txt'
        """).fetchall()
        if db.execute("SELECT 1 FROM download_cleanup WHERE json_type(payload, '$.restart') IS NOT NULL LIMIT 1").fetchone():
            return False
    if restart is not None:
        return rows == [(1, "paused_restart", None, restart)]
    return rows in ([(1, "cancelled", None, None)], [(1, "interrupted", None, None)])


def reopen(binary, out, env, root, paused=False):
    from concurrent.futures import ThreadPoolExecutor
    import threading
    import quit_windows

    command = start_app.command(binary, "--temporary", "--check-app")
    address = f"http://127.0.0.1:{env['ZEPHIUM_CHECK_PORT']}/window"
    wake = threading.Event()
    lock = root / ".store-lock"
    if paused:
        env = dict(env, ZEPHIUM_CHECK_PAUSE="1")
    first_env = dict(env, ZEPHIUM_CHECK_REOPEN="first")
    second_env = dict(env, ZEPHIUM_CHECK_REOPEN="second", ZEPHIUM_QUIT_WITH="reopen")

    def sole_owner(app):
        return quit_windows.lock_state(lock, app.pid).startswith("held by child yes,")

    with quit_windows.tree(command, first_env) as (app, active), ThreadPoolExecutor(2) as pool:
        first = pool.submit(check_quit.supervise, app, root, "download", 8,
                            trigger=("during", wake), reach=55)
        first.add_done_callback(lambda _: wake.set())
        # The closing listener holds the first process here until it has
        # answered the successor. A missed overlap must fail, even on fast hosts.
        wake.wait(56)
        until = time.monotonic() + 4
        while app.poll() is None and time.monotonic() < until:
            if quit_windows.launch_window(app.pid) is None:
                break
            time.sleep(0.01)
        if (not wake.is_set() or app.poll() is not None
                or quit_windows.launch_window(app.pid) is not None or not sole_owner(app)
                or len(list(root.glob(".session-*"))) != 1):
            print("FAIL closing window or profile ownership")
            return 1
        with quit_windows.tree([*command, address], second_env) as (child, _):
            if app.poll() is not None:
                print("FAIL first ended before second start")
                return 1
            second = pool.submit(check_quit.supervise, child, root, "reopen", 8, reach=65)
            # The first session marker must be gone when the successor
            # reaches the store. Also attribute the live lock to each PID.
            # Avoid taking a test lock in the gap between the two owners.
            successor = False
            conflicts = False
            while not second.done():
                if child.poll() is not None:
                    break
                if quit_windows.launch_window(child.pid) == "open":
                    state = quit_windows.lock_state(lock, child.pid)
                    if state.startswith("held by child yes,"):
                        successor = True
                    elif state not in ("free", "missing"):
                        conflicts = True
                time.sleep(0.01)
            old, new = first.result(), second.result()
            check_quit.check_disk(old, root)
            old.second = new
            required = ("quit hidden", "launch waiting")
            passed = (not old.failures() and not old.hung and not new.hung
                      and old.status == new.status == 0 and active() == 0
                      and successor and not conflicts and new.opened is not None
                      and all("PASS " + step in old.log.splitlines() for step in required)
                      and "PASS previous session closed" in new.log.splitlines()
                      and "PASS address visible" in new.log.splitlines()
                      and ("PASS partial paused" if paused else "PASS partial stopped") in new.log.splitlines()
                      and stopped(root, out, f"http://127.0.0.1:{env['ZEPHIUM_CHECK_PORT']}/journal.txt" if paused else None))
            print(old.summary(), "PASS native reopen" if passed else "FAIL native reopen")
            return int(not passed)


ERASURE = ("event-missing", "hang", "refuse-end", "save-hangs", "save-fails", "leftover-locked")
# One second shared by WM_CLOSE dispatch and observing process exit.
# Descendant cleanup has its own wait after the desktop is gone.
STOP_LIMIT = 8 + 2 + 1
ERASE_STEPS = {
    "ERASE step " + step for step in (
        "watchdog started", "suspension wait returned", "close queued",
        "close called", "close returned", "force attempted", "save asked", "stop",
    )
}
NOTICE = "Some private data could not be erased yet. Zephium will try again at the next start."
RECORD = ".zephium-webview2-processes-v1"
MARKER = ".zephium-webview2-generation-v1"


class ErasureFailure(Exception):
    """Only fixed, address-free descriptions may reach the check report."""


def require(ok, label):
    if not ok:
        raise ErasureFailure(label)


def private_browser(stack, app, root):
    """Pin the sole recorded private browser before posting close. Never reopen its PID."""
    import ctypes as c
    from ctypes import wintypes as w
    import re
    import quit_windows

    generation, = [p for p in (root / "web-content/private-runtime").iterdir() if p.is_dir()]
    with (generation / RECORD).open("rb") as f:
        record = f.read(513)
    require(len(record) <= 512 and (generation / MARKER).is_file(), "private generation")
    (pid, created), = re.findall(rb"(?m)^(\d+) (\d+)\nresolved$", record)
    pid = int(pid)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    kernel.OpenProcess.restype = w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.GetProcessTimes.argtypes = [w.HANDLE] + [c.POINTER(w.FILETIME)] * 4
    kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    kernel.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
    suspend = c.WinDLL("ntdll").NtSuspendProcess
    suspend.argtypes = [w.HANDLE]
    # SYNCHRONIZE, QUERY_LIMITED_INFORMATION, SUSPEND_RESUME, TERMINATE
    handle = kernel.OpenProcess(0x101801, False, pid)
    require(handle, "open private browser")
    stack.callback(kernel.CloseHandle, handle)
    times = [w.FILETIME() for _ in range(4)]
    require(kernel.GetProcessTimes(handle, *(c.byref(t) for t in times))
            and (times[0].dwHighDateTime << 32 | times[0].dwLowDateTime) == int(created)
            and f"{pid} msedgewebview2.exe" in quit_windows.children(app.pid).lower().splitlines(),
            "private browser identity")

    def signalled():
        result = kernel.WaitForSingleObject(handle, 0)
        require(result in (0, 258), "private handle wait")
        return result == 0

    def end():
        if not signalled():
            kernel.TerminateProcess(handle, 1)
        require(kernel.WaitForSingleObject(handle, 20000) == 0, "private browser survived")

    def freeze():
        require(not signalled() and suspend(handle) == 0, "suspend private browser")
        stack.callback(end)

    return generation, freeze, signalled


def lock_leftover(stack, generation):
    import ctypes as c
    from ctypes import wintypes as w
    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, c.c_void_p,
                                   w.DWORD, w.DWORD, w.HANDLE]
    kernel.CreateFileW.restype = w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    # CREATE_NEW, no sharing, including delete. Leave the file for the retry.
    path = generation / "held-by-check"
    handle = kernel.CreateFileW(str(path), 0x40000000, 0, None, 1, 0, None)
    require(handle != w.HANDLE(-1).value, "lock leftover")
    stack.callback(kernel.CloseHandle, handle)
    return path


def erase_launch(binary, env, world, fault=None):
    import ctypes as c
    from ctypes import wintypes as w
    from contextlib import ExitStack
    import queue
    import re
    import threading
    import quit_windows

    stops = fault and fault not in ("event-missing", "hang")
    messages = queue.Queue(maxsize=4096)
    overflow = threading.Event()
    clock = time.perf_counter
    log = []
    generation = edits = closed = hidden = forced = suspended = removed = None
    survived = False

    def read(pipe):
        # Never echo the child, including on failure. Keep draining after an overflow.
        with pipe:
            for raw in iter(lambda: pipe.readline(4096), b""):
                if len(raw) >= 4096:
                    overflow.set()
                try:
                    line = raw.decode(errors="replace").rstrip()
                    messages.put_nowait((clock(), line))
                    if line in ERASE_STEPS:
                        print(line, flush=True)
                except queue.Full:
                    overflow.set()

    def visible():
        return {hwnd for hwnd, _, name, shown in quit_windows.window_rows(app.pid)
                if shown and name == "GpuiFast::Window"}

    with quit_windows.tree(start_app.command(binary, "--temporary", "--check-app"), env) as (app, active):
        reader = threading.Thread(target=read, args=(app.stdout,), daemon=True)
        reader.start()
        deadline = clock() + 150
        with ExitStack() as stack:
            while True:
                if app.poll() is not None:
                    ended = clock()
                    break
                if clock() >= deadline:
                    # Say how far it came, with nothing that could name a page.
                    print("SEEN", f"{clock() - (closed or deadline):.1f}s after close",
                          "suspended" if suspended else "running", "forced", forced, "removed", removed)
                    raise RuntimeError("desktop timeout")
                if closed and not stops and not survived and clock() - closed >= 10.5:
                    require(visible() == normal, "normal windows did not survive")
                    survived = True
                if closed and hidden is None:
                    windows = visible()
                    if private not in windows:
                        hidden = clock() - closed
                        require(windows == normal and hidden < 1, "private window disappearance")
                    else:
                        require(clock() - closed < 1, "private window stayed visible")
                try:
                    now, line = messages.get(timeout=0.005)
                except queue.Empty:
                    continue
                require(len(log) < 4096 and not overflow.is_set(), "check output overflow")
                log.append(line)
                if line.startswith("ERASE edits "):
                    require(not edits and len(line) < 512, "edit witness")
                    edits = line.removeprefix("ERASE edits ")
                elif line.startswith("ERASE close "):
                    require(fault and edits and not closed, "unexpected close")
                    private = int(line.removeprefix("ERASE close "))
                    windows = visible()
                    normal = windows - {private}
                    require(len(windows) == 3 and len(normal) == 2, "three visible windows")
                    generation, freeze, signalled = private_browser(stack, app, world.root)
                    post = c.WinDLL("user32").PostMessageW
                    post.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
                    closed = clock()
                    require(post(private, 0x10, 0, 0), "post private close")
                    deadline = closed + (STOP_LIMIT if stops else 45)
                elif line == "ERASE suspend":
                    require(closed and not suspended and fault != "event-missing", "unexpected suspension")
                    freeze()
                    suspended = clock()
                    (world.folder / "erasure-suspended").touch(exist_ok=False)
                elif line in ("PASS private force attempted", "PASS private end refused"):
                    forced = now - closed
                elif line == "PASS private closed":
                    removed = now - closed
                    require(signalled() and visible() == normal, "private exit or normal windows")
                    require({p.name for p in generation.iterdir()} == {RECORD, MARKER},
                            "private data remained after close")
            # A suspended browser must be ended through our retained handle
            # before joining the pipe or starting another owner of the folder.
        until = clock() + 25
        while active() and clock() < until:
            time.sleep(0.02)
        require(active() == 0, "processes left after exit")
        reader.join(3)
        require(not reader.is_alive() and not overflow.is_set(), "incomplete check output")
        while not messages.empty():
            now, line = messages.get_nowait()
            log.append(line)
            if line == "PASS private end refused" and closed:
                forced = now - closed
        require(not any(line.startswith("FAIL ") or "panicked at" in line for line in log),
                "desktop assertion")
        require(not any(re.search(r"(?i)://|127\.0\.0\.1|localhost|\[::1\]", line)
                        or world.mark in line for line in log), "address in child output")
        status = app.returncode

    def passed(label):
        require(log.count("PASS " + label) == 1, label)

    locked = env["ZEPHIUM_CHECK_PART"] == "erase-locked"
    require([s for s in log if s.startswith("NOTICE ")] == (["NOTICE " + NOTICE] if locked else [])
            and log.count("PASS cleanup notice rendered") == int(locked), "private cleanup notice")
    if fault:
        passed("private local page")
        require(closed and hidden is not None, "missing window timing")
        elapsed = ended - closed
        print(f"Private window hidden in {hidden:.3f}s, desktop exited in {elapsed:.3f}s")
        if fault == "event-missing":
            passed("private event suppression armed")
            passed("private drain without event")
            require(forced is None and not suspended, "unexpected forced end")
        else:
            require(suspended and forced is not None and 4 <= forced < 8, "four-second force")
            passed("private end refused" if stops else "private force attempted")
        if stops:
            passed("private watchdog stop")
            passed({"save-hangs": "private save stalled", "save-fails": "private save failed"}
                   .get(fault, "private final save"))
            require(status != 0 and (10 if fault == "save-hangs" else 8) <= elapsed <= STOP_LIMIT,
                    "watchdog exit time or status")
            require(generation.is_dir() and any(p.is_dir() for p in generation.iterdir()),
                    "missing private leftover")
            return generation, edits
        passed("private exit proven")
        passed("private closed")
        require(removed is not None and 0 < removed < 8 and survived and not generation.exists(),
                "early desktop exit or residue")
        print(f"Private window removed in {removed:.3f}s")
    else:
        passed("leftover retained before first window" if locked else "leftover erased before first window")
    if fault or "ZEPHIUM_CHECK_EDITS" in env:
        passed("fresh note intact")
        passed("both normal windows intact")
    passed("native complete")
    # A forced drain is deliberately unclean if still retained at shutdown.
    if fault == "hang" and status == 1:
        require("Browser shutdown incomplete during handles" in log,
                "unexpected shutdown failure")
    else:
        require(status == 0, "normal exit status")
        passed("clean quit")


def erase(binary, env, world, fault):
    from contextlib import ExitStack
    for name in ("ZEPHIUM_CHECK_LEFTOVER", "ZEPHIUM_CHECK_EDITS", "ZEPHIUM_CHECK_ERASURE"):
        env.pop(name, None)
    try:
        first = dict(env, ZEPHIUM_CHECK_PART="erase", ZEPHIUM_CHECK_ERASURE=fault)
        result = erase_launch(binary, first, world, fault)
        if result:
            old, edits = result
            again = dict(env, ZEPHIUM_CHECK_PART="erase-reopen", ZEPHIUM_CHECK_LEFTOVER=old.name)
            if fault in ("refuse-end", "leftover-locked"):
                again["ZEPHIUM_CHECK_EDITS"] = edits
            if fault == "leftover-locked":
                with ExitStack() as stack:
                    held = lock_leftover(stack, old)
                    erase_launch(binary, dict(again, ZEPHIUM_CHECK_PART="erase-locked"), world)
                    require(held.exists(), "lock released too soon")
            erase_launch(binary, again, world)
            require(not old.exists(), "leftover survived restart")
    except ErasureFailure as error:
        print("FAIL native erasure", fault, error)
        return 1
    except Exception as error:
        print("FAIL native erasure", fault, type(error).__name__)
        return 1
    print("PASS native erasure", fault)
    return 0


def ready(binary, env, world):
    """Observe the original process and its entire job across two last closes."""
    import subprocess
    import threading
    import quit_windows

    command = start_app.command(binary, "--temporary", "--check-app")
    address = f"http://127.0.0.1:{env['ZEPHIUM_CHECK_PORT']}/link"
    expected = ["resident-page", "resident-open", "resident-quit"]
    for part in ("ready", "ready-off"):
        evidence = set()
        failures = []
        with quit_windows.tree(command, dict(env, ZEPHIUM_CHECK_PART=part)) as (app, active):
            def observe(what):
                if part != "ready" or not expected or expected[0] != what:
                    return False
                if what == "resident-page":
                    if not any(row.lower().endswith(" msedgewebview2.exe")
                               for row in quit_windows.children(app.pid).splitlines()):
                        return False
                else:
                    deadline = time.monotonic() + 10
                    while active() != 1 and time.monotonic() < deadline and app.poll() is None:
                        time.sleep(0.1)
                    if (app.poll() is not None or active() != 1
                            or quit_windows.launch_window(app.pid) is not None):
                        return False
                    print("PASS resident alone", what, flush=True)
                    if what == "resident-open":
                        with quit_windows.tree(start_app.command(binary, "--temporary", address), env) as (peer, _):
                            peer.communicate(timeout=6)
                            if peer.returncode != 0:
                                return False
                expected.pop(0)
                return True

            world.resident = observe

            def read():
                for raw in iter(lambda: app.stdout.readline(1024), b""):
                    if raw.startswith(b"FAIL ") and not failures:
                        failures.append("journey failed")
                    if raw.startswith(b"PASS ") and len(evidence) < 100:
                        evidence.add(raw[5:].decode(errors="replace").strip())

            reader = threading.Thread(target=read, daemon=True)
            reader.start()
            try:
                status = app.wait(timeout=175)
            except subprocess.TimeoutExpired:
                print("FAIL", part, "did not exit")
                return 1
            remaining = active()
            reader.join(timeout=3)
            needed = {"clean quit", "first window"}
            if part == "ready":
                needed.update(("ready page", "last window gone", "resident reopened",
                               "resident placement", "resident address", "reopened window gone", "icon quit"))
            else:
                needed.add("launcher disabled")
            missing = needed - evidence
            if status or remaining or reader.is_alive() or missing or failures or expected:
                print("FAIL", part, "exit", status, "remaining", remaining, "missing", sorted(missing), expected)
                return 1
            print("PASS", part, "clean exit with no child processes")
    return 0


def run(binary, out, part, environment, site):
    erasing = part.startswith("erase-") and part[6:] in ERASURE
    reopening = part in ("reopen", "paused")
    if not erasing and part not in (*QUIT, *STEPS, "ready", "pages") and not reopening:
        raise SystemExit("Unknown native check")
    if part == "pages":
        import check_pages
        pages = check_pages.Site()
        directory = pages.directory()
    else:
        directory = tempfile.TemporaryDirectory(prefix="zn-")
    with directory as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        world = check_windows.World(folder, "quiet" + secrets.token_hex(12), token)
        world.root.mkdir()
        quitting = part in QUIT or reopening
        kind = "download" if reopening else part
        local = site if quitting else fixtures(site, world)
        if part == "pages":
            local = pages.handler(site, world)
        if reopening:
            local = reopen_site(site)
        with environment(out, quit_kind=kind if quitting else None, site_type=local) as env:
            env.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=temp, TEMP=temp,
                       ZEPHIUM_CHECK_MARK=world.mark)
            if part == "pages":
                return check_pages.run(binary, env, pages)
            if erasing:
                return erase(binary, env, world, part[6:])
            if part == "ready":
                return ready(binary, env, world)
            if reopening:
                return reopen(binary, out, env, world.root, paused=part == "paused")
            if quitting:
                import quit_windows
                began = time.monotonic()
                with quit_windows.tree(start_app.command(binary, "--temporary", "--check-app"), env) as (app, active):
                    # Check before joining the pipe reader or looking at SQLite.
                    survivors = []
                    result = check_quit.supervise(app, world.root, part, 5, started=began,
                                                  reach=10 if part == "early" else 55,
                                                  on_exit=lambda: survivors.append(active()))
                    remaining, = survivors
                    elapsed = result.elapsed
                    passed = quit_ok(result, remaining)
                    print(result.summary(), f"start to end {elapsed:.3f}s, processes left {remaining}",
                          "PASS native quit" if passed else "FAIL native quit")
                    return int(not passed)
            if part == "banner":
                print("Press the Walk 1 banner when it appears. Leave system questions alone.", flush=True)
            journey = "notices" if part == "banner" else part
            log = check_windows.start(binary, journey, env, 60, lambda _, log: log.append("FAIL second start"), world)
            failures = verdict(part, log)
            if part == "private" and world.left() != "nothing":
                failures.append("private disk after exit")
            print(out, failures or ("simulated activation passed" if part == "notices" else "passed"))
            return int(bool(failures))
