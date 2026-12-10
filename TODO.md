# wubble: now

Hard reset on 2026-11-28: wubble is now a Chromium fork with a Preact WebUI shell (`chrome://wubble/`) and a minimal
Rust state store (`wubble-core`).

- **Roadmap:** [todo/chromium-roadmap.md](todo/chromium-roadmap.md)
- **Decisions:** [docs/decisions.md](docs/decisions.md)
- **Measurements:** [docs/measurements.md](docs/measurements.md)

## Where it stands (2026-12-09, evening)
- **Phase 0 passed on Linux:** Helium 0.23 on Chromium 159.0.8154.58 from the vendored tree, codecs and MV2 uBlock
  Origin checked (HEVC needs hardware decode, as stock), hosted ≈ `--wubble-stock` in every state, the base beats
  wubble 0.6.6 ([measurements](docs/measurements.md)).
- **Phase 1 on Linux:** branded (`out/Default/wubble`, `~/.config/wubble`, Wubble in the UI, Helium credited, Helium's
  update/crash/component paths off by default); `wubble-core` built in by GN + cxx (JSON bytes in and out).
- **Phase 2 daily-drivable on Linux:** the store owns spaces, rows, pins, folders, splits, peeks, little windows and
  surfaces; Chrome reports into it and runs its effects; session restore binds tabs to rows; shortcuts through one
  table; Chrome's own UI (find, prompts, downloads, fullscreen, DevTools, extension popups) works under the host;
  command bar with Chrome's suggestions and type-ahead held across the open; extensions strip; split view (2–3),
  peek (Shift+click), little windows (links from other apps); start page and wubble settings as their own pages.
  Two adversarial reviews per feature area; every finding fixed. The gate held after each lane.
- **Phase 3:** profile import (Arc sidebar, Chrome-family bookmarks/history/passwords, Firefox, bookmarks HTML) done
  and reviewed.
- **Round 3 (2026-12-09, night):** the 0.6.6 inventory's 20 lanes and round 2's four (context menus, folders by drop,
  password autofill, extension side panels) merged on `integ/round3` with their duplicates folded; cargo, fmt, clippy
  and tsc green. Not built yet: the engine build and the lanes' hand checks are phase B.
- **Round 3 built** (`chromium` at 3a67db4); its hand checks' findings went to lane polish.
- **Round 4 (2026-12-10):** eleven lanes plus polish merged on `integ/round4` with their duplicates folded (one window
  seam `frame.h`, one restart-to-update check, one Toast type, one autofill products table), cargo, fmt, clippy and tsc
  green: Chrome's downloads, bookmark, crash-restore and infobar surfaces, autofill beyond passwords, `<select>` and
  date pickers, and the Windows port's code (apply.py with a target column, helium-windows vendored, the platform
  seams, the frame, agents, fonts, imports, updates). Windows code is unbuilt: the owner's reviewer builds it
  ([todo/windows-roadmap.md](todo/windows-roadmap.md)).

## Next, in this order
1. **Round 4, phase B:** build `integ/round4` on Linux (pickers' `use_external_popup_menu` rebuilds content/blink),
   run the lanes' `scripts/shot.py` checks, fix what fails, fast-forward `chromium`. Windows: the reviewer's first build.
2. **Phase 3, the rest:** DRM deferred by the owner (agent sessions and containers are done).
3. **Phase 2 leftovers:** busy reasons not yet wired (downloads, WebRTC, unsaved input, beforeunload, DevTools), state
   diffs to the shell (whole state today), the store's reduce off the UI thread if it shows in profiles, Helium marks
   left (vector icons, onboarding logo, `helium://`).
4. **Phase 0 hand checks:** security key, phone passkey, Web Store install, gestures on the real desktop.
5. **Phase 4 — Ship v1 & cadence:** Chrome built-ins smoke checklist, one Linux package, updates (the check is done), and the Chromium
   rebase/security build routine (Chrome ships a milestone about every 2 weeks). macOS later.

## Archived (pre-reset CEF/Slint)
- Decisions: [docs/archive/decisions-cef-slint.md](docs/archive/decisions-cef-slint.md) · [docs/archive/open-decisions-cef-slint.md](docs/archive/open-decisions-cef-slint.md)
- Legacy roadmap: [todo/archive/cef-slint/](todo/archive/cef-slint/) (tag `v0.6.6` preserves the CEF/Slint codebase).
