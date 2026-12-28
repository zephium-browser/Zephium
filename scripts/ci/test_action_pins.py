"""Exercise the pin checker on temporary workflows without running any actions."""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

CHECKER = Path(__file__).with_name('check_action_pins.rb')
SHA = 'a' * 40
DIGEST = 'sha256:' + 'b' * 64
WORKFLOW = f"""\
on: push
jobs:
  build:
    runs-on: ubuntu-latest
    container: example/build@{DIGEST}
    steps:
      - uses: ./.github/actions/setup
      - uses: example/tools/build@{SHA} # v1.2.3
  test:
    runs-on: ubuntu-latest
    container:
      image: example/test@{DIGEST}
    services:
      db:
        image: example/db@{DIGEST}
    steps:
      - run: echo test
"""


def check(workflow):
    # The checker discovers workflows relative to its own location.
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        checker = root / 'scripts/ci' / CHECKER.name
        checker.parent.mkdir(parents=True)
        shutil.copyfile(CHECKER, checker)
        path = root / '.github/workflows/example.yml'
        path.parent.mkdir(parents=True)
        path.write_text(workflow)
        return subprocess.run(['ruby', str(checker)], cwd=root, text=True, capture_output=True)


class ActionPinTests(unittest.TestCase):
    def test_pinned_actions_images_and_local_actions_are_allowed(self):
        result = check(WORKFLOW)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_external_actions_require_a_full_commit_and_version_comment(self):
        for ref, reason in [
            ('v1 # v1.2.3', 'full commit SHA'),
            (SHA[:7] + ' # v1.2.3', 'full commit SHA'),
            (SHA, '`# vX.Y.Z` comment'),
            (SHA + ' # latest', '`# vX.Y.Z` comment'),
        ]:
            with self.subTest(ref=ref):
                result = check(WORKFLOW.replace(f'{SHA} # v1.2.3', ref))
                self.assertEqual(result.returncode, 1, result.stdout or result.stderr)
                self.assertIn(reason, result.stderr)

    def test_job_containers_and_services_require_digests(self):
        for image in ['example/build', 'example/test', 'example/db']:
            with self.subTest(image=image):
                result = check(WORKFLOW.replace(f'{image}@{DIGEST}', f'{image}:latest'))
                self.assertEqual(result.returncode, 1, result.stdout or result.stderr)
                self.assertIn(f'not pinned to a digest: {image}:latest', result.stderr)
