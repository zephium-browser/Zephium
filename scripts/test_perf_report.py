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


class SceneMemory(unittest.TestCase):
    def test_two_front_cards_in_different_windows_do_not_mask_the_peak(self):
        module = runpy.run_path(str(Path(__file__).with_name("perf-report.py")))
        shell = module["Journey"]()
        with patch.dict(shell.__call__.__globals__, usage=lambda mib: (mib, 0)):
            shell(100, "MEASURE scene profiles")
            shell(120, "MEASURE memory named_window 2 4194304")
            shell(133, "PASS front card")
            shell(160, "MEASURE memory private_window 3 8388608 33554432 67108864 12582912 0")
            shell(175, "PASS front card")
            shell(110, "MEASURE memory windows_closed 1 2097152")
            shell(108, "MEASURE end profiles 0 0 0 0 0 0")
        report = module["scene_report"](shell, module["Journey"]())
        self.assertIn("profiles · private_window · PASS front card", report)
        self.assertIn("| private_window | 3 | 160.00 | 8.00 | 32.00 | 64.00 | 12.00 |", report)
        self.assertIn("| windows_closed | 1 | 110.00 | 2.00 |", report)

    def test_retained_memory_is_measured_independently_of_the_camera(self):
        module = runpy.run_path(str(Path(__file__).with_name("perf-report.py")))
        shell, check = module["Journey"](), module["Journey"]()
        with patch.dict(shell.__call__.__globals__, usage=lambda mib: (mib, 0)):
            for journey in (shell, check):
                journey(100, "MEASURE scene look")
                journey(104, "PASS forty cards")
                if journey is check:
                    journey(120, "MEASURE photo 26-forty-light")
                    journey(147, "MEASURE readback 16777216")
                    journey(135, "MEASURE resumed")
                journey(999, "PASS https://private.invalid/")
                journey(110, "MEASURE end look 4194304 1048576 0 0 0 0")
                self.assertFalse(journey.valid(journey is check))
                journey(105, "PASS journey complete")
                journey(900)
                self.assertTrue(journey.valid(journey is check))
        report = module["scene_report"](shell, check)
        self.assertIn("look · PASS forty cards · 26-forty-light", report)
        self.assertIn("| look | 110.0 | 110.0 | 147.0 | 110.0 |", report)
        self.assertIn("| look | 4.00 | 1.00 |", report)
        self.assertNotIn("private", report)
