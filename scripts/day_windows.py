"""Counters for the suspended checkout process and its private job."""
from collections import Counter
from contextlib import contextmanager, ExitStack
import ctypes as c
from ctypes import wintypes as w
import math
from pathlib import Path
import re
import runpy
import subprocess
import time

import pages_windows as win
from check_pages import require, Failure
from quit_windows import window_rows

memory = runpy.run_path(str(Path(__file__).with_name("measure-memory.py")))
terminate = win.bind(win.kernel.TerminateJobObject, w.BOOL, w.HANDLE, w.UINT)
handles = win.bind(win.kernel.GetProcessHandleCount, w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
objects = win.bind(win.user.GetGuiResources, w.DWORD, w.HANDLE, w.DWORD)
system_info = win.bind(c.WinDLL("ntdll").NtQuerySystemInformation, w.LONG, w.ULONG,
                       c.c_void_p, w.ULONG, c.POINTER(w.ULONG))
BINARY = "zephium-shell.exe"
STRIP = ("WEBVIEW2_",)
KINDS = ("shell", "browser", "renderer", "gpu", "utility", "crashpad")
NOTES = (
    "Windows job members. Working sets can share pages. Memory is in bytes.",
    "Windows can retry suspension after 30 s. The tray uses the check launcher.",
    "no-cut omits the native page mask for the field. The window drawing and input stay intact.",
    "opaque removes the system backdrop. Comparisons check its state before and after motion.",
    "CPU is percent of one core. GPU sums engine percentages and can exceed 100.",
    "GPU totals cover reporting processes only. Missing counters are not measured.",
    "Thread context switches per second approximate wakeups. Short-lived threads "
    "and processes between samples can be missed.",
    "Background costs outside the job, including the desktop compositor, are not measured.",
)


def options(parser):
    parser.add_argument("--no-cut", action="store_true", help="also omit the native field mask")
    parser.add_argument("--no-acrylic", action="store_true", help="also use an opaque window")


def variants(args):
    return ["normal"] + (["no-cut"] if args.no_cut else []) + (["opaque"] if args.no_acrylic else [])


def gui_count(handle, kind):
    c.set_last_error(0)
    count = objects(handle, kind)
    return count if count or not c.get_last_error() else None


def gauges(handle):
    info = memory["CountersEx"]()
    info.size = c.sizeof(info)
    count = w.DWORD()
    require(memory["memory_info"](handle, c.byref(info), info.size), "process memory")
    require(handles(handle, c.byref(count)), "process handles")
    return dict(count=1, private_bytes=info.commit, working_set=info.working,
                handles=count.value, gdi=gui_count(handle, 0), user=gui_count(handle, 1))


def cpu(handle):
    stamps = [c.c_uint64() for _ in range(4)]
    require(memory["times"](handle, *map(c.byref, stamps)), "process times")
    return (stamps[2].value + stamps[3].value) / 10_000_000


class Thread(c.Structure):
    _fields_ = [("kernel", c.c_int64), ("user", c.c_int64), ("born", c.c_int64),
                ("wait", w.DWORD), ("start", c.c_void_p), ("pid", c.c_size_t),
                ("tid", c.c_size_t), ("priority", w.LONG), ("base", w.LONG),
                ("switches", w.DWORD), ("state", w.DWORD), ("reason", w.DWORD)]


class Process(c.Structure):
    # SYSTEM_PROCESS_INFORMATION, followed by NumberOfThreads records.
    _fields_ = [("next", w.DWORD), ("threads", w.DWORD), ("reserved", c.c_byte * 24),
                ("born", c.c_int64), ("times", c.c_int64 * 2),
                ("name", memory["UnicodeString"]), ("base", w.LONG),
                ("pid", c.c_size_t), ("rest", c.c_byte * 168)]


class Switches:
    def __init__(self):
        require(c.sizeof(Process) == 256 and c.sizeof(Thread) == 80, "64-bit process required")
        self.buf = c.create_string_buffer(1 << 20)
        self.last = {}
        self.total = Counter()

    def sample(self, members):
        # Read thread data only for a matching job PID and creation time.
        used = w.ULONG()
        while True:
            status = system_info(5, self.buf, len(self.buf), c.byref(used))
            if status & 0xffffffff != 0xc0000004:
                break
            size = max(used.value, 2 * len(self.buf))
            require(size <= 64 << 20, "thread snapshot limit")
            self.buf = c.create_string_buffer(size)
        require(status == 0 and used.value <= len(self.buf), "thread snapshot")
        pos = 0
        current = {}
        while True:
            require(pos + 256 <= used.value, "short process record")
            row = Process.from_buffer(self.buf, pos)
            end = pos + row.next if row.next else used.value
            require(pos + 256 + 80 * row.threads <= end <= used.value, "short thread record")
            key = row.pid, row.born
            if key in members:
                self.total[key] += 0
                for i in range(row.threads):
                    thread = Thread.from_buffer(self.buf, pos + 256 + i * 80)
                    identity = key, thread.tid, thread.born
                    old = self.last.get(identity, thread.switches)
                    self.total[key] += (thread.switches - old) & 0xffffffff
                    current[identity] = thread.switches
            if not row.next:
                break
            pos = end
        self.last = current


class Reading(c.Structure):
    _fields_ = [("status", w.DWORD), ("percent", c.c_double)]


class Engines:
    def __init__(self, stack):
        self.query = w.HANDLE()
        self.counters = {}
        self.integral = Counter()
        self.covered = Counter()
        self.path = None
        self.previous = None
        try:
            api = self.api = memory["pdh_api"]()
            if api.PdhOpenQueryW(None, 0, c.byref(self.query)):
                return
            stack.callback(api.PdhCloseQuery, self.query)
            self.read = win.bind(api.PdhGetFormattedCounterValue, w.DWORD, w.HANDLE,
                                 w.DWORD, c.POINTER(w.DWORD), c.POINTER(Reading))
            # Translate the wildcard, then collect only exact instances in our job.
            probe, size = w.HANDLE(), w.DWORD()
            path = r"\GPU Engine(*)\Utilization Percentage"
            if api.PdhAddEnglishCounterW(self.query, path, 0, c.byref(probe)):
                return
            try:
                status = api.PdhGetCounterInfoW(probe, False, c.byref(size), None)
                if (status != memory["PDH_MORE_DATA"]
                        or not c.sizeof(memory["CounterInfo"]) <= size.value <= 65536):
                    return
                buf = c.create_string_buffer(size.value)
                if not api.PdhGetCounterInfoW(probe, False, c.byref(size), buf):
                    self.path = memory["CounterInfo"].from_buffer(buf).path
            finally:
                if api.PdhRemoveCounter(probe):
                    self.path = None
        except (OSError, AttributeError):
            self.path = None

    def instances(self, members):
        pids = {key[0]: key for key in members}
        expand = self.api.PdhExpandWildCardPathW
        for _ in range(3):
            size = w.DWORD()
            if expand(None, self.path, None, c.byref(size), 0) != memory["PDH_MORE_DATA"]:
                return None
            if not 0 < size.value <= 2**20:
                return None
            buf = c.create_unicode_buffer(size.value)
            status = expand(None, self.path, buf, c.byref(size), 0)
            if status == memory["PDH_MORE_DATA"]:
                continue
            if status:
                return None
            found = {}
            for path in buf[:].split("\0"):
                match = re.search(r"\((pid_(\d{1,10})_[^()\\]+)\)\\", path, re.I)
                if match and (key := pids.get(int(match[2]))):
                    found[match[1]] = key
            return found
        return None

    def sample(self, members):
        if not self.path:
            return
        found = self.instances(members)
        if found is None:
            self.previous = None
            return
        valid = set(found.values())
        for name, (key, counter) in list(self.counters.items()):
            if found.get(name) != key:
                self.api.PdhRemoveCounter(counter)
                del self.counters[name]
        for name, key in found.items():
            if name not in self.counters:
                valid.discard(key)
                counter = w.HANDLE()
                path = rf"\GPU Engine({name})\Utilization Percentage"
                if not self.api.PdhAddEnglishCounterW(self.query, path, 0, c.byref(counter)):
                    self.counters[name] = key, counter
        if not self.counters or self.api.PdhCollectQueryData(self.query):
            self.previous = None
            return
        now = time.monotonic()
        prior, self.previous = self.previous, now
        if prior is None:
            return
        totals = Counter()
        for key, counter in self.counters.values():
            value = Reading()
            if (self.read(counter, 0x200 | 0x8000, None, c.byref(value))
                    or value.status not in (0, 1) or not math.isfinite(value.percent)
                    or value.percent < 0):
                valid.discard(key)
            else:
                totals[key] += value.percent
        for key in valid:
            self.integral[key] += totals[key] * (now - prior)
            self.covered[key] += now - prior


class Interval:
    def __init__(self, job, stack):
        self.job = job
        self.start_cpu = {}
        self.processes = {}
        self.switches = Switches()
        self.gpu = Engines(stack)
        self.gpu.sample(job.members())
        self.start = time.monotonic()
        self.tick(initial=True)

    def tick(self, initial=False):
        members = self.job.members()
        for key, handle in members.items():
            if key not in self.processes:
                self.start_cpu[key] = cpu(handle) if initial else 0
                self.processes[key] = handle
        self.switches.sample(members)
        if not initial:
            self.gpu.sample(members)

    def finish(self):
        self.tick()
        elapsed = time.monotonic() - self.start
        require(self.gpu.covered, "no GPU Engine counters for this job")
        require(any(key[0] == self.job.app.pid for key in self.switches.total),
                "missing shell thread counters")
        rows = {}
        for key, handle in self.processes.items():
            covered = self.gpu.covered[key]
            switches = self.switches.total.get(key)
            rows[key] = dict(cpu_pct=100 * (cpu(handle) - self.start_cpu[key]) / elapsed,
                             gpu_pct=self.gpu.integral[key] / covered if covered else None,
                             gpu_sample_s=covered or None,
                             switches_s=switches / elapsed if switches is not None else None)
        return elapsed, self.job.group(rows)


class Job:
    def __init__(self, app, tree, stack):
        self.app, self.tree = app, tree
        self.roles = {}
        self.tracking = False
        self.windowless = False
        self.other = None
        self.lost = False
        self.callback = win.notify(self.event)
        token = win.hook(3, 3, None, self.callback, 0, 0, 0)
        require(token, "foreground hook")
        stack.callback(win.unhook, token)

    def event(self, hook, event, hwnd, obj, child, thread, stamp):
        try:
            self.observe(hwnd)
        except Exception:
            self.lost = True

    def observe(self, hwnd):
        if not (self.tracking or self.windowless):
            return
        pid = w.DWORD()
        if hwnd and win.owner(hwnd, c.byref(pid)) and self.tree.identity(pid.value):
            return
        if self.tracking:
            self.lost = True
        elif hwnd:
            # Closing returns focus once. A second change means someone is working.
            if self.other is None:
                self.other = hwnd, pid.value
            self.lost |= self.other != (hwnd, pid.value)

    def check(self):
        msg = w.MSG()
        for _ in range(1024):
            if not win.peek(c.byref(msg), None, 0, 0, 1):
                break
            win.dispatch(c.byref(msg))
        self.observe(win.foreground())
        require(not self.lost, "foreground taken")

    def front(self, active):
        self.check()
        self.tracking = active
        self.windowless = not active
        self.other = None
        self.check()

    def window(self, visible):
        rows = [h for h, _, name, shown in window_rows(self.app.pid)
                if shown and name == "GpuiFast::Window"]
        require(len(rows) == int(visible), "unexpected workspace windows")
        return rows[0] if visible else None

    def backdrop(self, variant):
        value = w.DWORD()
        status = win.attribute(self.window(True), 38, c.byref(value), c.sizeof(value))
        require(status == 0 and value.value == (0 if variant == "opaque" else 3),
                "Acrylic state not confirmed")

    def verify_motion(self, result, variant, variants):
        if len(variants) > 1:
            self.backdrop(variant)
        if "no-cut" in variants:
            require(result.get("field_intersections", 0) > 0, "field mask not exercised")

    def members(self):
        self.tree.refresh()
        result = {}
        for pid, (handle, birth) in self.tree.pinned.items():
            if win.wait(handle, 0) == 0:
                continue
            key = pid, birth
            if key not in self.roles:
                try:
                    role = "shell" if pid == self.app.pid else memory["kind"](handle)
                except (RuntimeError, OSError):
                    if win.wait(handle, 0) == 0:
                        continue
                    raise
                self.roles[key] = role if role in KINDS else "utility"
            result[key] = handle
        require(any(pid == self.app.pid for pid, _ in result), "shell exited")
        return result

    def group(self, rows):
        groups = {}
        for kind in (*KINDS, "tree"):
            subset = [v for k, v in rows.items() if kind == "tree" or self.roles[k] == kind]
            totals = {}
            for metric in next(iter(rows.values())):
                values = [v[metric] for v in subset if v[metric] is not None]
                if metric == "gpu_sample_s":
                    totals["gpu_processes"] = len(values)
                elif metric == "gpu_pct":
                    totals[metric] = sum(values) if values else None
                else:
                    totals[metric] = sum(values) if len(values) == len(subset) else None
            groups[kind] = totals
        return groups, [(key, self.roles[key], row) for key, row in rows.items()]

    def snapshot(self, renderers=()):
        rows = {}
        for key, handle in self.members().items():
            try:
                rows[key] = gauges(handle)
            except Failure:
                if win.wait(handle, 0) != 0:
                    raise
        return self.group(rows)

    def commit(self):
        return self.snapshot()[0]["tree"]["private_bytes"]

    def interval(self, stack):
        return Interval(self, stack)

    def survivors(self):
        until = time.monotonic() + 10
        while time.monotonic() < until:
            self.tree.refresh()
            time.sleep(0.25)
        return len(self.tree.members())


@contextmanager
def launch(command, env):
    with ExitStack() as stack:
        tree = win.Tree(stack)
        app = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, creationflags=4)
        try:
            require(win.assign(tree.job, int(app._handle)), "assign private job")
            require(tree.identity(app.pid), "shell identity")
            job = Job(app, tree, stack)
            require(win.resume(int(app._handle)) == 0, "resume shell")
            yield job
        finally:
            # Only this unnamed job, after the survivor count.
            terminate(tree.job, 1)
            if app.poll() is None:
                app.kill()
            app.wait(timeout=5)
            app.stdin.close()
