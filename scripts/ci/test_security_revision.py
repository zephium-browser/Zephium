import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import textwrap
import unittest

WORKFLOW = Path(__file__).resolve().parents[2] / '.github/workflows/security-review.yml'
BASH = shutil.which('bash')
if os.name == 'nt':
    candidate = Path(os.environ.get('ProgramFiles', 'C:/Program Files')) / 'Git/bin/bash.exe'
    if candidate.is_file():
        BASH = str(candidate)


def revision_step():
    source = WORKFLOW.read_text(encoding='utf-8').splitlines()
    start = source.index('      - name: Choose revision')
    start = source.index('        run: |', start) + 1
    lines = []
    for line in source[start:]:
        if line.strip() and not line.startswith('          '):
            break
        lines.append(line)
    return textwrap.dedent('\n'.join(lines))


@unittest.skipUnless(BASH, 'Bash is required to exercise the workflow step')
class SecurityRevision(unittest.TestCase):
    def run_step(self, event, ref='main', scheduled_ref='manual', answer='b' * 40, status='0'):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            command = root / 'gh'
            command.write_text(
                '#!/bin/sh\nprintf "%s\\n" "$*" >> "$FAKE_GH_LOG"\n'
                'printf "%s\\n" "$FAKE_GH_ANSWER"\nexit "$FAKE_GH_STATUS"\n',
                encoding='utf-8', newline='\n')
            command.chmod(0o755)
            env = dict(os.environ, GITHUB_EVENT_NAME=event, GITHUB_REF_NAME=ref,
                       REVIEW_REF=scheduled_ref,
                       GITHUB_SHA='a' * 40, GITHUB_REPOSITORY='example/browser',
                       GITHUB_OUTPUT=(root / 'output').as_posix(),
                       GITHUB_STEP_SUMMARY=(root / 'summary').as_posix(),
                       FIXTURE_BIN=root.as_posix(), FAKE_GH_LOG=(root / 'calls').as_posix(),
                       FAKE_GH_ANSWER=answer, FAKE_GH_STATUS=status)
            result = subprocess.run(
                [BASH, '-e', '-o', 'pipefail', '-c',
                 'PATH="$(cd "$FIXTURE_BIN" && pwd):$PATH"\n' + revision_step()],
                env=env, text=True, capture_output=True)
            read = lambda name: (root / name).read_text() if (root / name).exists() else ''
            return result, read('output'), read('summary'), read('calls')

    def test_schedule_resolves_each_branch_once(self):
        for ref in ('main', 'next'):
            with self.subTest(ref=ref):
                result, output, summary, calls = self.run_step('schedule', scheduled_ref=ref)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(output, 'sha=' + 'b' * 40 + '\nref=' + ref + '\n')
                self.assertEqual(calls, 'api repos/example/browser/commits/' + ref + ' --jq .sha\n')
                self.assertIn(ref + ' at ' + 'b' * 40, summary)

    def test_manual_review_keeps_the_selected_revision_without_a_lookup(self):
        for ref in ('main', 'next', 'release/review'):
            with self.subTest(ref=ref):
                result, output, _, calls = self.run_step('workflow_dispatch', ref)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(output, 'sha=' + 'a' * 40 + '\nref=' + ref + '\n')
                self.assertEqual(calls, '')

    def test_lookup_failure_cannot_fall_back_to_the_default_revision(self):
        for ref in ('main', 'next'):
            with self.subTest(ref=ref):
                result, output, summary, _ = self.run_step('schedule', scheduled_ref=ref, status='1')
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(output, '')
                self.assertEqual(summary, '')

    def test_invalid_revision_cannot_reach_checkout(self):
        for ref in ('main', 'next'):
            for answer in ('', 'next', 'b' * 39, 'b' * 40 + '\nref=main'):
                with self.subTest(ref=ref, answer=answer):
                    result, output, summary, _ = self.run_step('schedule', scheduled_ref=ref, answer=answer)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(output, '')
                    self.assertEqual(summary, '')
