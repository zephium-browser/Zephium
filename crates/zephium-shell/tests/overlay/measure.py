"""Run with a zephium-shell built with --features measure-overlay.

Keep its window in front and unobstructed. Trips go from the page to the
edge, into the card and straight back onto the page. An additional final trip takes
mid-slide and settled captures. The timed trips never request readback. A scale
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

from capture import capture, page_pixels

HERE = Path(__file__).resolve().parent
FIELDS = ("sequence", "at_ms", "delta_ms", "hidden", "focus", "moves", "x", "y", "keys", "dpr")
FAILURES = {
    "fixture": "Fixture page was not presented",
    "sidebar": "Sidebar did not hide",
    "floating": "Card already open before baseline",
    "sensor": "Hidden sidebar edge missing",
    "backdrop": "Window system backdrop unavailable",
    "mask": "Could not apply the DirectComposition material mask",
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
        if any(t["pointer"] in ("page", "duplicate") for t in entering):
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

        def inside(t, card):
            if not card:
                return False
            x, y, w, h, _ = card
            return (max(sensor, x, left) <= t["x"] < min(x + w, left + width)
                    and max(y, top) <= t["y"] < min(y + h, top + height))

        if not any(t["pointer"] == "card" and t["state"]["floating"]
                   and inside(t, t["state"]["card"]) for t in entering[1:]):
            return f"{cycle} pointer did not enter the card over the page"
        if not leaving:
            return f"{cycle} missing card exit"
        leave = leaving[0]
        if leave["x"] < opened["edge_dip"]:
            return f"{cycle} exit stayed inside the card"
        if not (left <= leave["x"] < left + width and top <= leave["y"] < top + height):
            return f"{cycle} exit missed the live page"
        if leave["pointer"] != "page":
            return f"{cycle} exit did not reach the page exactly once"
        if leaving[-1]["state"]["floating"]:
            return f"{cycle} direct page move did not close the card"
        if not any(t["frames"] for t in leaving):
            return f"{cycle} card closed without a presentation"
        if leaving[-1]["state"]["edge_dip"] != sensor:
            return f"{cycle} hidden sidebar edge was not restored"
        if not any(t["pointer"] == "page" for t in leaving[1:]) or any(
                t["pointer"] not in ("page", "held") for t in leaving[1:]):
            return f"{cycle} return move did not reach the page"
        for trip, target in ((entering, 1), (leaving, 0)):
            last = trip[-1]["state"]
            if last["moving"] or last["progress"] != target:
                return f"{cycle} slide did not settle"
            edges = {t["state"]["edge_dip"] for t in trip if t["frames"]
                     and t["state"]["moving"] and sensor < t["state"]["edge_dip"] < opened["edge_dip"]}
            if len(edges) < 2:
                return f"{cycle} {trip[0]['phase']} missing intermediate presentations"
        if not opened["card"] or leaving[-1]["state"]["card"]:
            return f"{cycle} material opening not restored"
        rest = [t for t in entering if t["frames"] and not t["state"]["moving"]
                and t["state"]["progress"] == 1 and t["state"]["card"]]
        heights = {t["state"]["card"][3] for t in rest}
        if len(heights) < 2:
            return f"{cycle} missing presented height change while open"
        for t in rest:
            x, y, w, h, radius = t["state"]["card"]
            if (abs(x - 8) > .51 or abs(y - 8) > .51 or abs(radius - 20) > .51
                    or min(w, h) <= 2 * radius or y + h >= top + height):
                return f"{cycle} wrong resting card geometry"
        if any(not t["state"]["masked"] for t in rest) or leaving[-1]["state"]["masked"]:
            return f"{cycle} page mask did not follow the card"
        if not any(t["pointer"] == "card" and t["y"] >= opened["card"][1] + min(heights)
                   and inside(t, t["state"]["card"]) for t in entering):
            return f"{cycle} extra rows did not receive input"
        if not any(t["pointer"] == "page" and not t["state"]["card"] and inside(t, opened["card"])
                   for t in leaving[1:]):
            return f"{cycle} former card area did not return to the page"


def slide_report(trip, page, shots):
    # Bound both streams by the same presentations. Exclude the idle interval
    # before the first draw and the dwell after the spring has settled.
    active = [i for i, t in enumerate(trip) if t["state"]["moving"]]
    if not active:
        return None
    motion = trip[active[0]:active[-1] + 2]
    frames = [f for t in motion for f in t["frames"] if f["start_ms"] >= trip[0]["input_ms"]]
    if not frames:
        return None
    start, end = frames[0]["start_ms"], frames[-1]["end_ms"]
    samples = [s for s in page if start <= s["at_ms"] <= end]
    intervals, missed = [], []
    for a, b in zip(frames, frames[1:]):
        gap = b["end_ms"] - a["end_ms"]
        intervals.append(gap)
        if b["refresh_ms"] and gap > 1.5 * b["refresh_ms"]:
            missed.append(dict(start_ms=a["end_ms"], end_ms=b["end_ms"],
                               interval_budget_ms=1.5 * b["refresh_ms"],
                               signal_ms=b.get("signal_ms"), dirty_ms=b.get("dirty_ms"),
                               before_draw_ms=b["start_ms"] - a["end_ms"],
                               draw_ms=b["draw_ms"], present_ms=b["present_ms"],
                               work_ms=b["work_ms"], work_budget_ms=b["budget_ms"]))
    overlap = sum(any("file" in shot and shot["start_ms"] < gap["end_ms"]
                      and shot["end_ms"] > gap["start_ms"] for shot in shots) for gap in missed)
    refresh = next((f["refresh_ms"] for f in frames if f["refresh_ms"]), None)
    page_times = [start, *(s["at_ms"] for s in samples), end]
    page_gaps = [b - a for a, b in zip(page_times, page_times[1:])]
    return dict(cycle=trip[0]["cycle"], phase=trip[0]["phase"], duration_ms=end - start,
                refresh_ms=refresh, first_present_ms=frames[0]["end_ms"] - trip[0]["input_ms"],
                draws=len(frames), late=sum(f["late"] is True for f in frames),
                unknown_lateness=sum(f["late"] is None for f in frames),
                worst_draw_ms=max(f["draw_ms"] for f in frames),
                worst_interval_ms=max(intervals, default=None),
                long_intervals=len(missed), long_intervals_during_readback=overlap, gaps=missed,
                capture_trip=trip[0]["capture_trip"],
                long_page_intervals=sum(dt > 1.5 * refresh for dt in page_gaps) if refresh else None,
                page_frames=len(samples), max_page_ms=max((s["delta_ms"] for s in samples), default=None))


def resize_report(trip, page):
    requests = [t["resize_ms"] for t in trip if t["resize_ms"] is not None]
    if len(requests) != 1:
        return None
    start = requests[0]
    before = [t["state"]["card"] for t in trip if t["sample_ms"] <= start and t["state"]["card"]]
    if not before:
        return None
    for t in trip:
        card = t["state"]["card"]
        if not card or card[3] == before[-1][3] or t["state"]["moving"]:
            continue
        frames = [f for f in t["frames"] if f["start_ms"] >= start]
        if not frames:
            continue
        frame = frames[-1]
        end = frame["end_ms"]
        samples = [s for s in page if start <= s["at_ms"] <= end]
        return dict(cycle=t["cycle"], from_dip=before[-1][3], to_dip=card[3],
                    present_ms=end - start, draw_ms=frame["draw_ms"], late=frame["late"],
                    page_frames=len(samples), max_page_ms=max((s["delta_ms"] for s in samples), default=None))


def focus_issue(ticks, page):
    if any(t["state"]["keyboard"] == "background" for t in ticks):
        return "Measured window was in the background"
    # The first out tick may have delivered the leave but not yet drawn
    # the first closing frame. The card still has the keyboard then.
    owner = False
    since = ticks[0]["input_ms"]
    index = 0
    for i, t in enumerate(ticks):
        s = t["state"]
        card = t["phase"] == "in" or s["progress"] > 0 or s["floating"]
        if card != owner:
            since = t["input_ms"]
            owner = card
        if s["card_focus"] != card or s["gpui_page_focus"] == card:
            return "Unexpected keyboard owner in GPUI"
        if card and s["keyboard"] != "gpui":
            return "Card did not take the Windows keyboard"
        if t["phase"] == "baseline" and s["keyboard"] != "page":
            return "Page keyboard focus lost during baseline"
        # MoveFocus and document.hasFocus() follow native focus asynchronously.
        # Allow a short handoff, then check every sample through the next change.
        settled = i + 1 == len(ticks) or ticks[i + 1]["phase"] != t["phase"]
        check_after = since if t["phase"] == "baseline" else since + 50
        if (settled or t["sample_ms"] > check_after) and s["keyboard"] != ("gpui" if card else "page"):
            return "Unexpected settled Windows keyboard owner"
        while index < len(page) and page[index]["at_ms"] <= t["sample_ms"]:
            sample = page[index]
            if sample["at_ms"] >= check_after and sample["focus"] == card:
                return "Unexpected document focus"
            index += 1
        if settled and (not index or page[index - 1]["at_ms"] < t["sample_ms"] - 80):
            return "Missing settled document focus"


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
    if issue := focus_issue(ticks, page):
        issues.append(issue)
    slides, resizes = [], []
    for cycle in range(1, cycles + 1):
        for phase in ("in", "out"):
            trip = [t for t in ticks if t["cycle"] == cycle and t["phase"] == phase]
            if phase == "in":
                resize = resize_report(trip, page)
                if resize:
                    resizes.append(resize)
                    if resize["late"]:
                        issues.append(f"{cycle} late height change")
                elif not failure:
                    issues.append(f"{cycle} missing resize timing")
            report = slide_report(trip, page, shots)
            if not report and not failure:
                issues.append(f"{cycle} {phase} missing slide timings")
            if report:
                slides.append(report)
                if not report["page_frames"]:
                    issues.append(f"{cycle} {phase} missing page frames during motion")
                elif report["long_page_intervals"]:
                    issues.append(f"{cycle} {phase} page missed a refresh during motion")
                if report["late"] or report["long_intervals"]:
                    issues.append(f"{cycle} {phase} missed slide budget")
                    if report["long_intervals_during_readback"]:
                        issues.append(f"{cycle} {phase} slow presentation overlapped screen readback")
    if not any(t["pointer"] == "page" for t in ticks) or not page or page[-1]["moves"] == page[0]["moves"]:
        issues.append("No confirmed page pointer movement")
    if any(t["capture_trip"] != (t["cycle"] == cycles) for t in ticks):
        issues.append("Unexpected capture trip")
    errors = sorted({s["error"] for s in shots if "error" in s})
    if errors:
        issues.extend(error for error in errors if error not in issues)
    elif any(sum(s["phase"] == phase and "file" in s for s in shots) < 2 for phase in ("in", "out")):
        issues.append("Too few capture requests")
    else:
        for phase in ("in", "out"):
            trip = [t for t in ticks if t["cycle"] == cycles and t["phase"] == phase]
            if not any(shot["phase"] == phase and 0 <= shot["tick"] < len(trip)
                       and trip[shot["tick"]]["state"]["moving"]
                       and shot["start_ms"] >= trip[0]["input_ms"]
                       and any(.02 < t["state"]["progress"] < .98 and t["sample_ms"] >= shot["end_ms"]
                               for t in trip)
                       for shot in shots):
                issues.append(f"No mid-slide capture for {phase}")
        opened = [t for t in ticks if t["cycle"] == cycles and t["phase"] == "in"]
        closed = [t for t in ticks if t["cycle"] == cycles and t["phase"] == "out"]
        resize = next((t["resize_ms"] for t in opened if t["resize_ms"] is not None), None)

        def settled(name, trip, start, end, card):
            for shot in shots:
                if shot["phase"] != name or "file" not in shot or not 0 <= shot["tick"] < len(trip):
                    continue
                tick = trip[shot["tick"]]
                state = tick["state"]
                if (not state["moving"] and state["progress"] == (0 if card is None else 1)
                        and state["card"] == card and state["masked"] == (card is not None)
                        and start <= tick["sample_ms"] <= shot["start_ms"] <= shot["end_ms"] <= end):
                    return True
            return False

        if opened and resize is not None:
            prior_card = next((t["state"]["card"] for t in reversed(opened)
                               if t["sample_ms"] <= resize), None)
            if not prior_card or not settled("open", opened, opened[0]["input_ms"], resize, prior_card):
                issues.append("No settled capture before resize")
            if not settled("rest", opened, resize, opened[-1]["sample_ms"], opened[-1]["state"]["card"]):
                issues.append("No settled capture after resize")
        if closed and not settled("closed", closed, closed[0]["input_ms"], closed[-1]["sample_ms"], None):
            issues.append("No settled capture after close")
    edges = sorted({s["edge_dip"] for s in states})
    if len(edges) < 2:
        issues.append("No change in sidebar hit region")
    timed = [t for t in ticks if not t["capture_trip"]]
    timed_frames = [f for t in timed for f in t["frames"]]
    heights = sorted({s["card"][3] for s in states if s["card"]})
    return dict(cycles=cycles - 1, capture_cycle=cycles, slides=slides, resizes=resizes, ticks=len(ticks),
                timed_draws=len(timed_frames), timed_late=sum(f["late"] is True for f in timed_frames),
                card_heights_dip=heights, card_moves=sum(t["pointer"] == "card" for t in ticks),
                page_moves=sum(t["pointer"] == "page" for t in ticks),
                draws=len(frames), observed_edges_dip=edges,
                late=sum(f["late"] is True for f in frames),
                unknown_lateness=sum(f["late"] is None for f in frames),
                page_frames=len(page), max_page_ms=max((s["delta_ms"] for s in page), default=None),
                issues=issues)


def check_captures(folder, ticks, shots):
    # Read the saved DIBs only after the last trip. A healthy controller and
    # uninterrupted animation callbacks cannot prove a single visible pixel.
    for shot in shots:
        if "file" not in shot:
            continue
        phase = {"open": "in", "rest": "in", "closed": "out"}.get(shot["phase"], shot["phase"])
        trip = [t for t in ticks if t["capture_trip"] and t["phase"] == phase]
        i = shot["tick"]
        closed = shot["phase"] == "closed"
        released = None
        if closed:
            released = next((t["state"]["card"] for t in reversed(ticks)
                             if t["capture_trip"] and t["phase"] == "in"), None)
        if not 0 <= i < len(trip) or not (released if closed else trip[i]["state"]["card"]):
            shot["error"] = "Missing captured card geometry"
            continue
        try:
            with (folder / shot["file"]).open("rb") as bitmap:
                shot["pixels"] = page_pixels(bitmap, shot["width"], shot["height"], trip, i,
                                             released=released)
        except (OSError, ValueError):
            shot["error"] = "Cannot read overlay capture"
            continue
        pixels = shot["pixels"]
        if (pixels["beside"] or 0) < .65 or (pixels["below"] or 0) < .65:
            shot["error"] = f'{shot["file"]} missing visible page outside card'
        elif closed:
            if (pixels["inside"] or 0) < .65:
                shot["error"] = f'{shot["file"]} missing page in former card area'
        elif shot["phase"] in ("open", "rest") and pixels["inside"] is None:
            shot["error"] = "Cannot verify resting card interior"
        elif (pixels["inside"] or 0) > .05:
            shot["error"] = f'{shot["file"]} page visible through card'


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
                    if len(ticks) >= 43 * 512:
                        raise RuntimeError("Too many frame samples")
                    ticks.append(json.loads(line.removeprefix("MEASURE tick ")))
                elif line.startswith("MEASURE shot ") and hwnd and len(shots) < 9:
                    _, _, phase, tick, at = line.split()
                    if phase not in ("in", "out", "open", "rest", "closed"):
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
        check_captures(args.out, ticks, shots)
        samples.sort(key=lambda s: s["at_ms"])
        summary = summarize(ticks, samples, shots, args.cycles + 1, effective)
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
