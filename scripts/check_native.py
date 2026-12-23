"""Short Windows journeys. Only the checkout binary and a fresh local site."""
from pathlib import Path
import secrets
import tempfile
import time

import check_quit
import check_windows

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
                      if (!count && await Notification.requestPermission() !== 'granted') {
                        document.title = 'Refused'; return;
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


def stopped(root, out):
    from contextlib import closing
    import sqlite3

    files = list(root.glob("profile-*.sqlite"))
    if len(files) != 1 or any(out.glob("journal*.txt")):
        return False
    with closing(sqlite3.connect(files[0].as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        rows = db.execute("""
            SELECT terminal, json_extract(payload, '$.state'), json_extract(payload, '$.identity')
            FROM downloads WHERE json_extract(payload, '$.filename') = 'journal.txt'
        """).fetchall()
    return rows in ([(1, "cancelled", None)], [(1, "interrupted", None)])


def reopen(binary, out, env, root):
    from concurrent.futures import ThreadPoolExecutor
    import threading
    import quit_windows

    command = [binary, "--temporary", "--check-app"]
    address = f"http://127.0.0.1:{env['ZEPHIUM_CHECK_PORT']}/window"
    wake = threading.Event()
    lock = root / ".store-lock"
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
                      and "PASS partial stopped" in new.log.splitlines() and stopped(root, out))
            print(old.summary(), "PASS native reopen" if passed else "FAIL native reopen")
            return int(not passed)


def run(binary, out, part, environment, site):
    if part not in (*QUIT, *STEPS, "reopen"):
        raise SystemExit("Unknown native check")
    with tempfile.TemporaryDirectory(prefix="zn-") as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        world = check_windows.World(folder, "quiet" + secrets.token_hex(12), token)
        world.root.mkdir()
        quitting = part in QUIT or part == "reopen"
        kind = "download" if part == "reopen" else part
        local = site if quitting else fixtures(site, world)
        if part == "reopen":
            local = reopen_site(site)
        with environment(out, quit_kind=kind if quitting else None, site_type=local) as env:
            env.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=temp, TEMP=temp,
                       ZEPHIUM_CHECK_MARK=world.mark)
            if part == "reopen":
                return reopen(binary, out, env, world.root)
            if quitting:
                import quit_windows
                began = time.monotonic()
                with quit_windows.tree([binary, "--temporary", "--check-app"], env) as (app, active):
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
