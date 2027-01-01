"""No script starts the app where it can reach the keychain."""
import ast
from pathlib import Path
import subprocess
import sys
import unittest

import start_app

HERE = Path(__file__).resolve().parent
# These words start the app. The tool for the command line takes the first one
# as well, is another program, and has no key.
STARTS = {"--temporary", "--check-app", "--measure"}
TOOLS = {"check_outside.py"}
# What a script calls the app it starts.
CALLED = {"binary", "exe", "shell", "app"}
ONLY_WINDOWS = {".cs", ".ps1"}


def unguarded(source):
    """The lines that start the app by themselves."""
    tree = ast.parse(source)
    guarded = set()
    for call in ast.walk(tree):
        if isinstance(call, ast.Call) and ast.unparse(call.func) == "start_app.command":
            guarded.update(id(word) for word in call.args)
    for node in ast.walk(tree):
        word = isinstance(node, ast.Constant) and node.value in STARTS
        first = node.elts[0] if isinstance(node, (ast.List, ast.Tuple)) and node.elts else None
        by_name = (isinstance(node, ast.List) and isinstance(first, ast.Name) and first.id in CALLED)
        if (word and id(node) not in guarded) or by_name:
            yield node.lineno


class Start(unittest.TestCase):
    def test_every_start_goes_without_the_keychain(self):
        starts = 0
        for path in sorted(HERE.rglob("*")):
            name = path.relative_to(HERE).as_posix()
            if not path.is_file() or path.name.startswith("test_") or path.suffix in ONLY_WINDOWS:
                continue
            if path.suffix == ".py":
                source = path.read_text(encoding="utf-8")
                starts += source.count("start_app.command(")
                if name not in TOOLS:
                    self.assertEqual(list(unguarded(source)), [], name)
            elif path.suffix in {".sh", ".mjs", ".cjs", ".swift", ""}:
                lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
                own = [line for line in lines if "--temporary" in line and not line.lstrip().startswith("#")]
                self.assertEqual(own, [], name)
        self.assertGreater(starts, 10)

    def test_a_script_that_forgets_it_is_found(self):
        for source in ('run([binary, "--temporary"])', 'cmd = [target / "zephium-shell", "--temporary"]',
                       "Popen([exe], env=env)", 'cmd = start_app.command(binary)\ncmd = ["x", "--check-app"]'):
            self.assertTrue(list(unguarded(source)), source)
        self.assertFalse(list(unguarded('start_app.command(binary, "--temporary", *address)')))

    @unittest.skipUnless(sys.platform == "darwin", "the keychain is the Mac's")
    def test_the_guard_keeps_the_process_and_what_it_says(self):
        command = start_app.command(sys.executable, "-S", "-c", "import os; print(os.getpid())")
        with subprocess.Popen(command, stdout=subprocess.PIPE) as app:
            self.assertEqual(int(app.stdout.read()), app.pid)
        self.assertEqual(app.returncode, 0)


if __name__ == "__main__":
    unittest.main()
