#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: python3 engine/build-macos.py [--arch arm64|x86_64] [--rebase-in-place] [target ...]

Builds wubble's Chromium for macOS, natively, the way engine/build-linux.sh builds it for Linux, from Helium for macOS
(engine/helium-macos, vendored; its steps are build.sh's and devutils/shared.sh's, run here through Helium's own tools
in the shared helium-chromium of engine/helium-linux, pointed at our tree):
  1. Helium for macOS' steps, each stamped in the tree (.wubble-<step>.stamp) so a later run skips it: the Chromium
     tarball (mac, hash-checked, for this Mac's CPU) with Sparkle's sources and Helium's deps; pruning and the patch
     series (helium-chromium's, then helium-macos'); domain and name substitution; the translations; Helium's version;
     the macOS and shared resources.
  2. The shell (shell/ at the repo root, Preact): npm ci and npm run build, into shell/dist.
  3. engine/apply.py --target mac: //wubble with the shell's build, and engine/patches/series.
  4. args.gn: Helium's flags.gn and flags.macos.gn plus WUBBLE_ARGS and the target CPU (written only when it changed),
     configure_siso, gn gen, and autoninja for the targets given (default Helium's: chrome, chromedriver), Blink's
     bindings generators first at -j 2: each starts cpu_count Python workers (macOS' spawn start method, ~100 MB
     each), and eight at once thrashed a 16 GB Mac (2026-12-10).
  5. The agent relay (crates/wubble-mcp, cargo release) and, if one was built, wubble-ffmpeg (out/Default/wubble-ffmpeg)
     into Wubble.app/Contents/MacOS, beside the browser's executable, where //wubble (DIR_EXE) and the npm launcher
     look for them.
--rebase-in-place first moves a built tree to the Helium and wubble series checked out now without rebuilding what
did not change: steps 1 to 3 run in a side tree (WUBBLE_MAC_BUILD/rebase/src, from the cached tarball), and only the
files whose contents differ are copied into src (rsync -r -c, without -t: a copied file gets a fresh time, the others
keep theirs). Reverse-applying the old series cannot do it: the domain and name substitutions after the patches have no
backup and change the patches' context. Files in src the side tree lacks are listed in WUBBLE_MAC_BUILD/rebase-missing.txt,
never deleted. The side tree is deleted at the end, whatever happened.
Not done here: Helium's PGO profile (WUBBLE_ARGS turns PGO off, as on Linux), sccache/ccache, remote execution, Sparkle
(WUBBLE_ARGS keeps it off: updates come only from wubble's own manifest), and signing and the .dmg
(engine/sign-macos.py).

Needs a Mac with Xcode 26 and its Metal toolchain (xcodebuild -downloadComponent MetalToolchain), Homebrew's python@3.13
(3.11 or later), zstd, coreutils and gpatch (apply.py prefers it to Apple's older patch), pip's requests and pillow
(Helium's resource generator), npm and cargo; docs: engine/helium-macos/docs/building.md. The tree lives in
WUBBLE_MAC_BUILD (default .local/engine/helium-macos/build, 100+ GB); out/Default/ holds Wubble.app (branding.patch's
PRODUCT_FULLNAME). Env: JOBS (autoninja's -j, default its own).
"""
import argparse
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

ENGINE = Path(__file__).resolve().parent
ROOT = ENGINE.parent
HELIUM = ENGINE / "helium-linux" / "helium-chromium"
MAC = ENGINE / "helium-macos"
BUILD = Path(os.environ.get("WUBBLE_MAC_BUILD", ROOT / ".local" / "engine" / "helium-macos" / "build"))
SRC = BUILD / "src"
OUT = SRC / "out" / "Default"
UTILS = HELIUM / "utils"
CACHE = BUILD / "download_cache"
# wubble's args beside Helium's, as the Linux and Windows builds have them: official, without Helium's PGO profile; and
# no Sparkle, Helium's macOS updater (chrome/updater/sparkle.gni), which wubble's own update check replaces
WUBBLE_ARGS = ["is_official_build=true", "chrome_pgo_phase=0", "enable_sparkle=false"]
# the build's CPU as gn names it, and the host's CPU as Helium's downloads overlays are named (each overlay's Chromium
# tarball serves both target CPUs, as helium-macos' shared.sh says)
TARGET_CPU = {"arm64": "arm64", "x86_64": "x64"}
HOST_OVERLAY = {"arm64": "arm64", "x86_64": "x64"}
DEFAULT_TARGETS = ["chrome", "chromedriver"]
# Blink's bindings generators (generate_bindings.py's TaskQueue: a cpu_count pool, no flag or gn arg caps it), built
# before the rest at BINDINGS_JOBS
BINDINGS = "third_party/blink/renderer/bindings:generate_bindings_all"
BINDINGS_JOBS = "2"


def run(*command, cwd=None):
    subprocess.run([str(part) for part in command], cwd=cwd, check=True)


def util(name, *args):
    run(sys.executable, UTILS / f"{name}.py", *args)


def fetch(src):
    overlay = MAC / f"downloads.{HOST_OVERLAY[platform.machine()]}.ini"
    downloads = [HELIUM / "downloads.ini", overlay, MAC / "downloads.ini", HELIUM / "deps.ini"]
    util("downloads", "retrieve", "-i", *downloads, "-c", CACHE)
    util("downloads", "unpack", "-i", *downloads, "-c", CACHE, src)


def patch(src):
    util("prune_binaries", "--keep-build-dependencies", src, HELIUM / "pruning.list")
    gpatch = shutil.which("gpatch")
    util("patches", "apply", *(["--patch-bin", gpatch] if gpatch else []), src, HELIUM / "patches", MAC / "patches")


def substitute(src):
    util("domain_substitution", "apply", "-r", HELIUM / "domain_regex.list", "-f", HELIUM / "domain_substitution.list",
         src)
    # no backup tarball: engine/brand.py keeps its own of the strings it rewrites
    util("name_substitution", "--sub", "-t", src)


def resources(src):
    util("generate_resources", HELIUM / "resources" / "generate_resources.txt", HELIUM / "resources")
    util("replace_resources", MAC / "resources" / "platform_resources.txt", MAC / "resources", src)
    util("replace_resources", HELIUM / "resources" / "helium_resources.txt", HELIUM / "resources", src)


# Helium for macOS' preparation (its shared.sh's prepare_sources), one stamp per step: a step done is never redone, as
# on Linux and Windows (translations and resources rewritten for nothing recompile ~36,000 steps).
STEPS = [
    ("fetch", fetch),
    ("patch", patch),
    ("substitute", substitute),
    ("i18n", lambda src: util("i18n_apply", "-t", src)),
    ("version", lambda src: util("helium_version", "--tree", HELIUM, "--platform-tree", MAC, "--chromium-tree", src)),
    ("resources", resources),
]


# Steps 1 to 3 in `src`: what --rebase-in-place does in its side tree, and every build in src
def prepare(src):
    src.mkdir(parents=True, exist_ok=True)
    for name, step in STEPS:
        stamp = src / f".wubble-{name}.stamp"
        if not stamp.exists():
            print(f"step: {name}", flush=True)
            step(src)
            stamp.touch()
    run(sys.executable, ENGINE / "apply.py", src, "--target", "mac")


# The files under `tree` but out/, relative to it
def files(tree):
    found = set()
    for folder, dirs, names in os.walk(tree):
        if Path(folder) == tree and "out" in dirs:
            dirs.remove("out")
        found.update(Path(folder, name).relative_to(tree) for name in names)
    return found


def rebase():
    side = BUILD / "rebase" / "src"
    shutil.rmtree(side.parent, ignore_errors=True)
    try:
        prepare(side)
        # out/ is the build's; the side tree has no build output, configure_siso's backend config or gn files
        run("rsync", "-r", "-l", "-p", "-c", "--exclude=/out/", f"{side}/", f"{SRC}/")
        missing = sorted(str(path) for path in files(SRC) - files(side))
        (BUILD / "rebase-missing.txt").write_text("".join(f"{path}\n" for path in missing))
        print(f"rebase: {len(missing)} files in src not in the side tree, listed in {BUILD / 'rebase-missing.txt'}",
              flush=True)
    finally:
        shutil.rmtree(side.parent, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(usage=__doc__.splitlines()[0][len("usage: "):])
    parser.add_argument("--arch", choices=sorted(TARGET_CPU), default="arm64")
    parser.add_argument("--rebase-in-place", action="store_true")
    parser.add_argument("targets", nargs="*", default=DEFAULT_TARGETS)
    args = parser.parse_args()
    if platform.machine() not in HOST_OVERLAY:
        sys.exit(f"error: unsupported macOS host CPU {platform.machine()}")
    CACHE.mkdir(parents=True, exist_ok=True)
    print(f"build start, {args.arch}, targets {' '.join(args.targets)}", flush=True)
    npm = shutil.which("npm")
    run(npm, "ci", "--no-audit", "--no-fund", cwd=ROOT / "shell")
    run(npm, "run", "build", cwd=ROOT / "shell")
    if args.rebase_in_place:
        rebase()
    prepare(SRC)

    gn_args = "".join(f"{line}\n" for line in [
        (HELIUM / "flags.gn").read_text().strip(),
        (MAC / "flags.macos.gn").read_text().strip(),
        *WUBBLE_ARGS, f'target_cpu = "{TARGET_CPU[args.arch]}"'])
    OUT.mkdir(parents=True, exist_ok=True)
    if not (OUT / "args.gn").exists() or (OUT / "args.gn").read_text() != gn_args:
        (OUT / "args.gn").write_text(gn_args)
    run(sys.executable, "build/config/siso/configure_siso.py",
        "--rbe_instance=projects/rbe-chrome-untrusted/instances/default_instance",
        "--reapi_address=", "--reapi_instance=", "--reapi_backend_config_path=", cwd=SRC)
    run("buildtools/mac/gn", "gen", "out/Default", "--fail-on-unused-args", cwd=SRC)
    os.environ.setdefault("SISO_PATH", str(SRC / "third_party" / "siso" / "cipd" / "siso"))
    jobs = ["-j", os.environ["JOBS"]] if os.environ.get("JOBS") else []
    for step_jobs, targets in [(["-j", BINDINGS_JOBS], [BINDINGS]), (jobs, args.targets)]:
        run(sys.executable, "third_party/depot_tools/autoninja.py", *step_jobs, "-C", "out/Default", *targets, cwd=SRC)

    run("cargo", "build", "--release", "--locked", "-p", "wubble-mcp", "--bin", "wubble-mcp", cwd=ROOT)
    # beside the app's executable, where //wubble (DIR_EXE) and the npm launcher look; wubble-ffmpeg only if built
    for companion in [ROOT / "target" / "release" / "wubble-mcp", OUT / "wubble-ffmpeg"]:
        if companion.exists():
            shutil.copy2(companion, OUT / "Wubble.app" / "Contents" / "MacOS" / companion.name)
    print("build end", flush=True)


if __name__ == "__main__":
    main()
