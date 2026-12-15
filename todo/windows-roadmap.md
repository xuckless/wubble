# wubble on Windows: the roadmap

Written 2026-12-10. wubble is built on Linux only so far: Chromium 159.0.8154.58 with Helium's patch series, `//wubble` and
`wubble-core`. Windows is built and run by the owner's reviewer on a real Windows machine; we write the code on Linux,
cross-compile it here to check that it compiles, and run it in a Windows VM. macOS is out of scope. Plan for Linux:
[chromium-roadmap.md](chromium-roadmap.md). Decisions: [docs/decisions.md](../docs/decisions.md).

Tags: `[m]` measured, `[g]` estimate, `[u]` unverified. Each item says who does it:
**[L]** code we can write now on Linux (compile-checked by the cross-build once it exists, run in the VM);
**[R]** needs the reviewer's machine (native build, real GPU, hand checks);
**[D]** deferred.

## The base: Helium for Windows

- **What it is.** [imputnet/helium-windows](https://github.com/imputnet/helium-windows) (GPL-3.0; code taken from
  ungoogled-chromium-windows keeps BSD-3-Clause). It holds `build.py`, `package.py`, `signing.py`, `dev.ps1`,
  `downloads.ini`/`downloads.x64.ini`, `flags.windows.gn`, `installer/helium.nsi`, `scripts/` (gn, installer, release,
  source, toolchain, remoteexec), `devutils/setup.ps1`, `.config/configuration.winget`, and the shared patch repo as
  the git submodule `helium-chromium` (imputnet/helium).
- **Its patches.** The shared series (the same `helium-chromium` we vendor in `engine/helium-linux/helium-chromium`)
  already carries every Windows patch: `ungoogled-chromium/windows/*` (12: reorder and build-output off, encryption,
  machine id, event log, RLZ off, mini_installer, …) and `helium/windows/*` (`change-branding`, `helium-versioning`,
  `setup-chromium-version-migration`, `bundle-elevation-service`, `bundle-hyphenation-data`, `rbe-linux-workers`,
  `honor-swiftshader-buildflag`, `updater/{glue,build-wiring,register,helper,update-notifications}`). helium-windows'
  own `patches/series` adds only `upstream-fixes/backport-clang-fpm-helper-linkage.patch` and four WinSparkle patches.
- **How it builds.** `python build.py` then `python package.py` from a checkout with submodules. x64 uses
  `--tarball` (default): a prepared `chromium-<ver>-win-x64.tar.zst` from `tarballs.imput.net`, hashes from
  github.com/imputnet/chromium-tarballs; ARM64 needs `--clone` (gclient). No depot_tools for x64. Also fetched:
  NSIS 3.11, WinSparkle 0.9.3, PortableGit 2.52.0. `flags.windows.gn`: `enable_cdm_host_verification=true`,
  `enable_swiftshader=false`, `is_debug=false`, `target_cpu="x64"`. Output: a zip and installers under `build/`.
- **Packaging and signing.** NSIS (`installer/helium.nsi`), Chrome's mini_installer and a portable zip ("nsis, mini,
  portable"); `signing.py` signs with Azure Trusted Signing through `signtool /dlib` (SHA-256, timestamp
  `http://timestamp.acs.microsoft.com`), and VMP-signs `chrome.exe`/`chrome.dll` with castlabs EVS only when
  `EVS_PASSWD` is set. The browser binary stays `chrome.exe`.
- **Not verified:** what `helium.vsconfig` pins (components, SDK), the toolchain scripts (`scripts/toolchain.py`),
  what the win-x64 tarball holds beyond the base tarball, the WinSparkle appcast URL and whether it checks by default,
  and that a helium-windows tag pins the same `helium-chromium` commit as ours.

## The build

| | Native on Windows (the reviewer) | Cross-compile from this Linux box (us) |
|---|---|---|
| Toolchain | VS 2026 (18.x) Community, Windows 11 SDK 10.0.28000, Debugging Tools; Chromium's clang-cl, lld-link and Rust from the tarball | Chromium's Linux clang/lld/Rust (already in our tree) + a VS/SDK zip made once on Windows by `package_from_installed.py`, mounted case-insensitively |
| Source | helium-windows' flow (`build.py --tarball`) with our hooks between its patches and `gn gen` | the same tree: the win-x64 tarball or a gclient checkout with `target_os = ['win']`, Helium's series, our `apply.py` |
| What it gives | a runnable, signable, PGO-able release build; real GPU | a compile check of everything we write; builds for the VM; no PGO; Crashpad cannot capture stacks (asm stubbed, per win_cross.md) |
| Supported | yes (Chromium's docs) | "most parts" build (win_cross.md); Chromium runs a `linux-win-cross-rel` builder; not formally supported |

**Pick:** the reviewer builds natively (release, signing, real hardware). We cross-compile on the host, in the build
container under the same 16 GB cap and lock as the Linux build, and run the result in the VM. Release builds stay
native (PGO, working Crashpad).

- Chromium 159 asks for VS 2026: `build/vs_toolchain.py` packages "VS 2026 18 with 10.0.28000.2270 SDK"
  (`SDK_VERSION = '10.0.28000.0'`, `TOOLCHAIN_HASH = '3bfcb536c8'`); 2022 (17.0) is still accepted by the script, but
  the docs say ">=18.0.0" `[u]` whether 2022 compiles 159. helium-windows installs VS 18 Community too.
- The cross-build's VS zip: `package_from_installed.py 2026 -w 10.0.28000.0` (add `--noarm` without the ARM64 (Prior art: Phi Browser for Windows, cross-build table.)
  parts), then on Linux `DEPOT_TOOLS_WIN_TOOLCHAIN_BASE_URL=<dir>` and `GYP_MSVS_HASH_3bfcb536c8=<zip hash>`;
  `vs_toolchain.py` mounts it with ciopfs (not packaged in Fedora; the DEPS hook downloads one) or we unpack it on a
  casefold ext4 loop image `[u]`. Make the zip in our own Windows VM (VS Community there), so it never leaves the
  owner's machines; the VS licence's terms for this use are `[u]`, never publish the zip.
- Rust: Chromium builds the Rust standard library from source with its own toolchain (`rust_prebuilt_stdlib` is false
  when `use_chromium_rust_toolchain`; our Linux tree ships `rust-src` and only the linux-gnu std manifest), so the same
  rustc 1.101 compiles `wubble-core` and the cxx bridge for `x86_64-pc-windows-msvc` through `rust_static_library`
  `[u]` until our cross-build links it. `wubble-mcp` stays a Cargo binary: rustup `stable-x86_64-pc-windows-msvc` on
  the reviewer's machine; cross from here with cargo-xwin or the VS zip's libraries and lld-link `[u]`.

## Phase W0: the reviewer's first build starts and draws

- [ ] **[R]** Reviewer builds stock helium-windows at the tag for 159.0.8154.58 first (toolchain smoke, no wubble). `[g]` 3–6 h on 8–16 cores.
- [x] **[L]** Vendor helium-windows as `engine/helium-windows/` without its submodule; its build points at `engine/helium-linux/helium-chromium` (one copy, same commit `[u]`); THIRD_PARTY_NOTICES row (GPL-3.0 + BSD-3-Clause). **2026-12-10:** tag 0.23.0.1 (7098aff), whose submodule pins helium-chromium 1d1ed34, ours `[m]`; `build-windows.py` sets its scripts' paths to the shared tree and ours. (Merged 66213fd.)
- [x] **[L]** `engine/apply.py` replaces `apply.sh` (Git for Windows has bash and patch but no rsync): copy `//wubble`, core and shell by changed file with times kept, apply the series strictly (`git apply`, no fuzz), stamps, `--check`; `build-linux.sh` calls it. **2026-12-10:** GNU patch with apply.sh's flags rather than `git apply` (Helium for Windows applies its series with the tree's Git for Windows `patch.exe`; the same tool keeps Linux's stamps and verdicts); `--check` on the Linux tree prints what apply.sh printed, line for line `[m]`; series lines name their targets (`native-font-win.patch win`), `--target` defaults to the machine's; `apply.sh` runs it. (Merged 66213fd.)
- [x] **[L]** `.gitattributes`: `*.patch -text` and LF for `engine/**`, so a Windows checkout never rewrites patch line endings (Helium's setup sets `core.autocrlf false` for the same reason). (Merged 66213fd.)
- [x] **[L]** `engine/build-windows.py` (native): helium-windows' stages, then the shell build, `apply.py`, wubble's GN args, `gn gen`, `autoninja chrome mini_installer`, the relay; same steps as `build-linux.sh`, one stamp per step.
- [x] **[L]** `engine/build-win-cross.sh` (host, written untested 2026-12-10: the owner's reviewer is the Windows build): the Windows tree in `.local/engine/helium-windows/build`, Linux host tools from our tree, the VS zip, `target_os="win"`, the same container, 16 GB cap and `.local/cargo.lock`. First target `base_unittests`, then `chrome`. `[u]` win-x64 tarball vs gclient. (Merged 66213fd.) (Prior art: Phi Browser for Windows, cross-build table.)
- [x] **[L]** wubble's Windows GN args beside Helium's: Helium's `flags.windows.gn` plus ours from `build-linux.sh` (`proprietary_codecs`, `ffmpeg_branding="Chrome"`, `is_official_build`, `symbol_level=1`, `chrome_pgo_phase=0` for cross). **2026-12-10:** Helium's `flags.gn` already carries the codecs and symbol levels; `build-windows.py` adds `is_official_build=true` and `chrome_pgo_phase=0` natively too (no Helium PGO profile, as on Linux), the cross build `target_os="win"`. (Merged 66213fd.)
- [ ] **[L]** `//wubble` builds on Windows: `BUILD.gn` (`assert(is_linux || is_win)`, `//dbus` and Linux-only files in an `is_linux` list), `wubble-layer.patch` (`is_linux || is_win`, `IS_LINUX || IS_WIN`). **2026-12-10:** written (win-compile), merged 9a38ea9; unbuilt.
- [ ] **[L]** POSIX-only code split behind one interface each (`*_posix.cc` / `*_win.cc`), Windows stubs where W1 fills them: the agents socket (hosting reports "not on this platform"), Secret Service keys (none), `xdg` activation token (already `IS_LINUX`), `startup_id` (a Linux-only field of `CreateParams`: guard in `host_view.cc`). **2026-12-10:** written (win-compile; the stubs since filled by win-agents, win-services and win-frame: agents_socket.h, import_keys.h, updates.h CheckReplaced, frame.h), merged 9a38ea9, ee37197, 242bc28, 4bc20b1; unbuilt.
- [ ] **[L]** `base::FilePath` sweep: narrow `Append("…")`, `FilePath(std::string)`, `.value().c_str()` and `:`-split `PATH` do not compile on Windows (wide `StringType`); ~60 sites in `agents.cc`, `import.cc`, `media.cc`, `woff2_ttf.cc`, `extensions.cc`, `pages*.cc`, `webui.cc`, `store.cc` → `FILE_PATH_LITERAL`, `AppendASCII`, `FromUTF8Unsafe`, `AsUTF8Unsafe`. **2026-12-10:** written (win-compile), merged 9a38ea9; unbuilt.
- [ ] **[L]** Windows branding patch (`win-branding.patch`, from `helium/windows/change-branding.patch`): `kProductPathName` "Wubble" (`%LOCALAPPDATA%\Wubble\User Data`), app name and id "Wubble", ProgIDs `WubbleHTM`/`WubblePDF`, fresh GUIDs (app, Active Setup, toast activator, elevator), policy key `SOFTWARE\Policies\Wubble`, installer archive names; `chrome.exe` kept as Helium does. **2026-12-10:** written (win-compile), merged 9a38ea9; unbuilt.
- [ ] **[L]** Windows icons: `scripts/make-icons.py` writes `chrome.ico` and the tile PNGs; `brand-resources.txt` rows for `chrome/app/theme/chromium/win/`. **2026-12-10:** written (win-compile: ico writer and brand rows; the tiles wait on make-icons.py), merged 9a38ea9; unbuilt.
- [ ] **[L]** Helium's Windows services off by default as on Linux (`helium-endpoints.patch` grows Windows rows): the updater (WinSparkle appcast `[u]`), crash upload; nothing contacted before consent.
- [ ] **[L]** Borderless frame, minimum: `win-borderless-frame.patch` on `browser_frame_view_win.cc` and `browser_desktop_window_tree_host_win.cc` (client area is the whole window, no Chrome titlebar or caption buttons for `g_wubble_frame` windows, `NonClientHitTest` resize band 4/16 DIP, `HTCLIENT` elsewhere); `frame-resize.patch`'s `browser_view.cc` part is already cross-platform. **2026-12-10:** written (win-frame), merged ee37197; unbuilt. (Prior art: Phi Browser for Windows, Mica and the backdrop.)
- [ ] **[L]** `window.drag` on Windows: same op, Windows body (`ReleaseCapture` + `WM_NCLBUTTONDOWN`/`HTCAPTION` to the HWND: the system move loop keeps Aero Snap and the snap bar); `window.command` is already `views::Widget` calls. **2026-12-10:** written (win-frame (posted SC_MOVE|HTCAPTION, frame.h MoveWithPointer)), merged ee37197; unbuilt.
- [ ] **[L]** VM: Windows 11 eval guest (below), VS Community in it once to make the toolchain zip; the cross-built `mini_installer.exe` or `out` folder copied in over virtiofs or SMB.
- [ ] **[R]** First run: starts, BOTTOM/MIDDLE/TOP draw, a page loads, the sidebar and command bar work, the window moves, resizes, minimizes, closes. Logs and screenshots back as in the reviewer section.

**Gate:** the reviewer's native build starts and draws wubble's window with a page in it.

## Phase W1: daily-drivable, parity with Linux

### Window and input
- [ ] **[L]** Win11 corners: `DWMWCP_ROUND` (Chrome already asks for it in `hwnd_message_handler.cc`) and the DWM shadow (1 px frame extended); `g_wubble_frame` gives radius 0 on Windows so the host does not round on top of DWM's ~8 px. Square on Windows 10. Owner question below. **2026-12-10:** written (win-frame), merged ee37197; unbuilt. (Prior art: Phi Browser for Windows, Mica and the backdrop: caption-colour quirk.)
- [ ] **[L]** Maximized insets (Windows places a maximized window past the screen edge by the frame width), the auto-hide taskbar gap, fullscreen.
- [ ] **[L]** Dark window attributes: `DWMWA_USE_IMMERSIVE_DARK_MODE` and `DWMWA_BORDER_COLOR` from `skin.h`; the system menu (Alt+Space) dark through `AllowDarkModeForWindow` (already called) `[u]`. **2026-12-10:** written (win-frame), merged ee37197; unbuilt. (Prior art: Phi Browser for Windows, Mica and the backdrop.)
- [ ] **[R]** Snap: Win+arrows, drag to the top edge (snap bar), Win+Z; check the window keeps `WS_THICKFRAME`/`WS_MAXIMIZEBOX` so Windows offers them.
- [ ] **[L]** Caption buttons: the shell's (today the design's traffic lights) or Chrome's native Windows caption button container in the top right (snap layouts flyout on hover of maximize needs `HTMAXBUTTON` from `WM_NCHITTEST`). Owner question below; the code follows the answer. **2026-12-10:** written (win-frame (traffic lights; the maximize light answers HTMAXBUTTON)), merged ee37197; unbuilt.
- [ ] **[L]** Keys: Alt alone and F10 focus Chrome's hidden app menu (`IDC_FOCUS_MENU_BAR`) → a row in the host's command table (open Settings' menu or nothing); AltGr arrives as Ctrl+Alt with `EF_ALTGR_DOWN`: the host's key table (Ctrl+Alt+R Reader) skips it; Alt+F4 stays the system's close. **2026-12-10:** written (win-frame), merged ee37197; unbuilt.
- [ ] **[R]** IME (TSF): Japanese, Chinese, Korean composition in the command bar, the page and the start page; the type-ahead `Hold` rewriter across Ctrl+K with an IME on `[u]` (Windows delivers characters by `WM_CHAR`/TSF, not only key events).
- [ ] **[R]** Touch and pen (`WM_POINTER`): taps, the sidebar seam, split seams, the hidden sidebar's edge peek (touch has no hover), Windows' own edge swipes.
- [ ] **[R]** High DPI: 100/125/150/175 %, moving between monitors of different scale (per-monitor v2), the rounded page clip, glass and resize band at fractional scales.

### Platform services
- [ ] **[L]** Native font: on Windows Chrome's UI draws through DirectWrite; `ui/gfx/win/direct_write.cc` already builds a collection of sideloaded files plus system fonts (`SideLoadFontForTesting`): a patch sideloads `<exe>/fonts/*.ttf` before `InitializeDirectWrite` in the browser process. `[u]` whether renderers' DWrite font proxy sees that collection (WebUI uses `@font-face` anyway). **2026-12-10:** written (win-services (native-font-win.patch)), merged 4bc20b1; unbuilt.
- [ ] **[L]** Agents socket: Windows 10 1803+ has `AF_UNIX`; Chromium's `net::UnixDomainServerSocket` is POSIX-only, so `//wubble` gets a small winsock `AF_UNIX` server socket at the same `<user-data-dir>\mcp.sock`; the peer check is `SIO_AF_UNIX_GETPEERPID` → the process token's user SID equals ours; the folder's ACL (user-only under `%LOCALAPPDATA%`) replaces mode 0600. Fallback: a named pipe `\\.\pipe\wubble-mcp-<sid>` with a user-only DACL `[u]`. **2026-12-10:** written (win-agents (fail-closed peer check)), merged 242bc28; unbuilt.
- [ ] **[L]** Relay on Windows: `libc` only under `cfg(unix)`; the `uds_windows` crate (MIT) for the stream; default profile `%LOCALAPPDATA%\Wubble\User Data`; the owner check is the folder's ACL; `packages/wubble-mcp/lib/find.js` gets win32 install locations (`%LOCALAPPDATA%\Wubble\Application`). **2026-12-10:** written (win-agents), merged 242bc28; unbuilt.
- [ ] **[L]** Agent apps on Windows (`crates/wubble-core/src/harness.rs`, `Os::Windows` exists, no rows): a base column (home, `%APPDATA%`, `%LOCALAPPDATA%`) per row. `[u]` per app: Claude desktop `%APPDATA%\Claude\claude_desktop_config.json`, VS Code `%APPDATA%\Code\User\mcp.json`, Zed `%APPDATA%\Zed\settings.json`, Cursor `%USERPROFILE%\.cursor\mcp.json`, Codex `%USERPROFILE%\.codex\config.toml`, Claude Code `%USERPROFILE%\.claude.json`, opencode, Goose, Amp, Windsurf. **2026-12-10:** written (win-agents), merged 242bc28; unbuilt.
- [ ] **[L]** Agent file writes (`agent_apps.cc`): `open(O_CREAT|O_EXCL|O_NOFOLLOW)` + `fchmod` and `GetPosixFilePermissions` are POSIX; Windows creates with `base::File` `FLAG_CREATE` (fails on an existing file or link) and inherits the folder's ACL; `ReplaceFile` is already portable. **2026-12-10:** written (win-agents), merged 242bc28; unbuilt.
- [ ] **[L]** Import on Windows: `HOME` → `base::GetHomeDir()`/`LOCALAPPDATA`; Helium's row `%LOCALAPPDATA%\imput\Helium\User Data`; Chrome-family passwords: v10 is AES-256-GCM with the DPAPI-protected `os_crypt.encrypted_key` of `Local State` (`CryptUnprotectData`); Chrome's v20 app-bound keys are not readable by another app → counted unread with the CSV route; Secret Service stays Linux-only. **2026-12-10:** written (win-services (import_keys_win.cc; v20 counted unread)), merged 4bc20b1; unbuilt.
- [ ] **[L]** Media downloader: ffmpeg lookup with `wubble-ffmpeg.exe` beside the binary, `PATH` split on `;`, `ffmpeg.exe`, no `/usr` rows (`media.cc` `kFfmpegDirs` as a per-platform table); `media-hook.patch` is cross-platform. **2026-12-10:** written (win-compile), merged 9a38ea9; unbuilt.
- [ ] **[L]** Restart to update (`updates.cc`): `/proc/self/exe` inode compare has no Windows twin; Windows keeps the running `chrome.exe` and the installer writes `new_chrome.exe`, so `Replaced()` becomes "installed version ≠ running version" through Chrome's `GetInstalledVersion` (Helium's `update-notifications.patch` already adapts it); `UpgradeDetector` is built on Windows. **2026-12-10:** written (win-services (updates_win.cc)), merged 4bc20b1; unbuilt.
- [ ] **[R]** File dialogs: Chrome's `SelectFileDialog` is `IFileDialog` on Windows (no xdg/GTK portal); Settings' import picks and downloads' Save As work unchanged.
- [ ] **[R]** Notifications, jump list, default browser: stock Chrome code, all need an installed build (AppUserModelID on the Start-menu shortcut, the toast activator CLSID and the `StartMenuInternet` keys come from the installer): check after a user-level `mini_installer` install.
- [ ] **[R]** Passkeys: Windows Hello and phone hybrid through `webauthn.dll`; security keys.
- [ ] **[R]** GPU: ANGLE D3D11, WebGL2 effects at the display's rate, video decode (D3D11VA, HEVC via the HEVC extension `[u]`), the glass blur over video, DirectComposition overlays under MIDDLE.

### Tests and parity
- [ ] **[L]** Windows test harness: `base-check.py` (stdlib + DevTools) runs as is with `chrome.exe`; `shot.py`'s DevTools steps run as is, its seat (pipewire, mutter input) gets a Windows backend (window capture with `PrintWindow`/`PW_RENDERFULLCONTENT`, keys and pointer with `SendInput`) through `ctypes`. `headless.sh` has no twin: the VM's display is the invisible display. **2026-12-10:** written (win-compile (seat_win.py)), merged 9a38ea9; unbuilt.
- [ ] **[R]** The parity checklist: every Phase 2 and 0.6.6-parity feature of [chromium-roadmap.md](chromium-roadmap.md) on Windows (spaces, split, peek, little windows, DevTools pane, extensions and uBlock Origin MV2, video controls and PiP, downloader, import, agents, private windows, autoscroll).

**Gate:** the reviewer uses it as their daily browser for a week; every finding filed and fixed.

## Phase W2: ship

- [ ] **[L]** Installer: Chrome's `mini_installer` (user-level install to `%LOCALAPPDATA%\Wubble\Application`, shortcuts with AppUserModelID, ProgIDs, uninstall entry, in-place updates with `new_chrome.exe`) branded by `win-branding.patch`, plus a portable zip; NSIS only if mini_installer lacks something (Helium ships both); MSIX not pursued (package identity and Chrome's installer and default-browser model fit badly).
- [ ] **[R]** Authenticode: Azure Trusted Signing as Helium does (`signing.py`, Microsoft's eligibility rules for individuals `[u]`) or an OV certificate on a hardware token; SHA-256, RFC 3161 timestamp; `chrome.exe`, `chrome.dll`, the installer; SmartScreen reputation builds per certificate. (Prior art: Phi Browser for Windows, EVS signing sequence.)
- [ ] **[L]** Update channel: the update check's manifest (GitHub Releases, off by default) gets a Windows entry (installer URL, SHA-256); "Update" downloads it, checks the hash and `WinVerifyTrust`, runs it silently; Chrome's rename on restart finishes. WinSparkle not used.
- [ ] **[R]** Default browser (Settings opens Windows' Default apps for Wubble), toast notifications, jump list, uninstall leaves the profile unless asked.
- [ ] **[R]** Release builds native (PGO, Crashpad stacks), on the reviewer's machine or a rented Windows builder; the 4-week rebase cadence includes Windows.

**Gate:** a signed installer that installs, updates and uninstalls on a clean Windows 11 and Windows 10 22H2.

## Deferred

- [ ] **[L]** DRM: Widevine from Helium (decisions "DRM: Widevine from Helium"; no WebView2 tab, no PlayReady: Helium dropped it, aec5e02d). `enable_cdm_host_verification=true` from Helium's `flags.windows.gn`. **2026-12-10 (lane helium0231):** `build-windows.py` VMP-signs `out\Default\chrome.dll` (`--intermediate`) and `chrome.exe` (into `chrome.exe.sig`) with castLabs EVS after the build, natively, when EVS_ACCOUNT_NAME and EVS_PASSWD are set (`engine/evs.py`), as helium-windows 0.23.1.1's `signing.py`; unrun. Left: Authenticode goes before it once wubble signs; the installer must carry `chrome.exe.sig` and `chrome.dll.sig` (mini_installer's `chrome.release` lists neither: a patch) and drop a stale one on update (Phi's sequence below); the owner's EVS account; a check on a Widevine test page. (Prior art: Phi Browser for Windows, EVS signing sequence.)
- [ ] **[D]** ARM64 (Helium builds it with `--clone` only). (Prior art: Phi Browser for Windows, the arm64 V8 snapshot fix.)
- [ ] **[D]** The design's 21 px window radius on Windows (needs a translucent DirectComposition window: costs the DWM shadow, snap visuals and performance).
- [ ] **[D]** Mica or acrylic backdrop behind the shell. (Prior art: Phi Browser for Windows, Phi's recipe exists; deferred.)
- [ ] **[D]** Renaming `chrome.exe` to `wubble.exe` (installer constants across Chrome's installer).
- [ ] **[D]** System-level install, ADMX policy templates, MSIX / Microsoft Store.
- [ ] **[D]** Windows performance gate (ETW/WPR in place of `perf` in `linux-compare.py`); measured by hand on the reviewer's machine, never in CI.
- [ ] **[D]** Tab drag out to another window under the pointer (Windows can name it; Wayland cannot): the store's drag stays as on Linux.

## Owner questions

1. Window corners: DWM's ~8 px rounding and shadow on Windows 11 (recommended), or the design's 21 px through a translucent window (deferred above)?
2. Caption buttons: the design's traffic lights as on Linux, or Windows' native minimize/maximize/close at the top right (snap layouts flyout)?

## Prior art: Phi Browser for Windows (Apache-2.0)

[phibrowser/phibrowser-win](https://github.com/phibrowser/phibrowser-win) (cited as `win:path:line`; Apache-2.0, so short
excerpts are fine with this attribution) is the open client of a closed Chromium 158 fork that ships on Windows. Its
engine is a binary (`framework/`), so only the client, installer and docs are readable. Read 2026-12-10; nothing was
run. Notes from `.local/research/phi-report.md` sections 1, 3, 4 and 6, each claim re-checked against the clone.

### Mica and the backdrop (deferred, [D]: "Mica or acrylic backdrop behind the shell")

Their recipe is `PhiShellWindow::UpdateSidebarBackdrop` (`win:client/phi_shell_window.cc:6891-6990`), run on every relayout:

1. Off in content fullscreen, in high contrast (`SPI_GETHIGHCONTRAST`) and at transparency 0 (`:6896-6908`).
2. `DWMWA_USE_IMMERSIVE_DARK_MODE` follows the settled theme (`:6913-6917`).
3. `DWMWA_SYSTEMBACKDROP_TYPE` = `DWMSBT_MAINWINDOW` (Mica) or `DWMSBT_TRANSIENTWINDOW` (acrylic), from a "Window material"
   setting; 22H2 or later; if DWM refuses, the legacy path (`:6922-6944`).
4. Legacy: undocumented `SetWindowCompositionAttribute` with `ACCENT_ENABLE_ACRYLICBLURBEHIND`
   (`win:client/phi_legacy_acrylic.cc:14-35, 90-98`), dropped while the app is in the background, because the system
   backdrop goes solid on its own and the accent keeps blurring over whatever runs in front (`:6946-6951`).
5. `DwmExtendFrameIntoClientArea({-1,-1,-1,-1})` only on the system-backdrop path: on the accent path the extended frame
   paints black on Windows 11 (`:6963-6980`).
6. `DWMWA_CAPTION_COLOR = DWMWA_COLOR_NONE` while the backdrop is up, else "Show accent color on title bars" paints a
   hard accent band behind the top row (`:6982-6992`, their PHI-2181).
7. Every DWM attribute is cached and sent only on change (`:6918-6921`).
8. A dark tint is never more transparent than alpha 204 of 255 (`win:client/phi_backdrop.h:34-50`): over a light desktop
   dark acrylic washes out the white labels.

Their own later design doc says "D5: no Mica. Flat Space tint" (`win:docs/windows-native-ui-impl.md:35`) while the code
above ships it as a setting. Also: Windows EDIT controls paint alpha 0 over an extended frame
(`win:docs/windows-native-ui-impl.md:1285-1300`); we draw no Win32 controls, so it does not apply.

Mapped onto our frame work (`engine/patches/win-borderless-frame.patch`, `engine/src/wubble/frame_win.cc`):

- Already ours and matching theirs: the dark-mode attribute (step 2) is in the patch (`DWMWA_USE_IMMERSIVE_DARK_MODE`,
  with `DWMWA_BORDER_COLOR`, `DWMWCP_ROUND`). Nothing in it extends the frame or sets a caption colour, so steps 5 and 6 are
  not needed for the opaque window and do not touch the owner's decisions.
- The owner's decisions stand: Windows' own ~8 px DWM corners and shadow (`frame_win.cc:27`), and the design's traffic
  lights with Snap on the green light. A backdrop does not change either: DWM rounds the window with or without
  `DWMWA_SYSTEMBACKDROP_TYPE`.
- What Mica would take, if the owner un-defers it: (a) the compositor outputs alpha where BOTTOM is translucent, so the
  shell must paint no opaque ground there (a store row for it, per the code principles); (b) steps 3, 5, 6 in the patch's
  `BrowserDesktopWindowTreeHostWin` hook, sent only on change (step 7); (c) the guards of steps 1 and 8, and the legacy
  path only if Windows 10 is wanted (it is square and 22H2-less: probably not). Chromium 159 already sets
  `DWMSBT_MAINWINDOW` as a GPU-not-ready fallback in `desktop_window_tree_host_win.cc` (`ShouldAddDWMBackdrop`, `[u]`
  not re-read here: from the report). It stays deferred.
- Step 6 (caption colour) is the one to remember if a later frame change ever extends the frame for the shadow: the accent
  band appears then, with the setting on.

### Cross-build from Linux: what it settles in `engine/build-win-cross.sh` (written untested)

Phi builds its Windows framework on a Linux host (`win:docs/static-build-plan.md`). Their notes against our UNTESTED items:

| Our item | Phi's answer | Settled? |
|---|---|---|
| VS/SDK zip on a case-insensitive mount (ciopfs or casefold loop image `[u]`, "The build") | They use neither: the package sits on a plain case-sensitive directory with lowercase twins of the SDK libs and a `VC/Redist -> redist` symlink, because `vs_toolchain.py` spells it with a capital (`:472-482`) | Alternative to try if the casefold image fails; ours is still untried |
| `DEPOT_TOOLS_WIN_TOOLCHAIN_BASE_URL` plus `GYP_MSVS_HASH_<hash>` | Same two variables (`:264-267`) | Confirms the approach |
| `Debuggers/<cpu>/dbghelp.dll` | `vs_toolchain.py copy_dlls` (run by `gn gen`) hard-requires it; the SDK feed has no debugger MSIs, take it from the WinDbg package (`:472-476`) | New: check the VS zip carries it |
| Rust std for `wubble-core` on Windows `[u]` | The Rust std builds per target from source (report 1, `:500-502`, not re-read in the clone) | Consistent with our note; still `[u]` until it links |
| ARM64 `[D]` | `v8_snapshot_toolchain = "//build/toolchain/linux:clang_x64_v8_arm64"` in `args.gn`: on a Linux host, `v8/gni/snapshot_toolchain.gni` hands arm64 mksnapshot to the x64 host toolchain, so an x64 snapshot ships inside the arm64 `chrome.dll` and every renderer dies at V8 start-up (`:58-66`, `:484-500`) | Settled for when ARM64 is un-deferred; `build-win-cross.sh` is x64 and needs nothing now |
| Installer from Linux | `makensis` on Linux builds their NSIS installer (`:66-67`) | Possible for our NSIS if we ever want it; ours is `mini_installer` |

None of this was run. A pointer-authentication variant of the arm64 snapshot bug is in `win:docs/mac-parity.md:157`
per the report; the line is the Widevine row, so treat that cite as `[u]`.

### EVS signing sequence, next to [D] DRM

Phi does Widevine the Chrome way: the component-updated CDM plus castLabs EVS VMP signing of the host files, no WebView
swap (`win:docs/mac-parity.md:157`; CDM 4.10.3112.0 reached the license server as `PLATFORM_SOFTWARE_VERIFIED`, Spotify
plays: the report's reading). The sequence, from `win:installer/make-installer.sh:35-40, 207-221`:

1. Authenticode first: every `.exe` and `.dll` is code-signed (`:200-203`). "The VMP signature covers the code-signed
   file", so EVS comes after, never before.
2. `.sig` files are made at installer time, not at build time: the engine zip carries none. A `.sig` sits beside each host
   file: `Phi.exe.sig` and `framework\chrome.dll.sig`.
3. Flags: the main exe takes flag 1; `chrome.dll` takes flag 0, which EVS calls `--intermediate`. The comment at `:209-212`
   says that with flag 1 on both, every local check passes and the license server still says the host is tampered.
4. Without it the CDM plays but "runs unverified": services that demand VMP refuse a license.
5. The updater deletes a stale `Phi.exe.sig` on update, because the new exe's would match nothing
   (`win:installer/phi-installer.nsi:1250-1257`).

For us: Helium's `signing.py` already VMP-signs `chrome.exe` and `chrome.dll` when `EVS_PASSWD` is set (see "The base").
Against the sequence above (checked 2026-12-10 in helium-windows 0.23.1.1): (a) it runs after Authenticode
(`sign_staged_binaries`, then `vmp_sign_staged_binaries`), (b) it gives chrome.dll `--intermediate`, and the installer
ships both `.sig` files (`scripts/installer.py` VMP_SIGNATURES); (c) whether our installer removes a stale
`chrome.exe.sig` on update, which Chrome's `mini_installer` does not know about, is still `[u]`. Phi's account needs a castLabs EVS account, not a direct Google agreement; ours would too. Phi has no prior art for
the WebView2 fallback in [D] DRM. Their own test releases stay unsigned, so VMP services refuse them: expect the same of
our unsigned builds.

## The reviewer's guide

Written for a coding agent working on the reviewer's machine, step by step. Items marked `[u]` were not verified by
us; check them and say so in the PR.

### 1. Toolchains (pinned)

| Tool | Version and options |
|---|---|
| Windows | Windows 11 22H2 or newer (Dev Drive), x64 |
| Visual Studio | **2026 (18.x)** Community or better: workload "Desktop development with C++" (`Microsoft.VisualStudio.Workload.NativeDesktop`), "C++ ATL" and "C++ MFC" (`Microsoft.VisualStudio.Component.VC.ATLMFC`), recommended components on. Chromium 159 asks for VS 2026 (MSVC v145); VS 2022 (MSVC v143) is still listed by `build/vs_toolchain.py` but not by the docs `[u]`, so use 2026 |
| Windows SDK | Windows 11 SDK **10.0.28000** (Chromium's docs: 10.0.28000.2270), with **Debugging Tools for Windows** 10.0.26100.3323 or newer (Control Panel > Programs > Windows Software Development Kit > Change > Debugging Tools; `gn gen` copies `dbghelp.dll`) |
| Git | Git for Windows (helium-windows' winget pins `Git.Git`); `git config --global core.autocrlf false` and `core.longpaths true` before cloning |
| Python | 3.14 (helium-windows' winget config `Python.Python.3.14`; ungoogled-chromium-windows says 3.11+); `pip install requests Pillow` (helium-windows' setup); `pip install castlabs-evs` and the EVS account in EVS_ACCOUNT_NAME and EVS_PASSWD for Widevine's VMP signatures (optional: without them the build says it skipped them) |
| 7-Zip | `7zip.7zip` (unpacks the Chromium tarball) |
| q | Helium's patch tool, `%LOCALAPPDATA%\Programs\q` (installed by helium-windows' `setup.ps1`) |
| depot_tools | not needed for an x64 native build (helium-windows uses its tarball); needed only to make the toolchain zip (step 2.4) |
| Rust | Chromium's bundled toolchain (in the tarball) builds `wubble-core`; **rustup** `stable-x86_64-pc-windows-msvc` (>= 1.97, the workspace's `rust-version`) for `cargo test` and the relay `wubble-mcp` |
| Node | 22 LTS (the shell is built with node 22 here), npm from it |
| Machine | 8+ cores, 16 GB RAM minimum (32 GB+ recommended), 250 GB free (helium-windows makes a 250 GB Dev Drive; Chromium's docs say 100 GB minimum on NTFS) |
| Settings | Long paths on (`HKLM\SYSTEM\CurrentControlSet\Control\FileSystem\LongPathsEnabled = 1`), Developer Mode on, the build on a Dev Drive (Defender's performance mode) or the build folder and `python.exe`, `ninja.exe`, `siso.exe`, `clang-cl.exe`, `lld-link.exe` excluded from Defender |
| Env vars | `DEPOT_TOOLS_WIN_TOOLCHAIN=0` (use the installed VS; `build.py` may set it itself `[u]`); `vs2026_install` only when VS is not in `C:\Program Files\Microsoft Visual Studio\18\<edition>`, where `build/vs_toolchain.py` looks by itself |

Shortest route: helium-windows' own setup does most of it in an elevated PowerShell:
`irm https://raw.githubusercontent.com/imputnet/helium-windows/main/devutils/setup.ps1 | iex` (Git, Dev Drive,
`winget configure` with VS, Python, 7-Zip, Debugging Tools, q). Then add rustup and Node.

Seen on the first native build (2026-12-14: an i7-14650HX laptop, 16 GB, NTFS without a Dev Drive, `setup.ps1
-SkipDevDrive`, `JOBS=8`):
- **No spaces in any path the build sees.** A checkout under `C:\Users\First Last\` fails at Rust's depfile check ("Rust
  source file or input not in GN inputs: ../../../First"), and so does a TMP or TEMP under that profile. Put the checkout in a
  path without spaces (`C:\src\…`) and point `TMP` and `TEMP` at a folder there for the build's shell.
- **`python3` and `zstd` on PATH.** `gn gen` calls `python3`, which the python.org installer doesn't create: add a
  `python3.exe` hardlink beside `python.exe`. Helium's PGO fetch runs `zstd` (`winget install Meta.Zstandard`).
  Python 3.12 builds it as well as 3.14.
- **The page file after a reboot.** A system-managed page file grows during a build (to about 20 GB here) and is
  back to about 10 GB after a reboot, so a build resumed just after one can run out of commit ("LLVM ERROR: out of
  memory", "Insufficient system resources"). `build-windows.py` builds Blink's bindings generators first at `-j 2` for
  this; if it still happens, keep `JOBS` at 8 or below, or set a fixed page file of 32 GB or more `[u]`.

### 2. Build commands

From a "x64 Native Tools Command Prompt for VS" or PowerShell, on the Dev Drive (`D:` below). `engine\build-windows.py`
lands in Phase W0; until then do step 2.1 only.

    :: 2.1 the toolchain smoke: stock Helium for Windows at our Chromium version (no wubble)
    git clone --recurse-submodules https://github.com/imputnet/helium-windows D:\src\helium-windows
    cd D:\src\helium-windows
    git checkout --recurse-submodules <the tag for 159.0.8154.58>
    python build.py
    python package.py

    :: 2.2 wubble
    git clone --branch chromium https://github.com/xuckless/wubble D:\src\wubble
    cd D:\src\wubble
    npm --prefix shell ci && npm --prefix shell run build
    py engine\build-windows.py
    :: fetch + Helium's patches + engine\apply.py + gn gen + autoninja chrome mini_installer + the relay;
    :: the tree is .local\engine\helium-windows\build, the browser out\Default\chrome.exe

    :: 2.3 run (a scratch profile, logging on)
    .local\engine\helium-windows\build\src\out\Default\chrome.exe --user-data-dir=%TEMP%\wubble-test --enable-logging --v=1

    :: incremental: after a change in engine\src\wubble, engine\patches or shell\
    py engine\build-windows.py          :: every step is stamped; only apply, gn and ninja run again
    :: shell only, no engine rebuild:
    npm --prefix shell run build && chrome.exe --wubble-shell-dir=D:\src\wubble\shell\dist
    :: store tests and the relay
    cargo test --workspace
    cargo build --release -p wubble-mcp

    :: 2.4 the toolchain zip for our Linux cross-build (once per VS or SDK update; we can also make it in our VM)
    git clone https://chromium.googlesource.com/chromium/tools/depot_tools.git D:\src\depot_tools
    cd D:\src\depot_tools\win_toolchain
    python package_from_installed.py 2026 -w 10.0.28000.0
    :: add --noarm if the ARM64 components are not installed; it writes <hash>.zip: send it privately, never publish it

### 3. What to check first

- [ ] It starts: `chrome.exe` opens one window, no crash dialog, `chrome://version` says Wubble and 159.0.8154.58.
- [ ] It draws: the shell (sidebar, toolbar, gradient), a page in the middle with rounded corners, the command bar (Ctrl+K) over it with the glass.
- [ ] Window frame: no Windows titlebar, drag by the shell's top area, resize from every edge and corner, minimize, maximize, close, Win+arrows, dragging to the top edge, Alt+F4.
- [ ] Sidebar: new tab, switch, close, pin, folders, spaces, drag to reorder, Ctrl+Tab, Ctrl+1–9.
- [ ] Extensions: the Web Store installs one, uBlock Origin (bundled, MV2) runs and its popup opens from the extensions popover.
- [ ] Video: a YouTube video plays, the video controls show over it, picture in picture.
- [ ] DevTools: F12 docks beside the page on a seam, undocks.
- [ ] `chrome://gpu`: save it as a file and attach it.

Logs: `--enable-logging --v=1` writes `chrome_debug.log` in the user-data folder (`%TEMP%\wubble-test\chrome_debug.log`
with the command above; `%LOCALAPPDATA%\Wubble\User Data\` for an installed build). Crash dumps stay local in
`<user-data>\Crashpad\reports`. Screenshots: Win+Shift+S or PrintScreen, PNG, the whole window; one per check that
fails, named after it.

### 4. Fixing things

1. Before changing code, load the owner's caveman-code skill (https://github.com/xuckless/caveman-code, npm
   `@xuckless/caveman-code`): declarative tables over branching, one explicit state with named transitions, no
   duplication, no single-use helpers.
2. Read `AGENTS.md` and `docs/decisions.md`, and this roadmap's item for the area.
3. Never edit the vendored Helium trees (`engine/helium-linux`, `engine/helium-windows`) or the Chromium tree in
   place: a change to Chromium is a patch of ours at the end of `engine/patches/series`, one concern per patch, with
   a header saying why.
4. Windows-only code sits behind the shared interface (AGENTS.md: per-platform code implements one shared
   interface): a `*_win.cc` beside the `*_posix.cc`, a row in a per-platform table, `BUILDFLAG(IS_WIN)` only at that
   seam. Never break the Linux build; say in the PR if you could not build Linux.

### 5. Pull requests

- Fork xuckless/wubble; a branch `win/<topic>` off `chromium`; the PR targets `chromium`.
- One logical change per commit; messages as `git log --oneline` shows them: `area: what it does` (`shell: …`,
  `Patch: …`, `engine: …`). No AI attribution lines or session links in commits or the PR.
- The description says what broke, the fix, how it was checked on Windows (Windows version, GPU, scale), with the
  screenshots and the `chrome_debug.log` lines that show it.
- No PR template file: this section is the template.

## VMs on this box

The host: i7-14700F (28 threads), 31 GB RAM, 1.3 TB free on `/home`, KVM with `qemu-kvm` 10.2, libvirt 12,
`swtpm` and `edk2-ovmf` installed (TPM 2.0 and Secure Boot for Windows 11), `virtiofsd` installed; `virtio-win`
drivers not installed. The RTX 5060 drives the host's desktop.

- **(a) Building Chromium in the VM: possible, not worth it.** A Windows guest needs 16 GB+ and 250 GB; with the
  Linux build's 16 GB cap that is more than the box's 31 GB, so the two never run together (the box froze on
  2026-11-21 under memory pressure). Windows builds are slower than Linux ones on the same cores (Defender, NTFS/ReFS
  on a qcow2) `[g]` 1.5–2× the Linux build's 2 h 8 min. The cross-build on the host uses the same 16 GB cap, lock and
  tree tooling as the Linux build.
- **(b) Testing in the VM: yes, for function, not for performance.** 4–8 vCPUs, 8 GB (12 GB when no build runs),
  virtio disk and network, SPICE display. No GPU: the RTX 5060 cannot be passed through (it drives the host) and
  virtio-gpu has no 3D for Windows guests, so Windows uses the Microsoft Basic Display Adapter, D3D11 runs on WARP,
  and Chrome may blocklist it. Helium builds with `enable_swiftshader=false`, so try `--use-angle=d3d11-warp
  --ignore-gpu-blocklist` first, or build a VM variant with `enable_swiftshader=true` `[u]`. No numbers from the VM:
  no hardware video decode, no 120 Hz, glass and WebGL in software.
- **Licence:** the Windows 11 Enterprise evaluation ISO runs 90 days; snapshot the guest after setup and rebuild it
  from the ISO when it expires (whether `slmgr /rearm` extends an evaluation is `[u]`).
- **Driving it:** windows in the guest never reach the host's desktop session, so automation inside the guest is
  allowed (memory: no input injection on the desktop). GUI runs must start in the guest's logged-in session (auto
  logon plus a scheduled task, not an SSH session, which has no desktop) `[u]`.

**Recommendation (holds):** cross-compile on the host, in the container, for compile checks and VM builds; the VM
only runs and tests them (and makes the VS toolchain zip once). The reviewer's native build is the reference and the
release path.

## Every Linux-only site and its Windows answer

| Site | Linux today | Windows answer | Phase |
|---|---|---|---|
| `wubble-layer.patch`, `BUILD.gn` | `is_linux`, `assert(is_linux)`, `//dbus` | `is_linux \|\| is_win`, `//dbus` in the Linux list | W0 [L] |
| `apply.sh`, `build-linux.sh` | bash, rsync, docker | `apply.py` (Python, GNU patch), `build-windows.py` (native), `build-win-cross.sh` (host) | W0 [L] |
| `branding.patch` | `chrome_paths_linux`, desktop file, WM_CLASS | `win-branding.patch` (install_static, GUIDs, ProgIDs, icons) | W0 [L] |
| `linux-borderless-frame`, `window-corners`, `caption-buttons`, `little-window-frame` | `browser_frame_view_linux*` | `win-borderless-frame.patch` on `browser_frame_view_win`, `browser_desktop_window_tree_host_win`; DWM corners and shadow | W0/W1 [L] |
| `frame-resize.patch` | band via `NonClientHitTest` → xdg/X11 move-resize | same band, `WM_NCHITTEST` answers `HTLEFT`…`HTBOTTOMRIGHT` natively | W0 [L] |
| `host_view.cc` `window.drag` | `DesktopWindowTreeHostPlatform` + `WmMoveResizeHandler` (built only on Linux/Fuchsia) | `ReleaseCapture` + `WM_NCLBUTTONDOWN`/`HTCAPTION` | W0 [L] |
| `host_view.cc` `startup_id`, `wubble.cc` xdg token | XDG activation | none (guarded) | W0 [L] |
| `native-font.patch`, `woff2_ttf` | fontconfig app font dir | DirectWrite sideload (`ui/gfx/win/direct_write.cc`); `woff2_ttf` unchanged | W1 [L] |
| `agents.cc` socket | `UnixDomainServerSocket`, `geteuid`, `chmod 0600` | winsock `AF_UNIX`, peer SID by `SIO_AF_UNIX_GETPEERPID`, folder ACL; named pipe fallback | W1 [L] |
| `wubble-mcp` relay | `std::os::unix::net::UnixStream`, `libc::geteuid`, `~/.config/wubble` | `uds_windows`, folder ACL, `%LOCALAPPDATA%\Wubble\User Data` | W1 [L] |
| `agents.cc` `kApps`, `harness.rs` | `~/.config/…` | rows per OS with a base (home, `%APPDATA%`, `%LOCALAPPDATA%`) | W1 [L] |
| `agent_apps.cc` | `O_NOFOLLOW`, `fchmod`, POSIX modes | `base::File` `FLAG_CREATE`, inherited ACL | W1 [L] |
| `updates.cc` | `/proc/self/exe` inode | installed version vs running (`GetInstalledVersion`) | W1 [L] |
| `import.cc` | `HOME`, Secret Service over D-Bus, os_crypt v10/v11 | `GetHomeDir`/`LOCALAPPDATA`, DPAPI `Local State` key (v10 AES-GCM), v20 unread | W1 [L] |
| `media.cc` | `/usr/bin/ffmpeg`, `:` in PATH | `wubble-ffmpeg.exe`, `;`, `ffmpeg.exe` | W1 [L] |
| File dialogs | GTK/portal via Chrome | `IFileDialog` via Chrome (nothing to write) | W1 [R] |
| Keys | Chrome's table | Alt/F10 menu focus row, AltGr guard, Alt+F4 system | W1 [L] |
| IME, touch, pen, high DPI | Wayland/X11 via Ozone | TSF, `WM_POINTER`, per-monitor v2 (Chrome's) | W1 [R] |
| Dark title bar | none (no titlebar) | `DWMWA_USE_IMMERSIVE_DARK_MODE`, border colour | W1 [L] |
| Default browser, jump list, toasts | desktop file | installer registration (Chrome's code) | W1/W2 [R] |
| `headless.sh`, `shot.py`, `base-check.py` | headless mutter, pipewire | VM display; `shot.py` Windows seat; `base-check.py` as is | W1 [L] |
| `linux-compare.py` | `perf`, `/proc` | ETW by hand | [D] |
| Packaging, signing, updates | none yet | mini_installer + zip, Authenticode, manifest channel | W2 |
| `middle-click-autoscroll.patch` | turns Helium's Windows-only default on everywhere | already on by default on Windows | none |
