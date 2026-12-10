# AGENTS.md

## What this is

wubble is a Chromium-based browser, GPL-3.0-only. Following the 2026-11-28 reset it is a Chromium fork: Helium's
Chromium 159 (vendored in `engine/helium-linux/`) plus our layer `//wubble` (a C++ window host and a `chrome://wubble/`
WebUI shell, Preact + TypeScript) and a minimal Rust state store (`wubble-core`). The old CEF/Slint stack is preserved at
git tag `v0.6.6`. Active roadmap: [todo/chromium-roadmap.md](todo/chromium-roadmap.md) (summary: [TODO.md](TODO.md);
archived CEF/Slint roadmap: [todo/archive/cef-slint/](todo/archive/cef-slint/)). Decisions:
[docs/decisions.md](docs/decisions.md), read before proposing architecture.

## Layout

| Path | Role |
|---|---|
| `engine/helium-linux/` | Helium for Linux, vendored unmodified (credit in `THIRD_PARTY_NOTICES.md`): its patch series, build container, scripts |
| `engine/helium-windows/` | Helium for Windows, vendored unmodified, sharing `helium-linux/helium-chromium`: its build, packaging and signing scripts |
| `engine/src/wubble/` | `//wubble`: window host, WebUI, bridge. C++ |
| `engine/patches/`, `engine/apply.py` | Our hook patches on top of Helium's; `apply.py` (Linux and Windows; `apply.sh` runs it) applies them and links `//wubble` |
| `engine/build-linux.sh` | The Linux build, in Helium's container |
| `engine/build-windows.py`, `engine/build-win-cross.sh` | The Windows build, native (the reviewer's, [todo/windows-roadmap.md](todo/windows-roadmap.md)); the cross build from Linux (untested) |
| `shell/` | The Preact + TypeScript shell (`chrome://wubble/` BOTTOM and `overlay.html` TOP), Vite; built by `engine/build-linux.sh` into `shell/dist` and embedded (`dist/files.json` lists the files for GN) |
| `crates/wubble-core` | The Rust store: `Action` + `reduce` → `Effect`s, pure, unit-tested (serde only). `engine/apply.py` carries it to `//wubble/core`, GN's `rust_static_library` builds it, `engine/src/wubble/bridge.rs` (cxx, JSON in and out) and `store.{h,cc}` (one per profile, the effect table) connect it; Cargo runs its tests |
| `crates/wubble-mcp` | Agent sessions: the MCP protocol, tool table and the relay's pure tables (the library, no I/O), and the relay `wubble-mcp` (`src/bin/wubble-mcp`: MCP on stdio, DevTools on the browser's `<user-data-dir>/mcp.sock`, which `//wubble/agents.cc` serves while Settings > Agents (MCP) is on) |
| `packages/wubble-mcp` | The npm launcher: finds and runs the relay |
| `scripts/` | `base-check.py`, `shot.py` (+ `cdp.mjs`), `headless.sh`, `codec-clips.sh`, `make-icons.py`, `bench/` |
| `assets/`, `site/`, `ux/` | App icons, the website, the design pack (never edit `ux/pack/`) |

## Commands

    engine/build-linux.sh          # first build ~2 h; 30+ GB tree in .local/engine/helium-linux/build; incremental afterwards
    cargo test --workspace         # run as ~/Dev/wubble/.local/bin/cargo.sh test --workspace
    cargo build --release -p wubble-mcp   # the agent relay, target/release/wubble-mcp (via cargo.sh too)
    npm --prefix shell run build   # shell only: then run wubble with --wubble-shell-dir=$HOME/Dev/wubble/shell/dist (no engine rebuild)

The browser is `.local/engine/helium-linux/build/src/out/Default/wubble` (the agent relay `wubble-mcp` beside it);
`--wubble-stock` runs stock Chrome's window instead of ours. Checks that open a window run on the invisible display,
never on the desktop, under `~/Dev/wubble/.local/bin/run.sh timeout N scripts/headless.sh …`:

    # the base's codec and MV2 checklist (docstring: scripts/base-check.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 300 scripts/headless.sh python3 scripts/base-check.py \
      --chrome .local/engine/helium-linux/build/src/out/Default/wubble --clips DIR   # clips: scripts/codec-clips.sh DIR
    # screenshots of the composed window; keys, and DevTools steps for clicks, drags and bridge calls (docstring: scripts/shot.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 120 scripts/headless.sh python3 scripts/shot.py --out DIR \
      --do 'wait 5; shot start; key ctrl+k; wait 1; shot command' -- CMD ARGS...
    # hosted against stock, one binary (docstring: scripts/bench/linux-compare.py)
    ~/Dev/wubble/.local/bin/run.sh timeout 900 scripts/headless.sh python3 scripts/bench/linux-compare.py \
      --engine .local/engine/helium-linux/build/src/out/Default/wubble

Test runs reach loopback only: launch the browser with `"--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"`
(typed text that isn't a URL becomes a search: without this, a test sends it to the real search engine). Use windows of 1200x760 or smaller on the headless display: mutter maximizes a borderless window covering 80 % or more
of its area as it maps, and Chromium 159 then never draws (stock too).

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
- **UI follows the design repo** (`ux/`, the owner's `the-wallpaper-project`, branch `pixl-playroom`, `src/wubble`): its Preact TSX is ported 1:1 to the shell; derive, never invent.
- Platforms: Linux (Wayland, X11) now; macOS and Windows later ([docs/decisions.md](docs/decisions.md)).
- New logic in `wubble-core` comes with unit tests. Run the checks above before handing work back.
- Nothing phones home by default: any request wubble itself makes needs a flag that is off by default.
- Keep the roadmap current: [todo/chromium-roadmap.md](todo/chromium-roadmap.md) is the active 5-phase plan and [TODO.md](TODO.md) summarizes what is next. Pre-reset CEF/Slint plans are archived in [todo/archive/cef-slint/](todo/archive/cef-slint/). Record decisions in [docs/decisions.md](docs/decisions.md), one line each.
- No `pgrep -f` wait loops (they match themselves and never end): run the command under `timeout`, or wait on a file.
- Don't edit `ux/pack/`; don't commit `target/` or machine-specific paths. Commit only when asked; one logical change per commit.

## Read when the task touches it

- [docs/decisions.md](docs/decisions.md): decisions, before proposing architecture.
- [todo/chromium-roadmap.md](todo/chromium-roadmap.md): the phase plan.
- [docs/agents/research.md](docs/agents/research.md): the research documents, one line each; read the one for your area before designing in it.
- [docs/measurements.md](docs/measurements.md): hand-run numbers.
- [docs/orchestration.md](docs/orchestration.md): batches. Roadmap items run as lanes through the owner's user-level `lane-batch` workflow (scope contract, implement, caveman and adversarial reviews, refix, integrate): how, wubble's arguments and the rules learned. Written for the CEF/Slint tree; its crate and UI rules are stale.
- [docs/archive/cef-slint/](docs/archive/cef-slint/): the old stack's smokes, release process, macOS notes, design-fidelity rules and vendor rules (tag `v0.6.6` has its code).
