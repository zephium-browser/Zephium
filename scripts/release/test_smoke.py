"""Exercise the bundle check without installing or launching a browser."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import sqlite3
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
            store = root / "product"
            store.mkdir()
            db = store / "product-test.sqlite"
            with sqlite3.connect(db) as con:
                con.executescript("""
                    CREATE TABLE live_workspaces(id, day, archived);
                    INSERT INTO live_workspaces VALUES('w', 1, 0);
                    CREATE TABLE cards(id, kind);
                    CREATE TABLE pages(id, url);
                    CREATE TABLE placements(workspace, card, removed, opened);
                    CREATE TABLE field_drafts(slot, workspace, page, body);
                """)
            con.close()
            with sqlite3.connect(root / "meta.sqlite") as con:
                con.execute("CREATE TABLE settings(key, value)")
                con.execute("INSERT INTO settings VALUES('session.windows', ?)",
                            ('[{"slot":0,"scope":{"workspace":"w"},"front":2}]',))
            con.close()
            count = 0

            def launch(cmd, *, stdout, stderr, **kwargs):
                nonlocal count
                self.assertEqual(stderr, subprocess.STDOUT)
                if cmd[-1] == "--quit-check":
                    stdout.write(b"quit requested\n")
                    marker.unlink()
                elif cmd[-1] == "--temporary":
                    marker.touch()
                    first.poll.return_value = None
                else:
                    count += 1
                    with sqlite3.connect(db) as con:
                        con.execute("INSERT INTO cards VALUES(?, json_object('Page', ?))", (count, count))
                        con.execute("INSERT INTO pages VALUES(?, ?)", (count, cmd[-1]))
                        con.execute("UPDATE placements SET opened=0")
                        con.execute("INSERT INTO placements VALUES('w', ?, 0, 1)", (count,))
                    con.close()
                    stdout.write(f"launch {count}\n".encode())

            with patch.object(subprocess, "Popen") as start, \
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
        steps = [line for line in out.getvalue().splitlines() if line.startswith("STEP ")]
        self.assertEqual(len(steps), 7)
        self.assertEqual(err.getvalue().splitlines(), [
            "launch 1", steps[0], steps[1], "launch 2", steps[2], steps[3], steps[4],
            "quit requested", steps[5], "Browser shutdown timed out during engine processes", steps[6],
        ])
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")

    def test_clean_quit_prints_timing_without_diagnostics(self):
        out, err = StringIO(), StringIO()
        self.exercise(0, out, err)
        self.assertEqual(err.getvalue(), "")
        self.assertIn("PASS saved state same", out.getvalue())
        self.assertRegex(out.getvalue(), r"Quit wait \d+ ms")
