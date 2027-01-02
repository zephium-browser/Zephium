import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import textwrap
import unittest

WORKFLOWS = Path(__file__).resolve().parents[2] / '.github/workflows'
BASH = shutil.which('bash')
JQ = shutil.which('jq')
if os.name == 'nt':
    candidate = Path(os.environ.get('ProgramFiles', 'C:/Program Files')) / 'Git/bin/bash.exe'
    if candidate.is_file():
        BASH = str(candidate)


def workflow_script(workflow, step):
    source = (WORKFLOWS / workflow).read_text(encoding='utf-8').splitlines()
    start = source.index('      - name: ' + step)
    start = source.index('        run: |', start) + 1
    lines = []
    for line in source[start:]:
        if line.strip() and not line.startswith('          '):
            break
        lines.append(line)
    return textwrap.dedent('\n'.join(lines))


def run_revision(workflow, step, event, ref='main', scheduled_ref='manual', responses=None):
    answers = {'main': ('b' * 40, '0'), 'next': ('c' * 40, '0')}
    answers.update(responses or {})
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        command = root / 'gh'
        command.write_text(
            '#!/bin/sh\nprintf "%s\\n" "$*" >> "$FAKE_GH_LOG"\n'
            'case "$*" in\n'
            '  "api repos/example/browser/commits/main --jq .sha")\n'
            '    printf "%s\\n" "$FAKE_GH_MAIN_ANSWER"; exit "$FAKE_GH_MAIN_STATUS" ;;\n'
            '  "api repos/example/browser/commits/next --jq .sha")\n'
            '    printf "%s\\n" "$FAKE_GH_NEXT_ANSWER"; exit "$FAKE_GH_NEXT_STATUS" ;;\n'
            '  *) exit 2 ;;\n'
            'esac\n', encoding='utf-8', newline='\n')
        command.chmod(0o755)
        ref_name = ref
        for prefix in ('refs/heads/', 'refs/tags/'):
            if ref.startswith(prefix):
                ref_name = ref[len(prefix):]
                break
        env = dict(os.environ, GITHUB_EVENT_NAME=event, GITHUB_REF_NAME=ref_name,
                   GITHUB_REF=ref, REVIEW_REF=scheduled_ref,
                   GITHUB_SHA='a' * 40, GITHUB_REPOSITORY='example/browser',
                   GITHUB_OUTPUT=(root / 'output').as_posix(),
                   GITHUB_STEP_SUMMARY=(root / 'summary').as_posix(),
                   FIXTURE_BIN=root.as_posix(), FAKE_GH_LOG=(root / 'calls').as_posix(),
                   FAKE_GH_MAIN_ANSWER=answers['main'][0], FAKE_GH_MAIN_STATUS=answers['main'][1],
                   FAKE_GH_NEXT_ANSWER=answers['next'][0], FAKE_GH_NEXT_STATUS=answers['next'][1])
        result = subprocess.run(
            [BASH, '-e', '-o', 'pipefail', '-c',
             'PATH="$(cd "$FIXTURE_BIN" && pwd):$PATH"\n' + workflow_script(workflow, step)],
            env=env, text=True, capture_output=True)
        read = lambda name: (root / name).read_text() if (root / name).exists() else ''
        return result, read('output'), read('summary'), read('calls')


@unittest.skipUnless(BASH, 'Bash is required to exercise the workflow step')
class SecurityRevision(unittest.TestCase):
    def run_step(self, event, ref='main', scheduled_ref='manual', answer='b' * 40, status='0'):
        return run_revision('security-review.yml', 'Choose revision', event, ref, scheduled_ref,
                            {scheduled_ref: (answer, status)})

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


@unittest.skipUnless(BASH and JQ, 'Bash and jq are required to exercise the CodeQL workflow step')
class CodeQLRevision(unittest.TestCase):
    def test_push_analysis_keeps_the_triggering_commit_without_a_lookup(self):
        result, output, _, calls = run_revision(
            'codeql.yml', 'Choose revisions', 'push', 'refs/heads/next')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(output.removeprefix('revisions=')), [
            {'ref': 'refs/heads/next', 'sha': 'a' * 40},
        ])
        self.assertEqual(calls, '')

    def test_schedule_pins_each_branch_once(self):
        result, output, summary, calls = run_revision('codeql.yml', 'Choose revisions', 'schedule')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(output.removeprefix('revisions=')), [
            {'ref': 'refs/heads/main', 'sha': 'b' * 40},
            {'ref': 'refs/heads/next', 'sha': 'c' * 40},
        ])
        self.assertEqual(calls.splitlines(), [
            'api repos/example/browser/commits/main --jq .sha',
            'api repos/example/browser/commits/next --jq .sha',
        ])
        self.assertIn('refs/heads/main at ' + 'b' * 40, summary)
        self.assertIn('refs/heads/next at ' + 'c' * 40, summary)

    def test_manual_analysis_keeps_the_selected_branch_or_tag_as_json(self):
        for ref in ('refs/heads/main', 'refs/heads/next', 'refs/tags/v2.0.0', 'refs/heads/review/"quoted"'):
            with self.subTest(ref=ref):
                result, output, _, calls = run_revision('codeql.yml', 'Choose revisions',
                                                        'workflow_dispatch', ref)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(output.removeprefix('revisions=')), [
                    {'ref': ref, 'sha': 'a' * 40},
                ])
                self.assertEqual(calls, '')

    def test_failed_lookup_never_publishes_a_partial_matrix(self):
        for branch in ('main', 'next'):
            with self.subTest(branch=branch):
                result, output, summary, _ = run_revision('codeql.yml', 'Choose revisions',
                    'schedule', responses={branch: ('b' * 40, '1')})
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(output, '')
                self.assertEqual(summary, '')

    def test_invalid_sha_never_reaches_the_matrix(self):
        for branch in ('main', 'next'):
            for answer in ('', 'next', 'b' * 39, 'b' * 40 + '\nref=main'):
                with self.subTest(branch=branch, answer=answer):
                    result, output, summary, _ = run_revision('codeql.yml', 'Choose revisions',
                        'schedule', responses={branch: (answer, '0')})
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(output, '')
                    self.assertEqual(summary, '')


@unittest.skipUnless(BASH, 'Bash is required to exercise the strict checks')
class StrictReview(unittest.TestCase):
    def test_either_strict_failure_is_reported_after_both_checks_run(self):
        name = 'Check engine floors and advisory exceptions'
        source = (WORKFLOWS / 'security-review.yml').read_text(encoding='utf-8').splitlines()
        start = source.index('      - name: ' + name)
        end = source.index('        run: |', start)
        shell = next((line.split(':', 1)[1].strip() for line in source[start:end]
                      if line.startswith('        shell:')), None)
        self.assertIn(shell, (None, 'bash'))
        flags = ['--noprofile', '--norc', '-e', '-o', 'pipefail'] if shell == 'bash' else ['-e']
        script = workflow_script('security-review.yml', name)
        for floor, advisory in [(0, 0), (1, 0), (0, 1), (1, 1)]:
            with self.subTest(floor=floor, advisory=advisory), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                cargo = root / 'cargo'
                cargo.write_text(
                    '#!/bin/sh\necho "$*" >> "$FAKE_CARGO_LOG"\necho fixture-check\n'
                    'case "$*" in\n'
                    '  "xtask check-engine-floors --strict") exit "$FLOOR_STATUS" ;;\n'
                    '  "xtask check-advisory-exceptions --strict") exit "$ADVISORY_STATUS" ;;\n'
                    '  *) exit 2 ;;\n'
                    'esac\n', encoding='utf-8', newline='\n')
                cargo.chmod(0o755)
                env = dict(os.environ, FLOOR_STATUS=str(floor), ADVISORY_STATUS=str(advisory),
                           FAKE_CARGO_LOG=(root / 'calls').as_posix(), RUNNER_TEMP=root.as_posix(),
                           GITHUB_OUTPUT=(root / 'output').as_posix(), FIXTURE_BIN=root.as_posix())
                for key in ('SHELLOPTS', 'BASH_ENV', 'ENV', 'BASHOPTS'):
                    env.pop(key, None)
                result = subprocess.run(
                    [BASH, *flags, '-c', 'PATH="$(cd "$FIXTURE_BIN" && pwd):$PATH"\n' + script],
                    env=env, text=True, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual((root / 'calls').read_text().splitlines(), [
                    'xtask check-engine-floors --strict',
                    'xtask check-advisory-exceptions --strict',
                ])
                self.assertEqual((root / 'output').read_text(),
                                 'failed=' + str(int(bool(floor or advisory))) + '\n')
