#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: engine/release.py sign [--key K] [--password-file P] FILE...
       engine/release.py manifest --version V --base-url URL [--notes URL] --out FILE DIR

The update signatures and manifest, as 0.6.6's `wubble-release` wrote them (tag v0.6.6, crates/wubble-release; the
schema: crates/wubble-core/src/update/manifest.rs there), so 0.6.6's updater and install.sh take them:
  sign      FILE.minisig beside each FILE: minisign's prehashed signature (the `minisign` CLI, 0.10 or later, whose key
            and signature files are the ones rust-minisign wrote for wubble-release), trusted comment `file:<name>`.
            The key is the update key (default ~/.config/wubble-release/wubble-update.key); its password is the
            password file's text (default ~/.config/wubble-release/password; give --password-file '' for a key
            without one), fed to minisign on its standard input, never on a command line or printed.
  manifest  The manifest of release V from DIR's wubble-V-<platform>.tar.xz, each with its .minisig: schema 1, the
            version, the date (UTC), the release page (default: the base URL's /download/ as /tag/), and per platform
            the archive's URL under --base-url, its size, SHA-256 and signature text. Sign it after (`sign FILE`).
docs/release.md has the whole release.
"""
import argparse
import datetime
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

KEYS = Path.home() / ".config" / "wubble-release"
# 0.6.6's update::PLATFORMS: every platform id a manifest can carry, as the archives' names spell it
PLATFORMS = ("linux-x86_64", "macos-aarch64", "macos-x86_64")
SCHEMA = 1
VERSION = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?")


def sign(key, password_file, files):
    password = Path(password_file).read_bytes() if password_file else b""
    if password and not password.endswith(b"\n"):
        password += b"\n"
    for file in files:
        command = ["minisign", "-S", "-s", str(key), "-m", str(file), "-t", f"file:{file.name}"]
        subprocess.run(command, input=password, check=True, stdout=subprocess.DEVNULL)
        print(f"signed {file.name}")


def manifest(version, base_url, notes, out, folder):
    platforms = {}
    for platform in PLATFORMS:
        archive = folder / f"wubble-{version}-{platform}.tar.xz"
        if not archive.is_file():
            continue
        digest, size = hashlib.sha256(), 0
        with archive.open("rb") as f:
            while chunk := f.read(1 << 20):
                digest.update(chunk)
                size += len(chunk)
        platforms[platform] = {
            "url": f"{base_url.rstrip('/')}/{archive.name}",
            "size": size,
            "sha256": digest.hexdigest(),
            "signature": Path(f"{archive}.minisig").read_text(),
        }
    if not platforms:
        sys.exit(f"release: no update archive (wubble-{version}-<platform>.tar.xz) in {folder}")
    date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    body = {"schema": SCHEMA, "version": version, "date": date,
            "notes": notes or base_url.replace("/download/", "/tag/", 1), "platforms": platforms}
    out.write_text(json.dumps(body, indent=2) + "\n")
    print(f"wrote {out} for {version}: {', '.join(platforms)}")


def main():
    ap = argparse.ArgumentParser(description="wubble's update signatures and manifest (see the module docstring)")
    sub = ap.add_subparsers(dest="command", required=True)
    s = sub.add_parser("sign")
    s.add_argument("--key", type=Path, default=KEYS / "wubble-update.key")
    s.add_argument("--password-file", default=str(KEYS / "password"))
    s.add_argument("files", type=Path, nargs="+")
    m = sub.add_parser("manifest")
    m.add_argument("--version", required=True)
    m.add_argument("--base-url", required=True)
    m.add_argument("--notes")
    m.add_argument("--out", type=Path, required=True)
    m.add_argument("dir", type=Path)
    args = ap.parse_args()
    if args.command == "sign":
        sign(args.key, args.password_file, args.files)
    else:
        if not VERSION.fullmatch(args.version):
            sys.exit(f"release: not a version: {args.version}")
        manifest(args.version, args.base_url, args.notes, args.out, args.dir)


if __name__ == "__main__":
    main()
