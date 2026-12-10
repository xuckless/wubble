# Benchmarks and profiles (hand run)

What wubble is measured with, kept so every step has a before and an after on the same build. The rows marked
CEF-era were written for the CEF/Slint browser (tag `v0.6.6`): they read its `--measure` report, its trace or its
Slint and CEF frames, and have not been brought to the Chromium tree. Nothing here runs in `cargo test` or CI, and nothing asserts a number: take each figure several
times, give the spread and the load average (`cut -d' ' -f1-3 /proc/loadavg`). Results go to
[docs/measurements.md](../../docs/measurements.md); raw outputs stay outside the repo.

Every window run goes on the invisible display, under `timeout`:
`~/Dev/wubble/.local/bin/run.sh timeout 120 scripts/headless.sh <command>`. That display is one virtual monitor at 60 Hz
(1360x880 by default, `WUBBLE_HEADLESS_SIZE`); numbers tied to the refresh rate (frames, renders,
CPU per second) differ on a real 300 Hz display.

| File | What it measures |
|---|---|
| `profile.sh` | CEF-era: `perf record` on wubble's whole process tree while it shows a page served from loopback; writes the flame graphs (`NAME.svg`, `NAME-main.svg` for the main thread), `NAME.breakdown.txt` (below) and `NAME.cpu.txt` (tree and main-process CPU from `/proc`, user + system, with the load average) |
| `pgo.sh` | CEF-era, not a measurement: a profile-guided `dist` build of wubble into `target/pgo` (instrumented build, the `--measure` workloads, rebuild with the profile); untested, compare it with the plain build before use |
| `video-page.sh` | the profiling fixture: an 8 s 1080p60 VP9 clip looping muted at 854x480 in a still page (`video.html`) |
| `fold.py` | CEF-era: perf's samples to folded stacks: each Chromium helper process is one frame, runs of `libcef.so` frames in the main process collapse to one, LBR stacks (32 frames at most) are completed from the most common caller chain |
| `breakdown.py` | CEF-era: the folded stacks as two tables: samples by process, and wubble's main thread by what it does (frame arrival, the Slint render and its parts, the CEF pump); its rules name functions of the pinned Slint, Skia and wgpu |
| `runner.py` | one browser (wubble, Chromium or Firefox) on Speedometer 3.1 or MotionMark 1.3 served from loopback inside a 1000x680 frame; prints a JSON line: score, CPU seconds over the process tree, peak PSS |
| `linux-compare.py` | wubble against Firefox or a Chromium build (`--against chromium=PATH`), the Mac harness's states (idle, video, video under the find bar and the command bar, scrolling, typing) and an animation page (the rate each browser draws at), a fresh launch of each per state: CPU per process group, RSS/PSS, GPU (nvidia-smi), package W (RAPL, if readable) once a second, the tree's user-space instructions a second (each launch under `perf stat -I 1000`, inherited by every child), frames per second from the pages; the display's rate from `WUBBLE_HEADLESS_SIZE=WxH@R`; wubble's trace only under `--trace`; `samples.csv` and `results.md` (per state, wubble / the other, a verdict) in `.local/bench/<time>/`. The Chromium tree's gate is `--engine out/Default/wubble`: the hosted window against `--wubble-stock` on one binary (AGENTS.md has the command); about 8 min a round, `--rounds 2` needs `timeout 1800` |
| `common.py` | what the harnesses share: the process tree and its memory from `/proc`, a loopback server pages report to (`/log?k=v`), the seat (keys, pointer, screenshots), wubble's trace summary lines |
| `seat_win.py` | the seat on Windows (`SendInput`, `PrintWindow`) for `shot.py` and `base-check.py`; not run yet |
| `energy.sh`, `mac-energy.sh` | CEF-era: cost per scenario on Linux and on a Mac, from wubble's `--measure` report |
