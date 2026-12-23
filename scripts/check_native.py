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


def run(binary, out, part, environment, site):
    if part not in (*QUIT, *STEPS):
        raise SystemExit("Unknown native check")
    with tempfile.TemporaryDirectory(prefix="zn-") as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        world = check_windows.World(folder, "quiet" + secrets.token_hex(12), token)
        world.root.mkdir()
        quitting = part in QUIT
        with environment(out, quit_kind=part if quitting else None,
                         site_type=site if quitting else fixtures(site, world)) as env:
            env.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=temp, TEMP=temp,
                       ZEPHIUM_CHECK_MARK=world.mark)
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
