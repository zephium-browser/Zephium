import threading
import unittest
from http.client import HTTPConnection, IncompleteRead

from file_workflows import RESUME_BYTES, create_server


class DownloadTests(unittest.TestCase):
    def setUp(self):
        self.server = create_server()
        self.addCleanup(self.server.server_close)
        worker = threading.Thread(target=self.server.serve_forever, args=(0.05,))
        worker.start()
        self.addCleanup(worker.join)
        self.addCleanup(self.server.shutdown)

    def get(self, name, headers=None):
        client = HTTPConnection(*self.server.server_address, timeout=5)
        self.addCleanup(client.close)
        client.request("GET", f"/{self.server.token}/{name}", headers=headers or {})
        response = client.getresponse()
        self.addCleanup(response.close)
        return response

    def test_restart_sends_the_full_file_even_if_the_client_requests_a_range(self):
        first = self.get("restart")
        self.assertEqual(first.status, 200)
        self.assertIsNone(first.getheader("Accept-Ranges"))
        self.assertIsNone(first.getheader("ETag"))
        with self.assertRaises(IncompleteRead) as interrupted:
            first.read()
        partial = interrupted.exception.partial
        self.assertEqual(partial, RESUME_BYTES[:65536])

        retry = self.get("restart", {"Range": f"bytes={len(partial)}-"})
        self.assertEqual(retry.status, 200)
        self.assertIsNone(retry.getheader("Content-Range"))
        self.assertEqual(retry.read(), RESUME_BYTES)
        self.assertEqual(self.get("restart").read(), RESUME_BYTES)

    def test_restart_does_not_consume_the_resumable_interruption(self):
        with self.assertRaises(IncompleteRead):
            self.get("restart").read()
        invalid = self.get("resumable", {"Range": "bytes=invalid"})
        self.assertEqual(invalid.status, 416)
        with self.assertRaises(IncompleteRead) as interrupted:
            self.get("resumable").read()
        partial = interrupted.exception.partial
        retry = self.get("resumable", {"Range": f"bytes={len(partial)}-"})
        self.assertEqual(retry.status, 206)
        self.assertEqual(partial + retry.read(), RESUME_BYTES)
