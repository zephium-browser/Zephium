"""Measure the temporary viewer without saving process names, paths or IDs."""
import os
import re
import subprocess


def workers(pid):
    if os.name == "nt":
        # Request only numeric process data for renderers. WebView2 can give
        # the PDF its own renderer in addition to the page's main frame.
        query = """
        $all = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
        $browser = ($all | Where-Object { $_.ParentProcessId -eq APP_PID }).ProcessId
        $all | Where-Object { $_.ParentProcessId -in $browser -and $_.CommandLine -match '--type=renderer' } |
            ForEach-Object { Write-Output "$($_.ProcessId) $($_.WorkingSetSize)" }
        """.replace("APP_PID", str(pid))
        raw = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive",
                                       "-Command", query], timeout=6)
        return {int(pid): int(size) / 1048576 for pid, size in
                re.findall(rb"(?m)^(\d+) (\d+)\r?$", raw)}
    raw = subprocess.check_output(["ps", "-axo", "pid=,rss=,comm="], timeout=4)
    return {int(pid): int(size) / 1024 for pid, size in
            re.findall(rb"(?m)^\s*(\d+)\s+(\d+)\s+.*WebKit\.WebContent\s*$", raw)}


class Documents:
    def __init__(self, memory):
        self.memory = memory
        self.status = 0
        self.log = []
        self.before = None
        self.submitted = False

    def observe(self, app, line):
        if line not in ("PDF baseline\n", "PDF loaded\n"):
            return
        try:
            if line == "PDF baseline\n":
                self.before = ({} if os.name=="nt" else workers(app.pid)), self.memory(app)
                return
            shell = self.memory(app)
            after = workers(app.pid)
        except (ValueError, OSError, subprocess.SubprocessError):
            return
        if self.before is None:
            return
        before, base = self.before
        # XPC workers are launched by the system. Refuse ambiguous attribution
        # instead of reporting another window's memory as this document's.
        new = [rss for pid, rss in after.items() if pid not in before]
        if not new or (os.name != "nt" and len(new) != 1):
            self.log.append("FAIL ambiguous page process\n")
            return
        page = sum(new)
        self.log.extend([f"PDF shell {shell:.1f} MiB\n", f"PDF page {page:.1f} MiB\n"])
        self.log.append(("FAIL" if max(shell - base, page) >= 300 else "PASS") + " large memory\n")

    def finish(self, status, log):
        self.log.extend(log)
        if status or "PASS clean quit\n" not in log or "PASS journey complete\n" not in log:
            self.status = 1
