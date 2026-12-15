#!/usr/bin/env python3
# Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
"""usage: py engine\\build-windows.py [target ...]

Builds wubble's Chromium for Windows, natively, the way engine/build-linux.sh builds it for Linux, from Helium for
Windows (engine/helium-windows, vendored; its scripts run as they are, pointed at the shared helium-chromium of
engine/helium-linux and at our tree):
  1. Helium for Windows' steps, each stamped in the tree (.wubble-<step>.stamp) so a later run skips it: the Chromium
     tarballs (base and win-x64, hash-checked) and its downloads (NSIS, WinSparkle, Git for Windows, whose patch.exe
     applies the patches); pruning and the patch series (helium-chromium's, then helium-windows'); domain and name
     substitution and the translations; Helium's version; the Windows and shared resources.
  2. The shell (shell/ at the repo root, Preact): npm ci and npm run build, into shell/dist.
  3. engine/apply.py --target win: //wubble with the shell's build, and engine/patches/series.
  4. args.gn: Helium's flags.gn and flags.windows.gn plus WUBBLE_ARGS (written only when it changed), gn gen, and
     autoninja for the targets given (default Helium's release targets: chrome, chromedriver, setup, mini_installer).
  5. The agent relay (crates/wubble-mcp, cargo release) beside the browser as out\\Default\\wubble-mcp.exe.
  6. Natively, Widevine's VMP signatures (castLabs EVS, engine/evs.py; EVS_ACCOUNT_NAME and EVS_PASSWD from the environment,
     skipped with a line saying so when unset), as helium-windows' signing.py: chrome.dll as an intermediate, chrome.exe
     into chrome.exe.sig, both beside them in out\\Default, where Chrome's host check reads them (DIR_ASSETS). On
     Windows VMP signing comes AFTER Authenticode: when wubble signs its binaries (todo/windows-roadmap.md), that goes
     before this step, and the installer must carry the two .sig files (mini_installer's chrome.release lists neither).
Run it from a shell where python, git, npm and cargo are on PATH, with Visual Studio 2026 and the Windows SDK
installed as todo/windows-roadmap.md's reviewer's guide says; the build steps run in Visual Studio's environment
(Helium's toolchain.run_build_process). The tree lives in WUBBLE_WIN_BUILD (default
.local\\engine\\helium-windows\\build, 100+ GB); out\\Default\\chrome.exe is the browser. Env: JOBS (autoninja's -j,
default its own).

engine/build-win-cross.sh runs this on Linux in Helium's Linux build container (the HOSTS row "linux": Linux's host
tools, the Visual Studio files from a toolchain zip); that path is untested.
"""
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import evs

ENGINE = Path(__file__).resolve().parent
ROOT = ENGINE.parent
HELIUM = ENGINE / "helium-linux" / "helium-chromium"
BUILD = Path(os.environ.get("WUBBLE_WIN_BUILD", ROOT / ".local" / "engine" / "helium-windows" / "build"))
SRC = BUILD / "src"
OUT = SRC / "out" / "Default"
# wubble's args beside Helium's, as the Linux build has them: an official build without Helium's PGO profile
WUBBLE_ARGS = ["is_official_build=true", "chrome_pgo_phase=0"]
# Blink's bindings generators (generate_bindings.py's TaskQueue: a cpu_count pool, no flag or gn arg caps it), built
# before the rest at BINDINGS_JOBS, as build-macos.py does: beside 8 compile jobs on a 16 GB laptop, their pools ran
# Windows out of commit (clang "out of memory", "Insufficient system resources")
BINDINGS = "third_party/blink/renderer/bindings:generate_bindings_all"
BINDINGS_JOBS = "2"

# Helium for Windows' build steps; its paths are set to ours before its modules read them
sys.path.insert(0, str(ENGINE / "helium-windows"))
import scripts  # noqa: E402

scripts.HELIUM_REPO, scripts.BUILD_DIR, scripts.SOURCE_TREE, scripts.OUT_DIR = HELIUM, BUILD, SRC, OUT
scripts.DOWNLOAD_CACHE = Path(os.environ.get("WUBBLE_DOWNLOAD_CACHE", BUILD / "download_cache"))
sys.path.insert(0, str(HELIUM / "utils"))
import downloads  # noqa: E402
from _common import USE_REGISTRY, ExtractorEnum  # noqa: E402
from scripts import gn, source, toolchain  # noqa: E402


def run(*command, cwd=None):
    subprocess.run([str(part) for part in command], cwd=cwd, check=True)


def linux_tools():
    """The cross build's host tools: the linux-x64 tarball's (clang, lld, Rust, gn, siso, node, the sysroot) over the
    Windows tree; the Windows tree's own build config and PGO profiles stay. Then the toolchain zip's Visual Studio
    and SDK (WUBBLE_VS: its unpacked folder, on a case-insensitive filesystem) as vs_toolchain.py reads them (the
    file depot_tools' get_toolchain_if_necessary.py writes)."""
    info = downloads.DownloadInfo([HELIUM / "downloads.ini", ENGINE / "helium-linux" / "downloads.ini"])
    downloads.retrieve_downloads(info, scripts.DOWNLOAD_CACHE, ["chromium-linux"], True)
    downloads.check_downloads(info, scripts.DOWNLOAD_CACHE, ["chromium-linux"])
    tarball, top = info["chromium-linux"].download_filename, info["chromium-linux"].strip_leading_dirs
    keep = ["build/config/gclient_args.gni", ".landmines", "chrome/build/pgo_profiles"]
    run("tar", "--zstd", "-xf", scripts.DOWNLOAD_CACHE / tarball, "-C", SRC, "--strip-components=1",
        *(f"--exclude={top}/{path}" for path in keep))
    vs = Path(os.environ["WUBBLE_VS"])
    (SRC / "build" / "win_toolchain.json").write_text(json.dumps({
        "path": str(vs),
        "version": (vs / "VS_VERSION").read_text().strip(),
        "win_sdk": str(vs / "Windows Kits" / "10"),
        "wdk": str(vs / "wdk"),
        "runtime_dirs": [str(vs / name) for name in ("sys64", "sys32", "sysarm64")],
    }, indent=2))


# What differs by the machine building: how archives unpack, which patch applies Helium's series, the gn and siso
# binaries, how a build tool runs, the extra args, the host tools (after the tarballs unpack), and whether the shell
# and the relay are built here (the cross build's host script builds the shell; the relay is not cross-built).
HOSTS = {
    "win32": {
        "extractors": {ExtractorEnum.SEVENZIP: USE_REGISTRY, ExtractorEnum.WINRAR: USE_REGISTRY},
        "patch": source._PATCH_BIN,
        "gn": Path("buildtools/win/gn.exe"),
        "siso": Path("third_party/siso/cipd/siso.exe"),
        "run": toolchain.run_build_process,
        "args": [],
        "tools": lambda: None,
        "native": True,
    },
    "linux": {  # untested: engine/build-win-cross.sh
        "extractors": {ExtractorEnum.SEVENZIP: "7z"},
        "patch": Path(shutil.which("patch") or "/usr/bin/patch"),
        "gn": Path("buildtools/linux64/gn"),
        "siso": Path("third_party/siso/cipd/siso"),
        "run": run,
        "args": ['target_os="win"'],
        "tools": linux_tools,
        "native": False,
    },
}
HOST = HOSTS[sys.platform]
source._PATCH_BIN = HOST["patch"]

def resources():
    """Helium for Windows' copy_resources with its icons' sources in our shared helium-chromium: its list names them
    ../helium-chromium/, beside helium-windows where its submodule sits, and ours sits in helium-linux. The list is
    read with that prefix pointed at ours (an absolute path wins in generate_resources' join); the icons are written
    to helium-windows/resources/generated (its .gitignore), as upstream."""
    win = ENGINE / "helium-windows" / "resources"
    listing = BUILD / "generate_resources.win.txt"
    listing.write_text((win / "generate_resources.txt").read_text(encoding="utf-8")
                       .replace("../helium-chromium/", f"{HELIUM.as_posix()}/"), encoding="utf-8")
    source.generate_resources.generate_resources(listing, win)
    source.replace_resources.copy_resources(win / "platform_resources.txt", win, SRC)
    shared = HELIUM / "resources"
    source.generate_resources.generate_resources(shared / "generate_resources.txt", shared)
    source.replace_resources.copy_resources(shared / "helium_resources.txt", shared, SRC)


# Helium for Windows' preparation (its build.py's prepare_source), one stamp per step: a step done is never redone,
# as Helium's Linux steps (translations and resources rewritten for nothing recompile ~36,000 steps).
STEPS = [
    ("fetch", lambda: (source.fetch(True, False, HOST["extractors"]), HOST["tools"]())),
    ("patch", lambda: (source.prune(), source.apply_patches())),
    ("substitute", source.substitute),
    ("version", source.set_version),
    ("resources", resources),
]


def main():
    targets = sys.argv[1:] or list(gn.RELEASE_TARGETS)
    if HOST["native"]:
        toolchain.make_tmp_paths()
    SRC.mkdir(parents=True, exist_ok=True)
    scripts.DOWNLOAD_CACHE.mkdir(parents=True, exist_ok=True)
    print(f"build start, targets {' '.join(targets)}", flush=True)
    for name, step in STEPS:
        stamp = SRC / f".wubble-{name}.stamp"
        if not stamp.exists():
            print(f"step: {name}", flush=True)
            step()
            stamp.touch()

    if HOST["native"]:
        npm = shutil.which("npm")
        run(npm, "ci", "--no-audit", "--no-fund", cwd=ROOT / "shell")
        run(npm, "run", "build", cwd=ROOT / "shell")
    run(sys.executable, ENGINE / "apply.py", SRC, "--target", "win")

    args = "".join(f"{line}\n" for line in [
        (HELIUM / "flags.gn").read_text().strip(),
        (ENGINE / "helium-windows" / "flags.windows.gn").read_text().strip(),
        *WUBBLE_ARGS, *HOST["args"]])
    OUT.mkdir(parents=True, exist_ok=True)
    if not (OUT / "args.gn").exists() or (OUT / "args.gn").read_text() != args:
        (OUT / "args.gn").write_text(args)
    HOST["run"](HOST["gn"], "gen", Path("out/Default"), "--fail-on-unused-args", cwd=SRC)
    os.environ.setdefault("SISO_PATH", str(SRC / HOST["siso"]))
    jobs = ["-j", os.environ["JOBS"]] if os.environ.get("JOBS") else []
    for step_jobs, step_targets in [(["-j", BINDINGS_JOBS], [BINDINGS]), (jobs, targets)]:
        HOST["run"](sys.executable, Path("third_party/depot_tools/autoninja.py"), *step_jobs, "-C",
                    Path("out/Default"), *step_targets, cwd=SRC)

    if HOST["native"]:
        run("cargo", "build", "--release", "--locked", "-p", "wubble-mcp", "--bin", "wubble-mcp", cwd=ROOT)
        shutil.copy2(ROOT / "target" / "release" / "wubble-mcp.exe", OUT / "wubble-mcp.exe")
        skip = evs.skipped("chrome.exe and chrome.dll")
        if skip:
            print(skip, flush=True)
        else:
            run(*evs.sign("--intermediate", OUT / "chrome.dll"))
            run(*evs.sign(OUT / "chrome.exe", OUT / "chrome.exe.sig"))
    print("build end", flush=True)


if __name__ == "__main__":
    main()
