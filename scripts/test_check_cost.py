import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check_cost


class CostTests(unittest.TestCase):
    def verdict(self, *weights, whole=True):
        cases = [(f"part{i}", None, "rest", f"case {i}", 100) for i in range(len(weights))]
        found = [({} if weight is None else {"rest": weight}, whole) for weight in weights]
        with (tempfile.TemporaryDirectory() as out, mock.patch.object(check_cost, "CASES", cases),
              mock.patch.object(check_cost, "start", side_effect=found)):
            return check_cost.run("zephium", Path(out), {})

    def test_too_heavy_or_missing_fails_and_is_named(self):
        line, failures = self.verdict(99, 101)
        self.assertIn("case 0 99 MiB", line)
        self.assertEqual(failures, ["heavy at rest, case 1"] if sys.platform == "darwin" else [])
        self.assertEqual(self.verdict(None)[1], ["missing weight at rest, case 0"])
        self.assertEqual(self.verdict(50, whole=False)[1], ["missing weight at rest, case 0"])

    @unittest.skipUnless(sys.platform == "darwin", "the variable is the Mac's")
    def test_it_starts_with_what_a_person_s_start_gives_it(self):
        env = check_cost.as_opened({"PATH": "/bin"})
        self.assertEqual(env, {"PATH": "/bin", "MallocLargeCache": "0"})


if __name__ == "__main__":
    unittest.main()
