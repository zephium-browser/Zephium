"""Run native checks on workspace members selected by Cargo and the path gate."""
import json
import os
from pathlib import Path
import subprocess
import sys


def select(directories, packages, shell_graph):
    # A missing baseline, deleted member or shared build input affects everyone.
    if directories is None or not set(directories) <= packages.keys():
        return ["--workspace"], ["--workspace"]
    changed = {packages[d] for d in directories}
    lint = changed | {"zephium-shell"}
    tests = shell_graph & set(packages.values())
    if not {"zephium-shell", "zephium-host", "zephium-store"} <= tests:
        raise ValueError("Incomplete shell dependency graph")
    tests.update(changed)
    return [f"--package={p}" for p in sorted(lint)], [f"--package={p}" for p in sorted(tests)]


def main():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"]))
    root = Path(metadata["workspace_root"])
    packages = {Path(p["manifest_path"]).parent.relative_to(root).as_posix(): p["name"]
                for p in metadata["packages"]}
    tree = subprocess.check_output(
        ["cargo", "tree", "--locked", "-p", "zephium-shell", "--prefix", "none",
         "--edges", "normal,build", "--format", "{p}", "--color", "never"], encoding="utf-8")
    graph = {line.split()[0] for line in tree.splitlines() if line.strip()}
    lint, tests = select(json.loads(os.getenv("CHANGED_DIRS") or "null"), packages, graph)
    if sys.argv[1:] == ["clippy"]:
        # Test-only callers can hide dead code in a production library.
        for target in ("--all-targets", "--lib"):
            subprocess.run(["cargo", "clippy", "--locked", "--no-deps", *lint,
                            target, "--", "-D", "warnings"], check=True)
    elif sys.argv[1:] == ["test"]:
        # What one sees after some use is made up, and never in an ordinary build.
        subprocess.run(["cargo", "nextest", "run", "--locked", *tests,
                        "--features=zephium-shell/life-check",
                        "--profile", "ci", "--retries", "2", "--no-fail-fast"], check=True)
    else:
        sys.exit("usage: packages.py clippy|test")


if __name__ == "__main__":
    main()
