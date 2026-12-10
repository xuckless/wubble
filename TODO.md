# wubble: now

wubble is a Chromium fork (Helium's Chromium 159) with a Preact WebUI shell (`chrome://wubble/`) and a minimal Rust
state store (`wubble-core`). This page summarises; the items are in the plans.

- **Plans:** [todo/chromium-roadmap.md](todo/chromium-roadmap.md) (Phases 0–4, 0.6.6 parity, what is in flight and the
  open bugs) and [todo/windows-roadmap.md](todo/windows-roadmap.md) (Phases W0–W2).
- **Decisions:** [docs/decisions.md](docs/decisions.md) · **Measurements:** [docs/measurements.md](docs/measurements.md)
  · **0.6.6 features and their code:** [docs/port-from-066.md](docs/port-from-066.md)

## Where it stands (2026-12-10)
- **Released 0.7.0** (tag `v0.7.0`) for Linux and macOS (signed and notarised), offered to 0.6.x on both update
  channels. The site's `VERSION` (`site/assets/js/site.js`) is still 0.6.3: the owner's call.
- **Linux:** Phases 0 and 1 done but for hand checks, packaging and the macOS base (on hold); Phase 2 daily-drivable; the 0.6.6 features ported
  but the orbs and the print sheet. Rounds 3 and 4 of lanes merged; round 3 is built and was hand-checked.
- **Windows:** the code is written and merged (the build, the platform seams, frame, agents, fonts, imports, updates),
  unbuilt: the owner's reviewer builds it.
- **macOS:** the M0 to M2 code is written and merged in round 5 (build, seams, frame, keys and menu bar, signing),
  unbuilt; the host's input layer (Aura only) is the next lane, mac-inputlayer ([todo/macos-roadmap.md](todo/macos-roadmap.md)).

## Next, in this order (owner, 2026-12-10)
1. **The open bugs** ([roadmap: Now](todo/chromium-roadmap.md#now-in-flight-and-open-bugs-2026-12-10)), the ones met
   every day first: no "Save password?" offer, restored rows titled by their URL, print preview over the sidebar, the
   extension popup's white frame, the full-page screenshot, the Space swipe; on the Mac, the Cmd+T frame drop.
2. **Ad blocking:** first a run with uBlock Origin not started (a pref, off by default; its code kept) against shipped
   0.7.0, to measure the memory and CPU it costs (estimated ~200 MB, unmeasured); then, if worth it, port 0.6.6's Rust
   blocker (`wubble-blocker`, Brave's `adblock` crate, its bundled lists) into `//wubble`, network and cosmetic
   filtering and scriptlets after Brave's `brave_shields`. Checks: YouTube ads, ad-block test pages, cookie banners,
   with the owner's Mullvad off for the run.
3. **Low priority: Chrome's and Helium's UI in wubble's design**: [todo/ui-port-inventory.md](todo/ui-port-inventory.md), starting with one Settings.

Ongoing, as needed: DRM on the Mac (castLabs EVS, the owner's account), passkeys (Apple's browser passkey entitlement
for Touch ID; a security key and a phone on Linux, unchecked), 0.7.x installing its own updates (before 0.7.1), the
4-week Chromium security rebase, Windows W0 (the reviewer's first build), Phase 2 leftovers (state diffs, a default
Space for unclaimed links, cross-window `OrderTabs`), the Phase 0 hand checks and the Chrome built-ins checklist.
