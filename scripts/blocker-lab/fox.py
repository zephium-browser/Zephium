"""Run once, on an idle lab host. Five cold visits with the same signed reference."""
import json
import os
from pathlib import Path
import subprocess
import time
from collections import Counter


def visit(mode, trial=None):
    env = dict(os.environ, LAB_TRACE="1",
               LAB_CRX=str(Path("target/blocker-lab/run-dRAfkA/lite.crx").resolve()))
    env.pop("LAB_FOX_CONTROL", None)
    env.pop("LAB_FOX_TRIAL", None)
    if trial:
        env["LAB_FOX_TRIAL"] = trial
    log = subprocess.check_output(
        ["cargo", "xtask", "blocker-lab", "--only", "foxnews", "--jobs", "1",
         "--modes", mode], env=env, text=True, timeout=1200)
    root = Path(next(line[12:] for line in log.splitlines() if line.startswith("Evidence in ")))
    result = json.loads((root / (mode + ".jsonl")).read_text())
    rows = result["trace"]
    print(trial or mode, root, "inspect all three pictures for the wall", flush=True)
    if (result["crashed"] or result["pictures"] != 3
            or not rows or any(row[0] == "cut" for row in rows)):
        raise ValueError("incomplete trace")
    return rows


def paths(rows, event):
    return Counter((hi << 16 | lo, kind, source)
                   for name, _, *fields in rows if name == event and len(fields) == 4
                   for hi, lo, kind, source in [fields])


def compare(ours, other):
    for label, delta in [
        ("failed here, loaded there", paths(ours, "miss") & paths(other, "loaded")),
        ("extra loads there", paths(other, "loaded") - paths(ours, "loaded")),
        ("extra loads here", paths(ours, "loaded") - paths(other, "loaded")),
        ("extra timings there (success unknown)", paths(other, "timing") - paths(ours, "timing")),
    ]:
        print(label, "path / type (1 script) / source / count")
        for (key, kind, source), count in sorted(delta.items()):
            print(f"{key:08x} {kind} {source} {count}")
    for rows in (ours, other):
        print([row for row in rows if row[0] in ("listener", "timeout", "globals", "wall", "error")])


if __name__ == "__main__":
    baseline = visit("on")
    for mode, trial in [("lite", None), ("on", "disabled"), ("on", "unshift"), ("on", "timer")]:
        time.sleep(15)
        compare(baseline, visit(mode, trial))
