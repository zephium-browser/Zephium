"""Time durable UI edits with a shell built with the measure feature."""
import argparse
import os
from pathlib import Path
from statistics import median
import subprocess

from measure_support import temporary_profile
import start_app


def report(output):
    samples = {"note": [], "move": [], "tick": []}
    burst = None
    for line in output.splitlines():
        match line.split():
            case ["MEASURE", "save", kind, *values]:
                row = tuple(map(int, values))
                if (kind not in samples or len(row) != 5 or min(row) < 0
                        or row[0] != sum(row[1:]) or len(samples[kind]) >= 20):
                    raise ValueError("invalid save timing")
                samples[kind].append(row)
            case ["MEASURE", "saves", "40", elapsed] if burst is None:
                burst = int(elapsed)
            case ["MEASURE", "failed" | "unknown" | "save" | "saves", *_]:
                raise ValueError("save measurement failed")
    if burst is None or burst <= 0 or any(len(rows) != 20 for rows in samples.values()):
        raise ValueError("incomplete save measurement")

    print("Milliseconds per edit, 20 of each. Median per column and split of slowest edit.")
    print(f"{'Edit':<8}{'':9}{'Total':>12}{'Queue':>12}{'Transaction':>14}"
          f"{'Commit/fsync':>15}{'Reply to UI':>14}")
    for kind, rows in samples.items():
        middle = map(median, zip(*rows))
        for label, row in (("median", middle), ("slowest", max(rows))):
            fields = "".join(f"{n / 1e6:{width}.3f}"
                             for n, width in zip(row, (12, 12, 14, 15, 14)))
            print(f"{kind:<8}{label:<9}{fields}")
    print(f"40 notes at once took {burst / 1e6:.3f} ms")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("shell", type=Path)
    args = parser.parse_args()
    with temporary_profile("zephium-saves-") as folder:
        env = dict(os.environ, TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder))
        for key in ("ZEPHIUM_BUNDLE_CHECK", "ZEPHIUM_MEASURE_PAIR", "ZEPHIUM_MODEL_ORIGIN"):
            env.pop(key, None)
        result = subprocess.run(
            start_app.command(args.shell.resolve(strict=True), "--temporary", "--measure"),
            env=env, input=b"saves\nquit\n", stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, timeout=300, check=True,
        )
        report(result.stdout.decode("utf-8", "replace"))


if __name__ == "__main__":
    main()
