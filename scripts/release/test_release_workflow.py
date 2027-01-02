"""Exercise the release workflow's actual gating expression and note script."""
import itertools
import json
import os
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / 'packaging/signing.yml'


def job(text, name):
    return re.search(rf'^  {name}:\n(.*?)(?=^  \w[\w-]*:\n|\Z)', text, re.M | re.S).group(1)


class ReleaseWorkflowTests(unittest.TestCase):
    def assert_macos_import_check(self, workflow):
        macos = job(workflow, 'macos')
        steps = re.split(r'^      - ', macos, flags=re.M)[1:]
        build = next(i for i, step in enumerate(steps)
                     if step.startswith('name: Build, sign and notarize\n'))
        check = steps[build + 1]
        self.assertTrue(check.startswith('name: Check macOS WebKit imports\n'))
        self.assertIn('cargo run --locked -p xtask -- check-macos-imports', check)
        self.assertIn('target/aarch64-apple-darwin/release/bundle/macos/'
                      'Zephium.app/Contents/MacOS/zephium-shell', check)
        self.assertNotRegex(check, r'(?m)^        if:')
        self.assertNotIn('continue-on-error:', check)

    def test_macos_checks_binary_imports_immediately_after_build(self):
        self.assert_macos_import_check(WORKFLOW.read_text())

    def test_macos_import_check_rejects_every_intervening_step_form(self):
        marker = '      - name: Check macOS WebKit imports\n'
        for step in ['name: Intervening\n        run: true',
                     'run: true', 'uses: ./local-action']:
            with self.subTest(step=step), self.assertRaises(AssertionError):
                self.assert_macos_import_check(WORKFLOW.read_text().replace(
                    marker, f'      - {step}\n' + marker, 1))

    def test_macos_import_check_rejects_optional_gates(self):
        marker = '      - name: Check macOS WebKit imports\n'
        for field in ['if: false', 'continue-on-error: true']:
            with self.subTest(field=field), self.assertRaises(AssertionError):
                self.assert_macos_import_check(WORKFLOW.read_text().replace(
                    marker, marker + f'        {field}\n', 1))

    def test_release_guide_keeps_betas_off_stable_clients_after_bootstrap(self):
        guide = (ROOT / '.github/RELEASE.md').read_text()
        self.assertIn('After a stable release exists, publish betas with "Set as a pre-release"\n   checked and "Set as the latest release" unchecked', guide)
        self.assertIn('prerelease=true', WORKFLOW.read_text())

    def test_stable_publisher_checks_downloaded_assets_before_publishing(self):
        publish = job((ROOT / '.github/workflows/publish-stable.yml').read_text(), 'publish')
        command = 'cargo run --locked -p xtask -- check-release-assets dist "${TAG}" "${GITHUB_REPOSITORY}"'
        self.assertIn(command, publish)
        self.assertLess(publish.index('gh release download'), publish.index(command))
        self.assertLess(publish.index(command), publish.index('gh release edit'))
        validation = '      - name: Verify the complete draft and updater manifest\n'
        publication = '      - name: Publish the verified draft\n'
        step = publish.split(validation, 1)[1].split('\n      - ', 1)[0]
        self.assertIn(command, step)
        self.assertNotIn('continue-on-error:', step)
        self.assertLess(publish.index(validation), publish.index(publication))

    def test_draft_gates_all_required_jobs(self):
        publish = job(WORKFLOW.read_text(), 'publish')
        dependencies = re.search(r'^    needs: \[([^]]+)\]', publish, re.M).group(1).split(', ')
        self.assertEqual(set(dependencies), {'gate', 'ci', 'macos', 'windows'})
        match = re.search(r'^    if: \$\{\{ (.+) \}\}', publish, re.M)
        self.assertIsNotNone(match, 'draft needs an explicit condition')
        expression = match.group(1)
        for statuses in itertools.product(['success', 'failure', 'skipped', 'cancelled'], repeat=len(dependencies)):
            results = dict(zip(dependencies, statuses))
            for cancelled in [False, True]:
                condition = expression.replace('!cancelled()', str(not cancelled))
                condition = re.sub(r'needs\.(\w+)\.result', lambda m: repr(results[m[1]]), condition)
                condition = condition.replace('&&', ' and ').replace('||', ' or ')
                actual = eval(condition, {'__builtins__': {}}, {})
                expected = not cancelled and all(results[n] == 'success' for n in dependencies)
                self.assertEqual(actual, expected, (results, cancelled))


    def test_stable_publisher_rejects_unrelated_failed_or_other_tag_runs(self):
        publish = job((ROOT / '.github/workflows/publish-stable.yml').read_text(), 'publish')
        step = publish.split("      - name: Require the exact candidate's main CI and complete release workflow\n", 1)[1]
        script = textwrap.dedent(step.split('        run: |\n', 1)[1].split('\n      - name:', 1)[0])
        candidate = 'a' * 40
        ci = dict(head_sha=candidate, head_branch='main', event='push', conclusion='success')
        release = dict(head_sha=candidate, head_branch='v1.2.3', event='push', conclusion='success')
        cases = [(ci, release, True), (ci, dict(release, event='workflow_dispatch'), True)]
        for field, bad in [('head_sha', 'b' * 40), ('head_branch', 'other'),
                           ('event', 'pull_request'), ('conclusion', 'failure')]:
            cases.extend([(dict(ci, **{field: bad}), release, False),
                          (ci, dict(release, **{field: bad}), False)])
        for main_run, release_run, expected in cases:
            with self.subTest(main=main_run, release=release_run), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / 'ci.json').write_text(json.dumps({'workflow_runs': [main_run]}))
                (root / 'release.json').write_text(json.dumps({'workflow_runs': [release_run]}))
                gh = root / 'gh'
                gh.write_text('#!/bin/sh\ncase "$2" in\n*ci.yml*) cat "$FIXTURES/ci.json";;\n*release.yml*) cat "$FIXTURES/release.json";;\n*) exit 2;;\nesac\n')
                gh.chmod(0o755)
                result = subprocess.run(['bash', '-c', script], cwd=root,
                    env=dict(os.environ, PATH=f'{root}:{os.environ["PATH"]}', FIXTURES=directory,
                             CANDIDATE=candidate, TAG='v1.2.3', GITHUB_REPOSITORY='example/repo'),
                    capture_output=True, text=True)
                self.assertEqual(result.returncode == 0, expected, result.stderr)


    def test_release_and_publisher_share_tag_lock_and_latest_edits_are_serialized(self):
        release = WORKFLOW.read_text()
        stable = (ROOT / '.github/workflows/publish-stable.yml').read_text()
        for workflow in [release, stable]:
            group = re.search(r'^concurrency:\n  group: (.+)$', workflow, re.M).group(1)
            self.assertEqual(group, 'release-${{ inputs.tag || github.ref_name }}')
            for inputs, ref in [('v1.2.3', 'main'), ('', 'v1.2.3')]:
                self.assertEqual('release-' + (inputs or ref), 'release-v1.2.3')
        self.assertRegex(job(stable, 'publish'),
                         r'    concurrency:\n      group: stable-latest-publication\n      cancel-in-progress: false')

    def test_latest_promotion_requires_a_newer_canonical_stable_version(self):
        publish = job((ROOT / '.github/workflows/publish-stable.yml').read_text(), 'publish')
        step = publish.split('      - name: Publish the verified draft\n', 1)[1]
        script = textwrap.dedent(step.split('        run: |\n', 1)[1]) if '        run: |\n' in step else step.split('        run: ', 1)[1].strip()
        cases = [
            ('v1.10.0', 200, 'v1.9.9', 0, True),
            ('v1.9.0', 200, 'v1.10.0', 0, False),
            ('v1.10.0', 200, 'v1.10.0', 0, False),
            ('v1.0.0', 404, None, 1, True),
            ('v1.0.0', 403, None, 1, None),
            ('v1.0.0', 500, None, 1, None),
            ('v1.0.0', 0, None, 1, None),
            ('v1.0.0', 200, 'garbage', 0, None),
            ('v1.0.0', 200, 'v01.0.0', 0, None),
            ('v1.0.0', 200, 'v1.0.0-beta.1', 0, True),
            ('v1.0.1', 200, 'v1.1.0-beta.1', 0, False),
            ('v1.0.1', 200, 'v1.0.0-0', 0, True),
            ('v1.0.0', 200, 'v1.0.0-beta.1+build.01', 0, True),
            ('v1.0.0', 200, 'v1.0.0+build.01', 0, False),
            ('v1.0.0', 200, 'v1.0.0-01', 0, None),
            ('v1.0.0', 200, 'v1.0.0-beta..1', 0, None),
            ('v1.0.0', 200, 'v1.0.0-beta.', 0, None),
            ('v1.0.0', 200, 'v1.0.0-', 0, None),
            ('v1.0.0', 200, 'v1.0.0+build..1', 0, None),
            ('v1.0.0-beta.1', 404, None, 1, None),
            ('v1.0.0+build.1', 404, None, 1, None),
        ]
        for tag, status, latest, api_exit, expected in cases:
            with self.subTest(tag=tag, status=status, latest=latest), tempfile.TemporaryDirectory() as directory:
                work = Path(directory)
                payload = json.dumps({'tag_name': latest, 'draft': False, 'prerelease': False})
                response = f'HTTP/2.0 {status} Fixture\nContent-Type: application/json\n\n{payload}\n' if status else ''
                (work / 'response').write_text(response)
                gh = work / 'gh'
                gh.write_text("#!/bin/sh\nif [ \"$1\" = api ]; then cat \"$FIXTURES/response\"; exit \"$API_EXIT\"; fi\nif [ \"$1 $2\" = 'release edit' ]; then printf '%s\\n' \"$@\" > \"$FIXTURES/edit\"; exit 0; fi\nexit 9\n")
                gh.chmod(0o755)
                result = subprocess.run(['bash', '-euo', 'pipefail', '-c', script], cwd=work,
                    env=dict(os.environ, PATH=f'{work}:{os.environ["PATH"]}', TAG=tag,
                             GITHUB_REPOSITORY='example/repo', RUNNER_TEMP=directory,
                             FIXTURES=directory, API_EXIT=str(api_exit)), capture_output=True, text=True)
                if expected is None:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse((work / 'edit').exists())
                else:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn(f'--latest={str(expected).lower()}', (work / 'edit').read_text().splitlines())

    def test_stable_publication_only_changes_an_existing_verified_draft(self):
        workflow = (ROOT / '.github/workflows/publish-stable.yml').read_text()
        publish = job(workflow, 'publish')
        self.assertIn('actions: read', publish)
        self.assertNotIn('environment:', publish)
        self.assertNotIn('validate_qualification', publish)
        self.assertIn('--source-digest "${CANDIDATE}"', publish)
        self.assertIn('.head_branch == "main" and .event == "push"', publish)
        self.assertIn('release.yml', publish)
        self.assertIn("gh release view", publish)
        self.assertIn("grep -qx true", publish)
        self.assertIn('gh release edit "${TAG}" --draft=false', publish)
        self.assertNotIn('gh release create', publish)
        self.assertNotIn('gh release upload', publish)



class NativePackagingTests(unittest.TestCase):
    def test_release_and_ci_build_the_shell(self):
        import bundle
        manifest = (ROOT / 'crates/zephium-shell/Cargo.toml').read_text()
        exe = re.search(r'\[\[bin\]\]\nname = "([^"]+)"', manifest)[1]
        self.assertEqual(exe, 'zephium-shell')
        self.assertEqual(bundle.EXE, exe)
        setup = (ROOT / 'packaging/windows/browser.nsi').read_text()
        self.assertIn('!define EXE "zephium-desktop.exe"', setup)
        self.assertIn(f'${{STAGE}}\\{exe}.exe', setup)
        self.assertIn('$install/zephium-desktop.exe', job(WORKFLOW.read_text(), 'windows'))
        for os_name in ['windows', 'macos']:
            self.assertIn('scripts/release/bundle.py', job(WORKFLOW.read_text(), os_name))
        ci = job((ROOT / '.github/workflows/ci.yml').read_text(), 'bundle')
        self.assertLess(ci.index('scripts/release/bundle.py'), ci.index('scripts/release/smoke.py'))

    def test_release_requires_both_prepared_files_in_the_executable(self):
        from build_shell import verify_embedded
        with tempfile.TemporaryDirectory() as work:
            app, cache, native = [Path(work) / name for name in ("shell", "blocker.gz", "rule-list.gz")]
            cache.write_bytes(b"compiled")
            native.write_bytes(b"native")
            app.write_bytes(b"prefix-compiled-suffix")
            with self.assertRaisesRegex(RuntimeError, "rule-list.gz"):
                verify_embedded(app, [cache, native])
            app.write_bytes(b"prefix-compiled-native-suffix")
            verify_embedded(app, [cache, native])

    def test_release_refuses_missing_lists_even_with_an_inherited_bundle(self):
        from build_shell import build_shell
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as target, patch.object(subprocess, "run") as run:
            env = {"CARGO_TARGET_DIR": target, "ZEPHIUM_BLOCKER_BUNDLE": "stale"}
            with self.assertRaisesRegex(RuntimeError, "Missing prepared protection"):
                build_shell(["cargo", "build", "--release", "--target", "aarch64-apple-darwin"],
                            env=env)
            run.assert_called_once()
            tool = run.call_args.args[0]
            self.assertIn("package_blocker", tool)
            self.assertIn("--release", tool)
            self.assertEqual(tool[tool.index("--target") + 1], "aarch64-apple-darwin")
            self.assertNotIn("ZEPHIUM_BLOCKER_BUNDLE", run.call_args.kwargs["env"])

    def test_uninstall_takes_away_every_license_setup_brings(self):
        import bundle
        from unittest.mock import patch

        def notices(*command):
            Path(command[-1]).write_text('notices')

        setup = (ROOT / 'packaging/windows/browser.nsi').read_text()
        gone = setup.split('Section "Uninstall"', 1)[1]
        with tempfile.TemporaryDirectory() as work, patch.object(bundle, 'run', notices):
            stage = Path(work)
            bundle.resources(stage)
            brought = [file.relative_to(stage) for file in stage.rglob('*') if file.is_file()]
        self.assertIn(Path('licenses/blocker/NOTICE-cookies.txt'), brought)
        for file in brought:
            line = 'Delete "$INSTDIR\\' + '\\'.join(file.parts) + '"'
            self.assertIn(line, gone)

    def test_unsigned_archive_is_separate_and_requires_a_complete_app(self):
        import bundle
        import tarfile
        from unittest.mock import patch

        def native_tar(tool, *args):
            self.assertEqual(tool, '/usr/bin/tar')
            subprocess.run(['tar', *args], cwd=bundle.ROOT, check=True, timeout=30)

        with tempfile.TemporaryDirectory() as work, patch.object(bundle, 'run', native_tar):
            # macOS reaches its temporary folder through a symbolic link.
            root = Path(work).resolve()
            app = root / 'macos/Zephium.app'
            for name in ['Info.plist', 'MacOS/zephium-shell', 'MacOS/zephium-cli',
                         'Resources/licenses/THIRD_PARTY_NOTICES.txt']:
                file = app / 'Contents' / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(b'local fixture')

            shipping = app.with_suffix('.app.tar.gz')
            shipping.write_bytes(b'release fixture')
            output = bundle.unsigned_archive(app)
            self.assertEqual(output, root / 'unsigned/Zephium.app.tar.gz')
            with tarfile.open(output) as payload:
                shell = payload.extractfile('Zephium.app/Contents/MacOS/zephium-shell')
                self.assertEqual(shell.read(), b'local fixture')
            caller = Path.cwd()
            try:
                os.chdir(root)
                self.assertEqual(bundle.unsigned_archive(app.relative_to(root)), output)
            finally:
                os.chdir(caller)
            self.assertEqual(shipping.read_bytes(), b'release fixture')

            previous = output.read_bytes()
            (app / 'Contents/MacOS/zephium-shell').write_bytes(b'')
            with self.assertRaisesRegex(RuntimeError, 'zephium-shell'):
                bundle.unsigned_archive(app)
            self.assertEqual(output.read_bytes(), previous)

    def test_profile_identity_and_usage_keys(self):
        import bundle
        import plistlib
        stable, dev = [plistlib.loads(bundle.info("2.0.1", d)) for d in [False, True]]
        self.assertEqual(stable['CFBundleIdentifier'], 'app.zephium')
        self.assertEqual(stable['ZephiumControlIdentifier'], 'app.zephium.two')
        self.assertEqual(dev['CFBundleIdentifier'], 'app.zephium.two-dev')
        self.assertNotIn('CFBundleURLTypes', dev)
        self.assertEqual(stable['CFBundleShortVersionString'], '2.0.1')
        self.assertEqual(stable['LSEnvironment']['MallocLargeCache'], '0')
        self.assertEqual(dev['LSEnvironment'], stable['LSEnvironment'] | bundle.LOCAL)
        self.assertFalse(stable['LSEnvironment'].keys() & bundle.LOCAL)
        for capability in ['Microphone', 'Camera', 'Location', 'LocalNetwork', 'DownloadsFolder']:
            self.assertTrue(stable['NS' + capability + 'UsageDescription'])

    def test_a_development_copy_carries_the_program_agents_use(self):
        import bundle
        import sys
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as work:
            target = Path(work).resolve()

            def build(command, **_):
                (target / 'app').mkdir()
                for at, word in enumerate(command):
                    if word == '-p':
                        (target / 'app' / command[at + 1]).write_bytes(b'built')

            signed = []
            with patch.object(bundle, 'version', lambda: '2.0.0'), \
                    patch.object(bundle, 'target_dir', lambda: target), \
                    patch.object(bundle, 'build_shell', build), \
                    patch.object(bundle, 'run', lambda *args: signed.append(args[-1])), \
                    patch.object(sys, 'platform', 'darwin'), \
                    patch.object(sys, 'argv', ['bundle.py', '--dev']), \
                    patch('builtins.print'):
                bundle.main()
            binaries = target / 'app/Zephium Two Dev.app/Contents/MacOS'
            self.assertEqual(sorted(p.name for p in binaries.iterdir()),
                             ['zephium-cli', 'zephium-shell'])
            self.assertIn('zephium-cli', [Path(at).name for at in signed])


if __name__ == '__main__':
    unittest.main()
