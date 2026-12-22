"""Windowless protocol checks. Nothing here opens the browser or grabs pixels."""
from http.client import HTTPConnection
import json
from pathlib import Path
import re
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import measure


class Page(unittest.TestCase):
    def test_only_the_local_page_can_submit_a_bounded_batch(self):
        with measure.fixture() as (port, samples):
            conn = HTTPConnection("127.0.0.1", port, timeout=3)
            self.addCleanup(conn.close)
            conn.request("GET", "/overlay")
            reply = conn.getresponse()
            self.assertIn("connect-src 'self'", reply.headers["Content-Security-Policy"])
            endpoint = re.search(rb"/samples/[a-f0-9]+", reply.read())[0].decode()
            row = [9, 1000, 16.7, False, True, 2, 20, 9, 0, 1.25]
            for path, body, status in [
                ("/samples/not-a-token", [row], 404),
                (endpoint, [row] * 129, 400),
                (endpoint, [row[:-1] + [float("nan")]], 400),
                (endpoint, [row[:3] + ["false"] + row[4:]], 400),
                (endpoint, [row], 204),
            ]:
                conn.request("POST", path, json.dumps(body))
                reply = conn.getresponse()
                reply.read()
                self.assertEqual(reply.status, status)
            self.assertEqual([s["sequence"] for s in samples], [9])


class Output(unittest.TestCase):
    def test_setup_failure_names_the_cause_without_echoing_shell_text(self):
        args = SimpleNamespace(exe=Path("unused"), cycles=1, scale="native")
        with patch.object(measure.subprocess, "Popen") as launch, \
                patch.object(measure.ctypes, "windll", create=True) as win:
            app = launch.return_value.__enter__.return_value
            app.pid = 123
            app.stdout = [b"MEASURE rejected foreground\n", b"MEASURE failed\n"]
            with self.assertRaisesRegex(RuntimeError, "foreground"):
                measure.run(args, Path("."), 1, [], [])
            win.user32.AllowSetForegroundWindow.assert_called_once_with(123)
            app.stdout = [b"MEASURE rejected unexpected data\n", b"MEASURE failed\n"]
            with self.assertRaisesRegex(RuntimeError, "^Overlay measurement rejected$"):
                measure.run(args, Path("."), 1, [], [])

    def test_existing_results_are_preserved_across_reruns(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "ov-native"
            self.assertEqual(measure.output_folder(path), path)
            saved = path / "summary.json"
            saved.write_bytes(b"previous run")
            first, second = measure.output_folder(path), measure.output_folder(path)
            self.assertNotEqual(first, second)
            for child in (first, second):
                self.assertEqual(child.parent, path)
                self.assertEqual(list(child.iterdir()), [])
            self.assertEqual(saved.read_bytes(), b"previous run")
            with self.assertRaises(FileExistsError):
                measure.output_folder(saved)


class Report(unittest.TestCase):
    def setUp(self):
        self.ticks = []
        self.shots = []
        route = [("baseline", 762, 432, "page"), ("in", 2, 432, "gpui"),
                 ("in", 71, 432, "gpui"), ("out", 762, 26, "gpui"), ("out", 762, 432, "page")]
        for i, (phase, x, y, pointer) in enumerate(route):
            state = dict(floating=phase == "in", live=True, presented=True, replaced=False,
                         generation=3, initial_generation=3, cover="none", bounds=[8, 52, 1264, 760],
                         scale=1, page_dpi=1, keyboard="page", gpui_page_focus=True,
                         edge_dip=270 if phase == "in" else 4)
            self.ticks.append(dict(phase=phase, cycle=int(i != 0), input_ms=i * 20,
                                   sample_ms=i * 20 + 20, state=state,
                                   x=x, y=y, pointer=pointer,
                                   frames=[dict(late=None)] if i in (1, 3) else []))
            if i in (1, 3):
                self.shots.extend([dict(phase=phase, file="frame.bmp")] * 2)
        self.page = [dict(at_ms=i * 10, delta_ms=10, sequence=i, hidden=False,
                          moves=i, focus=True) for i in range(11)]

    def report(self):
        return measure.summarize(self.ticks, self.page, self.shots, 1, 1)

    def test_idle_ticks_and_unknown_lateness_are_not_successful_frames(self):
        result = self.report()
        self.assertEqual(result["issues"], [])
        self.assertEqual((result["ticks"], result["draws"], result["unknown_lateness"]), (5, 2, 2))

    def test_direct_page_exit_leaves_card_open_and_window_backgrounded(self):
        for t in self.ticks:
            t["state"]["keyboard"] = "background"
            if t["phase"] == "out":
                t.update(y=432, pointer="page", frames=[])
                t["state"].update(floating=True, edge_dip=270)
        self.shots = [dict(error="Measured window was in the background")] * 6
        self.assertEqual(self.report()["issues"], [
            "1 exit went directly to the page and skipped GPUI hover leave",
            "Measured window was in the background",
        ])

    def test_each_trip_must_restore_the_edge_and_reach_the_page(self):
        second = [dict(t, cycle=2, state=t["state"].copy()) for t in self.ticks[1:]]
        ticks = self.ticks + second
        self.assertIsNone(measure.trip_failure(ticks, 2))
        second[-1]["pointer"] = "unconsumed"
        self.assertIn("2 return move", measure.trip_failure(ticks, 2))
        second[-1]["state"]["edge_dip"] = 270
        self.assertIn("2 hidden sidebar edge", measure.trip_failure(ticks, 2))

    def test_a_draw_alone_cannot_prove_a_card_over_the_page(self):
        self.ticks[2]["x"] = 6
        self.assertIn("card over the page", self.report()["issues"][0])
        self.ticks[1]["x"] = 4
        self.assertIn("missed the hidden sidebar edge", self.report()["issues"][0])

    def test_idle_open_or_close_cannot_pass(self):
        for index in (1, 3):
            frames = self.ticks[index]["frames"]
            self.ticks[index]["frames"] = []
            self.assertIn("without a presentation", self.report()["issues"][0])
            self.ticks[index]["frames"] = frames

    def test_hidden_then_restored_and_stolen_focus_survive_summary(self):
        self.ticks[1]["state"].update(generation=4, keyboard="gpui")
        self.ticks[1]["pointer"] = "page"
        self.page[3].update(hidden=True, delta_ms=None)
        issues = self.report()["issues"]
        for reason in ("Document hidden", "Page hidden", "Page keyboard", "Edge or sidebar"):
            self.assertTrue(any(message.startswith(reason) for message in issues), issues)

    def test_missing_motion_or_page_samples_cannot_pass(self):
        for t in self.ticks[1:3]:
            t["state"]["floating"] = False
        self.page.clear()
        self.shots.clear()
        issues = self.report()["issues"]
        self.assertIn("1 edge hover did not open the card", issues)
        self.assertIn("Incomplete page frame coverage", issues)
        self.assertIn("Too few capture requests", issues)


if __name__ == "__main__":
    unittest.main()
