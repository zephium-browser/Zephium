"""Probe this checkout's debug window with the Windows SDK and .NET Framework."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="test without starting the app")
    args = parser.parse_args()
    framework = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319"
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/UnionMetadata"
    metadata = max(sdk.glob("10.*/Windows.winmd"), key=lambda p: tuple(map(int, p.parent.name.split("."))))
    references = ["System.Runtime", "System.Runtime.InteropServices.WindowsRuntime",
                  "System.Runtime.WindowsRuntime", "System.Drawing", "System.Core", "System",
                  "System.Web.Extensions", "WPF/WindowsBase", "WPF/UIAutomationClient", "WPF/UIAutomationTypes"]
    with tempfile.TemporaryDirectory(prefix="caption-check-") as temp:
        probe = Path(temp) / "probe.exe"
        subprocess.run([framework / "csc.exe", "/nologo", "/noconfig", f"/out:{probe}",
                        f"/reference:{metadata}", *(f"/reference:{framework / (ref + '.dll')}" for ref in references),
                        Path(__file__).with_suffix(".cs").resolve()], check=True, timeout=12)
        if args.self_test:
            return subprocess.run([probe, "--self-test"], timeout=8).returncode
        binary = ROOT / "target/debug/zephium-shell.exe"
        if binary.resolve(strict=True) != binary or not binary.is_file():
            raise SystemExit("Refusing redirected build path")
        out = Path(tempfile.mkdtemp(prefix="caption-", dir=ROOT / "target"))
        result = subprocess.run([probe, out], cwd=ROOT, timeout=64, capture_output=True, text=True)
        if result.returncode:
            raise SystemExit(result.stderr or "probe failed")
        report = {"folder": str(out), "points": json.loads(result.stdout)}
        text = json.dumps(report, indent=2)
        (out / "report.json").write_text(text + "\n", encoding="utf-8")
        print(text)
        return int(any(status.startswith("fail") for status in report["points"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
