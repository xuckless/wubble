# The roadmap

wubble's active roadmaps are [chromium-roadmap.md](chromium-roadmap.md) (written after the 2026-11-28 reset) and
[windows-roadmap.md](windows-roadmap.md), and the macOS plan [macos-roadmap.md](macos-roadmap.md). The root [TODO.md](../TODO.md) summarises them and links here. Architectural decisions live in
[docs/decisions.md](../docs/decisions.md).

| Path | What is in it |
|---|---|
| [chromium-roadmap.md](chromium-roadmap.md) | The Chromium roadmap (Phases 0–4), 0.6.6 parity, what is in flight and the open bugs |
| [windows-roadmap.md](windows-roadmap.md) | The Windows port (Phases W0–W2) and the reviewer's guide |
| [macos-roadmap.md](macos-roadmap.md) | The macOS port (Phases M0–M2), built on pixl-mac after the owner's go |
| [ui-port-inventory.md](ui-port-inventory.md) | Every Chrome and Helium UI a wubble window still shows, and what porting each to wubble's design takes (for later) |
| [done/](done/) | Shipped release logs (`0.6.1.md` …), kept as history |
| [archive/cef-slint/](archive/cef-slint/) | Archived pre-reset CEF/Slint roadmap (`in-progress/`, `upcoming/`, `shelved/`, `risks.md`); what 0.6.6 had is indexed in [docs/port-from-066.md](../docs/port-from-066.md) |

## Rules
- Keep the roadmaps and [TODO.md](../TODO.md) in sync: an item lives in one roadmap; TODO.md summarises and links.
- Tick an item when it lands, citing the commit (`(merged 9cc8964)` for a lane's merge, `(landed <hash>)` otherwise).
- Settled owner decisions go to [docs/decisions.md](../docs/decisions.md), one line each.
- When a release ships, record one line per shipped item in `done/<version>.md`.
