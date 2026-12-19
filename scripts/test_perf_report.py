"""Drive the measurement protocol with a small console process."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

measure = runpy.run_path(str(Path(__file__).with_name("perf-report.py")))["measure"]


class Diagnostics(unittest.TestCase):
    def exercise(self, ending, out, err, terminal="clean"):
        program = """
import sys
print("before interactive")
print("MEASURE interactive")
print("MEASURE ready", flush=True)
assert input() == "quit"
print("MEASURE", sys.argv[1], flush=True)
print("after clean")
print("shutdown reason", file=sys.stderr)
""" + ending
        start = subprocess.Popen

        def fixture(cmd, **kwargs):
            return start([sys.executable, "-c", program, terminal], **kwargs)

        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(out), redirect_stderr(err), \
                patch.object(subprocess, "Popen", fixture):
            measure(Path(tmp), "smoke")

    def test_explicit_failure_prints_the_reason_during_teardown(self):
        out, err = StringIO(), StringIO()
        with self.assertRaisesRegex(RuntimeError, "Measurement failed"):
            self.exercise("", out, err, terminal="failed")
        self.assertIn("shutdown reason", err.getvalue())
        self.assertNotIn("MEASURE", err.getvalue())
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")

    def test_late_failure_preserves_both_streams_without_protocol_lines(self):
        out, err = StringIO(), StringIO()
        with self.assertRaisesRegex(RuntimeError, "exit 1"):
            self.exercise("sys.exit(1)", out, err)
        self.assertIn("before interactive", err.getvalue())
        self.assertIn("after clean", err.getvalue())
        self.assertIn("shutdown reason", err.getvalue())
        self.assertNotIn("MEASURE", err.getvalue())
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")

    def test_success_only_prints_timing(self):
        out, err = StringIO(), StringIO()
        self.exercise("", out, err)
        self.assertEqual(err.getvalue(), "")
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")
