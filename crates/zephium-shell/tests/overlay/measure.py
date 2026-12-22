"""Run with a zephium-shell built with --features measure-overlay.

Keep its window in front and unobstructed. Trips go from the page to the
edge, into the card, above the page and back onto it. Only the first trip
requests captures. Compare later trips for timings free of screen readback. A scale
override exercises GPUI layout/rasterization and the page controller only.
"""
import argparse
import ctypes
from contextlib import contextmanager
import http.server
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import threading
import time

from capture import capture

HERE = Path(__file__).resolve().parent
FIELDS = ("sequence", "at_ms", "delta_ms", "hidden", "focus", "moves", "x", "y", "keys", "dpr")
FAILURES = {
    "fixture": "Fixture page was not presented",
    "sidebar": "Sidebar did not hide",
    "floating": "Card already open before baseline",
    "sensor": "Hidden sidebar edge missing",
    "controller": "Live composition controller unavailable",
    "foreground": "Measured window did not become foreground",
    "focus": "Page did not acquire keyboard focus",
    "scale": "Controller scale did not match requested scale",
    "geometry": "No room for the card, exit and page targets",
    "display": "Display frame timed out",
    "draw": "Presentation without a matching draw",
}


def output_folder(path):
    try:
        path.mkdir(parents=True)
    except FileExistsError:
        if not path.is_dir():
            raise
        return Path(tempfile.mkdtemp(prefix="run-", dir=path))
    return path


def decode_samples(data):
    rows = json.loads(data)
    if not isinstance(rows, list) or not 1 <= len(rows) <= 128:
        raise ValueError("invalid batch")
    for row in rows:
        if not isinstance(row, list) or len(row) != len(FIELDS):
            raise ValueError("invalid page sample")
        for i, value in enumerate(row):
            if i in (3, 4):
                if type(value) is not bool:
                    raise ValueError("invalid flag")
            elif value is None and i in (2, 6, 7):
                continue
            elif type(value) not in (int, float) or not -1e14 <= value <= 1e14:
                raise ValueError("invalid number")
        if any(type(row[i]) is not int or row[i] < 0 for i in (0, 5, 8)):
            raise ValueError("invalid counter")
    return [dict(zip(FIELDS, row)) for row in rows]


@contextmanager
def fixture():
    token = secrets.token_hex(16)
    page = (HERE / "page.html").read_bytes().replace(b"TOKEN", token.encode())
    samples = []

    class Local(http.server.BaseHTTPRequestHandler):
        timeout = 2

        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path != "/overlay":
                return self.send_error(404)
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(page)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; "
                             "style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'")
            self.end_headers()
            self.wfile.write(page)

        def do_POST(self):
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 0 < size <= 32768:
                    raise ValueError("invalid size")
                # Closing a socket with an unread request can reset the
                # connection on Windows before the client sees the refusal.
                body = self.rfile.read(size)
                if self.path != "/samples/" + token:
                    return self.send_error(404)
                batch = decode_samples(body)
                if len(samples) + len(batch) > 41000:
                    raise ValueError("too many samples")
            except (ValueError, RecursionError):
                return self.send_error(400)
            samples.extend(batch)
            self.send_response(204)
            self.end_headers()

    with http.server.HTTPServer(("127.0.0.1", 0), Local) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server.server_port, samples
        finally:
            server.shutdown()
            thread.join(3)


def trip_failure(ticks, cycles):
    # Report the first broken transition. A stuck card cannot open again.
    baseline = [t for t in ticks if t["phase"] == "baseline"]
    if not baseline:
        return "Missing page baseline"
    sensor = baseline[-1]["state"]["edge_dip"]
    if any(t["state"]["floating"] for t in baseline):
        return "Card already open during baseline"
    if sensor <= 0:
        return "Hidden sidebar edge missing"
    if any(t["pointer"] != "page" for t in baseline):
        return "Baseline move did not reach the page"
    for cycle in range(1, cycles + 1):
        entering = [t for t in ticks if t["cycle"] == cycle and t["phase"] == "in"]
        leaving = [t for t in ticks if t["cycle"] == cycle and t["phase"] == "out"]
        if not entering or not 0 <= entering[0]["x"] < sensor:
            return f"{cycle} missed the hidden sidebar edge"
        if any(t["pointer"] == "page" for t in entering):
            return "Edge or sidebar move forwarded to page"
        if entering[0]["pointer"] != "gpui":
            return f"{cycle} edge move did not reach GPUI"
        opened = entering[-1]["state"]
        if not opened["floating"]:
            return f"{cycle} edge hover did not open the card"
        if not any(t["frames"] for t in entering):
            return f"{cycle} card opened without a presentation"
        if not opened["bounds"]:
            return f"{cycle} page bounds missing under the card"
        left, top, width, height = opened["bounds"]
        if not any(max(sensor, left) <= t["x"] < min(opened["edge_dip"], left + width)
                   and top <= t["y"] < top + height and t["pointer"] == "gpui"
                   and t["state"]["floating"] for t in entering[1:]):
            return f"{cycle} pointer did not enter the card over the page"
        if not leaving:
            return f"{cycle} missing card exit"
        leave = leaving[0]
        if leave["pointer"] == "page":
            return f"{cycle} exit went directly to the page and skipped GPUI hover leave"
        if leave["x"] < opened["edge_dip"]:
            return f"{cycle} exit stayed inside the card"
        if not 0 <= leave["y"] < top:
            return f"{cycle} exit missed the strip above the page"
        if leave["pointer"] != "gpui" or leaving[-1]["state"]["floating"]:
            return f"{cycle} GPUI hover leave did not close the card"
        if not any(t["frames"] for t in leaving):
            return f"{cycle} card closed without a presentation"
        if leaving[-1]["state"]["edge_dip"] != sensor:
            return f"{cycle} hidden sidebar edge was not restored"
        if len(leaving) < 2 or any(t["pointer"] != "page" for t in leaving[1:]):
            return f"{cycle} return move did not reach the page"


def summarize(ticks, samples, shots, cycles, scale):
    if not ticks:
        raise RuntimeError("No GPUI ticks recorded")
    frames = [f for t in ticks for f in t["frames"]]
    failure = trip_failure(ticks, cycles)
    issues = [failure] if failure else []
    start, end = ticks[0]["input_ms"], ticks[-1]["sample_ms"]
    page = [s for s in samples if start <= s["at_ms"] <= end and s["delta_ms"] is not None]
    if len(page) < 2 or page[0]["at_ms"] > start + 250 or page[-1]["at_ms"] < end - 250:
        issues.append("Incomplete page frame coverage")
    if any(b["sequence"] != a["sequence"] + 1 for a, b in zip(page, page[1:])):
        issues.append("Page sample sequence interrupted")
    if any(s["hidden"] and start <= s["at_ms"] <= end for s in samples):
        issues.append("Document hidden")
    states = [t["state"] for t in ticks]
    if any(not s["live"] or not s["presented"] or s["replaced"] or
           s["generation"] != s["initial_generation"] or s["cover"] != "none" for s in states):
        issues.append("Page hidden, replaced or covered")
    if any(abs(s["scale"] - scale) > .0001 or s["page_dpi"] is None or
           abs(s["page_dpi"] - scale) > .0001 for s in states):
        issues.append("Scale changed or override lost")
    if any(s["bounds"] != states[0]["bounds"] for s in states):
        issues.append("Page bounds changed")
    if any(s["keyboard"] == "background" for s in states):
        issues.append("Measured window was in the background")
    elif any(s["keyboard"] != "page" for s in states):
        issues.append("Page keyboard focus lost in Windows")
    elif any(not s["gpui_page_focus"] for s in states):
        issues.append("Page keyboard focus lost in GPUI")
    elif any(not s["focus"] for s in page):
        issues.append("Document lost focus")
    if not any(t["pointer"] == "page" for t in ticks) or not page or page[-1]["moves"] == page[0]["moves"]:
        issues.append("No confirmed page pointer movement")
    errors = sorted({s["error"] for s in shots if "error" in s})
    if errors:
        issues.extend(error for error in errors if error not in issues)
    elif any(sum(s["phase"] == phase and "file" in s for s in shots) < 2 for phase in ("in", "out")):
        issues.append("Too few capture requests")
    edges = sorted({s["edge_dip"] for s in states})
    if len(edges) < 2:
        issues.append("No change in sidebar hit region")
    return dict(cycles=cycles, ticks=len(ticks), draws=len(frames), observed_edges_dip=edges,
                late=sum(f["late"] is True for f in frames),
                unknown_lateness=sum(f["late"] is None for f in frames),
                page_frames=len(page), max_page_ms=max((s["delta_ms"] for s in page), default=None),
                issues=issues)


def run(args, folder, port, ticks, shots):
    env = dict(os.environ, TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder),
               ZEPHIUM_OVERLAY_PORT=str(port), ZEPHIUM_OVERLAY_CYCLES=str(args.cycles),
               ZEPHIUM_OVERLAY_SCALE=args.scale)
    for name in ("ZEPHIUM_PAGE_HOST", "ZEPHIUM_MEASURE_PAIR", "ZEPHIUM_MODEL_ORIGIN"):
        env.pop(name, None)
    with subprocess.Popen([str(args.exe.resolve()), "--temporary", "--measure"], env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as app:
        dog = threading.Timer(120, app.kill)
        dog.start()
        hwnd = rejection = None
        try:
            # Grant only this child permission to activate its own window.
            # Windows may refuse. The shell checks actual foreground ownership.
            ctypes.windll.user32.AllowSetForegroundWindow(app.pid)
            app.stdin.write(b"overlay\nquit\n")
            app.stdin.flush()
            for raw in app.stdout:
                if not raw.startswith(b"MEASURE "):
                    continue
                line = raw.decode("utf-8", "replace").strip()
                if line.startswith("MEASURE window "):
                    _, _, handle, native, effective = line.split()
                    hwnd = int(handle)
                elif line.startswith("MEASURE tick "):
                    if len(ticks) >= 41 * 512:
                        raise RuntimeError("Too many frame samples")
                    ticks.append(json.loads(line.removeprefix("MEASURE tick ")))
                elif line.startswith("MEASURE shot ") and hwnd and len(shots) < 6:
                    _, _, phase, tick, at = line.split()
                    if phase not in ("in", "out"):
                        raise RuntimeError("Invalid capture phase")
                    shot = dict(phase=phase, tick=int(tick), requested_ms=float(at))
                    try:
                        shot.update(capture(hwnd, app.pid, args.out / f"{phase}-{int(tick):03}.bmp"))
                    except RuntimeError as exc:
                        shot["error"] = str(exc)
                    except OSError:
                        shot["error"] = "Could not save capture"
                    shots.append(shot)
                elif line.startswith("MEASURE rejected "):
                    rejection = FAILURES.get(line.removeprefix("MEASURE rejected "),
                                             "Overlay measurement rejected")
                elif line == "MEASURE unknown":
                    raise RuntimeError("Shell lacks the measure-overlay command")
                elif line == "MEASURE failed":
                    raise RuntimeError(rejection or "Shell measurement failed")
                elif line == "MEASURE overlay" and hwnd:
                    if app.wait(timeout=30):
                        raise RuntimeError("Shell shutdown failed")
                    return float(native), float(effective)
            raise RuntimeError(rejection or "Shell ended before completing overlay measurement")
        finally:
            dog.cancel()
            if app.poll() is None:
                app.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--cycles", type=int, choices=range(1, 21), default=5)
    parser.add_argument("--scale", choices=("native", "100", "125", "150"), default="native")
    parser.add_argument("--out", type=Path, default=Path("target") / f"overlay-{time.time_ns()}")
    args = parser.parse_args()
    if sys.platform != "win32" or not args.exe.is_file():
        parser.error("Provide the Windows measurement executable")
    if not ctypes.windll.user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4)):
        raise RuntimeError("Could not obtain physical screen coordinates")
    sys.path.insert(0, str(HERE.parents[3] / "scripts"))
    from measure_support import temporary_profile
    args.out = output_folder(args.out)
    print(args.out, flush=True)
    ticks, shots = [], []
    samples = []
    try:
        with temporary_profile("zephium-overlay-") as folder, fixture() as (port, samples):
            native, effective = run(args, folder, port, ticks, shots)
        samples.sort(key=lambda s: s["at_ms"])
        summary = summarize(ticks, samples, shots, args.cycles, effective)
        summary.update(native_scale=native, effective_scale=effective)
    except RuntimeError as exc:
        summary = dict(issues=[str(exc)])
    finally:
        for name, rows in (("gpui", ticks), ("page", samples), ("captures", shots)):
            with (args.out / (name + ".jsonl")).open("x", encoding="utf-8") as file:
                for row in rows:
                    print(json.dumps(row), file=file)
    report = json.dumps(summary, indent=2)
    (args.out / "summary.json").write_text(report + "\n", encoding="utf-8")
    print(report)
    return int(bool(summary["issues"]))


if __name__ == "__main__":
    sys.exit(main())
