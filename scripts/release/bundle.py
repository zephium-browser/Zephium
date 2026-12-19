#!/usr/bin/env python3
"""Build a native bundle. No installation, system registration or launch."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PACK = ROOT / "packaging"
CONFIG = json.loads((PACK / "release.json").read_text())
EXE = "zephium-shell"


def run(*args, **kwargs):
    subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def version():
    data = subprocess.check_output(["cargo", "metadata", "--locked", "--format-version",
                                    "1", "--no-deps"], cwd=ROOT)
    return next(p["version"] for p in json.loads(data)["packages"] if p["name"] == EXE)


def info(release, dev=False):
    data = plistlib.loads((PACK / "Info.plist").read_bytes())
    name = "Zephium Two Dev" if dev else "Zephium"
    data.update(CFBundleName=name, CFBundleDisplayName=name, CFBundleExecutable=EXE,
                CFBundleIdentifier=CONFIG["developmentIdentifier" if dev else "identifier"],
                CFBundlePackageType="APPL", CFBundleVersion=release.split("-")[0],
                CFBundleShortVersionString=release, CFBundleIconFile="icon.icns",
                NSPrincipalClass="NSApplication", NSHighResolutionCapable=True,
                LSMinimumSystemVersion=CONFIG["bundle"]["macOS"]["minimumSystemVersion"],
                LSApplicationCategoryType="public.app-category.productivity",
                NSHumanReadableCopyright=CONFIG["bundle"]["copyright"])
    if dev:
        data.pop("CFBundleURLTypes")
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
    shutil.copyfile(ROOT / "crates/zephium-ui/assets/icons/LICENSE-hugeicons.md",
                    licenses / "Hugeicons.txt")
    (licenses / "Fonts.txt").write_text(
        "Zephium uses the fonts installed with your system.\n"
        "macOS · Apple system UI font and Menlo\n"
        "Windows · Segoe UI Variable, Cascadia Mono or Consolas from Microsoft\n",
        encoding="utf-8")


def mac(build, release, dev=False):
    parent = build if dev else build / "bundle/macos"
    parent.mkdir(parents=True, exist_ok=True)
    name = "Zephium Two Dev.app" if dev else "Zephium.app"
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
        if not dev:
            resources(assets)
            shutil.copy(build / "zephium-cli", binaries)
            run("codesign", "--force", "--sign", "-", "--timestamp=none", binaries / "zephium-cli")
        run("codesign", "--force", "--sign", "-", "--timestamp=none",
            "--entitlements", PACK / "Entitlements.plist", app)
        run("codesign", "--verify", "--deep", "--strict", app)
        if (parent / name).exists():
            shutil.rmtree(parent / name)
        app.rename(parent / name)
    return parent / name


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
    build = ROOT / "target"
    command = ["cargo", "build", "--locked", "-j", "4", "-p", EXE]
    if args.target:
        command.extend(["--target", args.target])
        build /= args.target
    if not args.dev:
        command.extend(["--release", "-p", "zephium-cli"])
    build /= "debug" if args.dev else "release"
    run(*command, env=dict(os.environ, ZEPHIUM_CLI_VERSION=release, ZEPHIUM_CHANNEL="stable",
                           CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0"))
    if sys.platform == "darwin":
        app = mac(build, release, args.dev)
        if not args.app_only and not args.dev:
            print(image(app, release))
        print(app)
    elif sys.platform == "win32" and not args.dev:
        print(windows(build, release))
    else:
        parser.error("Use a native macOS or Windows build host.")


if __name__ == "__main__":
    main()
