"""Windowless checks of how the app check reads what the app says."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("check_app", Path(__file__).with_name("check-app.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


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


if __name__ == "__main__":
    unittest.main()
