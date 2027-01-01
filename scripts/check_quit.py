"""Time a throwaway quit and, optionally, the same profile's next start."""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from dataclasses import dataclass
import os
from pathlib import Path
import re
import secrets
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time

import start_app

KINDS = ("nothing", "page", "download", "agent", "recording", "all")
# Time to reach the quit. A busy machine is slow there, which is no hang.
REACH = 180
HANG = Path(__file__).resolve().parents[1] / "target/hang"


# Match the entire fixed schema before keeping a diagnostic from the child.
TIMING = re.compile("Browser shutdown" + "".join(
    rf" {step} [0-9]{{1,10}}ms" for step in (
        "total", "windows", "pending", "pages", "writers", "record", "jobs", "migration",
        "history", "services", "zoom", "erasure", "controllers", "engine processes", "handles",
        "cleanup", "downloads", "product", "protection", "store", "marker", "updates",
        "diagnostics", "temporary", "release", "listener")))


def required(kind):
    if kind == "reopen":
        return "window ready", "note restored", "local page loaded", "journey complete", "clean quit"
    opened = KINDS[1:] if kind == "all" else (kind,)
    return (*(f"open {name}" for name in opened), "note queued", "journey complete",
            "clean quit", "note saved", "session closed")


def saved(root):
    """Read the actual note body and its live canvas placement, including the WAL."""
    files = list((root / "product").glob("product-*.sqlite"))
    if len(files) != 1:
        return False
    with closing(sqlite3.connect(files[0].as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        return db.execute("""
            SELECT 1 FROM user_resources u
            JOIN cards c ON json_extract(c.kind, '$.Note') = u.id
            JOIN placements p ON p.card = c.id
            WHERE u.kind = 'note' AND u.trashed = 0 AND p.removed = 0
              AND json_extract(u.body, '$.content.document.document.content[0].content[0].text') = ?
            LIMIT 1
        """, ("Last coastal walk",)).fetchone() is not None


@dataclass
class Result:
    kind: str
    status: int
    hung: bool
    seconds: float | None
    log: str
    evidence: str = ""
    elapsed: float = 0
    opened: float | None = None
    second: Result | None = None

    def failures(self):
        lines = self.log.splitlines()
        errors = [line[5:] for line in lines if line.startswith("FAIL ")]
        if self.status and not self.hung:
            errors.append(f"exit {self.status}")
        if self.kind == "reopen" and self.opened is None and not any(s.startswith("PASS ") for s in lines):
            return errors or ["no window seen"]
        errors.extend(f"missing {step}" for step in required(self.kind)
                      if f"PASS {step}" not in lines and step not in errors)
        if self.second:
            errors.extend(f"second {error}" for error in self.second.failures())
        return errors

    def summary(self):
        duration = "-" if self.seconds is None else f"{self.seconds:.3f}s"
        state = "hung" if self.hung else "ended"
        verdict = ", ".join(self.failures()) or "passed"
        said = "; ".join(x for x in self.log.splitlines() if x.startswith("Browser shutdown"))
        summary = f"{self.kind} {state} quit {duration} {verdict} {said} {self.evidence}"
        if self.second:
            other = self.second
            opened = "no window seen" if other.opened is None else f"window in {other.opened:.3f}s"
            summary += (f" first exit {self.status}, second {opened}, waited {other.elapsed:.3f}s to exit,"
                        f" exit {other.status} {other.evidence}")
            summary += " " + " ".join("second " + line for line in other.log.splitlines()
                                      if line.startswith("Browser shutdown"))
        return " ".join(summary.split())


def snapshot(app, root, kind, log):
    HANG.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix=f"{kind}-{app.pid}-", dir=HANG))
    (folder / "steps.txt").write_text("".join(log), encoding="utf-8")
    if os.name == "nt":
        import quit_windows
        quit_windows.capture(app, root, folder)
    else:
        with (folder / "state.txt").open("w") as out:
            subprocess.run(["ps", "-M", "-p", str(app.pid)], stdout=out, timeout=5)
    return str(folder)


def supervise(app, root, kind, limit, *, trigger=None, started=None, watch=None, reach=None,
              on_exit=None):
    # A browser child can inherit stdout. Time the process handle, never EOF.
    log = []
    quitting = None
    opened = None
    if started is None:
        started = time.monotonic()
    if reach is None:
        reach = REACH

    def drain():
        nonlocal quitting, opened
        while raw := app.stdout.readline(512):
            now = time.monotonic()
            if not raw.endswith(b"\n"):
                while raw and not raw.endswith(b"\n"):
                    raw = app.stdout.readline(512)
                continue
            line = raw.rstrip(b"\r\n").decode(errors="replace")
            if line == "PASS journey complete" and quitting is None:
                quitting = now
                if watch:
                    watch.quit(now)
                if trigger and trigger[0] == "during":
                    trigger[1].set()
            if kind == "reopen" and line == "PASS window ready" and os.name != "nt" and opened is None:
                opened = now
            if len(log) < 512:
                if re.fullmatch(r"(PASS|FAIL) [a-zA-Z0-9 -]{1,80}", line):
                    log.append(line + "\n")
                # Which closing step failed or ran out of time. Fixed words only.
                elif TIMING.fullmatch(line) or re.fullmatch(r"Browser shutdown [a-z ()]{1,100}", line):
                    log.append(line + "\n")
                elif re.fullmatch(r"Download staging (open directory|read identity|open parent|"
                                  r"recheck directory|unlink payload|remove directory|sync parent)"
                                  r" failed \(errno [0-9]{1,3}\)", line):
                    log.append(line + "\n")
                elif "panicked at" in line:
                    log.append("FAIL panic\n")
                elif line in ("Error: request refused", "Error: could not reach the running window",
                              "Error: the previous window did not finish closing",
                              "Cannot open the window", "Could not open the Zephium profile",
                              "Could not start the native page host"):
                    log.append("FAIL " + line.removeprefix("Error: ") + "\n")
                elif "still running" in line.lower():
                    log.append("FAIL reported still running\n")

    if watch:
        watch.start(app)
    reader = threading.Thread(target=drain, daemon=True)
    reader.start()
    hung, evidence = False, ""
    try:
        while app.poll() is None:
            probing = kind == "reopen" and os.name == "nt" and opened is None
            if probing:
                import quit_windows
                try:
                    window = quit_windows.launch_window(app.pid)
                except OSError:
                    window = None
                if window == "open":
                    opened = time.monotonic()
                elif window == "still running":
                    log.append("FAIL still running shown\n")
                    break
            end = started + reach if quitting is None else quitting + limit
            left = end - time.monotonic()
            if left > 0:
                try:
                    app.wait(timeout=min(left, 0.01 if probing else 0.05))
                except subprocess.TimeoutExpired:
                    pass
                continue
            if quitting is None:
                log.append("FAIL quit not reached\n")
                break
            else:
                hung = True
                log.append("FAIL timeout\n")
                try:
                    evidence = snapshot(app, root, kind, log)
                except (OSError, subprocess.SubprocessError) as error:
                    evidence = f"capture failed ({type(error).__name__})"
                break
    finally:
        if app.poll() is None:
            app.kill()
            if trigger or kind == "reopen":
                log.append("FAIL ended by runner\n")
        app.wait()
        ended = time.monotonic()
        if on_exit is not None:
            on_exit()
        if trigger and trigger[0] == "after":
            trigger[1].set()
    reader.join(timeout=1)
    if watch:
        watch.finish(ended)
    if not reader.is_alive():
        app.stdout.close()
    seconds = None if hung or quitting is None else max(0, ended - quitting)
    if kind == "reopen" and opened is None:
        if not app.returncode and not log:
            log.append("FAIL likely handed over to the old process\n")
        elif app.returncode and not log:
            log.append("FAIL start refused or failed before opening\n")
        elif not any(line.startswith("FAIL ") for line in log):
            log.append("FAIL no visible window observed\n")
    result = Result(kind, app.returncode, hung, seconds, "".join(log), evidence,
                    ended - started, None if opened is None else opened - started)
    if trigger is None and kind != "reopen":
        check_disk(result, root)
    return result


def check_disk(result, root):
    try:
        kept = saved(root)
    except (OSError, sqlite3.Error):
        kept = False
    result.log += "PASS note saved\n" if kept else "FAIL note saved\n"
    closed = root.is_dir() and not any(root.glob(".session-*"))
    result.log += "PASS session closed\n" if closed else "FAIL session closed\n"


def run(binary, kind, limit, environment, again=None, *, watch=None):
    if kind not in KINDS:
        raise ValueError("unknown quit kind")
    # Short enough for the launch socket on macOS. A new endpoint on every run.
    with tempfile.TemporaryDirectory(prefix="zq-", dir="/private/tmp" if sys.platform == "darwin" else None,
                                     ignore_cleanup_errors=True) as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        root = folder / f"zephium-check-{token}"
        root.mkdir(mode=0o700)
        with environment(folder, quit_kind=kind) as env:
            env.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=str(folder), TEMP=str(folder))

            def start(settings):
                return subprocess.Popen(start_app.command(binary, "--temporary", "--check-app"), env=settings,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

            if again is None:
                return supervise(start(env), root, kind, limit, watch=watch)
            # Each child has its own output reader, process handle and quit deadline.
            # Wake directly from the reader or wait(), before joining or touching SQLite.
            wake = threading.Event()
            reopen = dict(env, ZEPHIUM_QUIT_WITH="reopen")
            with ThreadPoolExecutor(max_workers=1) as pool:
                app = start(env)
                first = pool.submit(supervise, app, root, kind, limit, trigger=(again, wake))
                first.add_done_callback(lambda _: wake.set())
                wake.wait()
                missed = again == "during" and app.poll() is not None
                second = None
                error = ""
                if missed:
                    error = "FAIL first ended before a start during quit\n"
                else:
                    began = time.monotonic()
                    try:
                        child = start(reopen)
                    except OSError as exc:
                        elapsed = time.monotonic() - began
                        error = f"FAIL second start failed after {elapsed:.3f}s ({type(exc).__name__})\n"
                    else:
                        second = supervise(child, root, "reopen", limit, started=began)
                result = first.result()
            result.second = second
            result.log += error
            # A live successor has its own .session marker in the same folder.
            check_disk(result, root)
            return result


def table(rows):
    yield "kind       runs ended hung  median   worst"
    for kind, results in rows.items():
        times = [s for hung, s in results if not hung and s is not None]
        hung = sum(h for h, _ in results)
        timing = f"{statistics.median(times):6.3f}s {max(times):6.3f}s" if times else "      -       -"
        yield f"{kind:10} {len(results):4} {len(results)-hung:5} {hung:4}  {timing}"


def main(environment, watch_factory=None):
    parser = argparse.ArgumentParser(description="Cycle through quit checks for N starts.")
    parser.add_argument("exe", type=Path)
    parser.add_argument("--runs", required=True, type=int)
    parser.add_argument("--with", dest="kinds", default=",".join(KINDS),
                        help="comma-separated kinds, default %(default)s")
    parser.add_argument("--limit", type=int, default=40, help="seconds from the quit to the end")
    if watch_factory is None:
        parser.add_argument("--again", nargs="?", const="after", choices=("after", "during"),
                        help="restart on exit (default) or at journey completion (during)")
    parser.set_defaults(again=None)
    args = parser.parse_args()
    kinds = args.kinds.split(",")
    if not args.exe.is_file() or args.runs < 1 or args.limit < 1:
        parser.error("provide an executable and positive runs and limit")
    if not set(kinds) <= set(KINDS):
        parser.error("choose from " + ", ".join(KINDS))
    rows = {}
    failed = False
    for i in range(args.runs):
        kind = kinds[i % len(kinds)]
        options = {"again": args.again} if args.again else {}
        if watch_factory:
            options["watch"] = watch_factory()
        result = run(args.exe.resolve(), kind, args.limit, environment, **options)
        print(i + 1, result.summary(), flush=True)
        rows.setdefault(kind, []).append((result.hung, result.seconds))
        failed |= result.hung or bool(result.failures())
    print(*table(rows), sep="\n")
    return int(failed)
