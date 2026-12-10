# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""Widevine's host check on macOS and Windows: castLabs EVS VMP-signs the browser's binaries, as Helium's signing does
(engine/helium-macos/sign_and_package_app.sh, engine/helium-windows/signing.py): `python -m castlabs_evs.vmp -n sign`
(non-interactive). The account comes only from the environment, EVS_ACCOUNT_NAME and EVS_PASSWD, which EVS reads
itself; nothing here or in the repo names one (pip install castlabs-evs; one `python -m castlabs_evs.account signup`).
castLabs' order (github.com/castlabs/electron-releases/wiki/EVS): macOS VMP-signs BEFORE codesign, Windows AFTER
Authenticode. Without the account the step is skipped: the browser runs, but Widevine plays nothing on it.
"""
import os
import sys

ACCOUNT = ("EVS_ACCOUNT_NAME", "EVS_PASSWD")


def sign(*args):
    """The argv that VMP-signs: a file and where its .sig goes, or `--intermediate` and a library."""
    return [sys.executable, "-m", "castlabs_evs.vmp", "-n", "sign", *map(str, args)]


def skipped(what):
    """None while the account is set; else the line saying `what` goes without a VMP signature, and why."""
    unset = [name for name in ACCOUNT if not os.environ.get(name)]
    if not unset:
        return None
    return (f"VMP signing skipped: {' and '.join(unset)} unset, so {what} has no Widevine signature (protected "
            f"content won't play); set the castLabs EVS account in the environment to sign")
