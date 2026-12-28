import datetime
import plistlib
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from passkeys import APP, PASSKEY, TEAM, grants, sign_app


def fixture():
    claims = {TEAM: "TEAM", APP: "TEAM.app.example", PASSKEY: True}
    return dict(TeamIdentifier=["TEAM"], ApplicationIdentifierPrefix=["TEAM"],
                Entitlements=claims, ProvisionsAllDevices=True, Platform=["OSX"],
                DeveloperCertificates=[b"fixture"], ExpirationDate=datetime.datetime.max)


class Passkeys(unittest.TestCase):
    @patch("passkeys.subprocess")
    def test_without_a_grant_only_the_original_entitlements_are_used(self, calls):
        with TemporaryDirectory() as work:
            app = Path(work) / "Example.app"
            base = Path(work) / "Entitlements.plist"
            sign_app(app, ["mock"], "TEAM", "app.example", base, None, Path(work))
            calls.check_output.assert_not_called()
            calls.run.assert_called_once_with(
                ["mock", "--options", "runtime", "--entitlements", base, app],
                check=True, stdin=calls.DEVNULL)

    @patch("passkeys.subprocess")
    def test_only_a_signer_in_the_grant_is_accepted(self, calls):
        for signer in [b"fixture", b"unrelated"]:
            with TemporaryDirectory() as folder:
                work = Path(folder)
                app = work / "Example.app"
                (app / "Contents").mkdir(parents=True)
                base = work / "base.plist"
                base.write_bytes(plistlib.dumps({"example": True}))
                supplied = work / "fixture"
                supplied.write_bytes(b"made up")
                (work / "signer0").write_bytes(signer)
                allowed = {**fixture()["Entitlements"], "example": True}
                calls.check_output.side_effect = [plistlib.dumps(fixture()), plistlib.dumps(allowed)]
                args = (app, ["mock"], "TEAM", "app.example", base, supplied, work)
                if signer == b"fixture":
                    sign_app(*args)
                    self.assertEqual((app / "Contents/embedded.provisionprofile").read_bytes(),
                                     supplied.read_bytes())
                    self.assertEqual(plistlib.loads((work / "Entitlements.plist").read_bytes()),
                                     allowed)
                else:
                    with self.assertRaises(SystemExit):
                        sign_app(*args)

    def test_only_exact_developer_id_grants_reach_the_app(self):
        profile = fixture()
        claims = profile["Entitlements"]
        self.assertEqual(grants(profile, "TEAM", "app.example"), claims)
        for key, bad in [(TEAM, "OTHER"), (APP, "TEAM.*"), (APP, "TEAM.app.example.dev"),
                         (PASSKEY, 1), (PASSKEY, False), (PASSKEY, None)]:
            with self.assertRaises(SystemExit):
                grants(dict(profile, Entitlements={**claims, key: bad}), "TEAM", "app.example")
        for bad in [dict(TeamIdentifier=["OTHER"]), dict(Platform=["iOS"]),
                    dict(ExpirationDate=datetime.datetime.min), dict(ProvisionsAllDevices=False)]:
            with self.assertRaises(SystemExit):
                grants({**profile, **bad}, "TEAM", "app.example")
