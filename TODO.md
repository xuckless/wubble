# wubble: now

wubble is a Chromium fork (Helium's Chromium 159) with a Preact WebUI shell (`chrome://wubble/`) and a minimal Rust
state store (`wubble-core`). This page summarises; the items are in the plans.

- **Plans:** [todo/chromium-roadmap.md](todo/chromium-roadmap.md) (Phases 0–4, 0.6.6 parity, what is in flight and the
  open bugs) and [todo/windows-roadmap.md](todo/windows-roadmap.md) (Phases W0–W2).
- **Decisions:** [docs/decisions.md](docs/decisions.md) · **Measurements:** [docs/measurements.md](docs/measurements.md)
  · **0.6.6 features and their code:** [docs/port-from-066.md](docs/port-from-066.md)

## Where it stands (2026-12-10)
- **Released 0.7.0** (tag `v0.7.0`), Linux, offered to 0.6.x through the update manifests. **macOS 0.7.0** is built and
  checked on the Mac and waits on the owner's signing run in Terminal (the login Keychain); then its archive is signed
  here, added to the release and to the manifests ([docs/release.md](docs/release.md), steps 3 to 6), and the site's
  `VERSION` (still 0.6.3) moves to 0.7.0.
- **Linux:** Phases 0 and 1 done but for hand checks, packaging and the macOS base (on hold); Phase 2 daily-drivable; the 0.6.6 features ported
  but the orbs and the print sheet. Rounds 3 and 4 of lanes merged; round 3 is built and was hand-checked.
- **Windows:** the code is written and merged (the build, the platform seams, frame, agents, fonts, imports, updates),
  unbuilt: the owner's reviewer builds it.
- **macOS:** the M0 to M2 code is written and merged in round 5 (build, seams, frame, keys and menu bar, signing),
  unbuilt; the host's input layer (Aura only) is the next lane, mac-inputlayer ([todo/macos-roadmap.md](todo/macos-roadmap.md)).

## Next, in this order
1. **The open bugs** from the round-3 and round-4 checks and polish's leftovers ([roadmap: Now](todo/chromium-roadmap.md#now-in-flight-and-open-bugs-2026-12-10));
   round 4 is built and checked on Linux (Wayland and X11), with lanes startbar (fb9c97f) and persist (23cd2e9) merged.
2. **Windows W0:** the reviewer's first build and first run.
3. **Phase 2 leftovers:** state diffs to the shell, a default Space for links no route claims, cross-window `OrderTabs` (unverified).
4. **Phase 0 hand checks:** security key, phone passkey, Web Store install, gestures on the real desktop.
5. **Phase 4:** the Chrome built-ins checklist, one Linux package, installing updates, the rebase routine. DRM: Widevine
   from Helium 0.23.1.1 (rebased 2026-12-10), waiting on the lead's build and check.
6. **Later: Chrome's and Helium's UI in wubble's design** (owner, 2026-12-10: not now): [todo/ui-port-inventory.md](todo/ui-port-inventory.md), starting with one Settings.
