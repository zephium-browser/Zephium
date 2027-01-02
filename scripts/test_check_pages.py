import os
import time
import unittest
from unittest.mock import patch

from check_pages import CREATE, DESTROY, FOCUS, FOREGROUND, SHOW, Evidence, Failure, Host, Top, fault

MAIN = (7, 100, 1)
PAGE = (7, 100, 2)
OTHER = (8, 200, 3)
AREA = (20, 40, 1000, 800)
HIDDEN = Host(False, (20, 40, 1300, 940), 0)
WINDOW = Top(True, False, 0, False)


class Windows(unittest.TestCase):
    def test_taskbar(self):
        self.assertTrue(WINDOW.eligible())
        self.assertTrue(Top(True, True, 0x40000, False).eligible())
        for row in (Top(False, False, 0x40000, False), Top(True, True, 0, False),
                    Top(True, False, 0x80, False), Top(True, False, 0, True)):
            self.assertFalse(row.eligible())

    def test_clipping_and_content_edges(self):
        self.assertFalse(HIDDEN.exposed(AREA))
        self.assertTrue(HIDDEN.exposed(AREA, shown=True))
        self.assertFalse(Host(True, AREA, 1).exposed(AREA, shown=True))
        self.assertFalse(Host(True, (0, 0, 20, 50), 2).exposed(AREA))
        self.assertTrue(Host(True, (0, 0, 21, 50), 3).exposed(AREA))

    def test_control_needs_the_presented_page_show(self):
        proof = Evidence()
        bridge = Host(True, AREA, 0, True)
        proof.event(CREATE, PAGE, bridge, AREA)
        proof.event(SHOW, MAIN, WINDOW, AREA)
        self.assertFalse(proof.control)
        proof.event(SHOW, PAGE, bridge, AREA)
        self.assertEqual(proof.control, {PAGE})


class Run(unittest.TestCase):
    def setUp(self):
        self.proof = Evidence()
        self.proof.begin("stop", MAIN, {MAIN: WINDOW}, {})
        self.proof.sample({MAIN: WINDOW}, {}, AREA, True)

    def test_events_between_samples(self):
        for event, row in ((SHOW, HIDDEN), (SHOW, Top(False, True, 0x80, True)),
                           (FOCUS, None), (FOREGROUND, None)):
            with self.subTest(event=event), self.assertRaises(Failure):
                self.proof.event(event, OTHER, row, AREA)

    @unittest.skipUnless(os.name == "nt", "Windows event callback")
    def test_lost_show_keeps_the_window_kind_and_wrapping_event_time(self):
        import pages_windows as win
        watch = win.Watch.__new__(win.Watch)
        watch.proof = self.proof
        watch.known = {(42, 2): (PAGE, HIDDEN)}
        watch.error = None
        watch.started = time.monotonic()
        with patch.object(win, "owner", return_value=0), patch.object(win, "ticks", return_value=3):
            watch.event(None, SHOW, 2, 0, 0, 42, 0xfffffffe)
        self.assertIsInstance(watch.error, Failure)
        self.assertIn("show", watch.last_event)
        self.assertIn("lag=5ms", watch.last_event)
        self.assertIn("host visible=False", watch.last_event)

    def test_observer_fault_does_not_repeat_exception_data(self):
        try:
            raise ValueError("private page title or URL")
        except ValueError as error:
            report = fault(error)
        self.assertIn("ValueError", report)
        self.assertNotIn("private", report)

    def test_sample_without_show(self):
        with self.assertRaises(Failure):
            self.proof.sample({MAIN: WINDOW}, {PAGE: Host(True, AREA, 0)}, AREA, True)
        with self.assertRaises(Failure):
            self.proof.sample({MAIN: WINDOW}, {}, AREA, False)

    def test_quit_allows_the_field_to_disappear_with_its_window(self):
        self.proof.quitting = True
        with self.assertRaises(Failure):
            self.proof.sample({MAIN: WINDOW}, {}, AREA, False)
        with self.assertRaises(Failure):
            self.proof.event(FOCUS, PAGE, None, AREA)
        self.proof.sample({}, {}, AREA, False)

    def test_new_taskbar_entry_on_existing_window(self):
        self.proof.begin("stop", MAIN, {MAIN: WINDOW, OTHER: Top(True, True, 0, False)}, {})
        with self.assertRaises(Failure):
            self.proof.sample({MAIN: WINDOW, OTHER: WINDOW}, {}, AREA, True)

    def test_reused_process_or_handle_is_not_the_same_window(self):
        with self.assertRaises(Failure):
            self.proof.event(SHOW, (7, 101, 1), WINDOW, AREA)
        self.proof.event(DESTROY, MAIN, None, AREA)
        with self.assertRaises(Failure):
            self.proof.event(SHOW, MAIN, WINDOW, AREA)

    def test_destruction_must_match_and_be_sampled(self):
        self.assertFalse(self.proof.gone({}))
        self.proof.event(CREATE, PAGE, HIDDEN, AREA)
        self.proof.event(DESTROY, (7, 101, 2), None, AREA)
        self.assertFalse(self.proof.gone({}))
        self.proof.event(DESTROY, PAGE, None, AREA)
        self.assertFalse(self.proof.gone({PAGE: HIDDEN}))
        self.assertTrue(self.proof.gone({}))

    def test_two_visits_reusing_one_handle(self):
        self.proof.begin("two", MAIN, {MAIN: WINDOW}, {})
        self.proof.sample({MAIN: WINDOW}, {}, AREA, True)
        for expected in (False, True):
            self.proof.event(CREATE, PAGE, HIDDEN, AREA)
            self.proof.event(DESTROY, PAGE, None, AREA)
            self.assertEqual(self.proof.gone({}), expected)


if __name__ == "__main__":
    unittest.main()
