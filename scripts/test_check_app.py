"""Windowless checks of how the app check reads what the app says."""
import importlib.util
from contextlib import closing, redirect_stdout
import http.client
from io import StringIO
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("check_app", Path(__file__).with_name("check-app.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
quit_check = check.check_quit
import check_native
import start_app


class Native(unittest.TestCase):
    def test_import_retry_has_only_a_repaired_history_to_read(self):
        from contextlib import closing
        with tempfile.TemporaryDirectory() as out:
            history = check.check_import.prepare(Path(out))
            mark = json.loads(history.with_name("Bookmarks").read_text(encoding="utf-8"))
            link, = mark["roots"]["bookmark_bar"]["children"]
            with closing(sqlite3.connect(history)) as db, self.assertRaises(sqlite3.OperationalError):
                db.execute("SELECT * FROM visits")
            check.check_import.repair(history)
            self.assertFalse(history.with_name("Bookmarks").exists())
            with closing(sqlite3.connect(history)) as db:
                rows = db.execute("SELECT urls.url FROM urls JOIN visits ON visits.url = urls.id")
                self.assertEqual(list(rows), [(link["url"],)])

    def test_quit_needs_real_evidence_speed_and_no_surviving_process(self):
        steps = "".join(f"PASS {step}\n" for step in quit_check.required("early"))
        row = quit_check.Result("early", 0, False, .25, steps, elapsed=10.24)
        self.assertTrue(check_native.quit_ok(row, 0))
        self.assertFalse(check_native.quit_ok(row, 1))
        row.elapsed = 10.25
        self.assertFalse(check_native.quit_ok(row, 0))
        row.seconds = 1
        self.assertFalse(check_native.quit_ok(row, 0))
        row.seconds, row.elapsed, row.log = .25, 1, "PASS clean quit\n"
        self.assertFalse(check_native.quit_ok(row, 0))

    def test_press_needs_a_delegate_and_the_page_returning(self):
        log = ["PASS " + name for name in (*check_native.STEPS["notices"], "native complete", "clean quit")]
        self.assertFalse(check_native.verdict("notices", log))
        for line in log:
            self.assertTrue(check_native.verdict("notices", [x for x in log if x != line]))
        self.assertTrue(check_native.verdict("notices", [*log, "FAIL stale"]))
        self.assertTrue(check_native.verdict("banner", log))

    def test_native_fixture_only_releases_the_background_page_for_its_owner(self):
        with tempfile.TemporaryDirectory() as temp:
            world = check.check_windows.World(Path(temp), "quiet" + "a" * 24, "b" * 32)
            site = check_native.fixtures(check.Site, world)
            with check.environment(Path(temp), site_type=site) as env:
                def get(path, headers=None):
                    with closing(http.client.HTTPConnection("127.0.0.1", int(env["ZEPHIUM_CHECK_PORT"]),
                                                            timeout=3)) as connection:
                        connection.request("GET", path, headers=headers or {})
                        response = connection.getresponse()
                        return response.status, response.read()
                self.assertEqual(get("/check/notify")[0], 403)
                self.assertFalse(world.release.is_set())
                self.assertEqual(get("/check/notify", {"X-Check": world.token}), (200, b"ready"))
                self.assertEqual(get("/wait-for-background"), (200, b"ready"))
                self.assertIn(world.mark.encode(), get("/" + world.mark)[1])
                self.assertIn(b"Notification.requestPermission", get("/workflow")[1])
                self.assertIn(b"Walking map", get("/quit/twelve/11")[1])

    @unittest.skipUnless(os.name == "nt", "Windows job objects")
    def test_job_sees_descendant_after_its_parent_exits(self):
        import quit_windows
        code = ("import subprocess,sys; "
                "subprocess.Popen([sys.executable,'-S','-c','import time; time.sleep(20)'],"
                "stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)")
        with quit_windows.tree([sys.executable, "-S", "-c", code], os.environ) as (app, active):
            self.assertEqual(app.wait(timeout=8), 0)
            self.assertEqual(active(), 1)
            app.stdout.close()


class Launch(unittest.TestCase):
    def test_only_checkout_builds_run_and_failures_propagate(self):
        with patch.object(check.subprocess, "check_output", return_value=".git"), \
                patch.object(check, "run", return_value=1) as run:
            for args, profile in (([], "app"), (["--debug"], "debug")):
                with self.subTest(profile=profile), tempfile.TemporaryDirectory() as out, \
                        patch.dict(check.os.environ, {"ZEPHIUM_CHECK_ROOT": out}, clear=True), \
                        patch.object(check.sys, "argv", ["check-app.py", *args]):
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
                      "agent replay", "budget changed", "asked again for the new budget", "agent page runs on Today",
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

    def test_every_part_is_judged_by_its_own_steps_alone(self):
        for part, own in check.PARTS.items():
            with self.subTest(part=part), tempfile.TemporaryDirectory() as out, patch.dict(
                    check.os.environ, {"ZEPHIUM_CHECK_ONLY": part}, clear=True), patch("builtins.print"):
                for name in ("import-partial", "import-retried", "migration-retry",
                             "migration-imported", "voice-listening", "voice-words",
                             "voice-device", "voice-settings", "voice-asked", "documents-card",
                             "documents-after-typing", "documents-restart"):
                    for theme in ("light", "dark"):
                        picture = b"\x89PNG\r\n\x1a\n" + bytes(8) + (1500).to_bytes(4, "big") * 2
                        (Path(out) / f"{name}-{theme}.png").write_bytes(picture)
                steps = check.required_steps(part)
                self.assertLessEqual({"clean quit", "journey complete", *own}, set(steps))
                self.assertNotIn("knowledge corrected", steps)
                log = "PAGE_MS 500\n" + "".join(f"PASS {step}\n" for step in steps)
                self.assertEqual(check.report(Path(out), log, 0, {}, None, camera=False), 0)
                missing = log.replace(f"PASS {steps[-1]}\n", "")
                self.assertEqual(check.report(Path(out), missing, 0, {}, None, camera=False), 1)
        with tempfile.TemporaryDirectory() as out, patch.dict(
                check.os.environ, {"ZEPHIUM_CHECK_ONLY": "plcaes"}, clear=True), patch("builtins.print"):
            log = "PASS clean quit\nPASS journey complete\n"
            self.assertEqual(check.report(Path(out), log, 0, {}, None, camera=False), 1)

    def test_a_page_that_was_to_fail_may_say_so_once(self):
        own = ("view-create: WebKit navigation failure stage=provisional\n"
               "view-create: provisional first-load navigation failed before commit\n")
        ends = "PASS clean quit\nPASS journey complete\n"
        with tempfile.TemporaryDirectory() as out, patch.dict(
                check.os.environ, {"ZEPHIUM_CHECK_ONLY": "everyday"}, clear=True), patch("builtins.print"):
            for log, status in ((own + "PASS failed\n" + ends, 0), (own + ends, 1), (own * 2 + "PASS failed\n" + ends, 1)):
                self.assertEqual(check.report(Path(out), log, 0, {}, None, camera=False), status)

    def test_a_page_nobody_answers_for_is_asked_for_twice_at_most(self):
        own = ("view-create: WebKit navigation failure stage=provisional domain=NSURLErrorDomain code=-1004\n"
               "view-create: provisional first-load navigation failed before commit\n")
        with tempfile.TemporaryDirectory() as out, patch.dict(
                check.os.environ, {"ZEPHIUM_CHECK_ONLY": "across"}, clear=True), patch("builtins.print"):
            ends = "".join(f"PASS {step}\n" for step in check.required_steps("across"))
            for times, status in ((1, 0), (2, 0), (3, 1)):
                self.assertEqual(check.report(Path(out), own * times + ends, 0, {}, None, camera=False), status)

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

class Quit(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def note(self, root):
        product = root / "product"
        product.mkdir()
        path = product / "product-test.sqlite"
        with closing(sqlite3.connect(path)) as db:
            db.executescript("""
                CREATE TABLE user_resources(id, kind, trashed, body);
                CREATE TABLE cards(id, kind);
                CREATE TABLE placements(card, removed);
                INSERT INTO cards VALUES ('walk', '{"Note":"n"}');
                INSERT INTO placements VALUES ('walk', 0);
            """)
            paragraph = {"content": [{"text": "Last coastal walk"}]}
            body = {"content": {"document": {"document": {"content": [paragraph]}}}}
            db.execute("INSERT INTO user_resources VALUES ('n','note',0,?)", (json.dumps(body),))
            db.commit()
        return path

    def test_only_the_saved_note_on_the_canvas_counts(self):
        self.assertFalse(quit_check.saved(self.root))
        path = self.note(self.root)
        self.assertTrue(quit_check.saved(self.root))
        with closing(sqlite3.connect(path)) as db:
            db.execute("UPDATE placements SET removed = 1")
            db.commit()
            self.assertFalse(quit_check.saved(self.root))
            db.execute("UPDATE placements SET removed = 0")
            db.execute("""UPDATE user_resources SET body = '{"title":"Last coastal walk"}'""")
            db.commit()
            self.assertFalse(quit_check.saved(self.root))

    def test_all_requires_every_open_proof_and_the_last_write(self):
        steps = ["open page", "open download", "open recording", "open agent", "open all",
                 "journey complete", "note queued", "clean quit", "note saved", "session closed"]
        log = "".join(f"PASS {step}\n" for step in steps)
        with patch.dict(os.environ, ZEPHIUM_CHECK_ONLY="quit", ZEPHIUM_QUIT_WITH="all"), redirect_stdout(StringIO()):
            self.assertEqual(check.report(self.root, log, 0, {}, None), 0)
            for step in steps:
                short = log.replace(f"PASS {step}\n", "")
                self.assertEqual(check.report(self.root, short, 0, {}, None), 1, step)
            self.assertEqual(check.report(self.root, log + "FAIL timeout\n", 0, {}, None), 1)

    def test_slow_attachment_is_local_and_only_for_downloads(self):
        for kind in ("page", "download", "all"):
            with check.environment(self.root, quit_kind=kind) as env:
                port = int(env["ZEPHIUM_CHECK_PORT"])
                with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=3)) as client:
                    client.request("GET", "/workflow")
                    self.assertEqual(b"iframe" in client.getresponse().read(), kind != "page")
                    client.request("GET", "/journal.txt")
                    reply = client.getresponse()
                    if kind == "page":
                        self.assertEqual(reply.read(), b"Coastal walks")
                    else:
                        self.assertGreater(reply.length, 1000000)
                        self.assertEqual(reply.read(13), b"Coastal walks")
                    reply.close()

    def test_own_profile_and_time_from_journey_even_when_clean_quit_prints_later(self):
        start = subprocess.Popen
        profiles = []

        def fixture(cmd, **kwargs):
            self.assertEqual(cmd, start_app.command("fixture", "--temporary", "--check-app"))
            env = kwargs["env"]
            self.assertNotIn("ZEPHIUM_MODEL_ORIGIN", env)
            self.assertNotIn("ZEPHIUM_CHECK_PART", env)
            self.assertEqual(env["ZEPHIUM_SEARCH_ORIGIN"], "http://127.0.0.1:" + env["ZEPHIUM_CHECK_PORT"])
            root = Path(env["TMP"]) / ("zephium-check-" + env["ZEPHIUM_BUNDLE_CHECK"])
            self.assertTrue(root.is_dir())
            profiles.append(root)
            self.note(root)
            return start([sys.executable, "-S", "-c", """
import time
print("PASS open nothing")
print("PASS note queued")
print("PASS journey complete", flush=True)
time.sleep(.15)
print("PASS clean quit")
"""], **kwargs)

        with patch.dict(os.environ, ZEPHIUM_MODEL_ORIGIN="remote", ZEPHIUM_CHECK_PART="first",
                        ZEPHIUM_BUNDLE_CHECK="unchanged"), patch.object(subprocess, "Popen", fixture):
            for _ in range(2):
                result = quit_check.run("fixture", "nothing", 5, check.environment)
                self.assertFalse(result.failures())
                self.assertGreater(result.seconds, .1)
                self.assertFalse(profiles[-1].exists())
        self.assertNotEqual(*profiles)

    def test_quit_keeps_fixed_prompt_failures_without_addresses(self):
        failures = ["unexpected native prompt - download permission",
                    "journal prompt - file picker",
                    "journal after download permission - pending prompt none"]
        lines = [f"FAIL {failure}" for failure in failures]
        lines.append("FAIL journal prompt - https://example.invalid/private")
        command = [sys.executable, "-S", "-c", f"print({chr(10).join(lines)!r})"]
        with subprocess.Popen(command, stdout=subprocess.PIPE) as app:
            result = quit_check.supervise(app, self.root, "download", 5)
        for failure in failures:
            self.assertIn(f"FAIL {failure}\n", result.log)
            self.assertIn(failure, result.summary())
        self.assertNotIn("example.invalid", result.log)

    def test_early_exit_is_not_a_quit_time_and_stale_session_fails(self):
        (self.root / ".session-test").touch()
        app = subprocess.Popen([sys.executable, "-S", "-c", "print('PASS clean quit')"], stdout=subprocess.PIPE)
        result = quit_check.supervise(app, self.root, "agent", 5)
        self.assertIsNone(result.seconds)
        self.assertFalse(result.hung)
        self.assertIn("missing open agent", result.failures())
        self.assertIn("session closed", result.failures())

    def pair(self, mode, second, *, first_exit=0, limit=5, window="open"):
        start = subprocess.Popen
        children, profiles = [], []
        seen = []

        def fixture(cmd, **kwargs):
            self.assertEqual(cmd, start_app.command("fixture", "--temporary", "--check-app"))
            env = kwargs["env"]
            token = env["ZEPHIUM_BUNDLE_CHECK"]
            self.assertRegex(token, "^[a-f0-9]{32}$")
            self.assertEqual(env["TMP"], env["TEMP"])
            self.assertEqual(env["TMPDIR"], env["TMP"] + "/")
            root = Path(env["TMP"]) / ("zephium-check-" + token)
            profiles.append(root)
            gate = root / "started"
            if not children:
                self.assertEqual(env["ZEPHIUM_QUIT_WITH"], "nothing")
                self.note(root)
                source = """
import os, sys, time
print('PASS open nothing')
print('PASS note queued')
print('PASS journey complete', flush=True)
if sys.argv[2] == 'during':
    while not os.path.exists(sys.argv[1]):
        time.sleep(.01)
print('PASS clean quit')
sys.exit(int(sys.argv[3]))
"""
            else:
                self.assertEqual(env["ZEPHIUM_QUIT_WITH"], "reopen")
                self.assertEqual(profiles[0], root)
                self.assertEqual(children[0].poll() is None, mode == "during")
                self.assertFalse(seen, "checked disk before restarting")
                source = second
            child = start([sys.executable, "-S", "-u", "-c", source, gate, mode, str(first_exit)], **kwargs)
            if children:
                gate.touch()
            children.append(child)
            return child

        saved = quit_check.saved

        def inspect(root):
            seen.append(root)
            self.assertTrue(all(child.poll() is not None for child in children))
            return saved(root)

        with patch.object(subprocess, "Popen", fixture), patch.object(quit_check, "saved", inspect), \
                patch.object(quit_check, "snapshot", return_value="captured"):
            if os.name == "nt":
                with patch("quit_windows.launch_window", return_value=window) as probe:
                    result = quit_check.run("fixture", "nothing", limit, check.environment, mode)
                    for call in probe.call_args_list:
                        self.assertEqual(call.args, (children[1].pid,))
            else:
                result = quit_check.run("fixture", "nothing", limit, check.environment, mode)
        self.assertEqual(len(children), 2)
        self.assertEqual(seen, profiles[:1])
        self.assertFalse(profiles[0].exists())
        return result

    reopened = """
import time
print("PASS window ready", flush=True)
time.sleep(.12)
print("PASS note restored")
print("PASS local page loaded")
print("PASS journey complete")
print("PASS clean quit")
"""

    def test_again_reuses_only_its_pair_and_times_the_window_before_exit(self):
        for mode in ("after", "during"):
            result = self.pair(mode, self.reopened)
            self.assertFalse(result.failures(), result.summary())
            self.assertGreater(result.second.elapsed - result.second.opened, .08)
            self.assertIn("window in", result.summary())
        result = self.pair("after", self.reopened, first_exit=1)
        self.assertIn("exit 1", result.failures())
        self.assertFalse(result.second.failures())

    def test_second_cannot_borrow_the_first_checks_or_just_leave_a_note_on_disk(self):
        for proof in ("note restored", "local page loaded", "clean quit", "window ready"):
            result = self.pair("after", self.reopened.replace("PASS " + proof, ""))
            self.assertIn("second missing " + proof, result.failures())

    def test_second_reports_handover_refusal_and_launch_timeout(self):
        for code, message in ((0, "handed over"), (1, "refused")):
            result = self.pair("during", f"raise SystemExit({code})", window=None)
            self.assertIn(message, result.summary())
            self.assertIn(f"exit {code}", result.summary())
            self.assertIn("waited", result.summary())
        message = "the previous window did not finish closing"
        result = self.pair("during", f"print('Error: {message}'); raise SystemExit(1)", window=None)
        self.assertIn(message, result.summary())

    def test_second_quit_has_its_own_deadline(self):
        with subprocess.Popen([sys.executable, "-S", "-c", "import time; time.sleep(20)"]) as other:
            try:
                result = self.pair("during", self.reopened + "time.sleep(20)", limit=.5)
                self.assertFalse(result.hung)
                self.assertTrue(result.second.hung)
                self.assertIn("second timeout", result.failures())
                self.assertIsNone(other.poll())
            finally:
                other.kill()

    @unittest.skipUnless(os.name == "nt", "Windows window classes")
    def test_only_a_visible_workspace_counts_and_a_busy_dialog_fails(self):
        import quit_windows
        rows = [(1, 2, "GpuiFast::Window", False), (2, 2, "GpuiFast::PlatformWindow", True)]
        with patch.object(quit_windows, "window_rows", return_value=rows):
            self.assertIsNone(quit_windows.launch_window(7))
            rows.append((3, 2, "GpuiFast::Window", True))
            self.assertEqual(quit_windows.launch_window(7), "open")
            rows[-1] = (4, 2, "#32770", True)
            with patch.object(quit_windows, "still_running", return_value=True):
                self.assertEqual(quit_windows.launch_window(7), "still running")
        result = self.pair("during", "import time; time.sleep(20)", window="still running")
        self.assertIn("still running shown", result.summary())

    def test_again_restarts_every_run(self):
        for args, mode in [(["--again"], "after"), (["--again", "during"], "during")]:
            argv = ["quit-loop", sys.executable, "--runs", "2", "--with", "nothing", *args]
            row = quit_check.Result("nothing", 0, False, 1, "")
            with patch.object(sys, "argv", argv), redirect_stdout(StringIO()), \
                    patch.object(quit_check, "run", return_value=row) as run:
                self.assertEqual(quit_check.main(check.environment), 1)
                self.assertEqual([c.kwargs["again"] for c in run.call_args_list], [mode, mode])

    def test_during_never_turns_an_early_exit_into_a_successful_after_run(self):
        start = subprocess.Popen

        def fixture(cmd, **kwargs):
            return start([sys.executable, "-S", "-c", "print('PASS journey complete later')"], **kwargs)

        with patch.object(subprocess, "Popen", side_effect=fixture) as calls:
            result = quit_check.run("fixture", "nothing", 5, check.environment, "during")
        calls.assert_called_once()
        self.assertIn("first ended before a start during quit", result.failures())

    def test_quit_timing_is_one_fixed_line_even_on_failure(self):
        timing = ("Browser shutdown total 11234ms windows 4ms pending 0ms pages 111ms writers 20ms "
                  "record 0ms jobs 0ms migration 0ms history 0ms services 0ms zoom 0ms erasure 0ms "
                  "controllers 20ms engine processes 11000ms handles 25ms cleanup 30ms downloads 0ms "
                  "product 1ms protection 0ms store 20ms marker 1ms updates 0ms diagnostics 0ms "
                  "temporary 0ms release 2ms listener 0ms")
        failure = "Download staging remove directory failed (errno 66)"
        lines = ["PASS journey complete", failure, failure + " /private/name",
                 failure.replace("remove directory", "private"), timing, timing.replace("writers", "private"),
                 timing.replace("25ms", "25ms extra"), timing + " https://private.invalid/"]
        command = [sys.executable, "-S", "-c", f"print({chr(10).join(lines)!r}); raise SystemExit(1)"]
        with subprocess.Popen(command, stdout=subprocess.PIPE) as app:
            result = quit_check.supervise(app, self.root, "page", 5)
        self.assertEqual(result.summary().count(timing), 1)
        self.assertEqual(result.log.count("Download staging"), 1)
        self.assertIn(failure + "\n", result.log)
        self.assertEqual(result.log.count("Browser shutdown"), 1)
        self.assertIn("exit 1", result.summary())

    def test_timeout_captures_before_ending_only_the_child(self):
        said = "Browser shutdown incomplete during engine processes"
        command = [sys.executable, "-S", "-c",
                   f"import time; print('PASS journey complete\\n{said}', flush=True); time.sleep(20)"]
        with subprocess.Popen(command, stdout=subprocess.DEVNULL) as other, subprocess.Popen(command, stdout=subprocess.PIPE) as app:
            try:
                def capture(process, root, kind, log):
                    self.assertIs(process, app)
                    self.assertIsNone(process.poll())
                    raise OSError("no space")

                with patch.object(quit_check, "snapshot", side_effect=capture) as witness:
                    result = quit_check.supervise(app, self.root, "page", .1)
                witness.assert_called_once()
                self.assertTrue(result.hung)
                self.assertIsNone(result.seconds)
                self.assertIsNotNone(app.poll())
                self.assertIsNone(other.poll())
                self.assertIn("capture failed", result.summary())
                self.assertIn(said, result.summary())
            finally:
                app.kill()
                other.kill()

    def test_a_slow_start_is_not_a_hang(self):
        command = [sys.executable, "-S", "-c", "import time; time.sleep(20)"]
        with subprocess.Popen(command, stdout=subprocess.PIPE) as app:
            try:
                with patch.object(quit_check, "REACH", .1), patch.object(quit_check, "snapshot") as witness:
                    result = quit_check.supervise(app, self.root, "page", 5)
                witness.assert_not_called()
                self.assertFalse(result.hung)
                self.assertIn("quit not reached", result.failures())
            finally:
                app.kill()

    def test_round_robin_and_table_leave_untimed_runs_out_of_median(self):
        args = ["quit-loop", sys.executable, "--runs", "5", "--with", "page,all", "--limit", "3"]
        def run(exe, kind, limit, environment):
            self.assertEqual(limit, 3)
            return quit_check.Result(kind, 0, False, 1, "")
        out = StringIO()
        with patch.object(sys, "argv", args), redirect_stdout(out), patch.object(quit_check, "run", run):
            self.assertEqual(quit_check.main(check.environment), 1)
        self.assertEqual([r.split()[1] for r in out.getvalue().splitlines()[:5]], ["page", "all"] * 2 + ["page"])
        rows = {"page": [(False, 1), (False, None), (True, None), (False, 3)]}
        self.assertEqual(list(quit_check.table(rows))[1].split(), ["page", "4", "3", "1", "2.000s", "3.000s"])

    @unittest.skipUnless(os.name == "nt", "Windows dump and lock ownership")
    def test_windows_snapshot_of_own_waiting_process(self):
        import quit_windows
        source = """
import msvcrt, sys, time
with open(sys.argv[1], 'w+b') as lock:
    msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
    print('ready', flush=True)
    time.sleep(30)
"""
        lock = self.root / ".store-lock"
        with subprocess.Popen([sys.executable, "-S", "-c", source, lock], stdout=subprocess.PIPE) as app:
            try:
                self.assertEqual(app.stdout.readline().strip(), b"ready")
                self.assertIn(str(app.pid), quit_windows.children(os.getpid()))
                quit_windows.capture(app, self.root, self.root)
                state = (self.root / "state.txt").read_text(encoding="utf-8")
                self.assertIn("held by child yes", state)
                self.assertIn("Wait ", state)
                self.assertNotIn("failed", state)
                with (self.root / "process.dmp").open("rb") as dump:
                    header = dump.read(32)
                self.assertEqual(header[:4], b"MDMP")
                self.assertEqual(int.from_bytes(header[24:32], "little") & 0x1060, 0x1060)
            finally:
                app.kill()
        self.assertEqual(quit_windows.lock_state(lock, app.pid), "free")


if __name__ == "__main__":
    unittest.main()
