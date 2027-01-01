#!/usr/bin/env python3
"""Exercise only the freshly built application, isolated from installed sessions."""
import contextlib
import json
import os
from pathlib import Path
import secrets
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

from bundle import EXE, target_dir, version

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import start_app


def check_upgrade(setup, directory, browser):
    """Simulate the previous per-user registration on the disposable runner."""
    import winreg

    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Zephium"
    access = winreg.KEY_READ | winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key, access=access) as entry:
        def read(name):
            return winreg.QueryValueEx(entry, name)[0]

        def write(name, value):
            winreg.SetValueEx(entry, name, 0, winreg.REG_SZ, value)

        if (Path(read("InstallLocation")) != directory or read("DisplayVersion") != version()
                or read("MainBinaryName") != browser.name):
            raise RuntimeError("Unexpected temporary browser registration")
        before = browser.stat()
        try:
            write("InstallLocation", f'"{directory}"')
            for previous, destination in [("999.0.0", directory), ("broken", directory),
                                          ("1.00.5", directory), ("1.0.5", directory.parent / "other")]:
                write("DisplayVersion", previous)
                refused = subprocess.run(f'"{setup}" /S /UPDATE /D={destination}', timeout=240)
                if refused.returncode == 0 or not os.path.samestat(before, browser.stat()):
                    raise RuntimeError("Setup accepted an invalid upgrade")
            subprocess.run(f'"{setup}" /S /UPDATE /D={directory}', check=True, timeout=240)
            if (read("DisplayVersion") != version() or Path(read("InstallLocation")) != directory
                    or os.path.samestat(before, browser.stat())):
                raise RuntimeError("Setup did not replace the previous installation")
        finally:
            write("InstallLocation", str(directory))
            write("DisplayVersion", version())


@contextlib.contextmanager
def installed():
    build = target_dir() / "release/bundle"
    if sys.platform == "darwin":
        app = build / "macos/Zephium.app"
        subprocess.run(["codesign", "--verify", "--strict", "--deep", app], check=True)
        yield app / "Contents/MacOS" / EXE
    elif sys.platform == "win32" and os.environ.get("GITHUB_ACTIONS") == "true":
        # Installer acceptance changes per-user browser registration. CI only.
        setup = build / "nsis" / f"Zephium_{version()}_x64-setup.exe"
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp) / "Zephium 2"
            missing = subprocess.run(f'"{setup}" /S /UPDATE /D={directory}', timeout=240)
            if missing.returncode == 0 or directory.exists():
                raise RuntimeError("Setup accepted an update without an installation")
            subprocess.run(f'"{setup}" /S /D={directory}', check=True, timeout=240)
            try:
                browser = directory / "zephium-desktop.exe"
                installed_file = browser.stat()
                replay = subprocess.run(f'"{setup}" /S /UPDATE /D={directory}', timeout=240)
                if replay.returncode == 0 or not os.path.samestat(installed_file, browser.stat()):
                    raise RuntimeError("Setup accepted a replay of the installed version")
                check_upgrade(setup, directory, browser)
                yield browser
            finally:
                subprocess.run(f'"{directory / "uninstall.exe"}" /S _?={directory}',
                               check=True, timeout=60)
                # _?= runs the uninstaller in place. Windows locks its own image.
                left = [str(path.relative_to(directory)) for path in directory.rglob("*")
                        if path.name != "uninstall.exe"]
                if left:
                    raise RuntimeError(f"Setup left files behind after uninstall: {left[:10]}")
    elif sys.platform == "win32":
        # Outside disposable runners leave all browser registrations alone.
        yield build.parent / f"{EXE}.exe"
    else:
        raise RuntimeError("Use macOS or Windows")


def database(path):
    # Include the WAL while the app is running. Leave a closed store untouched.
    mode = "?mode=ro" if path.with_name(path.name + "-wal").exists() else "?mode=ro&immutable=1"
    return contextlib.closing(sqlite3.connect(path.as_uri() + mode, uri=True, timeout=1))


def rows(root):
    databases = list((root / "product").glob("product-*.sqlite"))
    if not databases:
        return []
    db, = databases
    with database(db) as con:
        return con.execute("""
            SELECT w.id, w.day, c.id, p.url FROM pages p
            JOIN cards c ON json_extract(c.kind,'$.Page')=p.id
            JOIN placements l ON l.card=c.id
            JOIN live_workspaces w ON w.id=l.workspace
            WHERE l.removed=0 AND w.day IS NOT NULL AND w.archived=0
            ORDER BY p.url
        """).fetchall()


def seed_draft(root, workspace):
    # Only the disposable bundle profile. Insert once, before the second
    # launch, so reopening cannot recreate a draft the first quit lost.
    path, = (root / "product").glob("product-*.sqlite")
    with contextlib.closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=5)) as con:
        con.execute("INSERT INTO field_drafts(slot,workspace,page,body) VALUES(0,?,'',?)",
                    (workspace, "Unfinished launch draft"))
        con.commit()


def saved_state(root, accepted):
    workspace, _, cold, _ = accepted[0]
    warm = accepted[1][2]
    path, = (root / "product").glob("product-*.sqlite")
    with database(path) as con:
        live = con.execute("SELECT workspace,card FROM placements WHERE removed=0").fetchall()
        opened = con.execute("""
            SELECT l.workspace,c.id,p.url FROM placements l
            JOIN cards c ON c.id=l.card
            LEFT JOIN pages p ON p.id=json_extract(c.kind,'$.Page')
            WHERE l.removed=0 AND l.opened=1
        """).fetchall()
        edits = con.execute("SELECT slot,workspace,page,body FROM field_drafts").fetchall()
    with database(root / "meta.sqlite") as con:
        row = con.execute("SELECT value FROM settings WHERE key='session.windows'").fetchone()
        windows = json.loads(row[0]) if row else []
    if not (rows(root) == accepted
            and sorted(live) == sorted([(workspace, cold), (workspace, warm)])
            and opened == [(workspace, warm, accepted[1][3])]
            and edits == [(0, workspace, "", "Unfinished launch draft")]
            and len(windows) == 1 and windows[0]["slot"] == 0
            and windows[0]["scope"]["workspace"] == workspace and windows[0]["front"] == warm):
        raise RuntimeError("FAIL saved state")


def reopen(cmd, root, env, output):
    # No addresses or draft supplied on restart. The marker belongs to this
    # launch because the previous clean quit removed its own.
    app = subprocess.Popen(cmd, env=env, **output)
    try:
        end = time.monotonic() + 120
        while not list(root.glob(".session-*")):
            if app.poll() is not None or time.monotonic() >= end:
                raise RuntimeError("Restore did not start")
            time.sleep(0.05)
        subprocess.run([*cmd, "--quit-check"], env=env, check=True, timeout=15, **output)
        if app.wait(timeout=120) or list(root.glob(".session-*")):
            raise RuntimeError("Restored session did not close cleanly")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait(timeout=10)


@contextlib.contextmanager
def diagnostics():
    with tempfile.TemporaryFile() as log:
        try:
            yield log
        except BaseException:
            log.seek(0)
            for line in log:
                print(line.decode("utf-8", "replace").rstrip(), file=sys.stderr)
            raise


def check(exe, root, token):
    with diagnostics() as log:
        check_launches(exe, root, token, log)


def check_launches(exe, root, token, log):
    begun = time.monotonic()

    def step(text):
        # The app's own output shares the log, so each step also marks its place there.
        line = f"STEP {time.monotonic() - begun:6.2f} s  {text}"
        print(line, flush=True)
        log.write(f"{line}\n".encode())
        log.flush()

    env = dict(os.environ, ZEPHIUM_BUNDLE_CHECK=token)
    output = dict(stdout=log, stderr=subprocess.STDOUT)
    cmd = start_app.command(exe, "--temporary")
    urls = ["https://cold.invalid/", "https://warm.invalid/"]
    first = subprocess.Popen([*cmd, urls[0]], env=env, **output)
    step("first launch started")
    try:
        for count in (1, 2):
            if count == 2:
                subprocess.run([*cmd, urls[1]], env=env, check=True, timeout=15, **output)
                step("second launch handed over")
            end = time.monotonic() + 120
            while time.monotonic() < end:
                if first.poll() is not None:
                    raise RuntimeError("The first instance exited early")
                try:
                    snapshot = rows(root)
                    if [row[3] for row in snapshot] == urls[:count]:
                        break
                except sqlite3.OperationalError:
                    pass  # The first transaction may still be creating the schema.
                time.sleep(0.2)
            else:
                raise RuntimeError("External pages did not arrive in Today")
            if count == 1:
                seed_draft(root, snapshot[0][0])
            step(f"{count} of 2 cards stored")
        if snapshot[0][:2] != snapshot[1][:2] or not list(root.glob(".session-*")):
            raise RuntimeError("Expected one live Today session")
        started = time.monotonic()
        try:
            step("quit asked")
            subprocess.run([*cmd, "--quit-check"], env=env, check=True, timeout=15, **output)
            step("quit handed over")
            status = first.wait(timeout=120)
            step(f"first instance ended with {status}")
        finally:
            print(f"Quit wait {(time.monotonic() - started) * 1000:.0f} ms", flush=True)
        if status:
            raise RuntimeError(f"The first instance ended with {status}")
        if list(root.glob(".session-*")):
            raise RuntimeError("The session was still open after a quit")
        saved_state(root, snapshot)
        reopen(cmd, root, env, output)
        saved_state(root, snapshot)
        print("PASS saved state same", flush=True)
        log.seek(0)
        found = [line for line in log.read().decode("utf-8", "replace").splitlines()
                 if "failed step=" in line or "first page tried again" in line]
        for line in found:
            # A second try saves the person's page. Its cause still has to be found.
            print(f"::warning title=Page start::FINDING  {line}", flush=True)
        print("PASS  Cold launch, second launch, Today, clean quit and stored cards"
              + (f", {len(found)} findings" if found else ""))
    finally:
        if first.poll() is None:
            first.kill()
            first.wait(timeout=10)


if __name__ == "__main__":
    with diagnostics() as output, installed() as browser:
        nonce = secrets.token_hex(16)
        directory = Path(tempfile.gettempdir()) / f"zephium-check-{nonce}"
        directory.mkdir(mode=0o700)
        try:
            check_launches(browser, directory, nonce, output)
            if not (directory / "blocker-compiled-v1/current.bin").stat().st_size:
                raise RuntimeError("Empty protection cache after launch")
            if sys.platform == "darwin":
                store = directory / "web-content/content-rules"
                if not any(p.stat().st_size for p in store.glob("ContentRuleList-app.zephium.rules.v1.*")):
                    raise RuntimeError("Missing native protection list after launch")
            print("PASS  Protection lists found after launch")
        finally:
            shutil.rmtree(directory)
