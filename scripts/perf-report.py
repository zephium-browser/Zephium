"""Measure only the shell we launch. Run through perf-report.sh."""
import ctypes as c
from datetime import datetime
import os
from pathlib import Path
import platform
import re
import runpy
from statistics import median
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from measure_support import retry_locked, temporary_profile

CHECK = runpy.run_path(str(Path(__file__).with_name("check-app.py")))

STEPS = ("main", "directory", "profile", "product", "launched", "frame", "workspace", "interactive")
MARKERS = {f"MEASURE {step}".encode(): step for step in STEPS}
# Both processes write to the same inherited pipe. Optional endpoints keep
# older binaries, a missing bundle and the source fallback measurable.
POLICY_SPANS = (
    ("Workspace to interactive", "workspace", "interactive"),
    ("Helper · unpack and persist", "seed_begin", "seed_persisted"),
    ("Helper · open and verify record", "seed_persisted", "seed_record"),
    ("Helper · parse and check cosmetics", "seed_record", "seed_structure"),
    ("Helper · build scriptlets", "seed_structure", "seed_program"),
    ("Helper · validate selectors and controls", "seed_structure", "seed_selectors"),
    ("Helper · decode matchers", "seed_structure", "seed_matchers"),
    ("Helper · total to verified rules", "seed_begin", "seed_compiled"),
    ("Restore sites and extensions", "policy_begin", "sites_restored"),
    ("Remaining helper wait", "sites_restored", "seed_joined"),
    ("Open blocker and prepare sites", "seed_joined", "blocker_started"),
    ("Apply sites", "blocker_started", "sites_applied"),
    ("Maintain catalog", "sites_applied", "rules_requested"),
    ("Browser · dispatch and verify record", "rules_requested", "browser_record"),
    ("Browser · parse and check cosmetics", "browser_record", "browser_structure"),
    ("Browser · build scriptlets", "browser_structure", "browser_program"),
    ("Browser · validate selectors and controls", "browser_structure", "browser_selectors"),
    ("Browser · decode matchers", "browser_structure", "browser_matchers"),
    ("Browser · total to verified rules", "rules_requested", "rules_received"),
    ("Settle both policies", "rules_received", "policy_ready"),
    ("Ready to protected frame", "policy_ready", "interactive"),
)
if os.name == "nt":
    MARKERS.update({f"MEASURE {step}".encode(): step
                    for _, start, end in POLICY_SPANS for step in (start, end)})
ROOT = CHECK["ROOT"]
BINARY = ROOT / "target/release" / ("zephium-shell.exe" if os.name == "nt" else "zephium-shell")


def usage(app):
    """Shell memory in MiB and cumulative user + kernel CPU time in ms."""
    if os.name == "nt":
        times = (c.c_uint64 * 4)()
        # Borrow the pointer-sized Popen handle. Popen owns its lifetime.
        handle = c.c_void_p(int(app._handle))
        if not c.windll.kernel32.GetProcessTimes(handle, *(c.byref(times, i * 8) for i in range(4))):
            raise c.WinError()
        return CHECK["memory"](app), (times[2] + times[3]) / 10000
    if sys.platform != "darwin":
        raise RuntimeError("Run on macOS or Windows")
    # rusage_info_v0 begins with a 16-byte UUID followed by ten u64 fields.
    lib = c.CDLL(None)
    info = (c.c_uint64 * 12)()
    scale = (c.c_uint32 * 2)()
    if lib.proc_pid_rusage(app.pid, 0, c.byref(info)) or lib.mach_timebase_info(c.byref(scale)):
        raise OSError("Process usage unavailable")
    return info[9] / 1048576, (info[2] + info[3]) * scale[0] / scale[1] / 1e6


def profile(parent):
    dirs = list(parent.glob("zephium-two-*"))
    if len(dirs) != 1 or dirs[0].is_symlink() or not dirs[0].is_dir():
        raise RuntimeError("Expected one private throwaway directory")
    return dirs[0]


def restore(parent):
    dest = profile(parent)
    seed = parent / "seed"
    if any(dest.iterdir()) or seed.is_symlink() or not (seed / "product").is_dir():
        raise RuntimeError("Invalid launch pair")
    for child in list(seed.iterdir()):
        retry_locked(lambda: child.rename(dest / child.name))


def measure(parent, mode, idle=False, binary=BINARY):
    # Keep stdout live for the request/reply protocol. Stderr goes directly
    # to the file, including anything written while the process is exiting.
    with tempfile.TemporaryFile(buffering=0) as log:
        try:
            return launch(parent, mode, idle, binary, log)
        except BaseException:
            log.seek(0)
            for line in log:
                if not line.startswith(b"MEASURE "):
                    print(line.decode("utf-8", "replace").rstrip(), file=sys.stderr)
            raise


def launch(parent, mode, idle, binary, log):
    env = dict(os.environ, TMPDIR=str(parent), TEMP=str(parent), TMP=str(parent),
               ZEPHIUM_MEASURE_URL="http://127.0.0.1/", ZEPHIUM_MEASURE_PAIR=mode)
    command = [binary, "--temporary", "--measure"]
    if idle:
        command.append("--measure-idle")
    timings = {}
    early = None
    samples = []
    restored = False
    ready = clean = False
    quitting = None
    started = time.monotonic()
    with subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=log) as app:
        watchdog = threading.Timer(180 + 120 * idle, app.kill)
        watchdog.start()
        try:
            for raw in iter(lambda: app.stdout.readline(512), b""):
                received = time.monotonic()
                if not raw.startswith(b"MEASURE "):
                    log.write(raw)
                    continue
                line = raw.rstrip()
                if line in MARKERS:
                    timings.setdefault(MARKERS[line], (received - started) * 1000)
                    if line == b"MEASURE interactive" and idle:
                        time.sleep(5)
                        early, _ = usage(app)
                elif line == b"MEASURE restore" and mode == "warm" and not restored:
                    restore(parent)
                    app.stdin.write(b"+")
                    app.stdin.flush()
                    restored = True
                elif re.fullmatch(rb"MEASURE draws [0-9]{1,20}", line) and idle:
                    samples.append((*usage(app), int(line.split()[2]), time.monotonic()))
                elif line == b"MEASURE ready":
                    ready = True
                    quitting = time.monotonic()
                    app.stdin.write(b"quit\n")
                    app.stdin.flush()
                elif line == b"MEASURE clean":
                    clean = True
                    break
                elif line == b"MEASURE failed":
                    raise RuntimeError("Measurement failed")
        finally:
            watchdog.cancel()
            if app.poll() is None:
                try:
                    app.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    app.kill()
            app.wait()
            if quitting is not None:
                print(f"Quit wait {(time.monotonic() - quitting) * 1000:.0f} ms", flush=True)
            watchdog.join()
            for raw in iter(lambda: app.stdout.read(4096), b""):
                log.write(raw)
    if app.returncode or not ready or not clean or "interactive" not in timings or restored != (mode == "warm"):
        raise RuntimeError(f"Incomplete {mode} launch (exit {app.returncode})")
    if mode in ("fresh", "warm"):
        missing = [step for step in STEPS if step not in timings]
        if missing:
            raise RuntimeError(f"Missing startup markers: {', '.join(missing)}")
    if mode == "fresh":
        source = profile(parent)
        retry_locked(lambda: source.rename(parent / "seed"))
    if not idle:
        return timings, None
    if early is None or len(samples) != 2:
        raise RuntimeError("Missing idle samples")
    (settled, cpu, frames, start), (_, end_cpu, end_frames, end) = samples
    if end_cpu < cpu or end_frames < frames:
        raise RuntimeError("Idle counters reset")
    return timings, (early, settled, end_cpu - cpu, end_frames - frames, end - start)


class Journey:
    """Poll during scenes and sample immediately at step and camera boundaries."""
    def __init__(self):
        self.lock = threading.Lock()
        self.scene = self.step = self.photo = ""
        self.peak = 0
        self.where = "unavailable"
        self.levels = {}
        self.complete = False
        self.invalid = False
        self.photos = 0
        self.readback = 0
        self.holdings = {}
        self.allocations = {}
        self.phase = ""

    def __call__(self, app, line=""):
        with self.lock:
            if self.complete:
                return
            end = re.fullmatch(r"MEASURE end ([a-z_]{1,32})((?: [0-9]{1,15}){6})", line)
            sample = re.fullmatch(r"MEASURE memory ([a-z_]{1,32}) ([0-9]{1,3})"
                                  r"( [0-9]{1,15}(?:(?: [0-9]{1,15}){4})?)", line)
            if sample:
                label = sample[1]
                if not self.scene or label in self.allocations or (label != self.scene and self.scene != "profiles"):
                    self.invalid = True
                    return
                if label != self.scene:
                    self.phase, self.step = label, ""
            elif begin := re.fullmatch(r"MEASURE scene ([a-z_]{1,32})", line):
                self.invalid |= bool(self.scene) or begin[1] in self.levels
                self.scene, self.step, self.phase = begin[1], "", ""
            elif view := re.fullmatch(r"MEASURE view ([a-zA-Z0-9_-]{1,80})", line):
                self.step = view[1]
            elif photo := re.fullmatch(r"MEASURE photo ([a-zA-Z0-9_-]{1,80})", line):
                self.invalid |= bool(self.photo)
                self.photo = photo[1]
                self.photos += 1
            elif raster := re.fullmatch(r"MEASURE readback ([0-9]{1,15})", line):
                self.invalid |= not self.photo
                self.readback = max(self.readback, int(raster[1]))
            elif re.fullmatch(r"(PASS|FAIL) [a-zA-Z0-9 -]{1,80}", line):
                self.step = line
            elif line and line != "MEASURE resumed" and not line.startswith("MEASURE end "):
                return
            try:
                value = usage(app)[0]
            except (OSError, ValueError, subprocess.SubprocessError):
                self.invalid = True
                return
            if sample:
                sizes = [int(n) / 1048576 for n in sample[3].split()]
                self.allocations[label] = (int(sample[2]), value, *sizes)
            if value > self.peak:
                self.peak = value
                self.where = " · ".join(filter(None, (self.scene or "between scenes",
                                                       self.phase, self.step, self.photo)))
            if self.scene:
                levels = self.levels.setdefault(self.scene, [0, None])
                levels[0] = max(levels[0], value)
            if line == "MEASURE resumed":
                self.invalid |= not self.photo
                self.photo = ""
            if line.startswith("MEASURE end "):
                if not end or end[1] != self.scene or self.photo:
                    self.invalid = True
                    return
                levels[1] = value
                self.holdings[self.scene] = [int(n) / 1048576 for n in end[2].split()]
                self.scene = self.phase = ""
            if line == "PASS journey complete":
                self.complete = not self.scene and not self.photo and "look" in self.levels

    def valid(self, camera):
        return (self.complete and not self.invalid and self.peak > 0
                and bool(self.photos) == camera and bool(self.readback) == camera)


def scene_report(shell, check):
    rows = ["", "## Scene memory (MiB)", "",
            "Two independent temporary profiles replay the local journey, including both themes. "
            "Only the second captures previews, reads back frames and writes pictures. "
            "The difference includes timing and allocator variation. "
            "Peaks include samples at step boundaries. Steps name the latest check message.",
            "", f"- Without camera **{shell.peak:.1f}** at {shell.where}",
            f"- With camera **{check.peak:.1f}** at {check.where} ({check.photos} captures, "
            f"largest RGBA readback {check.readback / 1048576:.1f} MiB)",
            "", "| Scene | Without peak | After | With peak | After |",
            "|---|---:|---:|---:|---:|"]
    for name in dict.fromkeys([*shell.levels, *check.levels]):
        cells = [f"{value:.1f}" if value is not None else "—"
                 for run in (shell, check) for value in run.levels.get(name, (None, None))]
        rows.append(f"| {name} | " + " | ".join(cells) + " |")
    if shell.allocations:
        mac = any(len(sample) == 7 for sample in shell.allocations.values())
        columns = ["Checkpoint", "Windows", "Shell", "SQLite"]
        if mac:
            columns.extend(["Live heap", "Reserved heap", "Graphics", "Media"])
        rows.extend(["", "### Without camera, all windows (MiB)", "",
                     "SQLite overlaps the heap. Reserved includes live allocations and can exceed "
                     "resident memory. Graphics and media are macOS footprint tags including "
                     "compressed memory. These columns cannot be added together.", "",
                     "| " + " | ".join(columns) + " |", "|---|" + "---:|" * (len(columns) - 1)])
        for label, (windows, *values) in shell.allocations.items():
            cells = [f"{value:.2f}" for value in values]
            cells.extend(["—"] * (len(columns) - len(cells) - 2))
            rows.append(f"| {label} | {windows} | " + " | ".join(cells) + " |")
    rows.extend(["", "### Without camera, first window after each scene (MiB)", "",
                 "The first two columns count distinct textures referenced by images and cached "
                 "glyphs respectively. Shared textures can overlap. The rest count decoded pixels. "
                 "These are selected allocations, not a breakdown of the entire footprint.", "",
                 "| Scene | Image atlas | Glyph atlas | Cards | Page snapshots | Answers | Map |",
                 "|---|---:|---:|---:|---:|---:|---:|"])
    for name, sizes in shell.holdings.items():
        rows.append(f"| {name} | " + " | ".join(f"{size:.2f}" for size in sizes) + " |")
    return "\n".join(rows) + "\n"


def failed(idle, peak, status):
    return bool(status) or not peak or idle[3] != 0


def markdown(launches, idle, peak, status):
    early, settled, cpu, frames, span = idle
    memory = "working set" if os.name == "nt" else "physical footprint"
    host = f"Windows {platform.version()}" if os.name == "nt" else f"macOS {platform.mac_ver()[0]}"
    # First report, 20261218-194027-893330. Its scene check failed.
    reference = {"fresh": (3113.4, 4082.2), "warm": (404.3, 454.5)}
    rows = ["# Zephium performance", "",
            "**Failed**" if failed(idle, peak, status) else "**Passed**", "",
            "Deltas are against 20261218-194027-893330 on macOS 27.2.1 arm64. "
            "Only idle draws have a hard limit. The reference scene check failed, "
            "so its peak is partial.", "",
            f"{host} · {platform.machine()} · "
            "release with assertions for the local check fixtures", "",
            "Windows working set and macOS physical footprint measure different things. "
            "Cross-host differences are descriptive only.", "",
            "| First interactive frame | p50 | p95 | Five launches (ms) |",
            "|---|---:|---:|---|"]
    for mode, runs in launches.items():
        if len(runs) != 5:
            raise ValueError("Five launches required")
        interactive = [run["interactive"] for run in runs]
        ordered = sorted(interactive)
        baseline, high = reference[mode]
        rows.append(f"| {mode.title()} | {ordered[2]:.1f} ms ({ordered[2]-baseline:+.1f}) | "
                    f"{ordered[4]:.1f} ms ({ordered[4]-high:+.1f}) | "
                    + ", ".join(f"{run:.1f}" for run in interactive) + " |")
    rows.extend(["", "| Step since launch | Fresh median (ms) | Warm median (ms) |",
                 "|---|---:|---:|"])
    for step in STEPS:
        fresh, warm = (median(run[step] for run in launches[mode]) for mode in ("fresh", "warm"))
        rows.append(f"| {step} | {fresh:.1f} | {warm:.1f} |")
    if os.name == "nt":
        rows.extend(["", "Protection work starts before the workspace frame. "
                     "Scriptlet builds, selector checks and matcher decoding overlap.", "",
                     "| Median duration per launch (ms) | Fresh | Warm |", "|---|---:|---:|"])
        for label, start, end in POLICY_SPANS:
            cells = []
            for mode in ("fresh", "warm"):
                spans = [run[end] - run[start] for run in launches[mode]
                         if start in run and end in run and run[start] <= run[end]]
                cells.append(f"{median(spans):.1f}" if len(spans) == 5 else f"— ({len(spans)}/5)")
            rows.append(f"| {label} | {cells[0]} | {cells[1]} |")
    peak_text = f"{peak:.1f} MiB ({peak-311.8:+.1f})" if peak else "unavailable"
    if status:
        peak_text += " (check failed)"
    rows.extend(["", "| Shell measurement | Result |", "|---|---:|",
                 f"| {memory.title()} at 5 s | {early:.1f} MiB ({early-173.3:+.1f}) |",
                 f"| {memory.title()} at 60 s | {settled:.1f} MiB ({settled-105.5:+.1f}) |",
                 f"| Peak {memory} during check scenes | {peak_text} |",
                 f"| Settled idle CPU time | {cpu:.2f} ms ({cpu-7.56:+.2f}) |",
                 f"| Settled idle GPUI draws (expected 0) | {frames} |", "",
                 "Each fresh launch creates a throwaway profile. Its warm partner reopens the "
                 "saved data. Timings include process startup and end at the frame callback "
                 "following the first draw with page policy ready. Percentiles use nearest rank.",
                 "", f"The last warm launch stayed idle for 60 s before the {span:.2f} s "
                 "counter interval. Scene memory was sampled every 100 ms in a separate check. "
                 "Memory and CPU cover the shell process only. Browser helpers are excluded.", ""])
    return "\n".join(rows)


def main():
    common = subprocess.check_output(["git", "rev-parse", "--git-common-dir"], encoding="utf-8").strip()
    base = Path(common).resolve().parent / ".claude/plans/zephium-2/build"
    base = Path(os.getenv("ZEPHIUM_PERF_ROOT", base)).resolve()
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    # Always use the local recording, independent of the developer's services.
    for key in ("ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_SEARCH_ORIGIN", "GPUI_A11Y_ACTIVE",
                "ZEPHIUM_CHECK_ONLY", "ZEPHIUM_CHECK_SEARCHES", "ZEPHIUM_CHECK_SAVE_SEARCHES"):
        os.environ.pop(key, None)
    if sys.argv[1:] == ["--smoke"]:
        with temporary_profile() as parent:
            timings, _ = measure(parent, "smoke", binary=ROOT / "target/debug" / BINARY.name)
            print(f"Interactive in {timings['interactive']:.1f} ms, clean quit")
        return 0
    if sys.argv[1:]:
        sys.exit("usage: perf-report.py [--smoke]")
    launches = {"fresh": [], "warm": []}
    for i in range(5):
        with temporary_profile() as parent:
            for mode in launches:
                print(f"{mode.title()} launch {i + 1}/5", flush=True)
                timings, idle = measure(Path(parent), mode, i == 4 and mode == "warm")
                launches[mode].append(timings)
    shell, check = Journey(), Journey()
    out = base / "checks" / stamp
    out.mkdir(mode=0o700, parents=True)
    without = out / "without-camera"
    without.mkdir(mode=0o700)
    status = CHECK["run"](BINARY, without, shell, camera=False)
    status |= CHECK["run"](BINARY, out, check)
    if not shell.valid(False) or not check.valid(True) or shell.levels.keys() != check.levels.keys():
        print("Incomplete scene measurements", file=sys.stderr)
        status = 1
    peak = check.peak
    report = base / "perf" / f"{stamp}.md"
    report.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    report.write_text(markdown(launches, idle, peak, status) + scene_report(shell, check), encoding="utf-8")
    print(report)
    if idle[3]:
        print(f"Idle GPUI draws: {idle[3]} (limit 0)", file=sys.stderr)
    return int(failed(idle, peak, status))


if __name__ == "__main__":
    raise SystemExit(main())
