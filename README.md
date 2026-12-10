<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/logo-dark.svg"/>
  <img src="docs/readme/logo-light.svg" alt="wubble" width="300"/>
</picture>

**A Chromium-based browser where the whole window is one scene**

<a href="#license"><img alt="License: GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-8fb4ff?style=flat-square"/></a>

[wubble.cc](https://wubble.cc) · [How it works](#how-it-works) · [Build](#build) · [Roadmap](TODO.md)

</div>

wubble is an open-source web browser, Linux first. It is a Chromium fork, so sites work as they do in Chrome, and its window is drawn as one piece of glass: a web shell (`chrome://wubble/`, Preact) below the page, the page in a rounded viewport, and transient overlays above.

> **Under reconstruction.** On 2026-11-28 wubble moved from CEF and Slint to its own Chromium fork. The last release of the old stack is tag `v0.6.6`; there is no release of the new one yet.

## How it works

- **Base:** [Helium](https://github.com/imputnet/helium)'s Chromium 159 (ungoogled-chromium's patches and Helium's), vendored unmodified in `engine/helium-linux/` (and `engine/helium-windows/` for the Windows port). wubble is branded the way Helium brands Chromium (Helium's own tools, wubble's names: the `wubble` binary, `~/.config/wubble`); the About page credits Helium and Chromium, and `chrome://credits` lists both.
- **`//wubble`** (`engine/src/wubble/`, C++): the window host and the WebUI that serves the shell. Our hook patches on top of Helium's are in `engine/patches/`.
- **`wubble-core`** (Rust): a minimal store for Spaces, tabs, layout, sleep policy and every surface the shell draws, built into `//wubble`.
- **Status:** on Linux it is daily-drivable: Spaces, pins and folders, split view, peeks, little windows, the command bar, extensions with uBlock Origin, agent sessions over MCP, and most of what 0.6.6 had. The window host passes the zero-overhead gate: the browser process costs what stock Chrome's does, in every state measured ([docs/measurements.md](docs/measurements.md)). The Windows port is written and waiting for its first build. What is next: [TODO.md](TODO.md).

## Build

```sh
engine/build-linux.sh                  # Docker; the first build takes about 2 h and a 30+ GB tree in .local/
.local/engine/helium-linux/build/src/out/Default/wubble
cargo test --workspace                 # crates/wubble-core and crates/wubble-mcp
cargo build --release -p wubble-mcp    # the agent relay alone (the build puts it beside the browser; npx -y wubble-mcp runs it)
```

On Windows, `py engine\build-windows.py` builds it natively ([todo/windows-roadmap.md](todo/windows-roadmap.md) has the toolchain).

Working rules are in [AGENTS.md](AGENTS.md), decisions in [docs/decisions.md](docs/decisions.md).

## License

[GPL-3.0-only](LICENSE). Code adapted from other projects is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
