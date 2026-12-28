"""Optional Developer ID provisioning for browser passkeys."""
import datetime
import plistlib
import subprocess
from pathlib import Path

PASSKEY = "com.apple.developer.web-browser.public-key-credential"
APP = "com.apple.application-identifier"
TEAM = "com.apple.developer.team-identifier"


def grants(profile, team, bundle):
    expected = {APP: f"{team}.{bundle}", TEAM: team, PASSKEY: True}
    entitlements = profile.get("Entitlements", {})
    expiry = profile.get("ExpirationDate")
    if (profile.get("TeamIdentifier") != [team]
            or profile.get("ApplicationIdentifierPrefix") != [team]
            or "OSX" not in profile.get("Platform", [])
            or profile.get("ProvisionsAllDevices") is not True
            or not isinstance(expiry, datetime.datetime)
            or expiry <= datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)
            or not profile.get("DeveloperCertificates")
            or entitlements.get(APP) != expected[APP]
            or entitlements.get(TEAM) != team
            or entitlements.get(PASSKEY) is not True):
        raise SystemExit(f"Expected a valid macOS Developer ID passkey profile for {team}.{bundle}")
    return expected


def sign_app(app, sign, team, bundle, base, supplied, work):
    embedded = app / "Contents/embedded.provisionprofile"
    if embedded.exists() or embedded.is_symlink():
        raise SystemExit("Unexpected embedded profile. Rebuild before signing.")
    if supplied:
        with Path(supplied).open("rb") as source:
            raw = source.read(4 * 1024 * 1024 + 1)
        if not 0 < len(raw) <= 4 * 1024 * 1024:
            raise SystemExit("Invalid provisioning profile size")
        decoded = subprocess.check_output(
            ["/usr/bin/security", "cms", "-D"], input=raw, timeout=30)
        profile = plistlib.loads(decoded)
        allowed = plistlib.loads(base.read_bytes())
        allowed.update(grants(profile, team, bundle))
        base = work / "Entitlements.plist"
        base.write_bytes(plistlib.dumps(allowed))
        with embedded.open("xb") as output:
            output.write(raw)

    subprocess.run([*sign, "--options", "runtime", "--entitlements", base, app],
                   check=True, stdin=subprocess.DEVNULL)
    if supplied:
        prefix = work / "signer"
        signed = subprocess.check_output(
            ["codesign", "-d", "--extract-certificates", prefix,
             "--entitlements", "-", "--xml", app], timeout=30)
        actual = plistlib.loads(signed)
        if (actual != allowed or actual.get(PASSKEY) is not True
                or embedded.read_bytes() != raw
                or (work / "signer0").read_bytes() not in profile["DeveloperCertificates"]):
            raise SystemExit("Signed app identity or passkey entitlements do not match the profile")
