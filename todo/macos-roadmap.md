# wubble on macOS: the roadmap

Written 2026-12-10. wubble runs on Linux (Chromium 159.0.8154.58, Helium's series, `//wubble`, `wubble-core`); Windows
code is written and handed to a reviewer ([windows-roadmap.md](windows-roadmap.md)). macOS is built and checked by the
lead over `ssh pixl-mac` (M2 Pro), **only after the owner's go** (owner, 2026-12-10). Until then the [L] items below may
be written here. Plan for Linux: [chromium-roadmap.md](chromium-roadmap.md). Decisions:
[docs/decisions.md](../docs/decisions.md).

Tags: `[m]` measured, `[g]` estimate, `[u]` unverified. **[L]** code we write on Linux now (it cannot compile here:
Chromium's macOS build needs a Mac with Xcode); **[M]** needs pixl-mac (build, run, hand checks); **[D]** deferred.

## Pace (how the estimates are made)

Measured on 2026-12-09/10 in this tree `[m]`: a code lane takes 15–25 min and 5–6 run in parallel in that time; an
integrator merge round 10–15 min; a full Chromium build after a deep patch 1.5–2 h, an incremental one 10–30 min;
a real-input check run about 25 min. So estimates are wall-clock hours, counted in builds and check runs. macOS adds
one cost Linux lacks: every compile check needs pixl-mac (no cross-build), so fix passes are serial there.

## What carries over unchanged

The Preact shell, the store (`wubble-core`), the agent relay (`wubble-mcp`, already POSIX), and the views host
(`host_view`, the three layers): Chromium's Mac UI is views over `NativeWidgetMac`, so it should port without a rewrite
`[u]`. The per-platform seams written for Windows each take a `_mac` file: `frame.h`, `agents_socket.h`,
`agent_apps_file.h`, `import_keys.h`, `updates.h`, `paths.h`, and `media.cc`'s ffmpeg block.

## M0: the first build draws a window (~4–5 h `[g]`: ~45 min of code, then builds)

- [x] **[L]** Vendor Helium for macOS ([imputnet/helium-macos](https://github.com/imputnet/helium-macos), GPL-3.0) as
  `engine/helium-macos/`, as win-build vendored helium-windows; credit it; add the `mac` value to the `series` target
  column and to `engine/apply.py`. Helium began on macOS, so its Mac patches are its most exercised `[u]`.
  Done 2026-12-10, written and unbuilt: tag 0.23.0.1 (pins helium 1d1ed34; re-vendored at 0.23.1.1, helium 42bc655, on 2026-12-10; Chromium 159.0.8154.58, the same as
  `engine/helium-linux`); `apply.py --target mac` (prefers Homebrew's `gpatch`). Merged 2b782ab.
- [x] **[L]** `engine/build-macos.py`: fetch, apply, `gn gen`, build, as `build-linux.sh` / `build-windows.py`; arm64
  first (x86_64 and universal [D]). Done 2026-12-10, written and unbuilt (`--arch x86_64` is there, untried). Merged 2b782ab; it puts `wubble-mcp` and
  `wubble-ffmpeg` (if built) in `Wubble.app/Contents/MacOS` and keeps Sparkle off (`enable_sparkle=false`).
- [ ] **[L]** `//wubble` `BUILD.gn`: an `is_mac` block beside `is_linux` and `is_win`; the `_mac` seam files:
  - `frame_mac.mm`: a borderless full-size-content window, macOS's own traffic lights moved to where wubble draws them
    (native hover, full screen and tiling for free), the sidebar drag through `performWindowDragWithEvent:`, native
    corners; written, unbuilt (`frame_mac.mm`, `mac-frame.patch`, the store's `Session::lights`);
  - the agent socket's peer check with `getpeereid`/`LOCAL_PEERCRED` (fails closed, like Linux and Windows);
  - paths under `~/Library/Application Support/Wubble`; agent app files at their macOS homes;
  - Chrome password import through the Keychain's "Chrome Safe Storage" (Chromium's `os_crypt` Mac, BSD-3);
  - the restart-to-update check against the bundle; ffmpeg constants.

  **2026-12-10 (mac-seams):** written, unbuilt: the `is_mac` block; `agents_socket_posix.cc` and
  `agent_apps_file_posix.cc` as they are (net's `getpeereid` check); `import_keys_mac.mm` over the sealing Linux now
  shares (`import_keys_posix.cc`); `updates_mac.cc` (`proc_pidinfo` of the main image against `FILE_EXE`); Homebrew's
  folder for ffmpeg; the relay's default profile is Chrome's default user-data directory everywhere; the agent apps'
  macOS homes were already in `harness.rs` (now tested); the relay (`socket_path`) and the npm finder
  (`Wubble.app/Contents/MacOS`) know macOS. `frame_mac.mm` is mac-frame's. Merged 0281aec (mac-seams) and bcf0fb9
  (mac-frame), one `is_mac` block.
- [ ] **[L]** Branding: bundle id, Info.plist, helper apps (Renderer/GPU/Plugin), `.icns` from `scripts/make-icons.py`.
  **2026-12-10 (mac-seams):** written, unbuilt: `mac-branding.patch` (`mac` target: the data folder `Wubble`, the
  Keychain item `Wubble Safe Storage`, no Helium `Assets.car`); bundle id and helper names come from BRANDING
  (`branding.patch`); `brand-resources.txt` lays `macos/mac/wubble.icns` over `app.icns`. Left: a wubble `Assets.car`
  (Xcode `actool`, on the Mac). Merged 0281aec.
- [x] **[M]** Build stock helium-macos first (toolchain smoke, ~2 h `[g]`), then wubble (~2 h), then 2–4 compile-fix
  passes (10–30 min each; round 3 needed eight fix commits on Linux `[m]`). Gate: the setup page draws in the composed
  window, `wubble-core` linked, `cargo test` green on the Mac.
  **2026-12-10 (macbuild), as `ali` in `/Users/Shared/wubble-chromium*`:** fetch (4 GB, ~1 min), Helium's patches,
  `apply.py --target mac` (every mac line) and `gn gen` passed first time, ~5 min `[m]`. At JOBS=8 ninja thrashed at
  ~16.8k steps: load 174, swap 9.4 of 10 GB, 20 steps in 10 min, ssh timing out `[m]`; eight Blink bindings generators
  each start cpu_count (10) Python workers, ~100 MB each under macOS' spawn start method (nothing caps the pool), beside
  the owner's iOS Simulator. Fixed: `build-macos.py` builds `generate_bindings_all` first at -j 2 (~2 min), then the
  rest at JOBS=8: load ~13, ~860 steps/min early on `[m]`.
  No stock helium-macos build first: wubble's own was the toolchain smoke. Xcode 27.2 (SDK 27.2) needed nothing: no
  new warnings, no `-Wno-…`. The full ninja run took 2h02m (39.6k steps after ~17k earlier; 5.4 steps/s average), ~2h35m
  wall from the first fetch `[m]`. It linked, but without //wubble (wubble-layer.patch adds it on `is_linux` only).
  Two fix passes `[m]`: `mac-layer.patch` (//wubble into the macOS `chrome_dll`, `wubble::Start()` on macOS too, as
  win-layer) and `mac-context-menu.patch` (`g_wubble_context_menu` in `ChromeWebContentsViewDelegateViewsMac`: the one
  undefined symbol); every //wubble macOS source (`frame_mac`, `input_mac`, `import_keys_mac`, `updates_mac`, the posix
  seams) compiled the first time. Each pass: //wubble ~1 min, the framework's ThinLTO link ~3 min `[m]`.
  `cargo test --workspace` on the Mac: 518 + 35 passed `[m]`. First launch as `ali` (`open -n Wubble.app --args …`):
  one on-screen window 1448x905; BOTTOM (`chrome://wubble/`: rail, address, Personal, Start page), TOP
  (`overlay.html`) and the start page in the hole (1241x889) all render, seen through DevTools' captures `[m]`; the
  composed window itself is unseen until Screen Recording is granted to sshd-keygen-wrapper. Found on launch: from ssh,
  Chrome cannot read the login Keychain and blocks on a modal "Keychain" alert (`ShowKeychainStartupError`); test runs
  use `--use-mock-keychain`, which also keeps the owner's Keychain untouched. The shell logs WebGL
  `GL_INVALID_FRAMEBUFFER_OPERATION` (zero-size attachment) ~26 times at start `[m]`. Disk: build tree 33 GB, cache
  3.9 GB; pixlbot's abandoned tree 14 GB `[m]`.
  **Rebase to Helium 0.23.1.1 in place** (same Chromium): `build-macos.py --rebase-in-place` (side tree from the cached
  tarball, steps 1–3 there, `rsync -r -c` of the changed files into src, side tree removed) took ~9 min; the incremental
  build after it 8,522 steps in 52 min, the bindings generators untouched; it launches and draws as before `[m]`.
  Seen on launch: the start page's hint says "Ctrl L" on macOS (the shell's key text is Linux's: M1, Keys).
  **The owner's first checks (2026-12-10)**, measured with window-only captures (`screencapture -x -o -l`) and lldb on
  the debug instance:
  - Video strip: it opens and draws over the video both with CA overlays on and with `--disable-mac-overlays`
    (DevTools pointer moves; TOP's notice draws too), so stacking is fine `[m]`. `[contentView hitTest:]` over the page
    answers the page's `RenderWidgetHostViewCocoa`, over the sidebar BOTTOM's `[m]`. Real pointer moves were not
    testable (no Accessibility grant; NSEvents posted in-process reach no tracking area). The likely cause is the one
    the strip lane found on Linux (a removed same-process subframe dropped the main frame's input observer:
    `MainFrameInput`); check after the 0.7.0 build on a real YouTube page.
  - Sidebar overlap: the shell's `.wb-lights-native` box shrinks with the sidebar while macOS's three buttons need
    60x14 pt (14x14 at a 23 pt pitch), centred on the box. At 144 (SIDEBAR_MIN) the box is 19 wide, the buttons sit at
    x 0.5/23.5/46.5 and zoom covers Hide sidebar (40,13,26x26) by 20.5x14 pt; at 180 by 2.5x14 pt; none at 233 or 296
    or in the rail (zoom ends at 68, ~2 pt from the page) `[m]`. Handed to the sidebar lane.
  - [ ] Open: Cmd+T frame drop while hovering the command bar's glass. Not reproduced synthetically: TOP's rAF stays at
    120 Hz (p95 ~9 ms) with DevTools hover, overlays on and off; viz's `Display::DrawAndSwap` p95 0.8 ms and
    `SwapBuffers` p95 1.1 ms (max 1.8 and 3.1 ms); one run with `--disable-mac-overlays` showed 30 fps (33 ms) for ~4 s
    after opening and did not repeat `[m]`. Left: real pointer moves (browser-side `hitTest:`/`TopTakes` per move) and
    WindowServer's composition, which Chrome's trace does not see; needs the Accessibility grant.

## M1: usable every day (~4–6 h `[g]`: one coding wave, 1–2 builds, two check runs)

- [ ] **[L]** Keys: Cmd for Ctrl through the existing accelerator table (one table, a platform column), and macOS's app
  menu bar (Chrome's `MainMenuBuilder`, its commands routed to the store as the host routes keys).
  Written, unbuilt (lane mac-input): `kToolKeys`' `Modifiers {ctrl, command}` with 0.6.6's Mac rows, `mac-keys.patch`,
  `mac-main-menu.patch`; the menu's commands already reach `g_wubble_command` (`BrowserNativeWidgetMac::ExecuteCommand`). Merged 224d33f.
  Check first: Command+Option+arrows switch Spaces (not tabs), Control+1-9 Spaces (macOS's Mission Control may bind
  Control+digits to Desktops: System Settings > Keyboard > Shortcuts), Option+F hints off a field and `ƒ` in one,
  Command+Z undoes in a field, Command+Q gives the store's warning (and only it), the menu's Settings opens wubble's,
  Save Page As saves, Developer > Inspect Elements inspects, Bookmark All Tabs (pins the row: decide), keys while the
  command bar opens (`Hold`, below).
- [ ] **[L]** Trackpad: swipe back/forward, pinch zoom and elastic scroll stay Chromium's (`RenderWidgetHostViewMac`);
  the host's layers must not swallow them.
  Merged 98ced9c (lane mac-inputlayer, 2026-12-10; Linux built and re-checked with real input on Wayland and X11,
  the same as 867d150; macOS unbuilt): the host's input layer behind one seam, `input.h` (`PassThrough`,
  `Interceptor` with `Verdict` pass/drop/hold and `Replay`, `ShowPointer`); `input_aura.cc` is the old Aura code
  moved (Linux, Windows), `input_mac.mm` the AppKit one: TOP's view class gets a `hitTest:` (added at runtime, as
  Chromium's `override_ns_next_step_frame_hit_test.mm` does) that answers nil outside `TopTakes`, a local `NSEvent`
  monitor (as `EventMonitorMac`) holds, drops and replays the window's keys and button presses through
  `-[NSApplication sendEvent:]`, and `NSCursor`'s arrow ends autoscroll. The monitor's mask leaves out swipe, magnify,
  rotate, pressure and wheel events. `//ui/aura` and `//ui/platform_window` are deps of the Linux and Windows blocks
  only. Check first: clicks, wheel and hover reach the page through TOP where it draws nothing (a video's controls
  open, the notices) and stop at its panels; type Cmd+K then letters at once: they land in the bar in order (on Linux the first letters of a batch sent
  with no gap after Ctrl+K can still reach the page before Chrome runs the key: 867d150 too, not the seam's); Option+F
  hint letters; a press on a no-focus surface (a `<datalist>` or autofill dropdown, the password chip and prompt:
  `kNoFocus`) keeps the page's focus (the video controls are not one: a click on them takes the focus until they hide,
  as on Linux); autoscroll's end shows the arrow at once.
  Then, over the page with TOP closed and with a TOP surface open elsewhere: two-finger swipe back and forward
  (Chromium's `HistorySwiper`, its arrow; wubble's `gesture.rs`, unwired, must stay off on macOS), pinch zoom and
  smart zoom (two-finger double tap), elastic overscroll at each edge inside the page's rounded clip, momentum scroll, force click (Look Up), the
  sidebar's two-finger Space swipe (`SidebarScroll`) over BOTTOM only, and that none of them reach the page through a
  TOP panel.
- [ ] **[L]** System: full screen in its own Space, light/dark from the system (with the themes lane's
  System/Light/Dark), notifications, file dialogs, print, default-browser registration, file drag in and out.
  Light/dark written (lane mac-input, every platform): `scheme.h` reports Chrome's native theme (NSApp's effective
  appearance on macOS) as `Action::SystemScheme`; the System choice reads `session.system_dark`. The rest is Chrome's
  and needs no code: notifications go through Chrome's `UNUserNotificationCenter` path (the helper app's bundle id and
  its alert style come with branding: mac-seams), the default-browser registration is Chrome's
  (`shell_integration_mac.mm`, LaunchServices for http, https and .html: Settings' button runs it), file dialogs and
  print are Chrome's sheets on the window (check they sit on wubble's borderless window), file drag in lands on the page
  (TOP must pass drags as it passes clicks, above) and drag out from the page is Chrome's.
- [ ] **[L]** Imports and logins: Safari import; passkeys and Touch ID (request the restricted entitlement early on
  the owner's Apple developer account).
  Safari written (lane mac-input): Chrome's Safari importer (`ImporterList`, bookmarks only, listed where
  `~/Library/Safari/Bookmarks.plist` is readable, so wubble needs Full Disk Access; Settings could say so), and
  Helium's macOS folder. Chromium's newer Safari export importer (the ZIP Safari's File > Export Browsing Data writes:
  history and passwords too, `components/user_data_importer`) is a later item. Passkeys: Chrome's iCloud Keychain
  passkeys need `com.apple.developer.web-browser.public-key-credential` (restricted: request it on the owner's account
  now) in the app's entitlements (mac-release's plist, M2) and the provisioning profile that grants it; Touch ID for
  saved passwords is Chrome's (`LocalAuthentication`), no entitlement.
- [ ] **[M]** A check harness on the Mac: `scripts/shot.py` drives DevTools, so it runs as is; real input via macOS's
  own event posting (needs the Accessibility grant on pixl-mac, once, by the owner). Windows open on pixl-mac's screen.
- [ ] **[M]** The Linux round-4 check list, re-run on the Mac.

## M2: release (~2–3 h `[g]`, the owner at the keychain)

- [ ] **[L]** Signing script: Developer ID, hardened runtime, entitlements (JIT for V8, the helpers' own), then
  `notarytool` and `stapler`; a `.dmg`. The signing identity is in the owner's keychain: the owner unlocks it.
  Written, unrun: `engine/sign-macos.py` (`--dry-run` prints the plan; `engine/test_sign_macos.py` checks it). Merged
  f0fbb3f; its roles are Chromium 159's helpers and plists (no Plugin helper since 159).
- [ ] **[L]** Updates from wubble's signed release manifest (`updates_mac`), never a third-party updater feed.
  The manifest fetch is `updates.cc`'s `Fetch` (no platform code); manifest platform `macos-aarch64`/`macos-x86_64` names
  the `.dmg` sign-macos.py writes; the bundle check is mac-seams' `updates_mac`.
- [ ] **[L]** Widevine VMP with castLabs EVS (decisions "DRM: Widevine from Helium"): `engine/sign-macos.py` VMP-signs
  `<Name> Framework` into its `Resources/<Name> Framework.sig` before any codesign (castLabs' order on macOS, helium-macos
  0.23.1.1's `sign_and_package_app.sh`), when EVS_ACCOUNT_NAME and EVS_PASSWD are set (`engine/evs.py`; `--dry-run`
  prints it); `enable_cdm_host_verification=true` from Helium's `flags.macos.gn`; the plain helpers keep
  `disable-library-validation`, which Google's CDM needs. **2026-12-10 (lane helium0231):** written, unrun. Left: the
  owner's EVS account; Helium also signs those helpers with a library constraint (its
  `helper-library-constraint.plist`: the team's libraries or Google's `libwidevinecdm`), which `sign-macos.py` does not
  pass yet (`codesign --library-constraint`, the team id from the identity); a check on a Widevine test page. As Phi
  ships it (`Phi Framework.sig`; `.local/research/phi-report.md` section 4).
- [ ] **[D]** FairPlay-only content (Apple TV+, Apple Music): a `WKWebView` tab, later (the 2026-12-08 DRM plan's
  macOS half).

## Unknowns that could break the plan

- `NativeWidgetMac` and our layered host: transparency, the rounded page clip and TOP over the page may behave
  differently through remote_cocoa `[u]`.
- Helium's macOS release cadence may trail Linux's Chromium version; the base must match `engine/helium-linux` or we
  carry both.
- Real-input checks need pixl-mac's Accessibility and Screen Recording grants, which only the owner can give.
