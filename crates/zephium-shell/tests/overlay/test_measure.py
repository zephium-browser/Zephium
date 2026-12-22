"""Windowless protocol checks. Nothing here opens the browser or grabs pixels."""
from contextlib import redirect_stdout
from http.client import HTTPConnection
import io
import json
from pathlib import Path
import re
import struct
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import measure
from stall_probe import Sampler, StallProbe


class Probe(unittest.TestCase):
    def test_failed_context_read_balances_only_our_suspend(self):
        sampler = SimpleNamespace(tid=lambda h: 12, suspend=Mock(return_value=1),
                                  flags=SimpleNamespace(), control=1, ctx=0,
                                  context=Mock(return_value=False), resume=Mock(return_value=2))
        self.assertIsNone(Sampler.sample(sampler, 123, False))
        sampler.suspend.return_value = 0xFFFFFFFF
        self.assertIsNone(Sampler.sample(sampler, 123, False))
        sampler.resume.assert_called_once_with(123)

    def test_batched_presents_use_epoch_and_exclude_draw_and_end(self):
        with tempfile.TemporaryDirectory() as folder:
            probe = StallProbe(Path(folder))
            end = 1797978968518.375
            rows = [(end + dt, tid, cpu, name, 32, None) for dt, tid, cpu, name in [
                (-81, 1, 0, "earlier"), (-80, 1, 0, "draw"), (-41, 2, 5, "wait"),
                (-40, 1, 15, "driver"), (-1, 2, 5, "wait"), (0, 1, 30, "later")]]
            probe.ring.append((dict(at_ms=end-70, baseline=True, loaded={"0x1": "initial"}), []))
            probe.ring.append((dict(at_ms=end-35, baseline=False, loaded={"0x2": "driver"}), rows))
            probe.tick(dict(phase="in", cycle=1, capture_trip=False, frames=[
                dict(present_ms=30, end_ms=end-80), dict(start_ms=end-60, present_ms=40, end_ms=end),
                dict(present_ms=31, end_ms=end+31)]))
            first, second = map(json.loads, (Path(folder) / "stalls.jsonl").read_text().splitlines())
            self.assertEqual(first["before"], {"draw": 1, "wait": 1})
            self.assertEqual(first["inside"], {"driver": 1, "wait": 1})
            self.assertEqual(first["threads"]["1"][-1], [end-40, 15, "driver+0x20", None])
            self.assertEqual(first["threads"]["2"][-1][1], 5)
            self.assertEqual(first["loaded"], [[end-35, "driver"]])
            self.assertEqual(second["inside"], {"later": 1})

    def test_report_leaves_room_for_output_path_and_failure(self):
        probe = StallProbe(Path("."))
        probe.stalls = 1
        probe.inside.update(str(i) for i in range(50))
        probe.new.update((str(i), "inside") for i in range(50))
        with redirect_stdout(io.StringIO()) as output:
            probe.report()
        self.assertLessEqual(len(output.getvalue().splitlines()), 28)


class Page(unittest.TestCase):
    def test_only_the_local_page_can_submit_a_bounded_batch(self):
        with measure.fixture() as (port, samples):
            conn = HTTPConnection("127.0.0.1", port, timeout=3)
            self.addCleanup(conn.close)
            conn.request("GET", "/overlay")
            reply = conn.getresponse()
            self.assertIn("connect-src 'self'", reply.headers["Content-Security-Policy"])
            endpoint = re.search(rb"/samples/[a-f0-9]+", reply.read())[0].decode()
            row = [9, 1000, 16.7, False, True, 2, 20, 9, 0, 1.25, 0, None, False]
            for path, body, status in [
                ("/samples/not-a-token", [row], 404),
                (endpoint, [row] * 129, 400),
                (endpoint, [row[:9] + [float("nan")] + row[10:]], 400),
                (endpoint, [row[:10] + [-1] + row[11:]], 400),
                (endpoint, [row[:-1] + [float("nan")]], 400),
                (endpoint, [row[:3] + ["false"] + row[4:]], 400),
                (endpoint, [row], 204),
            ]:
                conn.request("POST", path, json.dumps(body))
                reply = conn.getresponse()
                reply.read()
                self.assertEqual(reply.status, status)
            self.assertEqual([s["sequence"] for s in samples], [9])


    def test_only_the_generated_movie_is_served_and_ranges_are_bounded(self):
        with tempfile.TemporaryDirectory() as folder:
            movie = Path(folder) / "motion.mp4"
            measure.write_movie(movie)
            data = movie.read_bytes()
            self.assertLess(len(data), 4 * 1024 * 1024)
            self.assertEqual(data[4:8], b"ftyp")
            self.assertIn(b"avc1", data)
            with measure.fixture(movie) as (port, _):
                conn = HTTPConnection("127.0.0.1", port, timeout=3)
                self.addCleanup(conn.close)
                conn.request("GET", "/overlay")
                reply = conn.getresponse()
                self.assertIn("media-src 'self'", reply.headers["Content-Security-Policy"])
                html = reply.read()
                self.assertIn(b'<video src="/motion.mp4"', html)
                self.assertNotIn(b"<canvas", html)
                for path, region, status in [
                    ("/../motion.mp4", "bytes=0-5", 404),
                    ("/motion.mp4", "bytes=0-1,4-5", 416),
                    ("/motion.mp4", "bytes=5-3", 416),
                    ("/motion.mp4", f"bytes={len(data)}-", 416),
                    ("/motion.mp4", "bytes=5-18", 206),
                    ("/motion.mp4", f"bytes={len(data)-14}-", 206),
                ]:
                    conn.request("GET", path, headers={"Range": region})
                    reply = conn.getresponse()
                    self.assertEqual(reply.status, status)
                    contents = reply.read()
                    if status == 206:
                        self.assertEqual(reply.headers["Content-Type"], "video/mp4")
                        self.assertEqual(contents, data[5:19] if region == "bytes=5-18" else data[-14:])

    def test_video_needs_both_presented_frames_and_advancing_media_time(self):
        page = [dict(at_ms=i * 40, video_frames=31 + i, media_time=(i % 5) / 30,
                     video_error=False) for i in range(12)]
        self.assertIsNone(measure.video_issue(page))
        for change in (dict(video_frames=31), dict(media_time=0), dict(video_error=True),
                       dict(video_frames=0), dict(media_time=None)):
            self.assertTrue(measure.video_issue([dict(s, **change) for s in page]))
        self.assertIn("stalled", measure.video_issue(page[:2] + page[-2:]))


class Stack(unittest.TestCase):
    def setUp(self):
        self.rows = []
        self.samples = []
        for i, (name, pointer, x, y) in enumerate([
            ("edge", "gpui", 2, 129), ("row", "card", 134, 99),
            ("overlap", "tip", 245, 99), ("corner", "card", 231, 85),
            ("extension", "tip", 330, 107), ("agent", "agent", 1120, 121),
            ("retained", "agent", 1120, 121), ("outside", "page", 1001, 61),
            ("released", "page", 1120, 121)
        ]):
            left = i < 5
            state = dict(card=[8, 8, 252, 182, 20] if left else None,
                         tip=[230, 84, 200, 46, 8] if 1 <= i < 5 else None,
                         agent=[1000, 60, 252, 122, 14] if i < 8 else None,
                         masked=i < 8, failed=False, moving=False, floating=left, presented=True,
                         live=True, replaced=False, generation=3, initial_generation=3, cover="none",
                         keyboard="gpui" if left else "page", card_focus=left, gpui_page_focus=not left,
                         bounds=[8, 52, 1264, 760], scale=1, page_dpi=1)
            self.rows.append(dict(target=name, pointer=pointer, x=x, y=y, state=state,
                                  input_ms=i * 200, sample_ms=i * 200 + 160))
            self.samples.append(dict(at_ms=i * 200 + 150, sequence=i, hidden=False, moves=max(0, i - 6), focus=not left))

    def issue(self):
        return measure.stack_issue(self.rows, self.samples, self.rows[0]["state"], False)

    def test_topmost_hit_and_release_are_required(self):
        self.assertIsNone(self.issue())
        for i, wrong in [(2, "card"), (3, "tip"), (4, "page"), (5, "duplicate"),
                         (6, "page"), (7, "agent"), (8, "agent")]:
            row = self.rows[i]
            correct, row["pointer"] = row["pointer"], wrong
            self.assertIn(row["target"], self.issue())
            row["pointer"] = correct
        self.rows[4]["x"] = 250
        self.assertIn("extension", self.issue())

    def test_independent_lifetime_and_focus(self):
        for sample in self.samples:
            sample["moves"] = 0
        self.assertIn("document pointer", self.issue())
        self.rows[6]["state"]["agent"] = None
        self.assertIn("retained", self.issue())
        self.rows[6]["state"]["agent"] = self.rows[5]["state"]["agent"]
        self.rows[5]["state"]["keyboard"] = "gpui"
        self.assertIn("keyboard", self.issue())

    def test_both_crops_must_hide_and_then_restore_real_page_pixels(self):
        width, height = 512, 360
        header = b"BM" + bytes(8) + struct.pack("<IIiiHHI", 54, 40, width, -height, 1, 32, 0)
        dark, page = bytes.fromhex("27201dff"), bytes.fromhex("443619ff")
        shots = []
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            for phase, target in measure.STACK_SHOTS.items():
                sample = next(r["sample_ms"] for r in self.rows if r["target"] == target)
                left = 900 if phase in ("right", "released") else 2
                shots.append(dict(phase=phase, file=phase + ".bmp", client_left=left,
                                  width=width, height=height, start_ms=sample+10, end_ms=sample+30))
                with (folder / (phase + ".bmp")).open("wb") as file:
                    file.write(header.ljust(54, b"\0"))
                    for row in range(height):
                        if phase == "stack" and row < 188:
                            end = 428 if 82 <= row < 128 else 258
                            file.write(dark * end + page * (width - end))
                        elif phase == "right" and 58 <= row < 180:
                            file.write(page * 100 + dark * 252 + page * (width - 352))
                        else:
                            file.write(page * width)
            def check():
                return measure.check_stack_captures(folder, self.rows, shots)

            self.assertIsNone(check())
            (folder / "released.bmp").write_bytes((folder / "right.bmp").read_bytes())
            self.assertIn("agent", check())
            (folder / "stack.bmp").write_bytes((folder / "retained.bmp").read_bytes())
            self.assertIn("stack", check())


class Output(unittest.TestCase):
    def test_setup_failure_names_the_cause_without_echoing_shell_text(self):
        args = SimpleNamespace(exe=Path("unused"), cycles=1, scale="native", baseline_ms=360)
        with patch.object(measure.subprocess, "Popen") as launch, \
                patch.object(measure.ctypes, "windll", create=True) as win:
            app = launch.return_value.__enter__.return_value
            app.pid = 123
            app.stdout = [b"MEASURE rejected foreground\n", b"MEASURE failed\n"]
            with self.assertRaisesRegex(RuntimeError, "foreground"):
                measure.run(args, Path("."), 1, [], [], [])
            win.user32.AllowSetForegroundWindow.assert_called_once_with(123)
            app.stdout = [b"MEASURE rejected unexpected data\n", b"MEASURE failed\n"]
            with self.assertRaisesRegex(RuntimeError, "^Overlay measurement rejected$"):
                measure.run(args, Path("."), 1, [], [], [])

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
                height = 332 if phase == "out" or step >= 5 else 182
                rect = [270 * progress - 262, 8, 262, height, 20] if card else None
                state = dict(card=rect, masked=card, floating=phase == "in" or (phase == "out" and step == 0),
                             live=True, presented=True, replaced=False, progress=progress,
                             generation=3, initial_generation=3, cover="none", bounds=[8, 52, 1264, 760],
                             scale=1, page_dpi=1, keyboard="gpui" if card else "page",
                             card_focus=card, gpui_page_focus=not card, moving=moving,
                             edge_dip=270 * progress if card else 4)
                frames = []
                if moving or (phase == "in" and step in (3, 5)) or (phase == "out" and step == 4):
                    frames.append(dict(late=None, draw_ms=step + 1, start_ms=i * 20,
                                       present_ms=9 - step, work_ms=None, budget_ms=20,
                                       end_ms=i * 20 + 10, refresh_ms=20))
                self.ticks.append(dict(phase=phase, capture_trip=phase != "baseline",
                                       cycle=int(phase != "baseline"), input_ms=i * 20,
                                       resize_ms=i * 20 if phase == "in" and step == 5 else None,
                                       sample_ms=i * 20 + 20, state=state,
                                       x=(2 if step == 0 else 31) if phase == "in" else (762 if card else 80),
                                       y=260 if phase == "in" and step == 7 else 120,
                                       pointer=("gpui" if step == 0 else "card") if phase == "in" else "page",
                                       frames=frames))
                if moving and step in (1, 2):
                    self.shots.append(dict(phase=phase, file="frame.bmp", tick=step,
                                           start_ms=i * 20 + 11, end_ms=i * 20 + 13))
                name = {("in", 3): "open", ("in", 6): "rest", ("out", 6): "closed"}.get((phase, step))
                if name:
                    self.shots.append(dict(phase=name, file=f"{name}.bmp", tick=step,
                                           start_ms=i * 20 + 21, end_ms=i * 20 + 25))
                self.page.append(dict(at_ms=i * 20 + 5, delta_ms=20, sequence=i, hidden=False,
                                      moves=i, focus=not card))
        self.entering = [t for t in self.ticks if t["phase"] == "in"]
        self.leaving = [t for t in self.ticks if t["phase"] == "out"]

    def report(self):
        return measure.summarize(self.ticks, self.page, self.shots, 1, 1)

    def test_idle_ticks_and_unknown_lateness_are_not_successful_frames(self):
        result = self.report()
        self.assertEqual(result["issues"], [])
        self.assertEqual((result["ticks"], result["draws"], result["unknown_lateness"]), (24, 9, 9))
        self.assertEqual([(r["draws"], r["page_frames"], r["worst_draw_ms"])
                          for r in result["slides"]], [(4, 4, 4), (4, 4, 5)])

    def test_only_the_extra_trip_reads_the_screen(self):
        timed = [dict(t, capture_trip=False) for t in self.ticks]
        extra = []
        for t in self.entering + self.leaving:
            frames = [dict(f, start_ms=f["start_ms"] + 380, end_ms=f["end_ms"] + 380)
                      for f in t["frames"]]
            extra.append(dict(t, cycle=2, input_ms=t["input_ms"] + 380,
                              sample_ms=t["sample_ms"] + 380, frames=frames,
                              resize_ms=t["resize_ms"] + 380 if t["resize_ms"] is not None else None))
        page = self.page + [dict(s, sequence=s["sequence"] + 19, at_ms=s["at_ms"] + 380)
                            for s in self.page[5:]]
        shots = [dict(s, start_ms=s["start_ms"] + 380, end_ms=s["end_ms"] + 380)
                 for s in self.shots]
        result = measure.summarize(timed + extra, page, shots, 2, 1)
        self.assertEqual(result["issues"], [])
        self.assertEqual((result["cycles"], result["capture_cycle"], result["timed_draws"]), (1, 2, 9))
        self.assertEqual([s["capture_trip"] for s in result["slides"]], [False, False, True, True])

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

    def test_slow_present_and_delayed_draw_do_not_require_late_work(self):
        frame = self.entering[1]["frames"][0]
        frame.update(late=False, work_ms=2, present_ms=23, end_ms=145)
        slide = self.report()["slides"][0]
        self.assertEqual(slide["late"], 0)
        gap, = slide["gaps"]
        self.assertEqual((gap["interval_budget_ms"], gap["before_draw_ms"], gap["present_ms"]),
                         (30, 10, 23))
        frame.update(start_ms=142, present_ms=1)
        gap, = self.report()["slides"][0]["gaps"]
        self.assertEqual((gap["before_draw_ms"], gap["present_ms"]), (32, 1))
        self.assertIn("1 in missed slide budget", self.report()["issues"])

    def test_captures_require_page_pixels_beside_and_below_but_not_inside(self):
        width, height = 512, 464
        header = b"BM" + bytes(8) + struct.pack("<IIiiHHI", 54, 40, width, -height, 1, 32, 0)
        dark = bytes.fromhex("27201dff")
        page = (bytes.fromhex("443619ff") * 40 + bytes.fromhex("66b2d3ff") * 24) * 8
        row = dark * width
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "rest.bmp"

            def check(beside, below, inside):
                shot = dict(phase="rest", file=path.name, tick=6, width=width, height=height)
                split = (page if inside else row)[:268 * 4] + (page if beside else row)[268 * 4:]
                path.write_bytes(header.ljust(54, b"\0") + row * 50 + split * 288
                                 + (page if below else row) * (height - 338))
                measure.check_captures(path.parent, self.ticks, [shot])
                return shot.get("error")

            self.assertIsNone(check(True, True, False))
            self.assertIn("outside card", check(False, False, False))
            self.assertIn("outside card", check(True, False, False))
            self.assertIn("outside card", check(False, True, False))
            self.assertIn("through card", check(True, True, True))

    def test_page_samples_only_at_rest_and_delayed_captures_do_not_pass(self):
        self.page = [s for s in self.page if not 100 <= s["at_ms"] <= 170]
        for shot in self.shots:
            shot["end_ms"] += 500
        issues = self.report()["issues"]
        self.assertIn("1 in missing page frames during motion", issues)
        self.assertIn("No mid-slide capture for in", issues)

    def test_idle_page_must_survive_both_resting_heights_and_close(self):
        # A healthy controller, moving frames and a working close can all
        # coexist with a blank page on the last commit of a resize.
        width, height = 512, 464
        header = b"BM" + bytes(8) + struct.pack("<IIiiHHI", 54, 40, width, -height, 1, 32, 0)
        dark = bytes.fromhex("27201dff")
        page = bytes.fromhex("443619ff")
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            for name, foot in (("open", 188), ("rest", 338), ("closed", 0)):
                row = dark * 268 + page * (width - 268)
                (path / f"{name}.bmp").write_bytes(header.ljust(54, b"\0") + row * foot
                                                   + page * width * (height - foot))
            shots = [dict(s, width=width, height=height) for s in self.shots
                     if s["phase"] in ("open", "rest", "closed")]
            measure.check_captures(path, self.ticks, shots)
            self.assertFalse(any("error" in shot for shot in shots), shots)
            (path / "closed.bmp").write_bytes((path / "rest.bmp").read_bytes())
            (path / "rest.bmp").write_bytes(header.ljust(54, b"\0") + dark * width * height)
            measure.check_captures(path, self.ticks, shots)
            self.assertNotIn("error", shots[0])
            self.assertIn("missing visible page outside card", shots[1]["error"])
            self.assertIn("former card area", shots[2]["error"])

    def test_resize_requires_a_draw_at_each_height_and_a_settled_capture(self):
        before = next(s for s in self.shots if s["phase"] == "open")
        before["end_ms"] = self.entering[5]["resize_ms"] + 1
        self.assertIn("No settled capture before resize", self.report()["issues"])
        self.shots = [s for s in self.shots if s["phase"] != "rest"]
        self.assertIn("No settled capture after resize", self.report()["issues"])
        self.entering[5]["frames"] = []
        self.assertIn("1 missing presented height change while open", self.report()["issues"])

    def test_resized_content_must_take_input_and_release_the_mask(self):
        resize = self.report()["resizes"][0]
        self.assertEqual((resize["from_dip"], resize["to_dip"], resize["present_ms"]), (182, 332, 10))
        self.entering[7]["pointer"] = "unconsumed"
        self.assertIn("1 extra rows did not receive input", self.report()["issues"])
        self.leaving[-1]["state"]["masked"] = True
        self.assertIn("1 page mask did not follow the card", self.report()["issues"])

    def test_wrong_radius_and_unreached_former_card_area_fail(self):
        self.entering[3]["state"]["card"][4] = 0
        self.assertIn("1 wrong resting card geometry", self.report()["issues"])
        self.entering[3]["state"]["card"][4] = 20
        for t in self.leaving:
            t["x"] = 760
        self.assertIn("1 former card area did not return to the page", self.report()["issues"])

    def test_readback_overlap_does_not_excuse_a_miss(self):
        self.entering[1]["frames"][0]["end_ms"] = 150
        report = self.report()
        self.assertEqual(report["slides"][0]["long_intervals_during_readback"], 1)
        self.assertIn("1 in missed slide budget", report["issues"])
        self.assertIn("1 in slow presentation overlapped screen readback", report["issues"])
        for shot in self.shots:
            shot.update(start_ms=500, end_ms=510)
        self.assertEqual(self.report()["slides"][0]["long_intervals_during_readback"], 0)

    def test_gap_records_where_the_mask_was_reused(self):
        self.entering[0]["state"]["mask_activity"] = [1, 2]
        self.entering[1]["state"]["mask_activity"] = [1, 3]
        self.entering[1]["frames"][0]["end_ms"] += 75
        gap = self.report()["slides"][0]["gaps"][0]
        self.assertEqual((gap["presentation"], gap["mask_before"], gap["mask_after"]),
                         (2, [1, 2], [1, 3]))

    def test_live_document_alone_does_not_prove_playback_during_motion(self):
        for i, sample in enumerate(self.page):
            index = 5 if 5 <= i <= 8 else i
            sample.update(video_frames=index + 1, media_time=index / 30, video_error=False)
        issues = measure.summarize(self.ticks, self.page, self.shots, 1, 1, video=True)["issues"]
        self.assertIn("1 in Video did not advance", issues)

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
