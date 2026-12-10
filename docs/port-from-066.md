# Porting from wubble 0.6.6

wubble 0.6.6 (git tag `v0.6.6`) was the CEF and Slint browser. Its code is no longer in the tree, but its features are
the parity bar (docs/decisions.md "Where the design is silent": follow 0.6.6). This is the one index from a 0.6.6 feature
to its code and to where it stands in the Chromium tree. Other documents link here instead of naming 0.6.6's files.

- Read a file: `git show v0.6.6:<path>`. List a folder: `git ls-tree --name-only v0.6.6 <folder>/`.
- Where things were: pure logic and tests in `crates/wubble-core/src/`, the Slint UI in `crates/wubble-ui/ui/`
  (`components/`, `kit/`), the CEF host glue in `crates/wubble/src/` (`host/`).
- "Added in" is the 0.6.6 commit that added the file (`git log --diff-filter=A v0.6.6 -- <path>`); read its message and
  the later `git log v0.6.6 -- <path>` for why it is as it is.
- "Merged" cites the merge commit of the lane that ported it; "landed" cites the commit itself when the port was not a
  merge. The open items are on [todo/chromium-roadmap.md](../todo/chromium-roadmap.md).

## Features

| Feature | 0.6.6 path | Added in | Chromium tree |
|---|---|---|---|
| Borderless window, four round corners, resize band | `crates/wubble-ui/ui/components/window-frame.slint` | ad34830 | ported: `linux-borderless-frame.patch` (landed 8b9b58c), `window-corners.patch` (landed 8420934), resizing (merged 7f9a655) |
| Window moved from the sidebar's glass | `crates/wubble-ui/ui/kit/chrome/sidebar.slint` | 6155a33 | ported (landed f1991ea) |
| Sidebar modes, the hidden sidebar's button and edge peek | `crates/wubble-core/src/chrome.rs` | 358e359 | ported (landed 0492b64) |
| Start page: the address field inside the page (`Placement::InPage`) | `crates/wubble-core/src/chrome.rs` | 045f98a | in flight (lane startbar: the start page's field drives the bar); today the field hands over to the command bar |
| Sidebar seam string, bowed page edges | `crates/wubble-core/src/seam.rs`, `crates/wubble-core/src/bow.rs` | 1a763f3, fd7b70c | ported in the shell (`bow.ts`; landed fee8cc8, 5c032fd) |
| Space accents and backdrop dyes | `crates/wubble-core/src/space.rs` | 473a1a2 | ported (`dye.rs`, landed 2f37b05) |
| Space editing: swatches | `crates/wubble-core/src/controls/swatches.rs` | b4eb654 | ported (merged d73b120) |
| List editor: every list setting, Spaces made and deleted there, an agent's sites | `crates/wubble-core/src/controls/list_editor.rs`, `crates/wubble-ui/ui/kit/controls/list-editor.slint` | 739916e | ported to the shell (lane listeditor: `pages/list-editor.tsx`, its interaction `pages/list-editor-machine.ts`): Spaces, routes, sites kept awake, sites with hidden video controls. Not yet, with what they need: the agent sheet's sites (the sheet asks yes or no; trimming needs the relay to take a subset), site zoom levels and permissions (Chrome's pages here), site video speeds (not on the settings page) |
| Spaces popup and its row menu | `crates/wubble-core/src/spacemenu.rs`, `crates/wubble-ui/ui/kit/chrome/spaces-menu.slint` | 762f75d | ported (landed 096c4aa; row menu merged d73b120) |
| Touch sizing, Space swipe | `crates/wubble-core/src/touch.rs`, `crates/wubble/src/host/swipe.rs` | d0b444b, 758f5f4 | ported (landed 0d2ba7e); the swipe failed its check (roadmap, open bugs) |
| Tab and folder menu | `crates/wubble-core/src/tabmenu.rs` | d0b444b | ported (landed 3895667) |
| Tidy tabs, close duplicates | `crates/wubble-core/src/tidy.rs` | 40f5d98 | ported (landed 47c8e2f, 3895667) |
| Auto-archive and the Archive page | `crates/wubble-core/src/archive.rs` | 40f5d98 | ported (landed 4d1d84b, 3895667) |
| Tab marks, tab and site mute | `crates/wubble-core/src/tabmarks.rs`, `crates/wubble-core/src/sitesound.rs` | 6835b86, df1a695 | ported (landed 3895667) |
| Tab hover card | `crates/wubble-core/src/hovercard.rs`, `crates/wubble-ui/ui/components/preview-card.slint` | 40f5d98, 28cc148 | ported (landed 0d2ba7e) |
| Tab drag out (new window, split drop, Spaces popup, ghost) | `crates/wubble-core/src/tabdrag.rs`, `crates/wubble/src/host/tab_drag.rs` | 7c76435, 9b0284c | ported (merged 2cb0c87) |
| Drops from other apps on the sidebar | `crates/wubble-core/src/dnd.rs` | a8c9e55 | ported (merged 2cb0c87) |
| Recently closed tabs, folders and Spaces | `crates/wubble-core/src/closed.rs`, `crates/wubble/src/host/recent.rs` | 81b865c, e3b794d | ported (landed 21fe223; folders and Spaces merged 25c43c6) |
| Command bar commands and answers | `crates/wubble-core/src/action.rs`, `crates/wubble-core/src/answer.rs` | 2f48eed, d7397ca | ported (merged 325ac6c) |
| 0.6.6's keys | `crates/wubble-core/src/keys.rs` | 2f48eed | ported (merged 6f53f9a); editing them is open |
| Reload/Stop, the back/forward history menu | `crates/wubble-ui/ui/components/nav-buttons.slint` | 78cee14 | ported (merged 6f53f9a) |
| Status bubble, tooltip, toast | `crates/wubble-ui/ui/components/status-bubble.slint`, `tooltip.slint`, `toast.slint` (same folder) | 49b9e2a, e4c53ba | ported (landed 0d2ba7e; zoom, fullscreen and quit toasts merged 1eddb61) |
| Warn before quitting | `crates/wubble-core/src/quit.rs` | 696f346 | ported (merged 1eddb61) |
| Crash restore notice | `crates/wubble-core/src/startup.rs`, `crates/wubble/src/host/startup.rs` | 696f346, bf46d46 | ported (merged 5551b80) |
| Middle-click autoscroll pointer | `crates/wubble-core/src/autoscroll.rs`, `crates/wubble-ui/ui/components/autoscroll-cursor.slint` | 356f98a | ported (merged 5c2c446) |
| Video controls | `crates/wubble-core/src/video.rs`, `crates/wubble-ui/ui/components/video-controls.slint` | e95c515 | ported (landed 696bbd2; frame button merged c3ce380) |
| Picture-in-picture card | `crates/wubble-core/src/pip.rs`, `crates/wubble-ui/ui/components/pip-card.slint` | e95c515, edbe964 | ported as Arc's mini player (landed 696bbd2) |
| PiP window controls | `crates/wubble-ui/ui/components/pip-controls.slint` | edbe964 | not ported: Chrome's PiP window keeps its own (decisions "PiP window controls") |
| Media downloader | `crates/wubble-core/src/media.rs` and `media/` | f13d455 | ported (landed 9275071, 3e7171d; folder picker merged c3ce380) |
| SponsorBlock | `crates/wubble-core/src/sponsor.rs` | e95c515 | ported, off by default (landed a1c5835, 2963949) |
| Boosts | `crates/wubble-core/src/boost.rs`, `crates/wubble-ui/ui/components/boost-panel.slint` | e95c515 | ported (landed d457957, 2963949) |
| Reader mode | `crates/wubble-core/src/reader.rs`, `crates/wubble-ui/ui/components/reader-controls.slint` | 7a7026c | ported (landed 920a493, 3d36573) |
| Link hints | `crates/wubble-core/src/hints.rs` | 7a7026c | ported (landed fc429e2, 3d36573) |
| Screenshots | `crates/wubble-core/src/shot.rs`, `crates/wubble-ui/ui/components/shot-overlay.slint` | 7a7026c | ported (landed 397e093, 3d36573); the full page fails its check |
| Per-site dark mode | `crates/wubble-core/src/pagetheme.rs` | 7a7026c | ported (landed 88cd2d8, 3d36573) |
| Click guard | `crates/wubble-core/src/click_guard.rs` | bd4d40d | ported (landed 9ef2982, cce5ad0) |
| Downloads popover and button | `crates/wubble-ui/ui/components/downloads-popover.slint`, `download-row.slint` (same folder) | 1cf1d2a, c5cb5d4 | ported (merged e2c01fa) |
| Bookmark sheet | `crates/wubble-ui/ui/components/bookmark-sheet.slint` | c5cb5d4 | ported (merged 9cc8964) |
| The sheet: a page's dialogs, sign-in, other apps | `crates/wubble-ui/ui/components/dialog-sheet.slint`, `sheet-frame.slint` (same folder) | e4c53ba, c5cb5d4 | ported (merged 43a6834) |
| Permission prompt | `crates/wubble-ui/ui/components/permission-prompt.slint`, `crates/wubble/src/prompt.rs` | 1cf1d2a | ported (merged 36a374d) |
| Find bar | `crates/wubble-ui/ui/components/find-bar.slint` | e4c53ba | ported (merged ff56c67) |
| Error panel | `crates/wubble-ui/ui/components/error-panel.slint`, `crates/wubble-core/src/neterror.rs` | 1cf1d2a, 26966ea | ported as CSS patches on Chrome's pages (merged 255cd6d) |
| Context menus | `crates/wubble-ui/ui/components/context-menu.slint`, `crates/wubble/src/menu.rs` | e4c53ba | ported (merged 69a4851) |
| Engine popups: `<select>` lists, pickers | `crates/wubble-ui/ui/components/popup-layer.slint` | e4c53ba | ported (merged 81a9543) |
| `<datalist>` dropdown | `crates/wubble-core/src/datalist.rs` | 2b5733a | ported (merged 81a9543) |
| Autofill: key chip, dropdown, save prompt | `crates/wubble-core/src/autofill.rs`, `crates/wubble-ui/ui/components/autofill-menu.slint` | 4e08134 | ported (passwords merged 7307fe9; addresses, cards merged 6458b6f) |
| Private windows | `crates/wubble-ui/ui/kit/chrome/private-mark.slint` | 4000014 | ported (merged ef4be56) |
| Popups as little windows | `crates/wubble-core/src/popup.rs`, `crates/wubble/src/host/popups.rs` | 7c76435, 49af0d0 | ported (merged 8cc7225) |
| DevTools docked | `crates/wubble-core/src/devtools.rs`, `crates/wubble/src/host/devtools.rs` | 40fface | ported (merged 3c8f12d) |
| Settings rows | `crates/wubble-core/src/settings.rs`, `crates/wubble-ui/ui/components/settings.slint` | 4ec48ea, 953ec3e | ported where wubble owns the setting (merged 8d6719e); Chrome's own are links |
| Calmer motion following the OS | `crates/wubble/src/os_motion.rs` | 4a3623c | ported (merged 8d6719e) |
| Site to Space routing | `crates/wubble-core/src/routing.rs` | 40f5d98 | ported (merged eb02fc0) |
| Updater | `crates/wubble-core/src/update.rs`, `crates/wubble/src/updater.rs` | 5757cfd, 4ccd853 | the check only (merged 32a901e); installing is Phase 4 |
| Agent hosting, the Allow sheet | `crates/wubble-core/src/agent/hosting.rs`, `crates/wubble-ui/ui/components/agent-sheet.slint` | 7ce94d9, e82ac27 | ported on Chrome's DevTools server (landed da9e037) |
| Agent apps' files | `crates/wubble-core/src/agent/harness.rs`, `crates/wubble-core/src/agent/jsonc.rs` | 7587e9d | ported (merged 7d83c11) |
| Agent activity log | `crates/wubble-core/src/agent/log.rs` | dfda6ac | ported (merged 7d83c11) |
| List pages: history, bookmarks, passwords, tasks, archive | `crates/wubble-core/src/pages.rs`, `crates/wubble-ui/ui/components/pages.slint` | 4ec48ea, c5cb5d4 | ported (landed b2c8596) |
| Extensions popover, settings and install sheet | `crates/wubble-ui/ui/components/extensions-popover.slint`, `extensions-section.slint`, `extension-sheet.slint` (same folder) | 7e5c3bc | ported (landed c5a0d30; install sheet merged 43a6834) |
| Address bar border beam | `crates/wubble-core/src/beam.rs`, `crates/wubble-ui/ui/components/border-beam.slint` | 433ac0f | ported in the shell's WebGL scene (landed 807252c; decisions "Beam and seam curves") |
| Native look: colours, radii, shadows, motion curves | `crates/wubble-core/src/motion.rs`, `crates/wubble-ui/ui/kit/gen/` | 2330c72 | ported as `//wubble/skin.h`, `motion.h` and the `native-*` patches (landed e62a4c9) |
| Thinking orb and mascots | `crates/wubble-core/src/orb/mod.rs`, `crates/wubble-ui/ui/kit/agent/thinking-orb.slint` | 15bf5e0 | open ([research](research/agent-widgets.md)) |
| Print sheet | `crates/wubble-core/src/print.rs`, `crates/wubble-ui/ui/components/print-sheet.slint` | a8c9e55 | open: Chrome's print preview stays, and hangs over the sidebar |
| Remembered state across restarts | `crates/wubble/src/persist.rs`, `crates/wubble/src/run_state.rs` | 8ecfb17, 1183e50 | in flight (lane persist: an audit of what is remembered) |

## Not ported

- **Chrome's own replaces it** (the roadmap's 0.6.6 parity section): HTTPS-only, secure DNS, spell check, IME,
  accessibility, pinch and kinetic scroll, the history swipe (Chromium's overscroll; decisions "History swipe"), the
  file chooser, media keys, caret browsing, the process singleton, print preview, the content blocker (uBlock Origin,
  bundled by Helium), the vault (Chrome's password store; decisions "Passwords").
- **CEF/Slint workarounds with no user-facing gap:** `pump`, `skia_cache`, `page_layer`, `gpu`, `stretch`, `scroller`,
  `clipboard`, `memreport`, `pressure`, `scope`, `os_online`, `screen_reader`, `blocker_gate`, `snapshot`.
