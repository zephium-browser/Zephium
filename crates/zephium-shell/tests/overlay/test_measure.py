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
        self.page = []
        for phase, positions in (("baseline", [0] * 5), ("in", [.2, .6, .9] + [1] * 6),
                                 ("out", [1, .8, .4, .1] + [0] * 6)):
            for step, progress in enumerate(positions):
                i = len(self.ticks)
                moving = 0 < progress < 1
                card = progress > 0
                state = dict(floating=phase == "in" or (phase == "out" and step == 0),
                             live=True, presented=True, replaced=False, progress=progress,
                             generation=3, initial_generation=3, cover="none", bounds=[8, 52, 1264, 760],
                             scale=1, page_dpi=1, keyboard="gpui" if card else "page",
                             card_focus=card, gpui_page_focus=not card, moving=moving,
                             edge_dip=270 * progress if card else 4)
                frames = []
                if moving or (phase == "in" and step == 3) or (phase == "out" and step == 4):
                    frames.append(dict(late=None, draw_ms=step + 1, start_ms=i * 20,
                                       end_ms=i * 20 + 10, refresh_ms=20))
                self.ticks.append(dict(phase=phase, cycle=int(phase != "baseline"), input_ms=i * 20,
                                       sample_ms=i * 20 + 20, state=state,
                                       x=(2 if step == 0 else 31) if phase == "in" else 762,
                                       y=432, pointer="gpui" if phase == "in" else "page",
                                       frames=frames))
                if moving and step in (1, 2):
                    self.shots.append(dict(phase=phase, file="frame.bmp", tick=step,
                                           start_ms=i * 20 + 11, end_ms=i * 20 + 13))
                self.page.append(dict(at_ms=i * 20 + 5, delta_ms=20, sequence=i, hidden=False,
                                      moves=i, focus=not card))
        self.entering = [t for t in self.ticks if t["phase"] == "in"]
        self.leaving = [t for t in self.ticks if t["phase"] == "out"]

    def report(self):
        return measure.summarize(self.ticks, self.page, self.shots, 1, 1)

    def test_idle_ticks_and_unknown_lateness_are_not_successful_frames(self):
        result = self.report()
        self.assertEqual(result["issues"], [])
        self.assertEqual((result["ticks"], result["draws"], result["unknown_lateness"]), (24, 8, 8))
        self.assertEqual([(r["draws"], r["page_frames"], r["worst_draw_ms"])
                          for r in result["slides"]], [(4, 4, 4), (4, 4, 5)])

    def test_direct_page_exit_leaves_card_open_and_window_backgrounded(self):
        for t in self.ticks:
            t["state"]["keyboard"] = "background"
            if t["phase"] == "out":
                t.update(y=432, pointer="page", frames=[])
                t["state"].update(floating=True, edge_dip=270)
        self.shots = [dict(error="Measured window was in the background")] * 6
        self.assertEqual(self.report()["issues"], [
            "1 direct page move did not close the card",
            "Measured window was in the background",
        ])

    def test_each_trip_must_restore_the_edge_and_reach_the_page(self):
        second = [dict(t, cycle=2, state=t["state"].copy()) for t in self.entering + self.leaving]
        ticks = self.ticks + second
        self.assertIsNone(measure.trip_failure(ticks, 2))
        second[-1]["pointer"] = "unconsumed"
        self.assertIn("2 return move", measure.trip_failure(ticks, 2))
        second[-1]["state"]["edge_dip"] = 270
        self.assertIn("2 hidden sidebar edge", measure.trip_failure(ticks, 2))

    def test_a_draw_alone_cannot_prove_a_card_over_the_page(self):
        for t in self.entering[1:]:
            t["x"] = 6
        self.assertIn("card over the page", self.report()["issues"][0])
        self.entering[0]["x"] = 4
        self.assertIn("missed the hidden sidebar edge", self.report()["issues"][0])

    def test_idle_open_or_close_cannot_pass(self):
        for trip in (self.entering, self.leaving):
            frames = [t["frames"] for t in trip]
            for t in trip:
                t["frames"] = []
            self.assertIn("without a presentation", self.report()["issues"][0])
            for t, saved in zip(trip, frames):
                t["frames"] = saved

    def test_page_crossing_must_be_direct_and_delivered_once(self):
        leave = self.leaving[0]
        for y, pointer, issue in [(26, "gpui", "missed the live page"),
                                  (432, "gpui", "exactly once"), (432, "duplicate", "exactly once")]:
            leave.update(y=y, pointer=pointer)
            self.assertIn(issue, self.report()["issues"][0])

    def test_snap_with_later_draws_is_not_a_slide(self):
        for t in self.entering:
            t["state"].update(moving=False, edge_dip=270, progress=1)
        self.assertIn("missing intermediate", self.report()["issues"][0])

    def test_stalled_frame_and_late_work_are_reported_separately(self):
        self.entering[1]["frames"][0].update(late=True, end_ms=150)
        slide = self.report()["slides"][0]
        self.assertEqual((slide["late"], slide["long_intervals"]), (1, 1))
        self.assertIn("1 in missed slide budget", self.report()["issues"])

    def test_page_samples_only_at_rest_and_delayed_captures_do_not_pass(self):
        self.page = [s for s in self.page if not 100 <= s["at_ms"] <= 170]
        for shot in self.shots:
            shot["end_ms"] += 500
        issues = self.report()["issues"]
        self.assertIn("1 in missing page frames during motion", issues)
        self.assertIn("No mid-slide capture for in", issues)

    def test_keyboard_must_return_to_the_same_page(self):
        self.leaving[-1]["state"]["keyboard"] = "gpui"
        self.assertIn("Unexpected settled Windows keyboard owner", self.report()["issues"])

    def test_slow_page_while_gpui_meets_budget(self):
        self.page[6]["at_ms"] += 12
        self.assertIn("1 in page missed a refresh during motion", self.report()["issues"])

    def test_document_cannot_take_focus_mid_slide(self):
        self.page[8]["focus"] = True
        self.assertIn("Unexpected document focus", self.report()["issues"])

    def test_hidden_then_restored_and_stolen_focus_survive_summary(self):
        self.ticks[1]["state"].update(generation=4, keyboard="gpui")
        self.entering[0]["pointer"] = "page"
        self.page[3].update(hidden=True, delta_ms=None)
        issues = self.report()["issues"]
        for reason in ("Document hidden", "Page hidden", "Page keyboard", "Edge or sidebar"):
            self.assertTrue(any(message.startswith(reason) for message in issues), issues)

    def test_missing_motion_or_page_samples_cannot_pass(self):
        for t in self.entering:
            t["state"]["floating"] = False
        self.page.clear()
        self.shots.clear()
        issues = self.report()["issues"]
        self.assertIn("1 edge hover did not open the card", issues)
        self.assertIn("Incomplete page frame coverage", issues)
        self.assertIn("Too few capture requests", issues)


if __name__ == "__main__":
    unittest.main()
