import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from run import MIB, QA, bundle, footprint, violations


class FrameMemoryTests(unittest.TestCase):
    def test_graphics_uses_dirty_bytes_across_mapped_and_unmapped_rows(self):
        sample = """
         100  2  3  1  Untagged (graphics)
          50  0  0  1  Owned physical footprint (unmapped) (graphics)
         200  0  0  3  WebKit Malloc
           phys_footprint: 350
           phys_footprint_peak: 500
        """
        self.assertEqual(footprint(sample), {"bytes": 350, "graphics": 150})
        self.assertEqual(footprint(sample.replace("350\n", "350 bytes\n"))["bytes"], 350)
        for malformed in (sample.replace("50  0", "50 MiB  0"),
                          sample.replace("(graphics)", "(other)"),
                          sample.replace("phys_footprint:", "phys_footprint_peak:")):
            with self.assertRaises(ValueError):
                footprint(malformed)

    def test_incomplete_or_reordered_samples_are_refused(self):
        with self.assertRaises(ValueError):
            violations([])
        with self.assertRaises(ValueError):
            violations([{"step": 0}] * 54)

    def test_each_budget_and_repeated_batches(self):
        rows = [{"step": i, "bytes": (250 if i == 0 else 400) * MIB,
                 "graphics": 80 * MIB} for i in range(54)]
        self.assertEqual(violations(rows), [])
        rows[0]["bytes"] += 1
        rows[0]["graphics"] += 1
        rows[23]["bytes"] += 1
        self.assertEqual(len(violations(rows)), 3)
        for i, row in enumerate(rows[24:]):
            row["bytes"] = (300 + i // 10) * MIB
        self.assertEqual(len(violations(rows)), 4)
        for row in rows[24:34]:
            row["bytes"] = 310 * MIB
        for row in rows[44:]:
            row["bytes"] = 306 * MIB
        self.assertEqual(len(violations(rows)), 4)

    def test_only_the_signed_instrumented_build_is_accepted(self):
        with tempfile.TemporaryDirectory() as root, patch("run.subprocess.run") as verify:
            path = Path(root) / "bundle/macos/Zephium Home QA.app"
            exe = path / "Contents/MacOS/zephium-desktop"
            exe.parent.mkdir(parents=True)
            exe.write_bytes(b"release")
            info = path / "Contents/Info.plist"
            def identity(identifier):
                info.write_bytes(plistlib.dumps({"CFBundleIdentifier": identifier,
                                                 "CFBundleExecutable": exe.name}))
            identity("app.zephium")
            with self.assertRaises(ValueError):
                bundle(path)
            verify.assert_not_called()
            identity(QA)
            with self.assertRaises(ValueError):
                bundle(path)
            exe.write_bytes(b"debug ZEPHIUM_FRAME_MEMORY")
            verify.side_effect = OSError("invalid signature")
            with self.assertRaises(OSError):
                bundle(path)
            verify.side_effect = None
            self.assertEqual(bundle(path), exe.resolve())
