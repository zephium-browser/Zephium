"""What the app is charged for while nobody does anything.

What the system charges is measured (the number Activity Monitor and Task
Manager show), not what is resident. Two starts of their own, unseen: an empty
profile, and one with a made-up month in it."""
import os
import plistlib
import re
import secrets
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import start_app
from check_documents import private

ROOT = Path(__file__).resolve().parents[1]
LONGEST = 420
# The start, the name of the rest it ends in, what it is called, and the most
# it may weigh. It weighed 83 to 91 and 176 to 205 MiB on a Mac at 1280 by 803
# points, and one more picture of the window the system may still hold is 17:
# above that something has come to stay. One who needs more says here what for.
CASES = (
    ("start", None, "start", "just started", 110),
    ("life", "month", "walked", "month, through ten workspaces and back", 230),
)


def as_opened(env):
    """The surroundings a person's start gives the app. Started by its bare
    name it would keep what it gave back, and weigh more than theirs does."""
    if sys.platform != "darwin":
        return dict(env)
    info = plistlib.loads((ROOT / "packaging/Info.plist").read_bytes())
    return {**env, **info.get("LSEnvironment", {})}


def start(binary, out, env, parts, life):
    """MiB by the name of each rest, and whether all of them were reached."""
    found, whole = {}, [False]
    with tempfile.TemporaryDirectory(prefix="zl-", dir="/private/tmp" if sys.platform == "darwin" else None) as temp:
        token = secrets.token_hex(16)
        (Path(temp) / f"zephium-check-{token}").mkdir(mode=0o700)
        env = as_opened(dict(env, ZEPHIUM_BUNDLE_CHECK=token, ZEPHIUM_CHECK_ONLY="cost", ZEPHIUM_CHECK_COST=parts,
                             ZEPHIUM_CHECK_OUT=str(out), TMPDIR=f"{temp}/", TMP=temp, TEMP=temp))
        # Nobody reads the screen aloud while this is measured.
        for name in ("GPUI_A11Y_ACTIVE", "ZEPHIUM_LIFE", "ZEPHIUM_MODEL_ORIGIN"):
            env.pop(name, None)
        if life:
            env["ZEPHIUM_LIFE"] = life
        command = start_app.command(binary, "--temporary", "--check-app", "--check-unseen")
        with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as app:
            def listen():
                for raw in app.stdout:
                    with (out / "log.txt").open("ab") as log:
                        log.write(raw)
                    line = raw.decode(errors="replace").strip()
                    if rest := re.fullmatch(r"COST ends ([a-z]+)", line):
                        try:
                            found[rest[1]] = private(app)
                        except (OSError, ValueError):
                            pass
                        (out / f"cost-{rest[1]}").touch()
                    elif line == "PASS journey complete":
                        whole[0] = True
            listener = threading.Thread(target=listen, daemon=True)
            listener.start()
            try:
                app.wait(timeout=LONGEST)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()
            listener.join(timeout=3)
    return found, whole[0] and app.returncode == 0


def run(binary, out, env):
    """What the report says of it, and what is wrong with it."""
    lines, failures = [], []
    for parts, life, name, title, limit in CASES:
        folder = out / f"cost-{parts}"
        folder.mkdir()
        found, whole = start(binary, folder, env, parts, life)
        weight = found.get(name)
        if weight is None or not whole:
            failures.append(f"missing weight at rest, {title}")
        # Windows counts differently and has no limit of its own yet.
        elif sys.platform == "darwin" and weight > limit:
            failures.append(f"heavy at rest, {title}")
        says = "missing" if weight is None else f"{weight:.0f} MiB"
        lines.append(f"{title} {says}" + (f" (limit {limit})" if sys.platform == "darwin" else ""))
    return "Shell at rest, as the system counts it: " + ", ".join(lines), failures
