"""Windowless checks of how the app check reads what the app says."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("check_app", Path(__file__).with_name("check-app.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


class Launch(unittest.TestCase):
    def test_only_checkout_builds_run_and_failures_propagate(self):
        with tempfile.TemporaryDirectory() as out, patch.dict(
                check.os.environ, {"ZEPHIUM_CHECK_ROOT": out}, clear=True), \
                patch.object(check.subprocess, "check_output", return_value=".git"), \
                patch.object(check, "run", return_value=1) as run:
            for args, profile in (([], "app"), (["--debug"], "debug")):
                with self.subTest(profile=profile), patch.object(check.sys, "argv", ["check-app.py", *args]):
                    self.assertEqual(check.main(), 1)
                    self.assertEqual(run.call_args.args[0].parent, check.ROOT / "target" / profile)
                    self.assertTrue(run.call_args.kwargs["windows"])
            with patch.object(check.sys, "argv", ["check-app.py", "--debug", "../other"]):
                with self.assertRaises(SystemExit):
                    check.main()
            self.assertEqual(run.call_count, 2)


class Log(unittest.TestCase):
    def test_partial_runs_require_their_own_steps_and_a_clean_exit(self):
        cases = {
            "browse": ("loopback address", "address card", "typed address went straight to the page",
                       "document ready", "page kept the canvas", "open page",
                       "same page from address and card", "link", "window", "grouped children"),
            "agent": ("not set up", "host permission", "model waiting", "answer complete",
                      "adjustment settled", "agent refused", "agent allowed", "agent paused",
                      "agent replay", "budget changed", "opening rewritten", "agent page runs on Today",
                      "agent page released on Today"),
            "workflow": ("workflow page", "download permission", "picker ready", "piece captured",
                         "recording", "grab preview", "workflow review", "workflow saved",
                         "workflow run", "download refused"),
        }
        for part, steps in cases.items():
            with self.subTest(part=part), tempfile.TemporaryDirectory() as out, patch.dict(
                    check.os.environ, {"ZEPHIUM_CHECK_ONLY": part}, clear=True), patch("builtins.print"):
                def verdict(log):
                    return check.report(Path(out), log, 0, {}, None, camera=False)
                log = "PASS clean quit\nPASS journey complete\n" + "".join(f"PASS {s}\n" for s in steps)
                if part == "browse":
                    self.assertEqual(verdict(log), 1)
                    log += "PAGE_MS 500\n"
                self.assertEqual(verdict(log), 0)
                self.assertEqual(verdict(log.replace(f"PASS {steps[-1]}\n", "")), 1)
                self.assertEqual(verdict(log.replace("PASS clean quit\n", "")), 1)
                if part == "agent":
                    check.os.environ["ZEPHIUM_MODEL_ORIGIN"] = "configured"
                    self.assertEqual(verdict(log.replace("PASS not set up\n", "")), 0)

    def test_a_long_line_leaves_the_next_one_whole(self):
        for length in (0, 505, 506, 507, 600, 5000):
            for end in (b"\n", b"\r\n", b""):
                said = check.cut(b"SEEN " + b"x" * length + end) + check.cut(b"FAIL typing\n")
                self.assertEqual(said.splitlines()[-1], "FAIL typing")
                self.assertTrue(all(len(line) < 512 for line in said.splitlines()))

    def test_press_requires_the_outcomes_without_full_run_measurements(self):
        from tempfile import TemporaryDirectory
        from unittest.mock import patch

        steps = ("clean quit", "journey complete", "confirm", "Discarded", "Kept",
                 "prompt", "Skipped", "Cliffs", "link", "window", "grouped children",
                 "two pages", "second page in use", "press in the second page", "a press moves the field")
        log = "".join(f"PASS {step}\n" for step in steps)
        with TemporaryDirectory() as folder, patch.dict(check.os.environ, ZEPHIUM_CHECK_ONLY="press"):
            out = Path(folder)
            for theme in ("light", "dark"):
                (out / f"page-{theme}.png").write_bytes(
                    b"\x89PNG\r\n\x1a\n" + bytes(8) + (1500).to_bytes(4, "big") + (1).to_bytes(4, "big")
                )
            self.assertEqual(check.report(out, log, 0, {}, None), 0)
            for step in ("link", "window", "grouped children", "a press moves the field"):
                self.assertEqual(check.report(out, log.replace(f"PASS {step}\n", ""), 0, {}, None), 1)
            self.assertEqual(check.report(out, log + "FAIL another window is in front\n", 0, {}, None), 1)
            self.assertIn("another window is in front", (out / "result.md").read_text(encoding="utf-8"))

if __name__ == "__main__":
    unittest.main()
