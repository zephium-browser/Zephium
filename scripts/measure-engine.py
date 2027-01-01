#!/usr/bin/env python3
"""One background window in a disposable profile. Allow a minute after compilation."""
from collections import Counter
import ctypes
import http.server
import json
import os
from pathlib import Path
import plistlib
import queue
import runpy
import statistics
import subprocess
import sys
import threading
import time

from measure_support import body, temporary_profile
import start_app

HERE = Path(__file__).resolve().parent
PERF = runpy.run_path(str(HERE / "perf-report.py"))
WINDOWS = sys.platform == "win32"
PAGE = """<!doctype html><meta charset=utf-8><title>Measurement page</title>
<style>body{font:17px sans-serif;max-width:70ch;margin:3em auto}
#target{position:fixed;inset:43% 43%;background:#ddd}</style>
<div id=target></div>
<script>
const report = name => fetch('./' + name, {cache:'no-store'}).catch(()=>{});
addEventListener('resize', () => report('resize'));
addEventListener('click', e => report(e.isTrusted && e.target.id === 'target' ? 'hit' : 'miss'));
</script>""" + body


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        action = self.path.rsplit("/", 1)[-1]
        if self.path not in ("/pair/0", "/pair/1", "/pair/hit", "/pair/miss", "/pair/resize"):
            self.send_error(404)
            return
        with self.server.lock:
            self.server.count[action] += 1
        data = PAGE.encode() if action in ("0", "1") else b""
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


def gpu(stop, samples):
    """System activity includes the desktop compositor. Keep the desktop still."""
    try:
        if WINDOWS:
            cmd = ("1..3 | ForEach-Object { "
                   "$r=Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine | "
                   "Group-Object { $_.Name -replace '^pid_[0-9]+_', '' } | ForEach-Object { "
                   "($_.Group | Measure-Object UtilizationPercentage -Sum).Sum }; "
                   "if ($r) { ($r | Measure-Object -Maximum).Maximum }; Start-Sleep -Milliseconds 800 }")
            out = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", cmd],
                                          timeout=8, creationflags=subprocess.CREATE_NO_WINDOW,
                                          stderr=subprocess.DEVNULL, text=True)
            samples.extend(float(v) for v in out.split())
        else:
            while not stop.is_set():
                raw = subprocess.check_output(["/usr/sbin/ioreg", "-r", "-d", "1", "-c", "IOAccelerator", "-a"],
                                              timeout=2, stderr=subprocess.DEVNULL)
                values = [entry.get("PerformanceStatistics", {}).get("Device Utilization %")
                          for entry in plistlib.loads(raw)]
                known = [v for v in values if isinstance(v, (int, float))]
                if known:
                    samples.append(max(known))
                stop.wait(0.4)
    except (OSError, ValueError, subprocess.SubprocessError, plistlib.InvalidFileException):
        return


def run(folder, server):
    env = dict(os.environ, TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder),
               ZEPHIUM_MEASURE_URL=f"http://127.0.0.1:{server.server_port}/")
    for key in ("ZEPHIUM_MEASURE_PAIR", "ZEPHIUM_NO_MATERIAL", "ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_SEARCH_ORIGIN"):
        env.pop(key, None)
    events = queue.Queue(64)
    deadline = time.monotonic() + 85
    command = start_app.command(PERF["BINARY"], "--temporary", "--measure", "--measure-background")
    app = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, text=True, errors="replace")
    tree = None

    def listen():
        for line in app.stdout:
            if line.startswith("MEASURE "):
                events.put(line[8:].strip())
        events.put("exit")

    def step(name, expected=None):
        if name:
            print(name, file=app.stdin, flush=True)
        end = min(deadline, time.monotonic() + 22)
        while True:
            try:
                line = events.get(timeout=max(0, end - time.monotonic()))
            except queue.Empty:
                raise RuntimeError(f"No response during {name or 'startup'}") from None
            if line in ("exit", "failed", "unknown") or line.startswith("slow"):
                raise RuntimeError(f"Check failed during {name or 'startup'}")
            if line.split(" ", 1)[0] == (expected or name):
                return line

    def memory(name):
        shell = PERF["usage"](app)[0]
        if tree:
            groups, _ = tree.sample()
            web = groups["web view"]
            note = f'{web["processes"]} web helpers, {web["working_set"]/1048576:.1f} MiB summed working set'
        else:
            pids = set(json.loads(step("renderers").split(" ", 1)[1]))
            total = 0
            read = 0
            for pid in pids:
                info = (ctypes.c_uint64 * 12)()
                if not ctypes.CDLL(None).proc_pid_rusage(pid, 0, ctypes.byref(info)):
                    total += info[9]
                    read += 1
            note = f"{read}/{len(pids)} web renderers, {total/1048576:.1f} MiB footprint" if read else "no renderer sample"
        print(f"{name}   shell {shell:.1f} MiB   {note}", flush=True)

    def counts():
        with server.lock:
            return server.count.copy()

    try:
        threading.Thread(target=listen, daemon=True).start()
        if WINDOWS:
            tree = runpy.run_path(str(HERE / "measure-memory.py"))["Tree"](app)
        step("", "ready")
        step("empty")
        print("Draw times in µs (median, p95, max). GPU is system-wide, including the compositor.")
        print("Shell memory is working set on Windows and footprint on macOS.")
        for mode in ("opaque", "sidebar", "canvas"):
            if not step(mode).endswith("available=true") and mode != "opaque":
                print(f"{mode}   system material unavailable")
                continue
            for moving in (False, True):
                samples, stop = [], threading.Event()
                sampler = threading.Thread(target=gpu, args=(stop, samples), daemon=True)
                sampler.start()
                _, cpu = PERF["usage"](app)
                try:
                    if moving:
                        stats = step("side-drag")
                    else:
                        before = int(step("draws").split()[1])
                        time.sleep(3)
                        draws = int(step("draws").split()[1]) - before
                        stats = f"idle draws {draws}"
                    mib, after = PERF["usage"](app)
                finally:
                    stop.set()
                    sampler.join(9)
                activity = f"{statistics.mean(samples):.1f}% ({len(samples)} samples)" if samples else "unavailable"
                print(f"{mode}   {mib:.1f} MiB   CPU {after-cpu:.1f} ms   GPU {activity}   {stats}", flush=True)
        step("normal")
        memory("Empty")
        pair = step("pair")
        memory(f'{pair.split()[1]} live')
        step("scale")
        start = time.monotonic()
        result = step("input")
        while not (counts()["hit"] or counts()["miss"]) and time.monotonic() - start < 3:
            time.sleep(0.01)
        print(f'{result}   trusted hits {counts()["hit"]}   misses {counts()["miss"]}   '
              f'round trip {(time.monotonic()-start)*1000:.0f} ms')
        step("single")
        for action in ("side-drag", "panel", "split-drag"):
            if action == "split-drag":
                step("split")
            before = counts()
            stats = step(action)
            delta = counts() - before
            print(f'{stats}   document resizes {delta["resize"]}   reloads {delta["0"] + delta["1"]}', flush=True)
        step("close", "closed")
        memory("Closed")
        print("quit", file=app.stdin, flush=True)
        if app.wait(timeout=10) or counts()["hit"] != 1 or pair != "pair 2":
            raise RuntimeError("The live pair, scaled click or shutdown did not complete")
    finally:
        if app.poll() is None:
            app.stdin.close()
            try:
                app.wait(timeout=6)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()
        if tree:
            tree.close()
        app.stdout.close()


def main():
    if sys.platform not in ("darwin", "win32"):
        sys.exit("Run on macOS or Windows.")
    subprocess.run([sys.executable, HERE / "release/build_shell.py", "cargo", "build", "--release", "--locked", "-j", "3", "-p", "zephium-shell",
                    "--bin", "zephium-shell", "--features", "measure"], cwd=HERE.parent, check=True)
    with temporary_profile() as folder, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        server.lock, server.count = threading.Lock(), Counter()
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            run(folder, server)
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    main()
