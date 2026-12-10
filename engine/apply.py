#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: engine/apply.py <chromium-src> [--check] [--target linux|win|mac]

Puts wubble into a Chromium tree that already has Helium's series (Linux, Windows or macOS): copies engine/src/wubble to
<src>/wubble (//wubble), the store (crates/wubble-core) to <src>/wubble/core and the shell's build (shell/dist, with
its files.json) to <src>/wubble/shell, then applies engine/patches/series in order, strictly (exact context, no fuzz;
line offsets are fine), then brands the tree (engine/brand.py: wubble's name in the UI strings, its icons).

The copy is rsync -a --delete's: a file is copied when its size or time differs and keeps its time, so only what
changed here recompiles; what the source no longer has is deleted. Each patch applied is stamped by name and hash in
<src>/.wubble-patches: a patch whose context a later patch changed no longer reverses cleanly, so the stamp is what
says it is in. A series line may name the targets it is for after the patch (`win-frame.patch win`); a line naming
none is for every target. --target is the tree's (default: this machine's, so the cross build passes win).
--check changes nothing and reports, per item, whether it is applied, would apply, or has drifted.

GNU patch does the applying everywhere: the system's, on Windows the one in the tree's Git for Windows (third_party/git,
Helium for Windows' own patch tool), on macOS Homebrew's gpatch before Apple's older patch (brew install gpatch;
engine/build-macos.py asks for it).

Modelled on Ardia v0.2.50 engine/ardiacore-linux/apply.sh (copy the layer, --check reports drift), Copyright 2026
Mantra Patel, Apache-2.0.
"""
import argparse
import filecmp
import hashlib
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

ENGINE = Path(__file__).resolve().parent
ROOT = ENGINE.parent
SHELL = ROOT / "shell" / "dist"
# //wubble's parts: where each comes from, where it goes under <src>, and the top-level names the copy leaves alone
# (neither copied nor deleted).
LAYER = (
    (ENGINE / "src" / "wubble", "wubble", {"shell", "core"}),
    (SHELL, "wubble/shell", set()),
    (ROOT / "crates" / "wubble-core", "wubble/core", {"target", "VERSION"}),
)
TARGETS = {"linux": "linux", "win32": "win", "darwin": "mac"}
STRICT = ["-p1", "-F0", "-N", "-s", "--no-backup-if-mismatch"]


def walk(root, keep):
    """os.walk relative to root, without the top-level names in keep."""
    for dirpath, dirs, files in os.walk(root):
        rel = Path(dirpath).relative_to(root)
        if rel == Path("."):
            dirs[:] = [d for d in dirs if d not in keep]
            files = [f for f in files if f not in keep]
        yield rel, dirs, files


def sync(src, dst, keep, check):
    """rsync -a --delete from src to dst, names in keep at the top left alone; returns whether anything differed."""
    wanted = {rel / name: name in dirs for rel, dirs, files in walk(src, keep) for name in dirs + files}
    differed = False
    for rel, dirs, files in walk(dst, keep):
        gone = [rel / name for name in dirs + files if wanted.get(rel / name) != (name in dirs)]
        dirs[:] = [d for d in dirs if rel / d not in gone]
        differed |= bool(gone)
        for path in [] if check else [dst / g for g in gone]:
            if path.is_dir() and not path.is_symlink():
                shutil.rmtree(path)
            else:
                path.unlink()
    for path, is_dir in wanted.items():
        have = dst / path
        # compared by content and copied with a fresh time: a copy keeping its source's older time would let ninja skip
        # it when an older version comes back (a baseline build, then the merge again, linked the stale objects)
        if is_dir or (have.is_file() and filecmp.cmp(src / path, have, shallow=False)):
            continue
        differed = True
        if not check:
            have.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src / path, have)
            shutil.copymode(src / path, have)
    return differed


def main():
    parser = argparse.ArgumentParser(usage=__doc__.splitlines()[0][len("usage: "):])
    parser.add_argument("src", type=Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--target", choices=sorted(set(TARGETS.values())), default=TARGETS.get(sys.platform))
    args = parser.parse_args()
    # in order with patch's and brand.py's output when piped
    sys.stdout.reconfigure(line_buffering=True)
    src, check = args.src.resolve(), args.check
    if not (src / "chrome" / "VERSION").is_file():
        sys.exit(f"error: {src} is not a Chromium src directory")
    if not (SHELL / "files.json").is_file():
        sys.exit(f"error: no shell build in {SHELL}: run npm ci && npm run build in shell/")

    differed = [sync(origin, src / to, keep, check) for origin, to, keep in LAYER]
    if check:
        print("differs: //wubble (apply copies it)" if any(differed) else "same:    //wubble")
    else:
        # wubble's version, [workspace.package]'s in Cargo.toml, for GN to give the store as Cargo does (BUILD.gn
        # rustenv); written only when it changed, so gn gen does not run again for nothing
        version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        version_file = src / "wubble" / "core" / "VERSION"
        if not version_file.exists() or version_file.read_text().strip() != version:
            version_file.write_text(version + "\n", newline="\n")
        print("copied:  //wubble")

    patch = shutil.which("gpatch") or shutil.which("patch") or src / "third_party" / "git" / "usr" / "bin" / "patch.exe"
    strict = [str(patch), *STRICT, "-d", str(src)]
    stamp = src / ".wubble-patches"
    stamped = set(stamp.read_text().splitlines()) if stamp.exists() else set()
    drift = False
    for line in (ENGINE / "patches" / "series").read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        name, *targets = line.split()
        if targets and args.target not in targets:
            print(f"skipped: {name} (for {', '.join(targets)})")
            continue
        body = (ENGINE / "patches" / name).read_bytes()
        sum_line = f"{name} {hashlib.sha256(body).hexdigest()}"

        def patch_ok(*flags):
            return subprocess.run([*strict, *flags], input=body, capture_output=True).returncode == 0

        if sum_line in stamped:
            print(f"applied: {name}")
            continue
        if patch_ok("-R", "--dry-run"):
            verdict = "applied"
        elif not patch_ok("--dry-run"):
            print(f"drift:   {name}", file=sys.stderr)
            drift = True
            if check:
                continue
            sys.exit(1)
        elif check:
            print(f"applies: {name}")
            continue
        else:
            subprocess.run(strict, input=body, check=True)
            verdict = "patched"
        if not check:
            with stamp.open("a", newline="\n") as out:
                out.write(sum_line + "\n")
        print(f"{verdict}: {name}")

    subprocess.run([sys.executable, ENGINE / "brand.py", src, *(["--check"] if check else [])], check=True)
    sys.exit(1 if drift else 0)


if __name__ == "__main__":
    main()
