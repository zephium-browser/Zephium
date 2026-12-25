"""Regression cases for silent omissions in the native jobs."""
import io
from pathlib import Path
import runpy
import subprocess
import unittest
from unittest.mock import patch

from packages import select

PERF = runpy.run_path(str(Path(__file__).resolve().parents[1] / "perf-report.py"))


class NativeGates(unittest.TestCase):
    def test_removed_member_or_missing_diff_cannot_drop_tests(self):
        members = {"crates/shell": "zephium-shell", "crates/host": "zephium-host",
                   "crates/store": "zephium-store", "xtask": "xtask"}
        for dirs in (None, ["crates/removed"], ["*"]):
            self.assertEqual(select(dirs, members, set()), (["--workspace"], ["--workspace"]))
        graph = {"zephium-shell", "zephium-store", "zephium-host", "third-party"}
        lint, tests = select([], members, graph)
        self.assertEqual(lint, ["--package=zephium-shell"])
        self.assertEqual(set(tests), {"--package=" + name for name in graph if name != "third-party"})
        lint, tests = select(["xtask"], members, graph)
        self.assertIn("--package=xtask", lint)
        self.assertEqual(set(tests), {"--package=" + name for name in members.values()})

    def test_changed_packages_cannot_mask_an_incomplete_shell_graph(self):
        members = {"crates/shell": "zephium-shell", "crates/host": "zephium-host",
                   "crates/store": "zephium-store"}
        graph = set(members.values())
        for directory, package in members.items():
            with self.subTest(missing=package):
                with self.assertRaisesRegex(ValueError, "Incomplete shell dependency graph"):
                    select([directory], members, graph - {package})

    def test_zero_exit_without_interactive_frame_or_clean_shutdown_fails(self):
        with patch.object(subprocess, "Popen") as start:
            app = start.return_value.__enter__.return_value
            app.returncode = 0
            for missing in ("interactive", "ready", "clean"):
                with self.subTest(missing=missing):
                    app.stdout = io.BytesIO(b"".join(
                        f"MEASURE {event}\n".encode() for event in ("interactive", "ready", "clean")
                        if event != missing))
                    with self.assertRaises(RuntimeError):
                        PERF["measure"](Path.cwd(), "smoke")

    def test_one_idle_draw_fails_even_with_a_passing_scene_check(self):
        idle = (180, 110, 8, 1, 60)
        self.assertTrue(PERF["failed"](idle, 320, 0))
        self.assertFalse(PERF["failed"]((180, 110, 8, 0, 60), 320, 0))
        self.assertTrue(PERF["failed"]((180, 110, 8, 0, 60), 0, 0))
