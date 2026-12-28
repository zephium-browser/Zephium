#!/usr/bin/env python3
"""Sign only on a provisioned, noninteractive Developer ID signing host."""
import argparse
import json
import os
import plistlib
import subprocess
import tempfile
from pathlib import Path

from passkeys import sign_app
from bundle import CONFIG, EXE, PACK, image, run, target_dir, update_archive, version


def required(name):
    value = os.environ.get(name)
    if not value:
        raise SystemExit(f"{name} is required for distribution signing")
    return value


def notarize(path, staple):
    result = subprocess.check_output(["xcrun", "notarytool", "submit", path,
        "--key", required("APPLE_API_KEY_PATH"), "--key-id", required("APPLE_API_KEY"),
        "--issuer", required("APPLE_API_ISSUER"), "--wait", "--timeout", "30m",
        "--output-format", "json"], stdin=subprocess.DEVNULL, timeout=1900)
    if json.loads(result)["status"] != "Accepted":
        raise SystemExit("Notarization refused")
    run("xcrun", "stapler", "staple", staple)
    run("xcrun", "stapler", "validate", staple)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target")
    parser.add_argument("--passkey-profile", type=Path,
                        default=os.environ.get("APPLE_PASSKEY_PROFILE") or None)
    args = parser.parse_args()
    identity = required("APPLE_SIGNING_IDENTITY")
    team = required("APPLE_TEAM_ID")
    if not identity.startswith("Developer ID Application: ") or not identity.endswith(f"({team})"):
        raise SystemExit("Expected the team's full Developer ID Application identity")
    for key in ["APPLE_API_KEY_PATH", "APPLE_API_KEY", "APPLE_API_ISSUER", "TAURI_SIGNING_PRIVATE_KEY"]:
        required(key)
    if not Path(required("APPLE_API_KEY_PATH")).is_file():
        raise SystemExit("Missing notarization API key")
    build = target_dir() / (args.target or "") / "release"
    app = build / "bundle/macos/Zephium.app"
    release = version()
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    if (info["CFBundleIdentifier"], info["CFBundleExecutable"], info["CFBundleShortVersionString"]) != (
            CONFIG["identifier"], EXE, release):
        raise SystemExit("Rebuild the release app before signing")
    run("codesign", "--verify", "--deep", "--strict", app)
    sign = ["codesign", "--force", "--timestamp", "--sign", identity]
    run(*sign, "--options", "runtime", app / "Contents/MacOS/zephium-cli", stdin=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory(dir=build) as temp:
        sign_app(app, sign, team, CONFIG["identifier"], PACK / "Entitlements.plist",
                 args.passkey_profile, Path(temp))
    run("codesign", "--verify", "--deep", "--strict", app)
    with tempfile.TemporaryDirectory(dir=build) as temp:
        archive = Path(temp) / "Zephium.zip"
        run("ditto", "-c", "-k", "--keepParent", app, archive)
        notarize(archive, app)
    update = app.with_suffix(".app.tar.gz")
    update_archive(app, update)
    run("cargo", "run", "--locked", "-j", "4", "-p", "xtask", "--",
        "sign-macos-updater", update, release)
    dmg = image(app, release)
    run(*sign, dmg, stdin=subprocess.DEVNULL)
    notarize(dmg, dmg)


if __name__ == "__main__":
    main()
