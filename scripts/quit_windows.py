"""Windows witnesses for a single child process, before the runner ends it."""
import ctypes as c
from ctypes import wintypes as w
import errno
import msvcrt
import os
import subprocess
from contextlib import contextmanager


@contextmanager
def tree(command, env):
    """Assign before the first instruction, so even short-lived parents count."""
    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.CreateJobObjectW.restype = w.HANDLE
    kernel.AssignProcessToJobObject.argtypes = [w.HANDLE, w.HANDLE]
    kernel.QueryInformationJobObject.argtypes = [w.HANDLE, c.c_int, c.c_void_p, w.DWORD, c.c_void_p]
    kernel.TerminateJobObject.argtypes = [w.HANDLE, w.UINT]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    resume = c.WinDLL("ntdll").NtResumeProcess
    resume.argtypes = [w.HANDLE]
    job = kernel.CreateJobObjectW(None, None)
    if not job:
        raise c.WinError(c.get_last_error())

    def active():
        # JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, including nested jobs.
        class Accounting(c.Structure):
            _fields_ = [("times", c.c_longlong * 4), ("faults", w.DWORD),
                        ("total", w.DWORD), ("active", w.DWORD), ("terminated", w.DWORD)]
        info = Accounting()
        if not kernel.QueryInformationJobObject(job, 1, c.byref(info), c.sizeof(info), None):
            raise c.WinError(c.get_last_error())
        return info.active

    app = None
    try:
        app = subprocess.Popen(command, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, creationflags=4)  # CREATE_SUSPENDED
        if not kernel.AssignProcessToJobObject(job, int(app._handle)):
            raise c.WinError(c.get_last_error())
        if resume(int(app._handle)):
            raise OSError("could not resume the check process")
        yield app, active
    finally:
        # Only the unnamed job created above. Observe survivors before cleanup.
        kernel.TerminateJobObject(job, 1)
        kernel.CloseHandle(job)
        if app is not None and app.poll() is None:
            app.kill()
            app.wait(timeout=5)


def lock_state(path, pid):
    """Distinguish an empty lock file left on disk from a live exclusive lock."""
    if not path.exists():
        return "missing"
    with path.open("r+b", buffering=0) as file:
        try:
            msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError as error:
            if error.errno not in (errno.EACCES, errno.EDEADLK):
                raise
        else:
            msvcrt.locking(file.fileno(), msvcrt.LK_UNLCK, 1)
            return "free"

        # FileProcessIdsUsingFileInformation lists openers, including this probe.
        # Attribute the conflicting lock only when there is a single other opener.
        class Openers(c.Structure):
            _fields_ = [("count", w.ULONG), ("ids", c.c_size_t * 128)]

        query = c.WinDLL("ntdll").NtQueryInformationFile
        query.argtypes = [w.HANDLE, c.c_void_p, c.c_void_p, w.ULONG, c.c_int]
        info, status = Openers(), (c.c_size_t * 2)()
        code = query(msvcrt.get_osfhandle(file.fileno()), status, c.byref(info), c.sizeof(info), 47)
        if code:
            return f"held, owner unknown (status {code})"
        owners = set(info.ids[:info.count]) - {os.getpid()}
        owner = "yes" if owners == {pid} else "unknown" if pid in owners else "no"
        return f"held by child {owner}, openers {sorted(owners)}"


def window_rows(pid):
    user = c.WinDLL("user32", use_last_error=True)
    callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.EnumWindows.argtypes = [callback, w.LPARAM]
    user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
    user.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
    user.IsWindowVisible.argtypes = [w.HWND]
    rows = []

    @callback
    def visit(hwnd, _):
        owner = w.DWORD()
        thread = user.GetWindowThreadProcessId(hwnd, c.byref(owner))
        if owner.value == pid:
            name = c.create_unicode_buffer(256)
            user.GetClassNameW(hwnd, name, len(name))
            rows.append((hwnd, thread, name.value, bool(user.IsWindowVisible(hwnd))))
        return True

    c.set_last_error(0)
    if not user.EnumWindows(visit, 0) and c.get_last_error():
        raise c.WinError(c.get_last_error())
    return rows


def windows(pid):
    return "\n".join(f"{hwnd:#x} thread {thread} {name} visible {visible}"
                     for hwnd, thread, name, visible in window_rows(pid)) or "none"


def launch_window(pid):
    # Never mistake the hidden platform window or a message box for the workspace.
    for hwnd, _, name, visible in window_rows(pid):
        if visible and name == "GpuiFast::Window":
            return "open"
        if visible and name == "#32770" and still_running(hwnd):
            return "still running"
    return None


def still_running(dialog):
    # Only inspect standard dialog labels. Never emit their contents or click a button.
    user = c.WinDLL("user32")
    find = user.FindWindowExW
    find.argtypes = [w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR]
    find.restype = w.HWND
    read = user.SendMessageTimeoutW
    read.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPWSTR, w.UINT, w.UINT, c.c_void_p]
    label = None
    for _ in range(8):
        label = find(dialog, label, "Static", None)
        if not label:
            break
        words = c.create_unicode_buffer(512)
        if read(label, 0x000D, len(words), words, 2, 50, None):  # WM_GETTEXT, SMTO_ABORTIFHUNG
            if "still running" in words.value.lower():
                return True
    return False


def children(pid):
    class Process(c.Structure):
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD),
                    ("heap", c.c_size_t), ("module", w.DWORD), ("threads", w.DWORD),
                    ("parent", w.DWORD), ("priority", w.LONG), ("flags", w.DWORD),
                    ("name", w.WCHAR * 260)]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.restype = w.HANDLE
    kernel.Process32FirstW.argtypes = kernel.Process32NextW.argtypes = [w.HANDLE, c.POINTER(Process)]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    snapshot = kernel.CreateToolhelp32Snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if snapshot == w.HANDLE(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        entry = Process(c.sizeof(Process))
        rows = []
        more = kernel.Process32FirstW(snapshot, c.byref(entry))
        while more:
            if entry.parent == pid:
                rows.append(f"{entry.pid} {entry.name}")
            more = kernel.Process32NextW(snapshot, c.byref(entry))
        if c.get_last_error() != 18:  # ERROR_NO_MORE_FILES
            raise c.WinError(c.get_last_error())
        return "\n".join(rows) or "none"
    finally:
        kernel.CloseHandle(snapshot)


def threads(pid):
    # No window titles, command lines or browsing addresses.
    command = """
    $ErrorActionPreference = 'Stop'
    $app = Get-Process -Id PID_NUMBER
    foreach ($t in $app.Threads) {
        $state = $t.ThreadState
        $reason = if ($state -eq 'Wait') { $t.WaitReason } else { '-' }
        "$($t.Id) $state $reason"
    }
    """
    result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                             command.replace("PID_NUMBER", str(pid))],
                            capture_output=True, text=True, errors="replace", timeout=8,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    return result.stdout + ("query failed" if result.returncode else "")


def dump(app, path):
    write = c.WinDLL("dbghelp", use_last_error=True).MiniDumpWriteDump
    write.argtypes = [w.HANDLE, w.DWORD, w.HANDLE, w.DWORD, c.c_void_p, c.c_void_p, c.c_void_p]
    # MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules | MiniDumpWithIndirectlyReferencedMemory
    flags = 0x1000 | 0x20 | 0x40
    with path.open("xb") as file:
        if not write(int(app._handle), app.pid, msvcrt.get_osfhandle(file.fileno()), flags, None, None, None):
            raise c.WinError(c.get_last_error())


def capture(app, root, folder):
    with (folder / "state.txt").open("w", encoding="utf-8") as state:
        print("pid", app.pid, file=state)
        for path in [root / ".store-lock", *(root / "product").glob(".product-*.lock")]:
            try:
                print(path.name, lock_state(path, app.pid), file=state)
            except OSError as error:
                print(path.name, "probe failed", error.errno, file=state)
        for query in (windows, children, threads):
            try:
                print(query.__name__, query(app.pid), sep="\n", file=state)
            except (OSError, subprocess.SubprocessError) as error:
                print(query.__name__, "query failed", type(error).__name__, file=state)
        state.flush()
        try:
            dump(app, folder / "process.dmp")
        except OSError as error:
            print("dump failed", error.winerror, file=state)
