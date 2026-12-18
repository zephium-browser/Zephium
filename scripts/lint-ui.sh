#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
python=python3
command -v python3 >/dev/null 2>&1 || python=python
exec "$python" - "$@" <<'PY'
from collections import Counter, defaultdict
from decimal import Decimal
from pathlib import Path
import re
import subprocess
import sys

# Match calls, including ones split across lines, without counting examples in
# comments, quoted text or raw strings. Keep line numbers for diagnostics.
tokens = re.compile(r'''//[^\n]*|/\*.*?\*/|r(?P<hash>\#*)".*?"(?P=hash)|"(?:\\.|[^"\\])*"|'[{}"]' ''', re.S | re.X)
calls = re.compile(r"""
    \bmod\s+(?:motion|platform|macos|windows)\s*\{|[{}]
  | \bpx\s*\(\s*(?P<number>-?\s*\d[\d_]*(?:\.[\d_]*)?(?:[eE][+-]?[\d_]+)?)(?:f32|f64)?\s*,?\s*\)
  | \b(?:hex|rgb|rgba|hsla|Duration\s*::\s*from_millis)\s*\([^()]*\)
  | \b(?:hex|rgb|rgba|hsla|Duration\s*::\s*from_millis)\s*\(
""", re.X)
scan = subprocess.run(["rg", "--no-config", "--files-with-matches", "--no-ignore",
                       "-g", "*.rs", "-g", "!look.rs", "-g", "!{motion,platform,macos,windows}.rs",
                       "-g", "!**/{motion,platform,macos,windows}/**",
                       r"\b(hex|rgb|rgba|hsla|px|Duration)\b",
                       "crates/zephium-shell/src/shell", "crates/zephium-ui/src"],
                      stdout=subprocess.PIPE, text=True)
if scan.returncode not in (0, 1):
    sys.exit(scan.returncode)
found = defaultdict(list)
for path in sorted(map(Path, scan.stdout.splitlines())):
    source = path.read_text(encoding="utf-8")
    code = tokens.sub(lambda m: re.sub(r"[^\n]", " ", m[0]), source)
    skip = 0
    for m in calls.finditer(code):
        if m[0].endswith("{"):
            if skip or m[0] != "{":
                skip += 1
        elif m[0] == "}":
            skip = max(0, skip - 1)
        elif not skip:
            if m["number"] and Decimal(re.sub(r"[\s_]", "", m["number"])) in (0, 1):
                continue
            literal = re.sub(r"\s+", "", source[m.start():m.end()])
            found[path.as_posix(), literal].append(code.count("\n", 0, m.start()) + 1)

# Multisets per file and literal. Removing a size cannot pay for a new one.
if sys.argv[1:] == ["--baseline"]:
    for (path, literal), lines in sorted(found.items()):
        print(len(lines), path, literal)
    sys.exit()
if sys.argv[1:]:
    sys.exit("usage: scripts/lint-ui.sh [--baseline]")
baseline = {}
for row in Path("scripts/lint-ui.baseline").read_text(encoding="utf-8").splitlines():
    count, path, literal = row.split()
    baseline[path, literal] = int(count)
current, previous = Counter(), Counter()
added = 0
for (path, _), n in baseline.items():
    previous[path] += n
for (path, literal), lines in found.items():
    current[path] += len(lines)
    for line in lines[baseline.get((path, literal), 0):]:
        print(f"{path}:{line}: new raw value {literal}", file=sys.stderr)
        added += 1
for path in sorted(current.keys() | previous.keys()):
    print(f"{current[path]:3} / {previous[path]:3}  {path}")
print(f"{sum(current.values())} raw values / {sum(previous.values())} baseline, {added} new")
sys.exit(int(bool(added)))
PY
