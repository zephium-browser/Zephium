"""Measure the temporary viewer without saving process names, paths or IDs.

What a process keeps for itself is measured, not what is resident: a mapped
file and pages shared with others count as resident but cost nothing.
"""
import ctypes
import os
import re
import subprocess


def footprint(pid):
    # rusage_info_v0 begins with a 16-byte UUID followed by ten u64 fields.
    info = (ctypes.c_uint64 * 12)()
    if ctypes.CDLL(None, use_errno=True).proc_pid_rusage(pid, 0, ctypes.byref(info)):
        raise OSError(ctypes.get_errno(), "Footprint unavailable")
    return info[9] / 1048576


def private(process):
    if os.name != "nt":
        return footprint(process.pid)

    class Counters(ctypes.Structure):
        _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32),
                    ("rest", ctypes.c_size_t * 6), ("private", ctypes.c_size_t),
                    ("peak", ctypes.c_size_t)]
    counters = Counters()
    if not ctypes.windll.psapi.GetProcessMemoryInfo(
            ctypes.c_void_p(int(process._handle)), ctypes.byref(counters), ctypes.sizeof(counters)):
        raise OSError("Private bytes unavailable")
    return counters.private / 1048576


def workers(pid):
    if os.name == "nt":
        # Request only numeric process data for renderers. WebView2 can give
        # the PDF its own renderer in addition to the page's main frame.
        query = """
        $all = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
        $browser = ($all | Where-Object { $_.ParentProcessId -eq APP_PID }).ProcessId
        $all | Where-Object { $_.ParentProcessId -in $browser -and $_.CommandLine -match '--type=renderer' } |
            ForEach-Object { Write-Output "$($_.ProcessId) $($_.PrivatePageCount)" }
        """.replace("APP_PID", str(pid))
        raw = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive",
                                       "-Command", query], timeout=6)
        return {int(pid): int(size) / 1048576 for pid, size in
                re.findall(rb"(?m)^(\d+) (\d+)\r?$", raw)}
    raw = subprocess.check_output(["ps", "-axo", "pid=,comm="], timeout=4)
    found = {}
    for pid in re.findall(rb"(?m)^\s*(\d+)\s+.*WebKit\.WebContent\s*$", raw):
        try:
            found[int(pid)] = footprint(int(pid))
        except OSError:
            pass  # It ended meanwhile, or is another person's.
    return found


class Documents:
    def __init__(self):
        self.status = 0
        self.log = []
        self.before = None
        self.submitted = False

    def observe(self, app, line):
        if line not in ("PDF baseline\n", "PDF loaded\n"):
            return
        try:
            if line == "PDF baseline\n":
                self.before = ({} if os.name=="nt" else workers(app.pid)), private(app)
                return
            shell = private(app)
            after = workers(app.pid)
        except (ValueError, OSError, subprocess.SubprocessError):
            return
        if self.before is None:
            return
        before, base = self.before
        # XPC workers are launched by the system. Refuse ambiguous attribution
        # instead of reporting another window's memory as this document's.
        new = [size for pid, size in after.items() if pid not in before]
        if not new or (os.name != "nt" and len(new) != 1):
            self.log.append("FAIL ambiguous page process\n")
            return
        page = sum(new)
        self.log.extend([f"PDF shell {base:.1f} to {shell:.1f} MiB\n", f"PDF page {page:.1f} MiB\n"])
        self.log.append(("FAIL" if max(shell - base, page) >= 300 else "PASS") + " large memory\n")

    def finish(self, status, log):
        self.log.extend(log)
        if status or "PASS clean quit\n" not in log or "PASS journey complete\n" not in log:
            self.status = 1
