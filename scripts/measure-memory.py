"""Measure the Windows shell and its web view tree in a throwaway profile."""
import argparse
from collections import defaultdict, deque
from contextlib import closing
import ctypes as c
import http.server
import json
import os
from pathlib import Path
import queue
import re
from statistics import median
import subprocess
import sys
import threading
import time
import warnings

if sys.platform != "win32":
    sys.exit("This measurement is for Windows.")

sys.path.insert(0, str(Path(__file__).resolve().parent))
from measure_support import H, temporary_profile
import start_app

DWORD, HANDLE, SIZE = c.c_uint32, c.c_void_p, c.c_size_t
kernel = c.WinDLL("kernel32", use_last_error=True)


class Entry(c.Structure):
    _fields_ = [("size", DWORD), ("usage", DWORD), ("pid", DWORD), ("heap", SIZE),
                ("module", DWORD), ("threads", DWORD), ("parent", DWORD),
                ("priority", c.c_long), ("flags", DWORD), ("unused", c.c_wchar * 260)]


class CountersEx(c.Structure):
    _fields_ = [("size", DWORD), ("faults", DWORD), ("peak", SIZE), ("working", SIZE),
                ("quotas_and_pagefile", SIZE * 6), ("commit", SIZE)]


class CountersEx2(CountersEx):
    _fields_ = [("private_working", SIZE), ("shared_commit", c.c_uint64)]


class UnicodeString(c.Structure):
    _fields_ = [("length", c.c_ushort), ("capacity", c.c_ushort), ("data", HANDLE)]


def api(name, result, *args):
    fn = getattr(kernel, name)
    fn.argtypes, fn.restype = args, result
    return fn


snapshot = api("CreateToolhelp32Snapshot", HANDLE, DWORD, DWORD)
first = api("Process32FirstW", c.c_int, HANDLE, c.POINTER(Entry))
next_entry = api("Process32NextW", c.c_int, HANDLE, c.POINTER(Entry))
open_process = api("OpenProcess", HANDLE, DWORD, c.c_int, DWORD)
close_handle = api("CloseHandle", c.c_int, HANDLE)
system_time = api("GetSystemTimeAsFileTime", None, c.POINTER(c.c_uint64))
times = api("GetProcessTimes", c.c_int, HANDLE, *([c.POINTER(c.c_uint64)] * 4))
memory_info = api("K32GetProcessMemoryInfo", c.c_int, HANDLE, HANDLE, DWORD)
query = c.WinDLL("ntdll").NtQueryInformationProcess
query.argtypes = (HANDLE, DWORD, HANDLE, DWORD, c.POINTER(DWORD))
query.restype = c.c_long


GPU_COUNTERS = {"gpu_shared": "Shared Usage", "gpu_dedicated": "Dedicated Usage",
                "gpu_total_committed": "Total Committed"}
PDH_MORE_DATA = 0x800007D2
PDH_FMT_LARGE_NOSCALE = 0x400 | 0x1000


class CounterInfo(c.Structure):
    # Prefix of PDH_COUNTER_INFO_W, followed by the path elements and strings.
    _fields_ = [("header", DWORD * 6), ("user", SIZE), ("query_user", SIZE),
                ("path", c.c_wchar_p)]


class CounterValue(c.Structure):
    _fields_ = [("status", DWORD), ("value", c.c_int64)]


def pdh_api():
    pdh = c.WinDLL("pdh")
    path, length, out = c.c_wchar_p, c.POINTER(DWORD), c.POINTER(HANDLE)
    for name, args in {
        "PdhOpenQueryW": (path, SIZE, out),
        "PdhCloseQuery": (HANDLE,),
        "PdhAddEnglishCounterW": (HANDLE, path, SIZE, out),
        "PdhRemoveCounter": (HANDLE,),
        "PdhGetCounterInfoW": (HANDLE, c.c_int, length, HANDLE),
        "PdhExpandWildCardPathW": (path, path, path, length, DWORD),
        "PdhCollectQueryData": (HANDLE,),
        "PdhGetFormattedCounterValue": (HANDLE, DWORD, length, c.POINTER(CounterValue)),
    }.items():
        fn = getattr(pdh, name)
        fn.argtypes, fn.restype = args, DWORD
    return pdh


def gpu_instances(pdh, handle, roles):
    # Localize the wildcard before expanding it. Remove it before collection
    # so PDH samples only exact instances belonging to this process tree.
    probe, size = HANDLE(), DWORD()
    if pdh.PdhAddEnglishCounterW(handle, r"\GPU Process Memory(*)\Shared Usage", 0,
                                 c.byref(probe)):
        return None
    if pdh.PdhGetCounterInfoW(probe, False, c.byref(size), None) != PDH_MORE_DATA:
        return None
    if not c.sizeof(CounterInfo) <= size.value <= 65536:
        return None
    info = c.create_string_buffer(size.value)
    if pdh.PdhGetCounterInfoW(probe, False, c.byref(size), info) or pdh.PdhRemoveCounter(probe):
        return None
    path = CounterInfo.from_buffer(info).path
    if not path:
        return None
    for _ in range(3):  # The instance list can change between calls.
        size = DWORD()
        if pdh.PdhExpandWildCardPathW(None, path, None, c.byref(size), 0) != PDH_MORE_DATA:
            return None
        if not 0 < size.value <= 2**20:
            return None
        paths = c.create_unicode_buffer(size.value)
        status = pdh.PdhExpandWildCardPathW(None, path, paths, c.byref(size), 0)
        if status == PDH_MORE_DATA:
            continue
        if status:
            return None
        instances = {}
        for item in paths[:].split("\0"):
            match = re.search(r"\((pid_([0-9]{1,10})_[^()\\]+)\)\\", item, re.I)
            if match and (pid := int(match[2])) in roles:
                instances[match[1]] = pid
        return instances
    return None


def graphics_memory(groups, roles):
    # Absolute byte gauges need one collection. Sum every adapter for a PID.
    for group in groups.values():
        group.update(dict.fromkeys(GPU_COUNTERS))
    handle = HANDLE()
    try:
        pdh = pdh_api()
        if pdh.PdhOpenQueryW(None, 0, c.byref(handle)):
            return
    except (OSError, AttributeError):
        return
    try:
        instances = gpu_instances(pdh, handle, roles)
        if not instances:
            return
        counters = []
        for instance, pid in instances.items():
            role = roles[pid]
            targets = (role,) if role == "shell" else (role, "web view")
            for key, name in GPU_COUNTERS.items():
                counter = HANDLE()
                path = rf"\GPU Process Memory({instance})\{name}"
                if pdh.PdhAddEnglishCounterW(handle, path, 0, c.byref(counter)):
                    counter = None
                counters.append((targets, key, counter))
        if pdh.PdhCollectQueryData(handle):
            return
        totals = defaultdict(int)
        invalid = set()
        for targets, key, counter in counters:
            reading = CounterValue()
            valid = (counter and not pdh.PdhGetFormattedCounterValue(
                counter, PDH_FMT_LARGE_NOSCALE, None, c.byref(reading))
                and reading.status in (0, 1) and reading.value >= 0)
            for target in targets:
                if valid:
                    totals[target, key] += reading.value
                else:
                    invalid.add((target, key))
        for (target, key), value in totals.items():
            if (target, key) not in invalid:
                groups[target][key] = value
    finally:
        pdh.PdhCloseQuery(handle)


def children():
    handle = snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if handle == HANDLE(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        result = defaultdict(list)
        entry = Entry(c.sizeof(Entry))
        more = first(handle, c.byref(entry))
        while more:
            result[entry.parent].append(entry.pid)
            more = next_entry(handle, c.byref(entry))
        if c.get_last_error() != 18:  # ERROR_NO_MORE_FILES
            raise c.WinError(c.get_last_error())
        return result
    finally:
        close_handle(handle)


def lifetime(handle):
    created, exited, cpu, user = (c.c_uint64() for _ in range(4))
    if not times(handle, c.byref(created), c.byref(exited), c.byref(cpu), c.byref(user)):
        raise c.WinError(c.get_last_error())
    return created.value, exited.value


def counters(handle):
    info = CountersEx2(c.sizeof(CountersEx2))
    success = memory_info(handle, c.byref(info), info.size)
    if not success or info.size < c.sizeof(CountersEx2):
        reason = f"Windows error {c.get_last_error()}" if not success else "short result"
        info = CountersEx(c.sizeof(CountersEx))
        if not memory_info(handle, c.byref(info), info.size):
            raise c.WinError(c.get_last_error())
        warnings.warn(f"EX2 refused ({reason}). Private working set unavailable.")
    return getattr(info, "private_working", None), info.commit, info.working


def kind(handle):
    # ProcessCommandLineInformation returns a counted string inside our buffer.
    buf = c.create_string_buffer(65536 + c.sizeof(UnicodeString))
    used = DWORD()
    status = query(handle, 60, buf, len(buf), c.byref(used))
    if status < 0:
        raise RuntimeError(f"Cannot classify web view process (NTSTATUS {status:#x})")
    value = UnicodeString.from_buffer(buf)
    base = c.addressof(buf)
    if (not value.data or value.length % 2 or value.data < base
            or value.data + value.length > base + min(used.value, len(buf))):
        raise RuntimeError("Invalid process information")
    switches = dict(re.findall(r'(?:^|\s)"?--(type|utility-sub-type)="?([^"\s]+)',
                               c.wstring_at(value.data, value.length // 2)))
    role = switches.get("type")
    if not role:
        return "browser"
    if role == "utility":
        service = switches.get("utility-sub-type", "").split(".")[0]
        if service in ("network", "storage", "audio"):
            return service
    return {"gpu-process": "gpu", "renderer": "renderer", "crashpad-handler": "crashpad",
            "crashpad": "crashpad"}.get(role, "other utility")


def empty():
    return dict(processes=0, private_working_set=0, private_bytes=0, working_set=0,
                **dict.fromkeys(GPU_COUNTERS, 0))


def add(group, private, commit, working):
    group["processes"] += 1
    if private is None or group["private_working_set"] is None:
        group["private_working_set"] = None
    else:
        group["private_working_set"] += private
    group["private_bytes"] += commit
    group["working_set"] += working


class Tree:
    def __init__(self, app):
        self.root = app.pid
        self.handles = {app.pid: int(app._handle)}  # borrowed from Popen
        self.roles = {}

    def close(self):
        for pid, handle in self.handles.items():
            if pid != self.root:
                close_handle(handle)

    def refresh(self):
        # Keep handles across snapshots so surviving children remain attributable
        # after their parent exits. Never follow a reused PID past its old lifetime.
        cutoff = c.c_uint64()
        system_time(c.byref(cutoff))
        links = children()
        pending = deque(self.handles)
        dead = []
        while pending:
            pid = pending.popleft()
            born, end = lifetime(self.handles[pid])
            if end and pid != self.root:
                dead.append(pid)
            for child in links.get(pid, ()):
                if child in self.handles:
                    continue
                handle = open_process(0x1000, False, child)  # QUERY_LIMITED_INFORMATION
                if not handle:
                    if c.get_last_error() == 87:  # exited since snapshot
                        continue
                    raise c.WinError(c.get_last_error())
                try:
                    start, _ = lifetime(handle)
                    # A PID reused between the snapshot and OpenProcess must
                    # wait for the next snapshot to establish its parent.
                    if born <= start <= cutoff.value and (not end or start <= end):
                        self.handles[child] = handle
                        pending.append(child)
                        handle = None
                finally:
                    if handle:
                        close_handle(handle)
        for pid in dead:
            close_handle(self.handles.pop(pid))
            self.roles.pop(pid, None)

    def sample(self):
        self.refresh()
        groups = {"shell": empty(), "web view": empty()}
        sampled = {self.root: "shell"}
        for pid, handle in self.handles.items():
            if pid == self.root:
                if lifetime(handle)[1]:
                    raise RuntimeError("Shell exited during measurement")
                add(groups["shell"], *counters(handle))
                continue
            try:
                if pid not in self.roles:
                    self.roles[pid] = kind(handle)
                values = counters(handle)
            except (OSError, RuntimeError):
                if lifetime(handle)[1]:
                    continue
                raise
            add(groups["web view"], *values)
            add(groups.setdefault(self.roles[pid], empty()), *values)
            sampled[pid] = self.roles[pid]
        return groups, sampled


def settled(tree):
    history = deque()
    start = time.monotonic()
    while True:
        now = time.monotonic()
        groups, sampled = tree.sample()
        commit = sum(groups[name]["private_bytes"] for name in ("shell", "web view"))
        history.append((now, commit))
        # Include the sample just before the boundary to cover a full five seconds.
        while len(history) > 1 and history[1][0] <= now - 5:
            history.popleft()
        values = [value for _, value in history]
        stable = now - history[0][0] >= 5 and 100 * (max(values) - min(values)) < min(values)
        if stable or now - start >= 60:
            graphics_memory(groups, sampled)
            return dict(groups=groups, seconds=now - start, limit_hit=not stable)
        due = min(now + 0.5, start + 60)
        time.sleep(max(0, due - time.monotonic()))


def replies(stream, events):
    try:
        for raw in iter(lambda: stream.readline(512), b""):
            if raw.startswith(b"MEASURE "):
                event = raw[8:].strip()
                if event in (b"ready", b"pair 2", b"closed", b"clean"):
                    events.put_nowait(event)
                elif event.startswith((b"pair", b"slow", b"unknown", b"failed")):
                    events.put_nowait(b"failed")
    finally:
        events.put_nowait(b"end")


def expect(events, expected, timeout=120):
    try:
        event = events.get(timeout=timeout)
    except queue.Empty:
        raise TimeoutError(f"Timed out waiting for {expected.decode()}") from None
    if event != expected:
        raise RuntimeError(f"Measurement failed while waiting for {expected.decode()}")


def quit_app(app, tree):
    start = time.monotonic()
    try:
        app.stdin.write(b"quit\n")
        app.stdin.flush()
    except BrokenPipeError:
        pass  # The exit code and clean marker are checked by the caller.
    try:
        while True:
            tree.refresh()
            remaining = start + 10 - time.monotonic()
            if remaining <= 0:
                break
            time.sleep(min(0.5, remaining))
        alive = sum(pid != app.pid and not lifetime(handle)[1]
                    for pid, handle in tree.handles.items())
        if alive:
            print(f"{alive} web view processes still alive 10 s after quit", flush=True)
        return alive
    finally:
        try:
            app.wait(timeout=max(0, start + 30 - time.monotonic()))
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
            raise


STATES = ("no page", "two pages", "closed", "closed, 60 s later")
KINDS = ("shell", "web view", "browser", "gpu", "renderer", "network", "storage",
         "audio", "other utility", "crashpad")


def measure(binary, folder, url):
    env = dict(os.environ, TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder),
               ZEPHIUM_MEASURE_URL=url)
    for key in ("ZEPHIUM_MEASURE_PAIR", "ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_SEARCH_ORIGIN"):
        env.pop(key, None)
    events = queue.Queue(32)
    states = {}
    with subprocess.Popen(start_app.command(binary, "--temporary", "--measure"), env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as app, closing(Tree(app)) as tree:
        try:
            threading.Thread(target=replies, args=(app.stdout, events), daemon=True).start()
            for name, command, reply in ((STATES[0], None, b"ready"),
                                         (STATES[1], b"pair\n", b"pair 2"),
                                         (STATES[2], b"close\n", b"closed")):
                if command:
                    app.stdin.write(command)
                    app.stdin.flush()
                expect(events, reply)
                states[name] = settled(tree)
                if states[name]["limit_hit"]:
                    print(f"  {name} hit the 60 s settling limit", flush=True)
            time.sleep(60)
            groups, sampled = tree.sample()
            graphics_memory(groups, sampled)
            states[STATES[-1]] = dict(groups=groups)
        finally:
            alive = quit_app(app, tree)
        if app.returncode:
            raise RuntimeError(f"Shell exited with code {app.returncode}")
        expect(events, b"clean", 2)
    return dict(states=states, alive_after_quit_10s=alive)


def report(runs, labels):
    print("\nMedian [min, max] in MiB except process counts.")
    if len(labels) == 2:
        print("B-A is the difference of medians.")
    for state in STATES:
        print(f"\n{state}")
        print(f"{'Group':15} {'Run':4} {'Processes':>18} {'Private WS':>24} "
              f"{'Private bytes':>24} {'Working set':>24} {'GPU shared':>24} "
              f"{'GPU dedicated':>24} {'GPU total committed':>24}")
        for kind_name in KINDS:
            rows = {}
            for label in labels:
                rows[label] = [run["states"][state]["groups"].get(kind_name, empty())
                               for run in runs if run["label"] == label]
            if kind_name not in ("shell", "web view") and not any(
                    row["processes"] for group in rows.values() for row in group):
                continue
            centers = defaultdict(list)
            for label, group in rows.items():
                cells = []
                for key in empty():
                    scale = 1 if key == "processes" else 1048576
                    values = [row[key] for row in group]
                    if None in values:
                        centers[key].append(None)
                        cells.append("n/a")
                    else:
                        center = median(values) / scale
                        centers[key].append(center)
                        cells.append(f"{center:.1f} [{min(values)/scale:.1f}, {max(values)/scale:.1f}]")
                print_row(kind_name, label, cells)
            if len(labels) == 2:
                print_row("", "B-A", ["n/a" if None in pair else f"{pair[1]-pair[0]:+.1f}"
                                      for pair in centers.values()])


def print_row(name, label, cells):
    print(f"{name:15} {label:4} {cells[0]:>18}" + "".join(f" {cell:>24}" for cell in cells[1:]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("second", type=Path, nargs="?")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    labels = {"A": str(args.binary.resolve(strict=True))}
    if args.second:
        labels["B"] = str(args.second.resolve(strict=True))
    runs = []
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), H) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for index in range(args.rounds):
                for label in (reversed(labels) if index % 2 else labels):
                    print(f"Round {index + 1}/{args.rounds} {label} {labels[label]}", flush=True)
                    with temporary_profile("zephium-memory-") as folder:
                        result = measure(labels[label], folder, f"http://127.0.0.1:{server.server_port}/")
                        runs.append(dict(round=index + 1, label=label, **result))
        finally:
            server.shutdown()
    if args.out:
        args.out.write_text(json.dumps(dict(binaries=labels, units="bytes", runs=runs),
                                       indent=2) + "\n", encoding="utf-8")
    report(runs, labels)


if __name__ == "__main__":
    main()
