"""Opt-in Windows sampling for measure.py's own child. Sampling perturbs timing.

modules.jsonl records observed changes, with the first snapshot as the baseline.
stalls.jsonl has one record per long Present. Each thread's samples contain
epoch ms, cumulative kernel + user CPU ms, IP and optional stack module hints.
CPU accounting is coarse. A flat counter alone does not establish a wait.
"""
from bisect import bisect_right
from collections import Counter, defaultdict, deque
import ctypes as c
from ctypes.wintypes import BOOL, DWORD, HANDLE, WORD
import json
import threading
import time


class ModuleInfo(c.Structure):
    _fields_ = [("base", HANDLE), ("size", DWORD), ("entry", HANDLE)]


def bind(dll, name, result, *args):
    fn = getattr(dll, name)
    fn.restype, fn.argtypes = result, args
    return fn


class Sampler:
    def __init__(self):
        k = c.WinDLL("kernel32", use_last_error=True)
        ptr = c.c_void_p
        self.machine = bind(k, "IsWow64Process2", BOOL, HANDLE, ptr, ptr)
        self.clock = bind(k, "GetSystemTimePreciseAsFileTime", None, ptr)
        self.modules = bind(k, "K32EnumProcessModules", BOOL, HANDLE, ptr, DWORD, ptr)
        self.info = bind(k, "K32GetModuleInformation", BOOL, HANDLE, HANDLE, ptr, DWORD)
        self.name = bind(k, "K32GetModuleBaseNameW", DWORD, HANDLE, HANDLE, ptr, DWORD)
        self.next_thread = bind(c.WinDLL("ntdll"), "NtGetNextThread", c.c_long,
                                HANDLE, HANDLE, DWORD, DWORD, DWORD, ptr)
        self.tid = bind(k, "GetThreadId", DWORD, HANDLE)
        self.times = bind(k, "GetThreadTimes", BOOL, HANDLE, ptr, ptr, ptr, ptr)
        self.suspend = bind(k, "SuspendThread", DWORD, HANDLE)
        self.context = bind(k, "GetThreadContext", BOOL, HANDLE, ptr)
        self.read = bind(k, "ReadProcessMemory", BOOL, HANDLE, ptr, ptr, c.c_size_t, ptr)
        self.resume = bind(k, "ResumeThread", DWORD, HANDLE)
        self.close = bind(k, "CloseHandle", BOOL, HANDLE)
        self.stamp = c.c_uint64()
        self.cpu = (c.c_uint64 * 4)()
        self.cpu_ptrs = [c.byref(self.cpu, i * 8) for i in range(4)]
        self.stack = (c.c_uint64 * 16)()
        self.images = {}

    def attach(self, app):
        # Borrow the actual Popen handle throughout. No PID lookup or global snapshot.
        self.process = int(app._handle)
        machines = []
        for handle in (-1, self.process):
            guest, native = WORD(), WORD()
            if not self.machine(handle, c.byref(guest), c.byref(native)):
                raise c.WinError(c.get_last_error())
            machines.append(guest.value or native.value)
        if machines[0] != machines[1] or machines[0] not in (0x8664, 0xAA64):
            raise RuntimeError("Probe requires matching 64-bit architectures")
        # winnt.h CONTEXT_CONTROL, 16-byte aligned, offsets in bytes.
        if machines[0] == 0x8664:
            flags, sp, ip, self.control = 48, 152, 248, 0x100001
        else:
            flags, sp, ip, self.control = 0, 256, 264, 0x400001
        self.buffer = c.create_string_buffer(1232 + 15)
        self.ctx = (c.addressof(self.buffer) + 15) & ~15
        self.flags = DWORD.from_address(self.ctx + flags)
        self.sp = c.c_uint64.from_address(self.ctx + sp)
        self.ip = c.c_uint64.from_address(self.ctx + ip)

    def now(self):
        self.clock(c.byref(self.stamp))
        return (self.stamp.value - 116444736000000000) / 10000

    def refresh(self):
        handles, needed = (HANDLE * 2048)(), DWORD()
        if not self.modules(self.process, handles, c.sizeof(handles), c.byref(needed)):
            return  # The loader may still be starting or changing its list.
        if needed.value > c.sizeof(handles):
            raise RuntimeError("Probe module limit exceeded")
        bases = set(handles[:needed.value // c.sizeof(HANDLE)])
        removed = self.images.keys() - bases
        added = {}
        for base in bases - self.images.keys():
            info, name = ModuleInfo(), c.create_unicode_buffer(260)
            if (base and self.info(self.process, base, c.byref(info), c.sizeof(info))
                    and self.name(self.process, base, name, len(name))):
                added[base] = (name.value, info.size)
        if added or removed:
            event = dict(at_ms=self.now(), baseline=not self.images,
                         loaded={hex(b): name for b, (name, _) in added.items()},
                         unloaded={hex(b): self.images[b][0] for b in removed})
            self.images = {b: v for b, v in self.images.items() if b in bases} | added
            self.bases = sorted(self.images)
            return event

    def locate(self, address):
        if self.images:
            i = bisect_right(self.bases, address) - 1
            if i >= 0:
                base = self.bases[i]
                name, size = self.images[base]
                if address - base < size:
                    return name, address - base
        return "?", address

    def sample(self, handle, scan):
        tid = self.tid(handle)
        if not tid or self.suspend(handle) == 0xFFFFFFFF:
            return
        try:
            self.flags.value = self.control
            if not self.context(handle, self.ctx):
                return
            at = self.now()
            # Only inspect the top 128 bytes occasionally. Discard all raw words.
            read = scan and self.read(self.process, self.sp.value, self.stack, c.sizeof(self.stack), None)
        finally:
            if self.resume(handle) == 0xFFFFFFFF:
                raise c.WinError(c.get_last_error())
        cpu = (self.cpu[2] + self.cpu[3]) / 10000 if self.times(handle, *self.cpu_ptrs) else None
        hints = None
        if read:
            hints = list(dict.fromkeys(self.locate(p)[0] for p in self.stack if p))
            if "?" in hints:
                hints.remove("?")
        name, offset = self.locate(self.ip.value)
        return at, tid, cpu, name, offset, hints

    def threads(self):
        previous = None
        try:
            while True:
                handle = HANDLE()
                # THREAD_QUERY_INFORMATION | THREAD_GET_CONTEXT | THREAD_SUSPEND_RESUME
                status = self.next_thread(self.process, previous, 0x4A, 0, 0, c.byref(handle))
                if status:
                    if status & 0xFFFFFFFF != 0x8000001A:  # STATUS_NO_MORE_ENTRIES
                        raise RuntimeError(f"Probe thread enumeration failed ({status:#x})")
                    break
                if previous:
                    self.close(previous)
                previous = handle.value
                yield previous
        finally:
            if previous:
                self.close(previous)


class StallProbe:
    def __init__(self, folder):
        self.folder = folder
        # Ticks arrive together after each trip (up to 1050 ms).
        self.ring = deque(maxlen=2048)
        self.done = threading.Event()
        self.worker = self.error = None
        self.before, self.inside, self.new = Counter(), Counter(), Counter()
        self.stalls = self.missing = 0

    def start(self, app):
        self.sampler = Sampler()
        self.sampler.attach(app)
        self.worker = threading.Thread(target=self.collect, args=(app,))
        self.worker.start()

    def collect(self, app):
        sampler = self.sampler
        refresh = 0
        try:
            with (self.folder / "modules.jsonl").open("x", encoding="utf-8") as log:
                while not self.done.is_set() and app.poll() is None:
                    start = time.perf_counter()
                    scan = start >= refresh
                    event = None
                    if scan:
                        refresh = start + .010
                        event = sampler.refresh()
                        if event:
                            print(json.dumps(event), file=log, flush=True)
                    rows = [r for h in sampler.threads() if (r := sampler.sample(h, scan))]
                    self.ring.append((event, rows))
                    delay = start + .002 - time.perf_counter()
                    if delay > 0:
                        time.sleep(delay)
        except Exception as exc:
            if app.poll() is None:
                self.error = exc

    def stop(self):
        self.done.set()
        if self.worker:
            self.worker.join()
        if self.error:
            raise RuntimeError(f"Thread sampling failed ({self.error})") from self.error

    def tick(self, tick):
        for frame in tick["frames"]:
            duration = frame["present_ms"]
            if duration > 30:
                self.record(tick, frame["end_ms"], duration)

    def record(self, tick, end, duration):
        start = end - duration
        prior = start - duration
        threads = defaultdict(list)
        counts = [Counter(), Counter()]
        loads = []
        for event, rows in list(self.ring):
            if event and not event["baseline"] and prior <= event["at_ms"] < end:
                for name in event["loaded"].values():
                    loads.append([event["at_ms"], name])
                    self.new[name, "inside" if event["at_ms"] >= start else "before"] += 1
            if not rows or rows[-1][0] < prior or rows[0][0] >= end:
                continue
            for at, tid, cpu, name, offset, hints in rows:
                if prior <= at < end:
                    counts[at >= start][name] += 1
                    threads[tid].append([at, cpu, f"{name}+{offset:#x}", hints])
        self.before.update(counts[0])
        self.inside.update(counts[1])
        self.stalls += 1
        self.missing += int(not all(counts))
        record = dict(cycle=tick["cycle"], phase=tick["phase"], capture_trip=tick["capture_trip"],
                      before_ms=prior, start_ms=start, end_ms=end, present_ms=duration,
                      before=counts[0], inside=counts[1], loaded=loads,
                      columns=["at_ms", "cpu_ms", "ip", "stack_candidates"], threads=threads)
        with (self.folder / "stalls.jsonl").open("a", encoding="utf-8") as log:
            print(json.dumps(record, separators=(",", ":")), file=log)

    def report(self):
        print(f"{self.stalls} Presents over 30 ms, {self.missing} with an empty sample window")
        if self.stalls:
            print("  inside   before   IP samples in equal windows")
            for name in sorted(self.inside | self.before,
                               key=lambda n: (-self.inside[n], -self.before[n]))[:17]:
                print(f"{self.inside[name]:>8} {self.before[name]:>8}   {name}")
            print(f"New modules observed ({sum(self.new.values())})")
            for (name, when), n in self.new.most_common(8):
                print(f"  {when}  {name}  x{n}")
