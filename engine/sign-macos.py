#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: python3 engine/sign-macos.py APP [--identity ID] [--notary-profile NAME] [--version V] [--arch A]
                                       [--out DIR] [--dry-run]

Signs, notarizes and packs a built Wubble.app (engine/build-macos.py's out/Default/<name>.app), as
scripts/release/package-macos.sh of tag v0.6.6 did for the CEF app, on the owner's Mac:
  0. Widevine's VMP signature of the framework's binary (castLabs EVS, engine/evs.py: EVS_ACCOUNT_NAME and EVS_PASSWD
     from the environment; skipped with a line saying so when unset), into its Resources/<binary>.sig, before any
     codesign (castLabs' order on macOS, helium-macos' sign_and_package_app.sh), so the seal covers the .sig;
  1. codesign every Mach-O file and bundle inside out (hardened runtime, secure timestamp), each with its role's
     entitlements (ENTITLEMENTS below), then the app; verify;
  2. notarytool submit --wait the app (zipped by ditto), stapler staple, spctl assess;
  3. a .dmg (the app and an /Applications link, hdiutil UDZO), signed, notarized and stapled;
  4. dist/wubble-<V>-macos-<arch>.dmg and its .sha256 in --out (default dist/).
The identity ("Developer ID Application: ...", WUBBLE_SIGN_IDENTITY) and the notarytool keychain profile
(`xcrun notarytool store-credentials NAME ...`, WUBBLE_NOTARY_PROFILE) come only from the flags or the environment:
nothing here or in the repo names one. Nothing edits the bundle after it is signed.
--dry-run prints the commands (the plan is a pure function of the bundle), VMP signing included, and runs none; it
needs neither identity, profile, EVS account nor a Mac. Written without a Mac at hand: check each step on first use (todo/macos-roadmap.md M2).

Entitlements follow Chromium's own plists (chrome/app/*-entitlements.plist, BSD-3-Clause): the renderer and GPU
helpers have the JIT, the plain helpers no library validation (which Widevine's CDM, signed by Google, needs: Helium's
widevine-helper-entitlements.patch gives Chrome's own signer the same), the app its devices. Restricted ones (passkeys, keychain access
groups) need a provisioning profile and are the owner's M2 step, not here.
"""
import argparse
import os
import platform
import plistlib
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

import evs

# Role -> entitlements, Chromium 159's (chrome/app/app-entitlements.plist for the app, helper-entitlements.plist,
# helper-renderer-entitlements.plist and helper-gpu-entitlements.plist for the helpers, as
# chrome/installer/mac/signing/parts.py gives them out). A bundle's role is its name's suffix (content's and chrome's
# helper apps, content/public/app/mac_helpers.gni: "<Name> Helper (Renderer).app"), the top bundle is "main",
# everything else (loose dylibs, the crashpad handler, the alerts helper, wubble-mcp) "plain". To give a role more, add
# keys here, not a branch below.
ENTITLEMENTS = {
    "main": [
        "com.apple.security.device.audio-input",
        "com.apple.security.device.bluetooth",
        "com.apple.security.device.camera",
        "com.apple.security.device.print",
        "com.apple.security.device.usb",
        "com.apple.security.personal-information.location",
        "com.apple.security.personal-information.photos-library",
    ],
    "helper": ["com.apple.security.cs.disable-library-validation"],
    "renderer": ["com.apple.security.cs.allow-jit"],
    "gpu": ["com.apple.security.cs.allow-jit"],
    "plain": [],
}
ROLE_SUFFIXES = {
    " Helper.app": "helper",
    " Helper (Renderer).app": "renderer",
    " Helper (GPU).app": "gpu",
    " Helper (Aperitif).app": "helper",
    " Helper (Aperitif Renderer).app": "renderer",
    " Helper (Aperitif GPU).app": "gpu",
}
BUNDLE_EXTENSIONS = (".app", ".framework", ".xpc")
MACHO_MAGICS = {
    bytes.fromhex(m)
    for m in ("feedface", "feedfacf", "cefaedfe", "cffaedfe", "cafebabe", "bebafeca", "cafebabf", "bfbafeca")
}
ARCHES = {"arm64": "aarch64", "aarch64": "aarch64", "x86_64": "x86_64"}


def is_macho(path):
    with open(path, "rb") as f:
        return f.read(4) in MACHO_MAGICS


def units(app):
    """(path, role) for everything to sign, contents before the bundle holding them, the app last. Symlinks are
    skipped (a framework's Versions/Current): codesign follows them from the bundle."""
    found = []
    for root, dirs, files in os.walk(app):
        for name in dirs + files:
            path = Path(root, name)
            if path.is_symlink():
                continue
            if path.is_dir() and name.endswith(BUNDLE_EXTENSIONS):
                found.append((path, next((r for s, r in ROLE_SUFFIXES.items() if name.endswith(s)), "plain")))
            elif path.is_file() and is_macho(path):
                found.append((path, "plain"))
    found.sort(key=lambda unit: -len(unit[0].parts))
    return found + [(Path(app), "main")]


def entitlements_plists(work):
    """Role -> the plist file written under `work` (none for a role without entitlements)."""
    plists = {}
    for role, keys in ENTITLEMENTS.items():
        if keys:
            plists[role] = Path(work, f"{role}.entitlements")
            plists[role].write_bytes(plistlib.dumps({key: True for key in keys}))
    return plists


def plan(app, identity, profile, version, arch, out, work, plists, vmp):
    """Every command of the release, in order, as argv lists, VMP signing first when `vmp`. Pure: reads the bundle,
    runs and writes nothing."""
    app, out, work = Path(app), Path(out), Path(work)
    sign = ["codesign", "--force", "--timestamp", "--options", "runtime", "--sign", identity]
    notarize = lambda path: ["xcrun", "notarytool", "submit", str(path), "--keychain-profile", profile, "--wait"]
    name = f"wubble-{version}-macos-{arch}"
    dmg, stage, zipped = out / f"{name}.dmg", work / "dmg", work / "app.zip"
    commands = []
    # Chrome checks "<Name> Framework" against Resources/"<Name> Framework.sig" (chrome/common/media/cdm_host_file_path.cc)
    for framework in app.glob("Contents/Frameworks/* Framework.framework") if vmp else []:
        commands.append(evs.sign(framework / framework.stem, framework / "Resources" / f"{framework.stem}.sig"))
    for path, role in units(app):
        entitlements = ["--entitlements", str(plists[role])] if role in plists else []
        commands.append([*sign, *entitlements, str(path)])
    commands += [
        ["codesign", "--verify", "--deep", "--strict", "--verbose=2", str(app)],
        ["ditto", "-c", "-k", "--keepParent", str(app), str(zipped)],
        notarize(zipped),
        ["xcrun", "stapler", "staple", str(app)],
        ["spctl", "--assess", "--type", "execute", "--verbose", str(app)],
        ["mkdir", "-p", str(stage), str(out)],
        ["ditto", str(app), str(stage / app.name)],
        ["ln", "-s", "/Applications", str(stage / "Applications")],
        ["rm", "-f", str(dmg)],
        ["hdiutil", "create", "-volname", app.stem, "-srcfolder", str(stage), "-format", "UDZO", "-ov", str(dmg)],
        [*sign, str(dmg)],
        notarize(dmg),
        ["xcrun", "stapler", "staple", str(dmg)],
        ["sh", "-c", f"cd {shlex.quote(str(out))} && shasum -a 256 {dmg.name} > {dmg.name}.sha256"],
    ]
    return commands


def main():
    ap = argparse.ArgumentParser(description="sign, notarize and pack Wubble.app (see the module docstring)")
    ap.add_argument("app", type=Path)
    ap.add_argument("--identity", default=os.environ.get("WUBBLE_SIGN_IDENTITY"))
    ap.add_argument("--notary-profile", default=os.environ.get("WUBBLE_NOTARY_PROFILE"))
    ap.add_argument("--version", help="default: the app's CFBundleShortVersionString")
    ap.add_argument("--arch", default=ARCHES.get(platform.machine()), choices=sorted(set(ARCHES.values())))
    ap.add_argument("--out", type=Path, default=Path(__file__).resolve().parent.parent / "dist")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    if not args.dry_run:
        if sys.platform != "darwin":
            sys.exit("sign-macos: runs on macOS only (--dry-run prints the plan anywhere)")
        for flag, value in (("--identity or WUBBLE_SIGN_IDENTITY", args.identity),
                            ("--notary-profile or WUBBLE_NOTARY_PROFILE", args.notary_profile)):
            if not value:
                sys.exit(f"sign-macos: set {flag}")
    if not (args.app / "Contents" / "Info.plist").is_file():
        sys.exit(f"sign-macos: {args.app} is not an app bundle")
    if not args.arch:
        sys.exit(f"sign-macos: unknown processor {platform.machine()}: pass --arch")
    version = args.version or plistlib.loads((args.app / "Contents" / "Info.plist").read_bytes())["CFBundleShortVersionString"]

    skip = evs.skipped("the framework")
    if skip:
        print(f"sign-macos: {skip}", flush=True)
    with tempfile.TemporaryDirectory(prefix="wubble-sign-") as work:
        plists = entitlements_plists(work)
        commands = plan(args.app, args.identity or "<identity>", args.notary_profile or "<profile>", version,
                        args.arch, args.out, work, plists, vmp=args.dry_run or not skip)
        for command in commands:
            print("+", shlex.join(command), flush=True)
            if not args.dry_run:
                subprocess.run(command, check=True)


if __name__ == "__main__":
    main()
