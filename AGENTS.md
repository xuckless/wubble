# AGENTS.md

## What this is

wubble is a Chromium-based browser, GPL-3.0-only: Helium's Chromium 159 (vendored in `engine/helium-linux/` and
`engine/helium-windows/`) plus our layer `//wubble` (a C++ window host and a `chrome://wubble/` WebUI shell, Preact +
TypeScript) and a minimal Rust state store (`wubble-core`). Linux is built and checked here; the Windows code is written
here and built by the owner's reviewer. Plans: [todo/chromium-roadmap.md](todo/chromium-roadmap.md) (summary:
[TODO.md](TODO.md)) and [todo/windows-roadmap.md](todo/windows-roadmap.md). Decisions:
[docs/decisions.md](docs/decisions.md), read before proposing architecture. Until the 2026-11-28 reset wubble was a
CEF/Slint browser, kept at git tag `v0.6.6`; its features are the parity bar, indexed in
[docs/port-from-066.md](docs/port-from-066.md).

## Layout

| Path | Role |
|---|---|
| `engine/helium-linux/`, `engine/helium-windows/`, `engine/helium-macos/` | Helium for Linux, Windows and macOS, vendored unmodified (credit in `THIRD_PARTY_NOTICES.md`); the other two use helium-linux's `helium-chromium` |
| `engine/src/wubble/` | `//wubble` (C++): window host, WebUI, the store's executor, the hooks Chrome calls. What the platform decides is one header with `_linux`/`_posix` and `_win` bodies picked in `BUILD.gn`: `frame.h`, `agents_socket.h`, `agent_apps_file.h`, `import_keys.h`, `updates.h`, and `input.h` (`_aura` for Linux and Windows, `_mac`); paths from UTF-8 through `paths.h` |
| `engine/patches/` | Our hook patches on top of Helium's, applied in `series` order; a line may name its targets after the patch (`native-font-win.patch win`), none means every target |
| `engine/apply.py` | Puts `//wubble`, the store and the shell's build into a Chromium tree, applies `series` strictly and stamps each patch, then brands (`brand.py`); `apply.sh` runs it |
| `engine/build-linux.sh`, `engine/build-windows.py`, `engine/build-win-cross.sh`, `engine/build-macos.py` | The Linux build in Helium's container; the native Windows build (the reviewer's); a cross build from Linux (untested); the native macOS build (written, unbuilt) |
| `shell/` | The Preact + TypeScript shell (`chrome://wubble/` BOTTOM and `overlay.html` TOP, plus the start, settings and list pages), Vite; built into `shell/dist` and embedded (`dist/files.json` lists the files for GN) |
| `crates/wubble-core` | The Rust store: `Action` + `reduce` → `Effect`s, pure, unit-tested (serde only). `apply.py` carries it to `//wubble/core`, GN's `rust_static_library` builds it (every source file is listed in `engine/src/wubble/BUILD.gn`), `engine/src/wubble/bridge.rs` (cxx, JSON in and out) and `store.{h,cc}` (one per profile, the effect table) connect it; Cargo runs its tests |
| `crates/wubble-mcp` | Agent sessions: the MCP protocol, tool table and the relay's pure tables (the library, no I/O), and the relay `wubble-mcp` (`src/bin/wubble-mcp`: MCP on stdio, DevTools on the browser's `<user-data-dir>/mcp.sock`, which `//wubble/agents.cc` serves while Settings > Agents (MCP) is on) |
| `packages/wubble-mcp` | The npm launcher: finds and runs the relay |
| `scripts/` | `base-check.py`, `shot.py` (+ `cdp.mjs`), `headless.sh`, `codec-clips.sh`, `make-icons.py`, `bench/` (`seat_win.py`: the Windows seat) |
| `scripts/fixtures/` | Test pages and small loopback servers for the checks; never in `site/`, which is the public website |
| `assets/`, `site/`, `ux/`, `tools/outline-icon` | App icons, the website, the design pack (never edit `ux/pack/`), the symbolic icon's writer |

## Commands

    engine/build-linux.sh          # first build ~2 h; 30+ GB tree in .local/engine/helium-linux/build; incremental afterwards
    engine/apply.py .local/engine/helium-linux/build/src --check   # per patch: applied, would apply or drifted; changes nothing
    py engine\build-windows.py     # on Windows only: the reviewer's build (todo/windows-roadmap.md, "The reviewer's guide")
    ~/Dev/wubble/.local/bin/cargo.sh test --workspace   # cargo only through cargo.sh (a lock and a memory cap)
    ~/Dev/wubble/.local/bin/cargo.sh build --release -p wubble-mcp   # the agent relay, target/release/wubble-mcp
    npm --prefix shell run build   # shell only: then run wubble with --wubble-shell-dir=$HOME/Dev/wubble/shell/dist (no engine rebuild)

Reading code (skink 1.4+): `skink code map DIR` for a folder at a glance, `outline PATH`, then `show 'PATH#Name'
'PATH#Other'` before reading a whole file; `find NAME` and `search` (syntax patterns) to locate. Edit with `edit`,
`replace`, `insert`, `signature`, `move` or `rename`: each answers with the errors it added. `refs`, `callers`,
`calls`, `impls`, `def` and `hover` need a language server: one shared, warm server per worktree (the first call
takes ~35 s, the next ones well under a second); run `skink code --stop` in your worktree when your lane is done.
C++ has outline, show, find and search (no clangd here yet). Grep stays for strings, CSS, patches and Chromium's tree.

Checks before handing work back: `cargo.sh test --workspace`, `cargo.sh fmt --all -- --check`, `cargo.sh clippy
--workspace --all-targets -- -D warnings`, `cd shell && npx tsc --noEmit -p .`, and `apply.py --check` when a patch changed.

The browser is `.local/engine/helium-linux/build/src/out/Default/wubble` (the agent relay `wubble-mcp` beside it);
`--wubble-stock` runs stock Chrome's window instead of ours. Checks that open a window run on the invisible display,
never on the desktop, under `~/Dev/wubble/.local/bin/run.sh timeout N scripts/headless.sh …`:

    # the base's codec and MV2 checklist (docstring: scripts/base-check.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 300 scripts/headless.sh python3 scripts/base-check.py \
      --chrome .local/engine/helium-linux/build/src/out/Default/wubble --clips DIR   # clips: scripts/codec-clips.sh DIR
    # screenshots of the composed window; real keys, pointer, buttons and wheel, and DevTools steps (docstring: scripts/shot.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 120 scripts/headless.sh python3 scripts/shot.py --out DIR \
      --do 'wait 5; shot start; key ctrl+k; wait 1; shot command' -- CMD ARGS...
    # hosted against stock, one binary (docstring: scripts/bench/linux-compare.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 900 scripts/headless.sh python3 scripts/bench/linux-compare.py \
      --engine .local/engine/helium-linux/build/src/out/Default/wubble

Test runs reach loopback only: launch the browser with `"--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"`
(typed text that isn't a URL becomes a search: without this, a test sends it to the real search engine), and serve
`scripts/fixtures/` on 127.0.0.1 (`python3 -m http.server PORT --bind 127.0.0.1 -d scripts/fixtures`; its `*.py` serve
their own ports). Use windows of 1200x760 or smaller on the headless display: mutter maximizes a borderless window
covering 80 % or more of its area as it maps, and Chromium 159 then never draws (stock too). Check hovers, drags and
clicks with shot.py's `pointer`, `nudge`, `button` and `wheel` steps: DevTools' synthetic mouse skips Chrome's real
event path, so a hover check through it passes falsely. A run that turns on Settings > Agents (MCP) sets `HOME` to a
scratch folder (it writes the agent apps' config files).

## Code principles

1. **Declarative first.** UI is a function of state: the Preact shell renders the store. Config, keybindings, policies and feature tables are data.
2. **No implicit state machines.** A lifecycle is one `enum` plus one pure `fn transition(state, event) -> (state, effects)`; no scattered booleans or callback ordering.
3. **Effects at the edge.** Transitions return effects as values; only the C++ bridge in `//wubble` executes them. `wubble-core` stays pure and unit-tested.
4. **One owner per state.** Each piece of state lives in one place; everything else derives from it.
5. **No duplicated code.** Reuse or extend before writing new. Per-platform code implements one shared interface. Two copies of a constant, token or table are duplication.
6. **Surfaces are store rows.** Every shell surface is a row in the store, and its visibility is decided by the store, never by the shell alone (no hover state feeding `shown`, no shell timer, no shell-written `*-open`).

## Working rules

- **Copy first.** Look for a crate or a proven implementation (Chromium, Helium, ungoogled-chromium, Firefox, Zen, Brave, Servo, Zed) and port it. GPL-3.0-compatible licences only (MIT, BSD, Apache-2.0, MPL-2.0); each copy carries a source comment and a `THIRD_PARTY_NOTICES.md` row.
- **No performance-dependent tests.** Nothing in `cargo test` or CI asserts timings, fps or throughput; performance is measured by hand on the owner's machines.
- **Sprint mode.** Breadth first to spec, each item reviewed for correctness and simplicity; hardening comes at the end of the build-out.
- **UI follows the design repo** (`ux/`, the owner's `the-wallpaper-project`, branch `pixl-playroom`, `src/wubble`): its Preact TSX is ported 1:1 to the shell; derive, never invent. Where it is silent, follow 0.6.6 ([docs/port-from-066.md](docs/port-from-066.md)).
- **Patches:** a new patch goes at the end of `engine/patches/series` (above the block of Windows-only lines); never change a patch already in `series`, add a new one. One concern per patch, with a header saying why.
- Platforms: Linux (Wayland, X11) built here; Windows written here and built by the reviewer ([todo/windows-roadmap.md](todo/windows-roadmap.md)); macOS later.
- New logic in `wubble-core` comes with unit tests. Run the checks above before handing work back.
- Nothing phones home by default: any request wubble itself makes needs a flag that is off by default.
- Keep the plans current: [todo/chromium-roadmap.md](todo/chromium-roadmap.md) and [todo/windows-roadmap.md](todo/windows-roadmap.md) hold the items, [TODO.md](TODO.md) summarizes what is next and links. Record decisions in [docs/decisions.md](docs/decisions.md), one line each.
- No `pgrep -f` wait loops (they match themselves and never end): run the command under `timeout`, or wait on a file.
- Don't edit `ux/pack/`, `engine/helium-linux/`, `engine/helium-windows/` or `engine/helium-macos/`; don't commit `target/` or machine-specific paths. Commit only when asked; one logical change per commit.

## Read when the task touches it

- [docs/decisions.md](docs/decisions.md): decisions, before proposing architecture.
- [todo/chromium-roadmap.md](todo/chromium-roadmap.md), [todo/windows-roadmap.md](todo/windows-roadmap.md): the plans.
- [docs/port-from-066.md](docs/port-from-066.md): porting a 0.6.6 feature: its code at `v0.6.6` and its status here.
- [docs/agents/research.md](docs/agents/research.md): the research documents by status; read the one for your area before designing in it.
- [docs/orchestration.md](docs/orchestration.md): lanes: parallel worktrees from the integration branch, one integrator who merges and builds, reports, reviews.
- [docs/measurements.md](docs/measurements.md): hand-run numbers.
