"""Exercise the bundle check without installing or launching a browser."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import smoke


class Diagnostics(unittest.TestCase):
    def exercise(self, status, out, err):
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(out), redirect_stderr(err):
            root = Path(tmp)
            marker = root / ".session-test"
            marker.touch()
            pages = []

            def launch(cmd, *, stdout, stderr, **kwargs):
                self.assertEqual(stderr, subprocess.STDOUT)
                if cmd[-1] == "--quit-check":
                    stdout.write(b"quit requested\n")
                    marker.unlink()
                else:
                    pages.append((1, 2, len(pages), cmd[-1]))
                    stdout.write(f"launch {len(pages)}\n".encode())

            with patch.object(smoke, "rows", return_value=pages), \
                    patch.object(subprocess, "Popen") as start, \
                    patch.object(subprocess, "run", side_effect=launch):
                first = start.return_value
                first.poll.return_value = None

                def wait(timeout):
                    first.poll.return_value = status
                    if status:
                        start.call_args.kwargs["stdout"].write(
                            b"Browser shutdown timed out during engine processes\n")
                    return status

                first.wait.side_effect = wait
                start.side_effect = lambda *a, **kw: launch(*a, **kw) or first
                smoke.check("fixture", root, "test")

    def test_failure_reports_all_instances_and_quit_time(self):
        out, err = StringIO(), StringIO()
        with self.assertRaisesRegex(RuntimeError, "ended with 1"):
            self.exercise(1, out, err)
        log = [re.sub(r"^STEP +[\d.]+ s  ", "- ", line) for line in err.getvalue().splitlines()]
        self.assertEqual(log, [
            "launch 1", "- first launch started", "- 1 of 2 cards stored",
            "launch 2", "- second launch handed over", "- 2 of 2 cards stored",
            "- quit asked", "quit requested", "- quit handed over",
            "Browser shutdown timed out during engine processes",
            "- first instance ended with 1",
        ])
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")

    def test_clean_quit_prints_timing_without_diagnostics(self):
        out, err = StringIO(), StringIO()
        self.exercise(0, out, err)
        self.assertEqual(err.getvalue(), "")
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")
