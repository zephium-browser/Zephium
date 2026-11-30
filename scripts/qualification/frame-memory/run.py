"""Measure a pre-signed, bundled debug Home QA on an empty desk with its agent configured.

python3 scripts/qualification/frame-memory/run.py --out /tmp/desk-memory
Pass --footprint-only on a separate fresh run to exclude Inspector and snapshot GC.
"""
import argparse
import json
import mmap
import os
from pathlib import Path
import platform
import plistlib
import re
import select
import statistics
import subprocess
import time

MIB = 1024 ** 2
QA = "app.zephium.home-qa"


def footprint(text):
    total = re.search(r"^[ \t]*phys_footprint:[ \t]*(\d+)(?:[ \t]*(?:B|bytes))?[ \t]*$", text, re.M)
    graphics = []
    for line in text.splitlines():
        if line.rstrip().endswith("(graphics)"):
            fields = line.split(None, 4)
            if len(fields) != 5 or not all(f.isdecimal() for f in fields[:4]):
                raise ValueError("unrecognized graphics row")
            graphics.append(int(fields[0]))
    if not total or not graphics:
        raise ValueError("unrecognized footprint output or missing graphics category")
    return {"bytes": int(total[1]), "graphics": sum(graphics)}


def violations(rows):
    if len(rows) != 54 or [r["step"] for r in rows] != list(range(54)):
        raise ValueError("incomplete scenario")
    failures = []
    if rows[0]["bytes"] > 250 * MIB:
        failures.append("idle frame exceeds 250 MiB")
    if rows[0]["graphics"] > 80 * MIB:
        failures.append("idle graphics exceeds 80 MiB")
    if any(row["bytes"] > 400 * MIB for row in rows[23:]):
        failures.append("settled workload exceeds 400 MiB")
    medians = [statistics.median(r["bytes"] for r in rows[start:start+10])
               for start in (24, 34, 44)]
    if medians[0] < medians[1] < medians[2] or medians[2] > medians[1] + 4 * MIB:
        failures.append("repeated ten-search batches did not plateau")
    return failures


def bundle(path):
    path = path.resolve(strict=True)
    if path.name != "Zephium Home QA.app" or path.parent.parts[-2:] != ("bundle", "macos"):
        raise ValueError("expected an isolated Home QA build artifact")
    with (path / "Contents/Info.plist").open("rb") as f:
        info = plistlib.load(f)
    if info["CFBundleIdentifier"] != QA or info["CFBundleExecutable"] != "zephium-desktop":
        raise ValueError("unexpected QA bundle identity")
    subprocess.run(["codesign", "--verify", "--strict", "-R",
                    'identifier "app.zephium.home-qa" and anchor apple generic', path], check=True)
    exe = path / "Contents/MacOS/zephium-desktop"
    with exe.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as binary:
        if binary.find(b"ZEPHIUM_FRAME_MEMORY") < 0:
            raise ValueError("Home QA executable does not include the debug memory probe")
    return exe


def command(app, step):
    app.stdin.write(bytes([step]))
    app.stdin.flush()
    until = time.monotonic() + 130
    while time.monotonic() < until:
        if not select.select([app.stdout], [], [], max(0, until - time.monotonic()))[0]:
            break
        line = app.stdout.readline(8192)
        if not line:
            break
        if line.startswith(b"FRAME_MEMORY "):
            _, pid, data = line.split(b" ", 2)
            return int(pid), json.loads(data)
    raise RuntimeError(f"no response to step {step} from signed debug QA")


def run(args):
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise ValueError("this footprint scenario requires macOS arm64")
    exe = bundle(args.bundle)
    # Check access before launching a window or doing any work in the QA profile.
    for tool in (["footprint"], ["vmmap", "--summary"]):
        subprocess.run(tool + [str(os.getpid())], stdout=subprocess.DEVNULL, check=True)
    processes = subprocess.check_output(["ps", "-ax", "-o", "comm="], text=True)
    if any("Zephium Home QA.app/Contents/MacOS/" in row for row in processes.splitlines()):
        raise RuntimeError("close the existing Home QA session before measuring startup")
    args.out.mkdir(mode=0o700, parents=True, exist_ok=False)
    app = subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, bufsize=0,
                           env={**os.environ, "ZEPHIUM_FRAME_MEMORY": "1"})
    rows = []
    try:
        until = time.monotonic() + 30
        pid, counts = command(app, 0)
        while pid == 0 and time.monotonic() < until:
            time.sleep(.5)
            pid, counts = command(app, 0)
        for step in range(54):
            if step:
                current, counts = command(app, step)
                if current != pid:
                    raise RuntimeError("QA frame process changed")
            if not counts or counts.get("step") != step or pid <= 0:
                raise RuntimeError(f"QA step {step} failed or did not settle")
            if step and any(counts[key] != rows[0][key] for key in ("width", "height", "dpr")):
                raise RuntimeError("QA viewport changed during the scenario")
            for name, tool in (("footprint", ["footprint", "-f", "bytes"]),
                               ("vmmap", ["vmmap", "--summary"])):
                with (args.out / f"{step:02}-{name}.txt").open("x") as f:
                    subprocess.run(tool + [str(pid)], stdout=f, check=True, timeout=60)
            row = {**counts, "pid": pid, **footprint((args.out / f"{step:02}-footprint.txt").read_text())}
            if not args.footprint_only:
                if step == 0:
                    current, connected = command(app, 254)
                    if current != pid or not connected:
                        raise RuntimeError("could not connect the QA frame inspector")
                for attempt in range(10):
                    current, heap = command(app, 255)
                    if current == pid and heap and heap.get("objects", 0) > 0:
                        break
                    if step or attempt == 9:
                        raise RuntimeError("missing QA frame heap snapshot")
                    time.sleep(.5)
                row["heap"] = heap
            with (args.out / "samples.jsonl").open("a") as f:
                print(json.dumps(row), file=f)
            print(f'{step:02}  {row["bytes"]/MIB:.2f} MiB  graphics {row["graphics"]/MIB:.2f} MiB', flush=True)
            rows.append(row)
    finally:
        app.stdin.close()
        if app.poll() is None:
            try:
                app.wait(timeout=15)
            except subprocess.TimeoutExpired:
                app.terminate()
                app.wait(timeout=15)
        app.stdout.close()
    failures = violations(rows)
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    target = os.environ.get("CARGO_TARGET_DIR")
    parser.add_argument("--bundle", type=Path, required=not target,
                        default=Path(target or ".") / "debug/bundle/macos/Zephium Home QA.app")
    parser.add_argument("--out", type=Path, required=True, help="new directory for this run")
    parser.add_argument("--footprint-only", action="store_true")
    run(parser.parse_args())
