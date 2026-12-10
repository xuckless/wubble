# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""python3 engine/test_sign_macos.py: sign-macos.py's plan over a fake bundle (no Mac needed), and evs.py's skip."""
import importlib.util
import os
import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import evs

spec = importlib.util.spec_from_file_location("sign_macos", Path(__file__).with_name("sign-macos.py"))
sign = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sign)

MACHO = bytes.fromhex("cffaedfe") + b"\0" * 8
HELPERS = "Contents/Frameworks/W Framework.framework/Versions/1/Helpers"
FILES = {  # path in the fake bundle -> its role when signed
    "Contents/MacOS/Wubble": "plain",
    "Contents/Frameworks/W Framework.framework/Versions/1/W Framework": "plain",
    "Contents/Frameworks/W Framework.framework/Versions/1/Libraries/libx.dylib": "plain",
    f"{HELPERS}/W Helper (Renderer).app/Contents/MacOS/W Helper (Renderer)": "plain",
    f"{HELPERS}/W Helper.app/Contents/MacOS/W Helper": "plain",
    f"{HELPERS}/W Helper (Alerts).app/Contents/MacOS/W Helper (Alerts)": "plain",
    f"{HELPERS}/W Helper (GPU).app/Contents/MacOS/W Helper (GPU)": "plain",
    f"{HELPERS}/chrome_crashpad_handler": "plain",
}
BUNDLES = {
    "Contents/Frameworks/W Framework.framework": "plain",
    f"{HELPERS}/W Helper (Renderer).app": "renderer",
    f"{HELPERS}/W Helper.app": "helper",
    f"{HELPERS}/W Helper (Alerts).app": "plain",
    f"{HELPERS}/W Helper (GPU).app": "gpu",
}


class Plan(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.app = Path(self.tmp.name, "Wubble.app")
        for rel in FILES:
            (self.app / rel).parent.mkdir(parents=True, exist_ok=True)
            (self.app / rel).write_bytes(MACHO)
        for rel in BUNDLES:
            (self.app / rel).mkdir(parents=True, exist_ok=True)
        (self.app / "Contents/Resources").mkdir()
        (self.app / "Contents/Resources/readme.txt").write_text("not code")
        (self.app / "Contents/Frameworks/W Framework.framework/Versions/Current").symlink_to("1")
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleShortVersionString": "1.2.3"}))
        self.addCleanup(self.tmp.cleanup)

    def test_units_are_every_code_file_and_bundle_inside_out_the_app_last(self):
        found = sign.units(self.app)
        expected = {self.app / r: role for r, role in {**FILES, **BUNDLES}.items()} | {self.app: "main"}
        self.assertEqual(dict(found), expected)
        for i, (path, _) in enumerate(found):
            self.assertFalse(any(path.is_relative_to(earlier) for earlier, _ in found[:i]), f"{path} after its container")
        self.assertEqual(found[-1], (self.app, "main"))

    def test_plan_signs_then_notarizes_then_packs(self):
        with tempfile.TemporaryDirectory() as work:
            plists = sign.entitlements_plists(work)
            cmds = sign.plan(self.app, "ID", "PROF", "1.2.3", "aarch64", "/o", work, plists, vmp=False)
        verbs = [c[0] if c[0] != "xcrun" else c[1] for c in cmds]
        signs = verbs.count("codesign") - 2  # the verify and the dmg's
        self.assertEqual(signs, len(sign.units(self.app)))
        self.assertEqual(verbs[signs:], ["codesign", "ditto", "notarytool", "stapler", "spctl", "mkdir", "ditto", "ln",
                                         "rm", "hdiutil", "codesign", "notarytool", "stapler", "sh"])
        for c in cmds[:signs]:
            self.assertIn("runtime", c)
            self.assertIn("ID", c)
            role = dict(sign.units(self.app))[Path(c[-1])]
            self.assertEqual("--entitlements" in c, bool(sign.ENTITLEMENTS[role]), c[-1])
            if sign.ENTITLEMENTS[role]:
                self.assertTrue(c[c.index("--entitlements") + 1].endswith(f"{role}.entitlements"))
        self.assertTrue(any("wubble-1.2.3-macos-aarch64.dmg" in part for part in cmds[-1]))
        self.assertTrue(all("PROF" in c for c in cmds if "notarytool" in c))

    def test_vmp_signs_the_framework_binary_before_any_codesign(self):
        framework = self.app / "Contents/Frameworks/W Framework.framework"
        with tempfile.TemporaryDirectory() as work:
            plists = sign.entitlements_plists(work)
            plain = sign.plan(self.app, "ID", "PROF", "1.2.3", "aarch64", "/o", work, plists, vmp=False)
            cmds = sign.plan(self.app, "ID", "PROF", "1.2.3", "aarch64", "/o", work, plists, vmp=True)
        self.assertEqual(cmds[0], evs.sign(framework / "W Framework", framework / "Resources/W Framework.sig"))
        self.assertEqual(cmds[0][1:5], ["-m", "castlabs_evs.vmp", "-n", "sign"])
        self.assertEqual(cmds[1:], plain)
        self.assertFalse(any("castlabs_evs.vmp" in c for c in plain))

    def test_evs_skips_unless_the_whole_account_is_set(self):
        cases = [  # (name, environment) -> the variables the skip names, none: signs
            ("both set", {"EVS_ACCOUNT_NAME": "a", "EVS_PASSWD": "p"}, []),
            ("none set", {}, ["EVS_ACCOUNT_NAME", "EVS_PASSWD"]),
            ("no password", {"EVS_ACCOUNT_NAME": "a"}, ["EVS_PASSWD"]),
            ("no account", {"EVS_PASSWD": "p"}, ["EVS_ACCOUNT_NAME"]),
            ("empty password", {"EVS_ACCOUNT_NAME": "a", "EVS_PASSWD": ""}, ["EVS_PASSWD"]),
        ]
        for name, env, unset in cases:
            with self.subTest(name), mock.patch.dict(os.environ, env, clear=True):
                skip = evs.skipped("X")
                self.assertEqual(skip is None, not unset)
                for variable in unset:
                    self.assertIn(variable, skip)
                if skip:
                    self.assertIn("X", skip)

    def test_plist_holds_exactly_the_roles_keys(self):
        with tempfile.TemporaryDirectory() as work:
            plists = sign.entitlements_plists(work)
            self.assertEqual(set(plists), {r for r, k in sign.ENTITLEMENTS.items() if k})
            for role, path in plists.items():
                self.assertEqual(set(plistlib.loads(path.read_bytes())), set(sign.ENTITLEMENTS[role]))


if __name__ == "__main__":
    unittest.main()
