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


def run_step(workflow, step, stub, *, log='', **variables):
    source = (WORKFLOWS / workflow).read_text(encoding='utf-8').splitlines()
    start = source.index('      - name: ' + step)
    run = source.index('        run: |', start)
    if any(line.startswith('      - ') for line in source[start + 1:run]):
        raise ValueError(f'{step} has no script')
    shell = next((line.split(':', 1)[1].strip() for line in source[start:run]
                  if line.startswith('        shell:')), None)
    if shell not in (None, 'bash'):
        raise ValueError(f'Unsupported shell for {step}: {shell}')
    flags = ['--noprofile', '--norc', '-e']
    if shell == 'bash':
        flags.extend(['-o', 'pipefail'])
    lines = []
    for line in source[run + 1:]:
        if line.strip() and not line.startswith('          '):
            break
        lines.append(line)
    script = textwrap.dedent('\n'.join(lines))
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / 'review.log').write_text(log, encoding='utf-8', newline='\n')
        env = dict(os.environ, GITHUB_REPOSITORY='example/browser', RUNNER_TEMP=root.as_posix(),
                   GITHUB_OUTPUT=(root / 'output').as_posix(),
                   GITHUB_STEP_SUMMARY=(root / 'summary').as_posix(), **variables)
        for key in ('SHELLOPTS', 'BASH_ENV', 'ENV', 'BASHOPTS', 'GH_TOKEN', 'GITHUB_TOKEN', 'TITLE'):
            env.pop(key, None)
        result = subprocess.run([BASH, *flags, '-c', stub + '\n' + script], cwd=root,
                                env=env, text=True, capture_output=True, timeout=15)

        def read(name):
            path = root / name
            return path.read_text(encoding='utf-8') if path.exists() else ''

        return result, read('output'), read('summary'), read('calls')


def run_revision(workflow, step, event, ref='main', scheduled_ref='manual', responses=None):
    answers = {'main': ('b' * 40, '0'), 'next': ('c' * 40, '0')}
    answers.update(responses or {})
    gh = r'''
gh() {
    echo "$*" >> calls
    case "$*" in
        "api repos/example/browser/git/ref/heads/main --jq .object.sha") echo "$MAIN_SHA"; return "$MAIN_STATUS" ;;
        "api repos/example/browser/git/ref/heads/next --jq .object.sha") echo "$NEXT_SHA"; return "$NEXT_STATUS" ;;
        *) return 2 ;;
    esac
}
'''
    return run_step(workflow, step, gh, GITHUB_EVENT_NAME=event, GITHUB_REF=ref,
                    GITHUB_REF_NAME=ref.removeprefix('refs/heads/').removeprefix('refs/tags/'),
                    GITHUB_SHA='a' * 40, REVIEW_REF=scheduled_ref,
                    MAIN_SHA=answers['main'][0], MAIN_STATUS=answers['main'][1],
                    NEXT_SHA=answers['next'][0], NEXT_STATUS=answers['next'][1])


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
                self.assertEqual(calls, 'api repos/example/browser/git/ref/heads/' + ref + ' --jq .object.sha\n')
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
            'api repos/example/browser/git/ref/heads/main --jq .object.sha',
            'api repos/example/browser/git/ref/heads/next --jq .object.sha',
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
        cargo = r'''
cargo() {
    echo "$*" >> calls
    echo fixture-check
    case "$*" in
        "xtask check-engine-floors --strict") return "$FLOOR_STATUS" ;;
        "xtask check-advisory-exceptions --strict") return "$ADVISORY_STATUS" ;;
        *) return 2 ;;
    esac
}
'''
        for floor, advisory in [(0, 0), (1, 0), (0, 1), (1, 1)]:
            with self.subTest(floor=floor, advisory=advisory):
                result, output, _, calls = run_step(
                    'security-review.yml', 'Check engine floors and advisory exceptions', cargo,
                    FLOOR_STATUS=str(floor), ADVISORY_STATUS=str(advisory))
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(calls.splitlines(), [
                    'xtask check-engine-floors --strict',
                    'xtask check-advisory-exceptions --strict',
                ])
                self.assertEqual(output, f'failed={floor or advisory}\n')


@unittest.skipUnless(BASH and JQ, 'Bash and jq are required to exercise issue reporting')
class ReviewIssue(unittest.TestCase):
    def report(self, branch, log='', lookup_status=0):
        gh = r'''
gh() {
    echo "$*" >> calls
    case "$1 $2" in
        "issue list")
            if [[ "$LOOKUP_STATUS" != 0 ]]; then return "$LOOKUP_STATUS"; fi
            jq -br "${!#}" <<< "$OPEN_ISSUES" ;;
        "issue create"|"issue comment") cat "$RUNNER_TEMP/issue.md" ;;
        *) return 2 ;;
    esac
}
'''
        issues = [{'number': 11, 'title': 'Engine security review due (main)'},
                  {'number': 12, 'title': 'Engine security review due (next)'}]
        result, _, _, calls = run_step(
            'security-review.yml', 'Open or update the review issue', gh, log=log,
            OPEN_ISSUES=json.dumps(issues), LOOKUP_STATUS=str(lookup_status),
            REVIEW_REF=branch, REVIEW_SHA='d' * 40,
            GITHUB_SERVER_URL='https://example.test', GITHUB_RUN_ID='42')
        self.assertNotEqual(result.returncode, 0)
        return result, calls.splitlines()

    def test_an_expired_review_updates_only_its_branch_issue(self):
        log = '::error title=Advisory exception expired::update the deadline\n'
        for branch, number in [('main', 11), ('next', 12)]:
            with self.subTest(branch=branch):
                result, calls = self.report(branch, log)
                self.assertEqual(len(calls), 2, result.stderr)
                self.assertTrue(calls[1].startswith(f'issue comment {number} '), calls)
                self.assertIn('Advisory exception expired', result.stdout)
                self.assertIn('update the deadline', result.stdout)
                self.assertIn(branch, result.stdout)
                self.assertIn('d' * 40, result.stdout)

    def test_a_failure_without_an_expiry_does_not_invent_a_deadline(self):
        result, calls = self.report('release', 'cannot read policy file\n')
        self.assertEqual(len(calls), 2, result.stderr)
        self.assertTrue(calls[1].startswith('issue create '), calls)
        self.assertIn('Engine security review due (release)', calls[1])
        self.assertIn('example/browser/actions/runs/42', result.stdout)
        self.assertIn('security review failed', result.stdout)
        self.assertNotIn('expired deadlines', result.stdout)

    def test_a_failed_lookup_never_creates_a_second_issue(self):
        result, calls = self.report('main', lookup_status=7)
        self.assertEqual(result.returncode, 7)
        self.assertEqual(len(calls), 1)
        self.assertTrue(calls[0].startswith('issue list '))
