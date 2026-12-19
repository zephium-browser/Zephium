"""Windowless checks of the local network and storage witnesses."""
from contextlib import closing
import http.client
import http.server
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

import check_windows as check


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass


class Witness(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        world = self.world = check.World(Path(folder.name).resolve(), "quiet123", "test")
        self.site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), check.pages(Site, world))
        self.addCleanup(self.site.server_close)
        self.addCleanup(self.site.shutdown)
        threading.Thread(target=self.site.serve_forever, args=(0.02,), daemon=True).start()

    def get(self, path, proxy=None, tunnel=False, control=False, host=None):
        port = self.site.server_port
        with closing(http.client.HTTPConnection("127.0.0.1", proxy or port, timeout=3)) as client:
            if tunnel:
                client.set_tunnel(host or "127.0.0.1", 80 if host else port)
            elif proxy:
                authority = host or f"127.0.0.1:{port}"
                path = f"http://{authority}{path}"
            client.request("GET", path, headers={"X-Check": self.world.token} if control else {})
            response = client.getresponse()
            self.assertEqual(response.status, 200)
            return response.read()

    def test_direct_duplicate_is_visible_even_after_tunnel_and_proxy_hits(self):
        world = self.world
        world.proxies = [check.proxy(world, n, self.site.server_port) for n in range(2)]
        try:
            a, b = [p.server_port for p in world.proxies]
            self.get("/quiet123/private", a)
            self.get("/quiet123/picture.png", a, tunnel=True)
            self.get("/quiet123/favicon.ico", a)
            self.get("/quiet123/favicon.ico", b)
            self.get("/quiet123/picture.png")
            self.assertEqual(self.get("/check/routes", control=True), b"1 0 0 1 0 1 1 1 0")
            self.get("/check/stop?proxy=0", control=True)
            self.assertEqual(world.proxies[0].fileno(), -1)
            with self.assertRaises(ConnectionRefusedError):
                # Winsock retries a refused connect before reporting WSAECONNREFUSED.
                # A timeout must still fail this test.
                socket.create_connection(("127.0.0.1", a), timeout=3 if sys.platform == "win32" else 1).close()
            self.get("/broken")
            self.assertEqual(self.get("/check/direct", control=True), b"1")
            self.get("/check/resume?proxy=0", control=True)
            self.get("/quiet123/private", a)
        finally:
            for server in world.proxies:
                server.shutdown()
                server.server_close()

    def test_named_resources_and_separate_https_attempts(self):
        proxy = check.proxy(self.world, 0, self.site.server_port)
        self.addCleanup(proxy.server_close)
        self.addCleanup(proxy.shutdown)
        for i, name in enumerate(check.RESOURCES):
            self.get("/quiet123/" + name, proxy.server_port, tunnel=i == 1, host="private.check.test")
        self.assertEqual(self.get("/check/routes", control=True), b"1 0 0 1 0 0 1 0 0")
        self.get("/state", proxy.server_port, tunnel=True, host="192.0.2.1")
        for host in ("engine.example.com", "engine.example.com", "public.check.test"):
            self.get("/check/forget", control=True)
            self.assertEqual(self.get("/check/heard?proxy=0", control=True), b"")
            with closing(http.client.HTTPConnection("127.0.0.1", proxy.server_port, timeout=3)) as client:
                client.set_tunnel(host, 443)
                with self.assertRaisesRegex(OSError, "502"):
                    client.connect()
            self.assertEqual(self.get("/check/heard?proxy=0", control=True), host.encode())

    def test_form_reports_can_arrive_out_of_order(self):
        self.get("/form/2/3/3/1")
        self.get("/form/2/3/2/0")
        self.assertEqual(self.get("/check/form", control=True), b"(2, 3, 3, 1)")
        self.assertEqual(self.get("/check/routes", control=True), b"0 0 0 0 0 0 0 0 0")

    def test_write_waits_until_drain(self):
        world = self.world
        folder = world.root / "product"
        folder.mkdir(parents=True)
        with closing(sqlite3.connect(folder / "product-sample.sqlite", timeout=1)) as db:
            db.execute("PRAGMA journal_mode=WAL")
            self.assertEqual(self.get("/check/hold?profile=sample", control=True), b"held")
            try:
                db.execute("PRAGMA busy_timeout=0")
                with self.assertRaisesRegex(sqlite3.OperationalError, "locked"):
                    db.execute("BEGIN IMMEDIATE")
            finally:
                world.release.set()
            db.execute("PRAGMA busy_timeout=1000")
            db.execute("BEGIN IMMEDIATE")
            self.assertFalse(world.expired.is_set())

    def lock_files(self, *files):
        original = Path.open

        def locked(path, *args, **kwargs):
            if path in files:
                raise PermissionError("locked")
            return original(path, *args, **kwargs)

        return patch.object(Path, "open", locked)

    @patch.object(sys, "platform", "win32")
    def test_live_scan_reads_past_locks_and_retries_every_path_after_exit(self):
        world = self.world
        first, second, readable = [world.folder / name for name in ("Cookies", "LOCK", "journal")]
        for file in (first, second, readable):
            file.write_bytes(b"clean")
        with self.lock_files(first, second), patch("builtins.print") as seen:
            self.assertEqual(self.get("/check/disk", control=True), b"nothing")
            for file in (first, second):
                self.assertIn(file.name, str(seen.call_args_list))
            readable.write_bytes(world.mark.encode())
            self.assertEqual(world.left(live=True), "check")
        readable.unlink()
        # Even if the directory walk misses them, both exact paths are due.
        world.files = lambda *_: ()
        self.assertEqual(world.left(), "nothing")
        second.write_bytes(world.mark.encode("utf-16-be"))
        with self.lock_files(first):
            self.assertEqual(world.left(), "check unreadable-check")
        second.unlink()
        self.assertEqual(world.left(), "nothing")

    @unittest.skipUnless(sys.platform == "win32", "Windows sharing modes")
    def test_real_exclusive_handle_is_rechecked(self):
        import ctypes
        from ctypes import wintypes

        file = self.world.folder / "Cookies"
        file.write_bytes(self.world.mark.encode())
        create = ctypes.windll.kernel32.CreateFileW
        create.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD,
                           ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
        create.restype = wintypes.HANDLE
        handle = create(str(file), 0x80000000, 0, None, 3, 0, None)
        self.assertNotEqual(handle, wintypes.HANDLE(-1).value)
        try:
            self.assertEqual(self.world.left(live=True), "nothing")
            self.assertEqual(self.world.left(), "unreadable-check")
        finally:
            self.assertTrue(ctypes.windll.kernel32.CloseHandle(wintypes.HANDLE(handle)))
        self.assertEqual(self.world.left(), "check")

    def test_only_live_windows_locks_can_wait(self):
        world = self.world
        file = world.folder / "index"
        file.touch()
        with self.lock_files(file), patch.object(sys, "platform", "darwin"), patch.object(
                check.subprocess, "check_output", return_value=str(world.folder)):
            self.assertEqual(world.left(live=True), "unreadable-check")
        with patch.object(sys, "platform", "win32"), patch.object(Path, "open", side_effect=OSError("I/O")):
            self.assertEqual(world.left(live=True), "unreadable-check")

    @patch.object(sys, "platform", "win32")
    def test_foreground_refusal_fails_once_only_before_the_walk(self):
        _, failures = check.verdict(["PASS first window", check.FRONT_REQUIRED])
        self.assertEqual(failures, ["the check needs the window in front"])
        with patch("builtins.print"):
            _, failures = check.verdict(["PASS first window"])
        self.assertIn("0 of 2 form and question intact", failures)

    def test_private_marker_across_block_boundary(self):
        world = self.world
        # Keep this test entirely within its own temporary directory.
        world.files = lambda kind, place: place.iterdir() if kind == "check" else ()
        self.assertEqual(world.left(), "nothing")
        with (world.folder / "journal").open("wb") as file:
            file.seek(256 * 1024 - 3)
            file.write(world.mark.encode("utf-16-le"))
        self.assertEqual(world.left(), "check")


if __name__ == "__main__":
    unittest.main()
