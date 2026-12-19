"""Windowless checks of how the app check reads what the app says."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("check_app", Path(__file__).with_name("check-app.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


class Log(unittest.TestCase):
    def test_a_long_line_leaves_the_next_one_whole(self):
        for length in (0, 505, 506, 507, 600, 5000):
            for end in (b"\n", b"\r\n", b""):
                said = check.cut(b"SEEN " + b"x" * length + end) + check.cut(b"FAIL typing\n")
                self.assertEqual(said.splitlines()[-1], "FAIL typing")
                self.assertTrue(all(len(line) < 512 for line in said.splitlines()))


if __name__ == "__main__":
    unittest.main()
