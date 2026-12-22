"""Build the native shell with fresh, target-specific protection caches."""
import contextlib
import hashlib
import mmap
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def verify_embedded(binary, files):
    with binary.open("rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as app:
        for path in files:
            with path.open("rb") as data, mmap.mmap(data.fileno(), 0, access=mmap.ACCESS_READ) as payload:
                if app.find(payload) < 0:
                    raise RuntimeError(f"Shell is missing prepared protection file: {path.name}")


def inputs(tool):
    """What the prepared lists are made from: the lists, the code and this system."""
    seen = hashlib.sha256(repr((tool, platform.platform(), platform.mac_ver())).encode())
    sources = [ROOT / "assets/blocker-seed/v1", ROOT / "Cargo.lock", *ROOT.glob("crates/zephium-blocker*"),
               *ROOT.glob("crates/zephium-host/examples/*"), ROOT / "crates/zephium-core/src",
               ROOT / "crates/zephium-host/src/blocker_bundle.rs", ROOT / "crates/zephium-host/src/rule_seed.rs",
               ROOT / "crates/zephium-engine/src/platform/macos/content_filter.rs"]
    for source in sources:
        for path in sorted(source.rglob("*")) if source.is_dir() else [source]:
            if path.is_file():
                seen.update(str(path.relative_to(ROOT)).encode())
                seen.update(hashlib.sha256(path.read_bytes()).digest())
    return seen.hexdigest()


@contextlib.contextmanager
def folder_for(target, keep):
    if keep:
        folder = target / "blocker-bundle"
        folder.mkdir(exist_ok=True)
        yield str(folder)
    else:
        with tempfile.TemporaryDirectory(prefix="blocker-", dir=target) as folder:
            yield folder


def build_shell(command, *, env=None, binary=None, keep=False):
    """`keep` reuses lists made from the same inputs, for checks and measuring. A release never does."""
    env = dict(os.environ if env is None else env)
    env.pop("ZEPHIUM_BLOCKER_BUNDLE", None)
    tool = ["cargo", "run", "--locked", "-p", "zephium-host", "--example", "package_blocker"]
    for flag in ("--profile", "--target", "-j"):
        if flag in command:
            tool.extend([flag, command[command.index(flag) + 1]])
    if "--release" in command:
        tool.append("--release")
    target = ROOT / env.get("CARGO_TARGET_DIR", "target")
    target.mkdir(parents=True, exist_ok=True)
    with folder_for(target, keep) as folder:
        stamp = target / "blocker-bundle.inputs"
        made_from = inputs(tool) if keep else None
        if not keep or not stamp.is_file() or stamp.read_text() != made_from:
            stamp.unlink(missing_ok=True)
            if keep:
                shutil.rmtree(folder)
                Path(folder).mkdir()
            subprocess.run([*tool, "--", folder], cwd=ROOT, env=env, check=True)
            if keep:
                stamp.write_text(made_from)
        required = ["bundle.json", "blocker.gz"]
        if sys.platform == "darwin":
            required.append("rule-list.gz")
        for name in required:
            path = Path(folder) / name
            if not path.is_file() or not path.stat().st_size:
                raise RuntimeError(f"Missing prepared protection file: {name}")
        env["ZEPHIUM_BLOCKER_BUNDLE"] = folder
        subprocess.run(command, cwd=ROOT, env=env, check=True)
        if binary is not None:
            verify_embedded(binary, [Path(folder) / name for name in required if name.endswith(".gz")])


if __name__ == "__main__":
    build_shell(sys.argv[1:], keep=True)
