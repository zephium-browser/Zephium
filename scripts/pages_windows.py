"""Observe the checkout process and its descendants without terminating them."""
import ctypes as c
from ctypes import wintypes as w
from contextlib import contextmanager, ExitStack
from itertools import islice
import subprocess
import time

from check_pages import (CREATE, DESTROY, SHOW, FOCUS, FOREGROUND, Disturbed,
                         Evidence, Host, Top, require, window_state)
import start_app

EVENTS = {CREATE: "create", DESTROY: "destroy", SHOW: "show", FOCUS: "focus",
          FOREGROUND: "foreground"}

kernel = c.WinDLL("kernel32", use_last_error=True)
user = c.WinDLL("user32", use_last_error=True)
dwm = c.WinDLL("dwmapi")
handle, hwnd, dword = w.HANDLE, w.HWND, w.DWORD
pointer = c.POINTER
visit = c.WINFUNCTYPE(w.BOOL, hwnd, w.LPARAM)
notify = c.WINFUNCTYPE(None, handle, dword, hwnd, w.LONG, w.LONG, dword, dword)


class Gui(c.Structure):
    _fields_ = [("size", dword), ("flags", dword), ("active", hwnd), ("focus", hwnd),
                ("other", hwnd * 4), ("caret", w.RECT)]


class Members(c.Structure):
    _fields_ = [("assigned", dword), ("count", dword), ("pids", c.c_size_t * 256)]


def bind(function, result, *args):
    function.argtypes, function.restype = args, result
    return function


job_create = bind(kernel.CreateJobObjectW, handle, c.c_void_p, w.LPCWSTR)
assign = bind(kernel.AssignProcessToJobObject, w.BOOL, handle, handle)
query = bind(kernel.QueryInformationJobObject, w.BOOL, handle, c.c_int, pointer(Members), dword,
             pointer(dword))
in_job = bind(kernel.IsProcessInJob, w.BOOL, handle, handle, pointer(w.BOOL))
close = bind(kernel.CloseHandle, w.BOOL, handle)
open_process = bind(kernel.OpenProcess, handle, dword, w.BOOL, dword)
times = bind(kernel.GetProcessTimes, w.BOOL, handle, *([pointer(w.FILETIME)] * 4))
image_name = bind(kernel.QueryFullProcessImageNameW, w.BOOL, handle, dword, w.LPWSTR, pointer(dword))
wait = bind(kernel.WaitForSingleObject, dword, handle, dword)
ticks = bind(kernel.GetTickCount, dword)
resume = bind(c.WinDLL("ntdll").NtResumeProcess, w.LONG, handle)
open_thread = bind(kernel.OpenThread, handle, dword, w.BOOL, dword)
thread_process = bind(kernel.GetProcessIdOfThread, dword, handle)
hook = bind(user.SetWinEventHook, handle, dword, dword, handle, notify, dword, dword, dword)
unhook = bind(user.UnhookWinEvent, w.BOOL, handle)
peek = bind(user.PeekMessageW, w.BOOL, pointer(w.MSG), hwnd, w.UINT, w.UINT, w.UINT)
dispatch = bind(user.DispatchMessageW, c.c_ssize_t, pointer(w.MSG))
windows = bind(user.EnumWindows, w.BOOL, visit, w.LPARAM)
children = bind(user.EnumChildWindows, w.BOOL, hwnd, visit, w.LPARAM)
owner = bind(user.GetWindowThreadProcessId, dword, hwnd, pointer(dword))
foreground = bind(user.GetForegroundWindow, hwnd)
gui_info = bind(user.GetGUIThreadInfo, w.BOOL, dword, pointer(Gui))
visible = bind(user.IsWindowVisible, w.BOOL, hwnd)
window = bind(user.GetWindow, hwnd, hwnd, w.UINT)
style = bind(user.GetWindowLongW, w.LONG, hwnd, c.c_int)
class_name = bind(user.GetClassNameW, c.c_int, hwnd, w.LPWSTR, c.c_int)
rectangle = bind(user.GetWindowRect, w.BOOL, hwnd, pointer(w.RECT))
attribute = bind(dwm.DwmGetWindowAttribute, w.LONG, hwnd, dword, pointer(dword), dword)
region = bind(user.GetWindowRgn, c.c_int, hwnd, handle)
gdi = c.WinDLL("gdi32")
create_region = bind(gdi.CreateRectRgn, handle, *([c.c_int] * 4))
delete_region = bind(gdi.DeleteObject, w.BOOL, handle)


class Tree:
    # A PID can remain in the job list after its exact handle signals.
    EXITED = object()

    def __init__(self, stack):
        self.job = job_create(None, None)
        require(self.job, "create observation job")
        stack.callback(close, self.job)
        self.stack = stack
        self.pinned = {}
        self.browser_seen = False

    def identity(self, pid, *, listing=False):
        if pid in self.pinned:
            process, birth = self.pinned[pid]
            status = wait(process, 0)
            require(status in (0, 258), "process wait")
            if status == 258:
                return pid, birth
        if pid not in self.members():
            return None
        process = open_process(0x101000, False, pid)  # synchronize and query
        if not process:
            return None

        def ended(label):
            error = c.get_last_error()
            status = wait(process, 250) if listing else None
            require(status == 0, f"{label} error={error} wait={status}")
            return self.EXITED

        try:
            member = w.BOOL()
            if not in_job(process, self.job, c.byref(member)) or not member:
                return ended("unverified process") if listing else None
            stamp = [w.FILETIME() for _ in range(4)]
            if not times(process, *map(c.byref, stamp)):
                return ended("process creation time")
            birth = stamp[0].dwHighDateTime << 32 | stamp[0].dwLowDateTime
            path = c.create_unicode_buffer(32768)
            size = dword(len(path))
            # The image name can disappear just before the handle signals exit.
            if not image_name(process, 0, path, c.byref(size)):
                return ended("process identity")
            self.browser_seen |= path.value.lower().endswith("\\msedgewebview2.exe")
            require(len(self.pinned) < 256, "process limit")
            self.stack.callback(close, process)
            self.pinned[pid] = process, birth
            process = None
            return pid, birth
        finally:
            if process:
                close(process)

    def members(self):
        # While a process ends, the count and the list differ for a moment.
        for _ in range(20):
            rows = Members()
            if (query(self.job, 3, c.byref(rows), c.sizeof(rows), None)
                    and rows.assigned == rows.count <= len(rows.pids)):
                return set(rows.pids[:rows.count])
            time.sleep(0.005)
        require(False, "incomplete process list")

    def refresh(self):
        for pid in self.members():
            if self.identity(pid, listing=True) is None:
                require(pid not in self.members(), "unverified process")

    def empty(self):
        self.refresh()
        return not self.members() and all(wait(p, 0) == 0 for p, _ in self.pinned.values())


def rect(h):
    r = w.RECT()
    require(rectangle(h, c.byref(r)), "window bounds")
    return r.left, r.top, r.right, r.bottom


def name(h):
    value = c.create_unicode_buffer(256)
    require(class_name(h, value, len(value)), "window class")
    return value.value


class Watch:
    def __init__(self, stack, tree, root):
        self.tree, self.root = tree, root
        self.proof = Evidence()
        self.ready = False
        self.known = {}
        self.error = None
        self.started = time.monotonic()
        self.step = "start"
        self.last_event = "none"
        self.last_sample = "none"
        self.content = (0, 0, 0, 0)
        self.clip = create_region(0, 0, 0, 0)
        require(self.clip, "create region")
        stack.callback(delete_region, self.clip)
        self.callback = notify(self.event)
        # Descendants can show a window before the next process enumeration.
        # Filter at dispatch, before reading any window data.
        for first, last in ((CREATE, SHOW), (FOCUS, FOCUS), (FOREGROUND, FOREGROUND)):
            token = hook(first, last, None, self.callback, 0, 0, 0)  # WINEVENT_OUTOFCONTEXT
            require(token, "install window hook")
            stack.callback(unhook, token)

    def elapsed(self):
        return round((time.monotonic() - self.started) * 1000)

    def report(self):
        p = self.proof
        return (f"step={self.step} t={self.elapsed()}ms samples={p.samples}"
                f" created={p.created} destroyed={p.destroyed} live={len(p.live)}"
                f" sample=[{self.last_sample}] event=[{self.last_event}]")

    def row(self, h):
        if style(h, -16) & 0x40000000:  # WS_CHILD
            # Composed pages show their transparent accessibility site.
            kind = name(h)
            bridge = kind.lower() == "static" and style(h, -20) & 0x08200020 == 0x08200020
            if not bridge and kind != "WRY_WEBVIEW":
                return None
            return Host(bool(visible(h)), rect(h), region(h, self.clip), bridge)
        cloak = dword()
        shown = bool(visible(h))
        result = attribute(h, 14, c.byref(cloak), c.sizeof(cloak))  # DWMWA_CLOAKED
        require(not shown or result == 0, "window cloak state")
        return Top(shown, bool(window(h, 4)), style(h, -20), bool(cloak.value))

    def outside(self, pid):
        if not self.proof.case or (self.proof.quitting and not visible(self.proof.main[-1])):
            return
        if pid and pid not in self.tree.members():
            raise Disturbed

    def event(self, _, event, h, obj, child, thread, stamp):
        if self.error or not h or (event in (CREATE, SHOW, DESTROY) and (obj or child)):
            return
        known = self.known.get((thread, h))
        row = known[1] if known else None

        def remember():
            # WinEvent timestamps are wrapping 32-bit uptime milliseconds.
            lag = (ticks() - stamp) & 0xffffffff
            self.last_event = (f"{EVENTS[event]} t={self.elapsed()}ms lag={lag}ms"
                               f" {window_state(row)}")

        try:
            if event == DESTROY:
                if known:
                    remember()
                    del self.known[thread, h]
                    self.proof.event(event, known[0], None, self.content)
                return
            pid = dword()
            window_thread = owner(h, c.byref(pid))
            if not window_thread or (window_thread != thread and event in (CREATE, SHOW)):
                # A flash can end before the out-of-context callback arrives.
                if event in (SHOW, FOCUS, FOREGROUND) and self.proof.case:
                    require((thread, h) not in self.known, "lost window event")
                    sender = open_thread(0x0800, False, thread)
                    if sender:
                        try:
                            source = thread_process(sender)
                            require(not self.tree.identity(source), "unresolved window event")
                            if event == FOREGROUND:
                                self.outside(source)
                        finally:
                            close(sender)
                return
            identity = self.tree.identity(pid.value)
            if identity is None:
                if event == FOREGROUND:
                    self.outside(pid.value)
                return
            key = (*identity, h)
            if event not in (FOREGROUND, FOCUS):
                row = self.row(h)
                if row:
                    require(len(self.known) < 4096, "window limit")
                    self.known[thread, h] = key, row
            remember()
            self.proof.event(event, key, row, self.content)
        except Exception as error:
            self.error = self.error or error
            remember()

    def pump(self):
        message = w.MSG()
        for _ in range(1024):
            if not peek(c.byref(message), None, 0, 0, 1):
                break
            dispatch(c.byref(message))
        if self.error:
            raise self.error

    def sample(self):
        self.tree.refresh()
        tops, hosts = {}, {}
        main = main_thread = None

        @visit
        def collect(h, _):
            nonlocal main, main_thread
            row = None
            try:
                pid = dword()
                thread = owner(h, c.byref(pid))
                if not thread or pid.value not in self.tree.pinned:
                    return True
                identity = self.tree.identity(pid.value)
                if identity is None:
                    return True
                key = (*identity, h)
                row = self.row(h)
                if isinstance(row, Top):
                    tops[key] = row
                    if identity == self.root and row.visible and name(h) == "GpuiFast::Window":
                        main, main_thread = key, thread
                        self.content = rect(h)
                elif row:
                    hosts[key] = row
                return True
            except Exception as error:
                # A window can close between being listed and being read.
                if not owner(h, c.byref(dword())):
                    return True
                self.last_sample = f"read t={self.elapsed()}ms {window_state(row)}"
                self.error = self.error or error
                return False

        listed = windows(collect, 0)
        if self.error:
            raise self.error
        require(listed, "enumerate windows")
        for key in list(tops):  # A window found below one can join the list.
            children(key[-1], collect, 0)
        if self.error:
            raise self.error
        focus = Gui(c.sizeof(Gui))
        known = main is not None and gui_info(main_thread, c.byref(focus))
        front = foreground()
        if self.proof.case and front and front != self.proof.main[-1]:
            pid = dword()
            if owner(front, c.byref(pid)):
                self.outside(pid.value)
        if self.proof.case and main:
            require(known, "field focus state")
        self.ready = bool(known and front == focus.focus == main[-1])
        self.last_sample = (f"t={self.elapsed()}ms main={main is not None}"
                            f" front={bool(main and front == main[-1])}"
                            f" focused={bool(known and focus.focus == main[-1])}"
                            f" tops={len(tops)} hosts={len(hosts)} bounds={self.content}")
        if hosts:
            self.last_sample += " " + " ".join(map(window_state, islice(hosts.values(), 3)))
        self.proof.sample(tops, hosts, self.content, self.ready and main == self.proof.main)
        return tops, hosts, main


@contextmanager
def observe(binary, env):
    with ExitStack() as stack:
        tree = Tree(stack)
        app = subprocess.Popen(start_app.command(binary, "--temporary", "--check-app"), env=env,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=4)
        process = int(app._handle)
        try:
            require(assign(tree.job, process), "assign observation job")
            root = tree.identity(app.pid)
            require(root, "shell identity")
            watch = Watch(stack, tree, root)
        finally:
            require(resume(process) == 0, "resume shell")
        yield app, tree, watch
