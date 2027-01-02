#!/usr/bin/env python3
"""Build a native bundle. No installation, system registration or launch."""
import argparse
from build_shell import build_shell
from functools import cache
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PACK = ROOT / "packaging"
CONFIG = json.loads((PACK / "release.json").read_text())
EXE = "zephium-shell"
DEV_APP = "Zephium Two Dev.app"
# The agent and the deeper search of a development app, without an account.
LOCAL = {name: "http://127.0.0.1:8787" for name in ("ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_SEARCH_ORIGIN")}
OPENERS = {
    "open.sh": ("Opens this copy. What you do in it stays, also for the next copies.", ""),
    "open-fresh.sh": ("Opens this copy with a profile that is thrown away when it quits.", " --args --temporary"),
}


def run(*args, **kwargs):
    subprocess.run(args, cwd=ROOT, check=True, **kwargs)


@cache
def metadata():
    data = subprocess.check_output(["cargo", "metadata", "--locked", "--format-version",
                                    "1", "--no-deps"], cwd=ROOT)
    return json.loads(data)


def version():
    return next(p["version"] for p in metadata()["packages"] if p["name"] == EXE)


def target_dir():
    return Path(metadata()["target_directory"])


def info(release, dev=False):
    data = plistlib.loads((PACK / "Info.plist").read_bytes())
    name = "Zephium Two Dev" if dev else "Zephium"
    data.update(CFBundleName=name, CFBundleDisplayName=name, CFBundleExecutable=EXE,
                CFBundleIdentifier=CONFIG["developmentIdentifier" if dev else "identifier"],
                ZephiumControlIdentifier=CONFIG["developmentIdentifier" if dev else "storageIdentifier"],
                CFBundlePackageType="APPL", CFBundleVersion=release.split("-")[0],
                CFBundleShortVersionString=release, CFBundleIconFile="icon.icns",
                NSPrincipalClass="NSApplication", NSHighResolutionCapable=True,
                LSMinimumSystemVersion=CONFIG["bundle"]["macOS"]["minimumSystemVersion"],
                LSApplicationCategoryType="public.app-category.productivity",
                NSHumanReadableCopyright=CONFIG["bundle"]["copyright"])
    if dev:
        data.pop("CFBundleURLTypes")
        # However it is opened, from the Dock as well.
        data.setdefault("LSEnvironment", {}).update(LOCAL)
    else:
        data["CFBundleDocumentTypes"] = [dict(CFBundleTypeName="Document",
            CFBundleTypeRole="Viewer", LSHandlerRank="Alternate",
            LSItemContentTypes=["public.html", "public.plain-text", "public.png",
                                "public.jpeg", "com.adobe.pdf"])]
    return plistlib.dumps(data)


def resources(dst):
    for source, name in CONFIG["bundle"]["resources"].items():
        target = dst / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(PACK / source, target)
    licenses = dst / "licenses"
    run(sys.executable, "scripts/release/third_party_notices.py", licenses / "THIRD_PARTY_NOTICES.txt")
    look = ROOT / "crates/zephium-ui/assets"
    shutil.copyfile(look / "solar/LICENSE.md", licenses / "Solar icons.txt")
    shutil.copyfile(look / "solar/LICENSE-CC-BY-4.0.txt", licenses / "Solar icons, CC BY 4.0.txt")
    shutil.copyfile(look / "fonts/geist/LICENSE-OFL.txt", licenses / "Geist.txt")


def mac(build, release, dev=False):
    parent = build if dev else build / "bundle/macos"
    parent.mkdir(parents=True, exist_ok=True)
    name = DEV_APP if dev else "Zephium.app"
    with tempfile.TemporaryDirectory(dir=parent) as work:
        app = Path(work) / name
        contents = app / "Contents"
        binaries = contents / "MacOS"
        binaries.mkdir(parents=True)
        assets = contents / "Resources"
        assets.mkdir()
        (contents / "Info.plist").write_bytes(info(release, dev))
        shutil.copyfile(PACK / "icons/icon.icns", assets / "icon.icns")
        # All blocker modes re-exec the signed main binary.
        shutil.copy(build / EXE, binaries)
        # Agents reach the app's tools through the program beside it, in every copy.
        shutil.copy(build / "zephium-cli", binaries)
        run("codesign", "--force", "--sign", "-", "--timestamp=none", binaries / "zephium-cli")
        if not dev:
            resources(assets)
        run("codesign", "--force", "--sign", "-", "--timestamp=none",
            "--entitlements", PACK / "Entitlements.plist", app)
        run("codesign", "--verify", "--deep", "--strict", app)
        if (parent / name).exists():
            shutil.rmtree(parent / name)
        app.rename(parent / name)
    return parent / name


def openers(folder):
    for name, (about, words) in OPENERS.items():
        script = folder / name
        script.write_text(f'#!/bin/bash\n# {about}\ncd "$(dirname "$0")" && open -n "{DEV_APP}"{words}\n')
        script.chmod(0o755)


def update_archive(app, output):
    run("/usr/bin/tar", "-czf", output, "-C", app.parent, app.name)


def unsigned_archive(app):
    app = app.absolute()
    destination = app.parent.parent / "unsigned"
    destination.mkdir(exist_ok=True)
    output = destination / "Zephium.app.tar.gz"
    with tempfile.TemporaryDirectory(dir=destination) as work:
        archive = Path(work) / output.name
        update_archive(app, archive)
        required = {
            "Zephium.app/Contents/Info.plist",
            f"Zephium.app/Contents/MacOS/{EXE}",
            "Zephium.app/Contents/MacOS/zephium-cli",
            "Zephium.app/Contents/Resources/licenses/THIRD_PARTY_NOTICES.txt",
        }
        with tarfile.open(archive, "r|gz") as payload:
            for entry in payload:
                if entry.isfile() and entry.size:
                    required.discard(entry.name)
        if required:
            raise RuntimeError(f"Missing update files: {sorted(required)}")
        archive.replace(output)
    return output


def image(app, release):
    bundle = app.parent.parent
    dest = bundle / "dmg" / f"Zephium_{release}_aarch64.dmg"
    dest.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=bundle) as work:
        stage = Path(work) / "volume"
        stage.mkdir()
        run("ditto", app, stage / app.name)
        (stage / "Applications").symlink_to("/Applications")
        # Create HFS+ directly. No disk attachment or Finder registration.
        raw = Path(work) / "volume.dmg"
        run("hdiutil", "makehybrid", "-hfs", "-hfs-volume-name", "Zephium",
            "-o", raw, stage)
        run("hdiutil", "convert", raw, "-ov", "-format", "UDZO", "-o", dest)
        run("hdiutil", "verify", dest)
    return dest


def windows(build, release):
    out = build / "bundle/nsis"
    out.mkdir(parents=True, exist_ok=True)
    compiler = shutil.which("makensis") or r"C:\Program Files (x86)\NSIS\makensis.exe"
    with tempfile.TemporaryDirectory(dir=out) as work:
        stage = Path(work)
        resources(stage)
        for binary in [EXE, "zephium-cli"]:
            shutil.copy(build / f"{binary}.exe", stage)
        run(compiler, "/V3", f"/DVERSION={release}", f"/DSTAGE={stage}",
            f"/DNUMERIC_VERSION={release.split('-')[0]}",
            f"/DBUNDLEID={CONFIG['identifier']}", f"/DOUT={out}", PACK / "windows/browser.nsi")
    return out / f"Zephium_{release}_x64-setup.exe"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target")
    parser.add_argument("--dev", action="store_true")
    parser.add_argument("--app-only", action="store_true")
    args = parser.parse_args()
    release = version()
    build = target_dir()
    command = ["cargo", "build", "--locked", "-j", "4", "-p", EXE, "-p", "zephium-cli"]
    if args.target:
        command.extend(["--target", args.target])
        build /= args.target
    if args.dev:
        command.extend(["--profile", "app"])
    else:
        command.append("--release")
    build /= "app" if args.dev else "release"
    binary = build / (f"{EXE}.exe" if sys.platform == "win32" else EXE)
    env = dict(os.environ, ZEPHIUM_CLI_VERSION=release, ZEPHIUM_CHANNEL="stable",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0")
    build_shell(command, env=env, binary=binary)
    if sys.platform == "darwin":
        app = mac(build, release, args.dev)
        if args.dev:
            openers(app.parent)
        if not args.app_only and not args.dev:
            print(image(app, release))
            print(unsigned_archive(app))
        print(app)
    elif sys.platform == "win32" and not args.dev:
        print(windows(build, release))
    else:
        parser.error("Use a native macOS or Windows build host.")


if __name__ == "__main__":
    main()
