# Chrome's and Helium's UI left in a wubble window: the port inventory

Written 2026-12-10 (lane uinventory, docs only, nothing ported). Every user-visible UI a hosted wubble window can still
show that is Chrome's or Helium's, how a user gets there, and what porting it to wubble's design takes. The owner
(2026-12-10): "we need to port everything in our design style … including page not found errors and not secure pages …
leave that to later, let's make things run as is right now." So this is the list for later; nothing here is in flight.
Tags as in the roadmap: `[u]` unknown without a run.

## Why there are two settings pages

`chrome://wubble-settings` is wubble's own Settings (`shell/src/pages/settings.tsx`). It holds only what wubble's store
owns: Spaces, sidebar, liquid, peek, sleeping and archive, boosts, reader, link hints, video controls and saving,
agents, updates, import, shortcuts. What Chrome owns stays Chrome's: decision "Settings links to Chrome's settings"
(2026-12-09) made those rows plain links to Chrome's page, which opens in the same tab. Chrome's page is Helium's
`chrome://settings`, with wubble's skin only (`native-colors.patch` through `chrome://theme/colors.css`,
`webui-skin.patch`, `webui-skin-controls.patch`); its DOM, sections and copy are Helium's, including Helium's layout
options for a window wubble does not draw (the owner's screenshot: Classic, Dynamic, Compact, Vertical, centred address
bar, frameless mode).

Where wubble's pages send the user to Chrome's:

| From | Row | Goes to |
|---|---|---|
| Settings > General | When Wubble opens | `chrome://settings/onStartup` |
| Settings > General | Search engine | `chrome://settings/search` |
| Settings > General | Default browser | `chrome://settings/defaultBrowser` |
| Settings > General | Scroll by middle-click and drag | `chrome://flags/#middle-click-autoscroll` |
| Settings > General | Containers (Open) | `chrome://flags/#helium-containers` |
| Settings > General | Everything else | `chrome://settings` |
| Settings > Appearance | Minimum font size | `chrome://settings/fonts` |
| Settings > Extensions | All extension settings | `chrome://extensions` |
| Settings > Privacy | Privacy and security | `chrome://settings/privacy` |
| Settings > Privacy | Site permissions | `chrome://settings/content` |
| Settings > Privacy | Page zoom | `chrome://settings/content/zoomLevels` |
| Settings > Privacy | Clear browsing data | `chrome://settings/clearBrowserData` |
| Settings > Privacy | Block ads and trackers | uBlock Origin's dashboard (`chrome-extension://…/dashboard.html`) |
| Settings > Downloads | Where files go | `chrome://settings/downloads` |
| Settings > About | Credits | `chrome://credits` |
| The site menu, page info | Site settings | `chrome://settings/content/siteDetails?site=…` (`chrome::ShowSiteSettings`) |
| The command bar | Clear browsing data | Chrome's clear-data dialog over `chrome://settings` (`IDC_CLEAR_BROWSING_DATA`) |
| Passwords page | Checkup and more | `chrome://password-manager/checkup` |
| Bookmarks page | Chrome's bookmark manager | `chrome://bookmarks/` |
| Downloads page (dangerous or insecure item) | Chrome's downloads | `chrome://downloads/` |

Settings' own Passwords and Your downloads rows already open wubble's pages. Typing `chrome://settings` opens Chrome's;
Ctrl+, opens wubble's.

**Proposed end state: one Settings.**
1. `chrome://wubble-settings` is the only Settings, and the bare `chrome://settings` forwards to it (one more row in
   `webui.cc` kHosts' `takes`, as History's does).
2. The rows people use are ported inline, in the design's own rows (the design repo's `pages/settings.tsx` already has
   them: startup, search engine and suggestions, default browser, page zoom, HTTPS, Do Not Track, site permissions by
   type as Ask/Allow/Block, clear browsing data, downloads folder, ask where, open safe files). They read and write
   Chrome's own prefs and services through the settings page's handler with a named allowlist, as Chrome's
   `settingsPrivate` does. Chrome stays the one owner of each value; wubble's page is only its view.
3. Chrome's settings are not embedded in an iframe: `chrome://settings` refuses framing, and a frame would keep
   Chrome's look. The rare, deep pages (a site's details, cookie exceptions, secure DNS provider, languages and spell
   check, accessibility, system and proxy, certificates, reset, Helium services and fingerprinting) stay Chrome's
   sub-pages, skinned, reached from "More" rows. In hosted profiles their navigation hides every section wubble has
   ported and every Helium row that does nothing or fights wubble's window. Chrome's settings already have a
   switch for this (`page_visibility.ts`, which guest mode uses), so a loadTimeData flag for hosted profiles hides
   them.
4. Step 3's hiding is the cheap first step (one lane, an incremental build) and can land before any porting.

## How to read the tables

- **State:** `own` (wubble draws it, on Chrome's logic where Chrome owns the data); `restyled` (Chrome's or Helium's
  page or view with wubble's skin: colours, font, radii, the error-panel CSS); `stock Chrome` / `stock Helium` (no wubble
  skin beyond the global colour mixer); `hidden` (Chrome's view lies under the host or has no entry point in a hosted
  window); `system` (the OS draws it); `third-party` (an extension's own page).
- **Porting takes:** one of: a wubble page or section in the shell kit; a restyle (a CSS patch, or a colour id in
  `native-colors.patch`); a route to an existing wubble surface (the sheet, the toast, a popover, the site menu, the
  prompt); hide in hosted profiles; leave as is.
- **Source:** the design repo (`.local/the-wallpaper-project/src/wubble/…`, the `pixl-playroom` branch), 0.6.6
  (`git show v0.6.6:<path>`), or "derive" where neither has it (decisions: where the design is silent, follow 0.6.6;
  where both are, derive from the nearest design surface).
- **Size** is in waves at the measured pace (`todo/macos-roadmap.md` "Pace"): one wave is one lane's 15–25 min of
  code, 5–6 lanes per wave. Each round then costs a 10–15 min merge, a build and a ~25 min real-input check. Every row
  here builds incrementally (10–30 min: WebUI resources, `//wubble`, views code), with no Blink or mojom change, unless
  it says `deep` (1.5–2 h). "½" means it shares a lane with another row.
- **Rows F1–F9** (the finishing touches) are the small surfaces Chrome draws itself: a bubble, a tooltip, a scrollbar, a
  colour. Each is a patch or a few lines of CSS, not a page.
- **P:** P1 seen daily, P2 sometimes, P3 rare.

## Pages (chrome:// and other WebUI pages)

| # | UI | Reached by | State | Porting takes | Source | Size | P |
|---|---|---|---|---|---|---|---|
| P1 | `chrome://settings`, every section | the links above, typed, Chrome's own "Manage…" links in bubbles | restyled (stock Helium) | One Settings (above); section by section in the next table | design `pages/settings.tsx`; 0.6.6 `crates/wubble-core/src/settings.rs` | the next table, ~10 | P1 |
| P2 | Clear browsing data dialog | command bar, Settings > Privacy, Ctrl+Shift+Del | restyled (stock Helium: `settings/clear-browsing-data-popup.patch`) | Settings > Privacy's "Clear browsing data" group (checks, Clear now) on Chrome's `BrowsingDataRemover`; the command opens that group | design `pages/settings.tsx` rows `clear-*` | 1 | P2 |
| P3 | `chrome://extensions` (details, site access, shortcuts, errors, developer mode) | Settings > Extensions "All extension settings" | restyled (stock Chrome) | Settings > Extensions gains a detail view per extension (site access, options, errors) and developer mode; shortcuts join wubble's key list | 0.6.6 `crates/wubble-ui/ui/components/extensions-section.slint` | 2 | P2 |
| P4 | `chrome://password-manager` sub-pages (checkup, settings, export, import) | Passwords page "Checkup and more", typed sub-paths | restyled (stock Chrome) | Passwords page: weak and reused checkup (local), export and import, and 0.6.6's two rows (offer to save, offer saved logins); then forward every sub-path | 0.6.6 `crates/wubble-core/src/settings.rs` (Privacy rows), `crates/wubble-ui/ui/components/pages.slint` | 2 | P2 |
| P5 | `chrome://downloads` | Downloads page's "Chrome's downloads" (dangerous or insecure item), links from pages, private windows | restyled (stock Chrome) | Keep or Discard a dangerous or insecure file in wubble's page and popover (Chrome's `DownloadItem` validate calls); then drop the button | 0.6.6 `crates/wubble-ui/ui/components/download-row.slint` | 1 | P2 |
| P6 | `chrome://bookmarks` | Bookmarks page's "Chrome's bookmark manager", links from pages | restyled (stock Chrome) | Sort, export to HTML and folder editing on wubble's page; drop the button | 0.6.6 `crates/wubble-ui/ui/components/pages.slint` | 1 | P3 |
| P7 | `chrome://history` sub-paths (synced tabs) | typed, links from pages | restyled (stock Chrome) | Forward every `history/*` path, not only the bare one (TakeOver) | none | ½ | P3 |
| P8 | Helium's new tab page | typed `chrome://new-tab-page`; guest windows | stock Helium (`ui/clean-new-tab-page.patch`) | Forward `new-tab-page` to the start page; guest: row P13 | design `pages/start.tsx` | ½ | P3 |
| P9 | Print preview (`chrome://print`) | Ctrl+P, command bar, page menu | restyled (colours only); window-centred, hangs over the sidebar (open bug) | Place it over the page's box as the tab-modal dialogs are (`g_wubble_page_box`), and CSS on print preview's sidebar to 0.6.6's print sheet. A native sheet on `PrintViewManager` is the larger option (4+) | 0.6.6 `crates/wubble-ui/ui/components/print-sheet.slint`, `crates/wubble-core/src/print.rs` | 2 | P2 |
| P10 | PDF viewer | opening a PDF | stock Helium (`ui/pdf-viewer.patch`); how dark it is `[u]` | CSS on the viewer's toolbar, side nav and page selector: the design's tokens and lucide icons | derive (design `browser/chrome.tsx` toolbar) | 1 | P2 |
| P11 | Setup (`wubble://setup`, Helium's onboarding) | the first launch of every profile | restyled (`onboarding-skin.patch`); copy Helium's | A wubble page in the shell kit on Helium's onboarding handler and prefs: services consent, search engine, import (Settings' Import steps), default browser | derive (the start page, Settings' Import) | 3 | P2 (first impression) |
| P12 | Profile picker, profile customization, Settings > Profiles | launch with two or more profiles, Chrome's Settings | stock Helium (`ui/profile-picker-cleanup.patch`, `ui/profile-customization-cleanup.patch`) | Hide "add profile" in hosted profiles until wubble has a profile story; later a picker in the start page's style | derive | 2 | P3 |
| P13 | Guest windows (every page and view) | profile picker's Guest | stock Chrome and Helium (decision "Private windows": guest stays stock) | Host guest windows as private ones are hosted | decisions "Private windows" | 1 | P3 |
| P14 | About (`chrome://settings/help`, `chrome://help`) | Chrome's Settings nav "About Wubble", command bar Help (`IDC_HELP_PAGE_VIA_MENU`) | restyled (stock Helium: `settings/about-page-tweaks.patch`, `settings/reenable-update-status.patch`; its update status `[u]` against wubble's Updates) | Forward both to `chrome://wubble-settings/#about` | wubble's Settings > About | ½ | P3 |
| P15 | `chrome://flags` | Settings > General's autoscroll and Containers rows, typed | restyled (stock Helium: `ui/improve-flags-webui.patch`) | The two rows become real switches in Settings (about_flags, with the restart toast); the flags page stays a developer page | wubble's Settings | 1 | P2 |
| P16 | Certificate viewer and manager (`chrome://view-cert`, `chrome://certificate-manager`) | page info > Certificate; Chrome's Settings > Security | restyled (colours) | Leave as is (expert UI) | — | — | P3 |
| P17 | Developer and internals pages (version, gpu, net-internals, inspect, crashes, sandbox, `chrome://about`) | typed; Settings > About links Credits | restyled in part; crashes and inspect stay light (open bug) | Leave; force dark where `colors.css` misses (`color-scheme` CSS) | — | ½ | P3 |
| P18 | `chrome://management`, `chrome://policy` | typed; a "managed" notice if Helium's fixed policies show one `[u]` | stock Chrome | Leave; check once whether a hosted profile says "managed" anywhere | — | — | P3 |
| P19 | Web app pages (`chrome://apps`, `chrome://app-settings`) and installed app windows | command bar "Install app", "Create shortcut…" | stock Chrome | Leave until wubble has a web-app story | — | — | P3 |
| P20 | uBlock Origin's pages (dashboard, popup, strict-block page) | Settings > Privacy "Block ads and trackers", the extensions popover, a blocked page | third-party | Leave (an extension's UI); 0.6.6's native filter-list rows exist if the owner wants them | 0.6.6 `crates/wubble-core/src/settings.rs` (Privacy: filter lists) | — | P2 |

## Chrome's Settings, section by section (row P1)

| Section (Helium's nav) | Its rows | In a hosted window | End state | Source | Size | P |
|---|---|---|---|---|---|---|
| Appearance > Layout | Classic, Dynamic, Compact, Vertical; centred address bar; minimal URL; loading progress in the address bar; frameless mode (pin sidebar, pin toolbar); vertical tabs expand on hover and collapse key; tab strip right-aligned; tab scrolling | do nothing (wubble's window has no Chrome tab strip, toolbar or location bar) or fight it (frameless mode and window decorations act on the frame wubble draws `[u]`) | **hide in hosted profiles** | — | ½ (with the other hides) | P1 |
| Appearance > Appearance | Theme, Use GTK, Use QT, classic, reset theme | the colour mixer forces dark over themes; a GTK, QT or extension theme may still tint what the mixer leaves `[u]` | **hide in hosted profiles** | — | (same ½) | P1 |
| Appearance > Appearance | Customize your toolbar; rounded frame around web contents; home button; bookmarks bar; tab groups in bookmarks bar; side panel position; glass and native frame materials; window decorations | do nothing; Customize opens Chrome's side panel, hidden under the host `[u]` | **hide in hosted profiles** | — | (same ½) | P1 |
| Appearance > Appearance | Show zoom indicator | the zoom toast depends on it (`notice-toasts.patch`, `hosted-anchors.patch`) | **hide, pinned on** | — | (same ½) | P1 |
| Appearance > Appearance | Home page | wubble's Home command runs `IDC_HOME`, which reads it | port: 0.6.6's "Home page (empty: the start page)" row | 0.6.6 `crates/wubble-core/src/settings.rs` | ½ | P2 |
| Appearance > Appearance | Page zoom, fonts | work | port page zoom inline; fonts stay a linked sub-page | design `pages/settings.tsx` row `zoom` | ½ | P2 |
| Appearance > Behavior | hover cards (images, memory); keep pins; Ctrl+Tab in recent order; open new tabs next to the active one; auto-pin tab groups; split view drag and drop; copy-URL shortcut | wubble's own hover cards, pins, tab order and split; Ctrl+Tab and Ctrl+Shift+C are wubble's keys; whether Helium's pins still act on Chrome's strip under the host `[u]` | **hide in hosted profiles** | — | (same ½) | P1 |
| Appearance > Behavior | Shift+right-click shows the page's own menu | likely works through wubble's menu hook `[u]` | keep | — | — | P3 |
| Profiles | name, avatar, Helium's avatars, Import bookmarks and settings | Import is Helium's dialog; wubble's Settings > Import is the one | hide Import (forward to wubble's); profiles as P12 | — | (same ½) | P3 |
| Privacy and security | third-party cookies, site settings, security (HTTPS, secure DNS, certificates), Helium services, fingerprinting noise, clear data on exit, web push, Do Not Track and GPC, clear browsing data | work | port the design's rows inline: HTTPS (0.6.6's off/upgrade/only), Do Not Track, the four permission defaults, clear browsing data (P2). Keep site details, cookie exceptions, secure DNS provider, Helium services and noise as linked sub-pages | design `pages/settings.tsx` (`https`, `dnt`, `perm-*`, `clear-*`); 0.6.6 `crates/wubble-core/src/https.rs` | 2 | P1 |
| Performance | memory saver, energy saver, Helium's tab freezing | fights wubble's own freeze and unload (Settings > Tabs); whether both act today `[u]` | hide in hosted profiles, and keep Chrome's memory saver off there (a decision row) | decisions "Browse settings" | ½ | P2 |
| Search engine | default engine, manage engines and site search, suggestions (Helium moved them here), Helium's bangs | work | port engine and suggestions inline; managing engines stays a linked sub-page (later 0.6.6's "Your own search engines" in the list editor) | design rows `engine`, `suggest`; 0.6.6 `settings.rs` | 1 | P1 |
| Default browser | make default | works | port inline: one button (`shell_integration`) | design row `default` | ½ | P1 |
| On startup | continue, new tab, specific pages | works | port inline: the design's segments; "specific pages" in the list editor | design row `startup`; 0.6.6 `settings.rs` ("When wubble opens", "Pages to open") | 1 | P1 |
| Languages | languages, spell check, translate | works | keep, linked | — | — | P3 |
| Downloads | location, ask where | works | port inline (the media folder picker's Choose is reused) | design rows `dlPath`, `askWhere`, `openSafe` | ½ | P1 |
| Accessibility | focus highlight, caret browsing, captions (Helium turns them off), UI density | works; UI density changes Chrome's views only `[u]` | keep, linked; hide UI density | — | — | P3 |
| System | background apps, hardware acceleration, proxy, Helium's keyboard shortcuts | works; Helium's shortcuts edit Chrome's accelerator table, which wubble's keys run through | keep, linked; Helium's shortcut editor becomes wubble's key editor (the roadmap's "editing them is open") | 0.6.6 `crates/wubble-core/src/keys.rs` | 2 | P2 |
| Reset settings | reset | works | keep, linked | — | — | P3 |
| Extensions, About (nav links) | open `chrome://extensions`, `chrome://settings/help` | Chrome's pages | point them at wubble's sections | — | (same ½) | P1 |
| Autofill (addresses, payment methods) | removed by Helium (`settings/remove-autofill.patch`) | wubble's dropdown fills saved addresses and cards, but nothing lists or edits them `[u]` | a list page beside Passwords, on Chrome's personal data | 0.6.6 `pages.slint` (the list pages) | 1 | P3 |

## Errors and interstitials

| # | UI | Reached by | State | Porting takes | Source | Size | P |
|---|---|---|---|---|---|---|---|
| E1 | Net error pages ("This site can't be reached", every `ERR_*`, offline with the dino game, blocked by policy, Helium's extension-download error) | a failed load | restyled (`error-pages.patch`, `error-pages-motion.patch`: 0.6.6's error panel); some still show light (open bug) | Find the light cases and finish the CSS; lucide icons where Chrome's remain; leave the dino game | 0.6.6 `crates/wubble-ui/ui/components/error-panel.slint` | ½ | P1 |
| E2 | Certificate errors ("Your connection is not private") | a bad certificate | restyled (same CSS; Details unfolded) | Done; covered by E1's check | 0.6.6 `error-panel.slint` | — | P2 |
| E3 | HTTPS-Upgrades fallback, HTTPS-only "Connection is not secure" | `http://` with HTTPS-only on | restyled, as it shares the stylesheet `[u]` | Check it; 0.6.6's wording | 0.6.6 `crates/wubble-core/src/https.rs` | — | P2 |
| E4 | Lookalike URL ("Did you mean…"), insecure form submission, mixed content | rare pages | restyled, as they share the stylesheet `[u]` | Check | — | — | P3 |
| E5 | Captive portal | a hotel network | restyled, as it shares the stylesheet; whether this build detects portals `[u]` | Check | — | — | P3 |
| E6 | Safe Browsing ("Dangerous site") | — | not built (Helium's `safe_browsing_mode=0`) | none | — | — | — |
| E7 | uBlock Origin's strict-block page | a blocked domain | third-party | Leave (P20) | — | — | P2 |
| E8 | "Aw, Snap!" (sad tab) | a renderer crash | restyled (`sad-tab.patch`), in the host's page view | Done | 0.6.6 `error-panel.slint` | — | P2 |
| E9 | "Page unresponsive" (Wait / Exit page) | a hung renderer | stock Chrome (`HungRendererDialogView`, tab-modal, the colour mixer only), centred on the page's box | Route to the sheet, as alert and beforeunload are (a hook in its view, `sheet_hooks.h`) | 0.6.6 `crates/wubble-ui/ui/components/dialog-sheet.slint` | 1 | P2 |
| E10 | "Not secure" in the address field | every `http:` page, a certificate error passed, mixed content | own, but by scheme only: the site button's lock on `https:`, an amber open lock on `http:`, the bubble otherwise (`shell/src/browser/site.ts` SECURITY); Chrome's security level (Not secure, Dangerous) shows only in page info | The tab row carries Chrome's `SecurityStateTabHelper` level; the field says "Not secure" (coral on a passed certificate error) | 0.6.6 `crates/wubble-ui/ui/kit/chrome/address-pill.slint` (lock and bubble), the words derived | 1 | P1 |
| E11 | `file://` folder listing | opening a folder | stock Chrome (`net/base/dir_header.html`) | CSS patch: the list pages' rows | 0.6.6 `pages.slint` | ½ | P3 |
| E12 | `view-source:` | command bar, Ctrl+U, page menu | stock Chrome (Blink's view-source CSS) | Leave, or the design's code tokens in that CSS | — | ½ | P3 |

## Dialogs, bubbles, prompts and panels

| # | UI | Reached by | State | Porting takes | Source | Size | P |
|---|---|---|---|---|---|---|---|
| D1 | Permission prompts outside wubble's prompt: the `<permission>` element's, and any in a little window | a page asks | stock Chrome (skinned, at the site icon); every other prompt in a hosted tab is own (TOP), but Helium's Widevine prompt (D26) | Route little windows' too (whether a little window can show TOP's prompt `[u]`) | 0.6.6 `crates/wubble-ui/ui/components/permission-prompt.slint` | 1 | P3 |
| D2 | Device choosers (USB, HID, Serial, Bluetooth) | a page asks | stock Chrome (`ChooserBubbleUiViews`, at the site anchor `[u]`) | wubble's prompt with a list of devices (the menu's rows) | derive (the prompt) | 1 | P3 |
| D3 | Screen sharing: the picker, the "sharing this tab" bar, the indicator | `getDisplayMedia` | picker stock Chrome (tab-modal, skinned); then the portal's own dialog on Wayland (system); the tab-sharing bar is not a confirm infobar, so it stays in Chrome's container under the host `[u]` | The picker in the sheet (tabs and windows as rows); the sharing bar as a toast with Stop | derive (the sheet, the toast) | 2 | P2 |
| D4 | Page info (connection, certificate, cookies, permissions, Helium's fingerprinting row) | the site menu's first row (the address field's site button), command bar "Site information" | stock Chrome (skinned, at the site icon) | Fold it into wubble's site menu through Chrome's `PageInfoUI` interface (Chrome's model, wubble's view) | derive (the site menu) | 2 | P2 |
| D5 | Cookie controls bubble | its location-bar icon is hidden; whether a badge or the site menu reaches it `[u]` | stock Chrome (at the page's top right) | Fold into the site menu with D4 | derive | ½ | P3 |
| D6 | Translate | command bar, page menu "Translate to…" | stock Helium (Helium's translate provider, `ui/translate-ui.patch`; at the page's top right) | A popover on `TranslateUIDelegate` (languages, Show original, Always) | derive (the popovers) | 2 | P2 |
| D7 | QR code | command bar, page menu "Create QR code" | stock Chrome (at the page's top right) | A popover with Chrome's QR image | derive | ½ | P3 |
| D8 | Cast | command bar "Cast…", page menu | stock Chrome; anchored to a pinned action that `page-anchor.patch` does not cover (decisions "Chrome's anchors in the host") so it may land on a hidden view `[u]`; this build has no mDNS, so it finds nothing | Hide in hosted profiles (drop the command row and the menu item) | — | ½ | P3 |
| D9 | Send tab to self, sharing hub, Chrome's screenshot editor (Helium's `core/enable-screenshots.patch`) | entry points in the hidden toolbar | hidden `[u]` | Check nothing reaches them; wubble's screenshot tool is the one | — | — | P3 |
| D10 | Passwords: manage bubble, auto sign-in notice | the key chip `[u]`, a sign-in | stock Chrome (at the page's top right); save and update are own | The key chip opens a popover of the site's logins (the Passwords page's data) | 0.6.6 `crates/wubble-ui/ui/components/autofill-menu.slint` | 1 | P2 |
| D11 | Passkeys and security keys (WebAuthn dialogs) | a site's passkey sign-in | stock Chrome (tab-modal, skinned, on the page's box) | The sheet, step by step `[u]` | derive (the sheet) | 3 | P3 |
| D12 | Autofill save address, card, IBAN | a form | whether Helium offers them `[u]`; stock Chrome | An offer in the key chip's place, as the password offer | 0.6.6 `autofill-menu.slint` | 1 | P3 |
| D13 | Extension popup's frame | the extensions popover, a pinned action | stock Chrome bubble at the shell's anchor; a white frame (open bug: a colour id missing from the mixer) | The colour id and the design's popover radius | `native-colors.patch` | ½ | P1 |
| D14 | Extension uninstall confirmation | Settings > Extensions Remove, `management.uninstallSelf` | stock Chrome (window-modal, skinned) | The sheet, as install is (`install_hooks.h`) | 0.6.6 `crates/wubble-ui/ui/components/extension-sheet.slint` | ½ | P2 |
| D15 | Extension installed ("… has been added") | after an install | stock Helium (`ui/clean-up-installed-extension-bubble.patch`), anchored to the hidden extensions button `[u]` | A toast that offers to pin it | derive (the toast) | ½ | P2 |
| D16 | Extension site-access requests, Chrome's extensions menu | the hidden toolbar; `host_view.cc` still has a second `extensions.menu` op that opens Chrome's menu, unreachable behind the first (dead) | hidden | Site access rows in the popover or Settings > Extensions (P3) | 0.6.6 `extensions-popover.slint` | 1 | P3 |
| D17 | Chrome's side panels (reading list, bookmarks, history, reading mode, customize Chrome) | page menu "Open in reading mode" `[u]`, Chrome's Settings "Customize your toolbar" | hidden (Chrome's side panel lies under the host; only extensions' panels are panes) | Hide the entry points in hosted profiles; wubble's reader replaces reading mode | — | ½ | P2 |
| D18 | Chrome's toasts ("Link copied", "Image copied", …; Helium's `ui/toast.patch`) | page menu copy actions | stock Helium, placed by the hidden contents view `[u]` | Route `ToastController` to the store's toast | 0.6.6 `crates/wubble-ui/ui/components/toast.slint` | ½ | P2 |
| D19 | Infobars that are not confirm infobars (tab sharing, automated test software, Helium's compact debugger warning) | rare | stay in Chrome's container under the host `[u]`; confirm infobars and the crash bubble are own (toast offers) | Mirror them into the toast as notices | 0.6.6 `toast.slint` | 1 | P3 |
| D20 | Web app install, Create shortcut | command bar | stock Chrome (tab-modal, skinned) | The sheet | 0.6.6 `dialog-sheet.slint` | ½ | P3 |
| D21 | Bookmark editor (the folder tree dialog) | Chrome's bookmark bar and menus, all hidden `[u]` | hidden | none (wubble's bookmark sheet is the one) | — | — | P3 |
| D22 | Picture-in-picture window controls, document PiP's frame | a video's PiP | stock Chrome (decisions "PiP window controls": kept; no style hook) | A patch to `VideoOverlayWindowViews`' painting, if the owner reverses the decision | 0.6.6 `crates/wubble-ui/ui/components/pip-controls.slint` | 2 | P2 |
| D23 | Find bar in a little window | Ctrl+F in a popup window | restyled (Helium's find bar with the skin) | Leave, or TOP's find bar if little windows get TOP | 0.6.6 `find-bar.slint` | — | P3 |
| D24 | File dialogs (open, save as, upload, folder) and the system print dialog | downloads asking where, uploads, Save page, print preview's "system dialog" | system (GTK or the portal) | Leave as system UI: out of scope | — | — | — |
| D25 | Certificate viewer | page info | restyled (P16) | Leave | — | — | P3 |
| D26 | Helium's Widevine prompt (install consent with its privacy note and Google's terms, "Installing Widevine…" with the download's progress, a failure's Retry, "component updates are off" with Open Helium services, Relaunch on Linux; per site "Use Widevine…"; the "Block on other sites by default" box), then Chrome's reload infobar | a site asks for Widevine (`RequestWidevineAccess`) | stock Helium (`helium_widevine_permission_bubble_view.cc`, skinned, at the site icon): `prompts.cc` kChromesPrompt keeps it out of wubble's prompt, whose Allow would skip `WidevineRequest::OnAccepted` (no consent, nothing installs) | wubble's prompt with the request's stages: the store's PermissionAsked gains the explanation, the stage and its progress, the box and the two button labels (`GetAllowAlwaysText`, `GetBlockText`); Allow runs `OnAccepted` and keeps the prompt while it asks to (`helium::WidevineRequest`, `//chrome/browser/media:helium_widevine`); the reload infobar is a confirm infobar, so it is the toast already `[u]` | 0.6.6 `permission-prompt.slint` (the prompt), derive (the progress: the downloads popover's bar) | 1 | P2 |

Already wubble's own (no row above): the prompt for every other permission, the address field's badges and site
menu (Chrome's content-setting bubbles' actions), the sheet (alert, confirm, prompt, beforeunload, HTTP sign-in, links to
other apps, many downloads, extension install, the agent's Allow, the bookmark sheet), the toast (zoom, fullscreen,
quit, crash restore, confirm infobars, the default-browser offer), the downloads popover (with a file's security
page), the extensions popover and side-panel panes, the autofill dropdown and the password offer, `<select>` lists,
the find bar, DevTools' pane, the status bubble of a hovered link (not its loading text: F1), hover cards, the tooltips of the shell's own buttons (not a page's `title`: F2), the PiP card, the video strip, reader, boosts,
screenshots, link hints, the autoscroll pointer, little windows. Restyled and done: date, time and colour pickers
(`picker-skin.patch`); Chrome's menus, bubbles and dialogs take the colour mixer, font, shapes and motion
(`native-*.patch`). Hidden for good: Chrome's task manager (Shift+Esc is wubble's Tasks), the avatar and incognito
bubbles, the global media controls, the tab strip and toolbar.

## Menus

| # | UI | Reached by | State | Porting takes | Source | Size | P |
|---|---|---|---|---|---|---|---|
| M1 | Page context menu | right-click | own (wubble's menu on Chrome's model, `context-menu.patch`); Chrome's items that open hidden or stock UI remain: Open in reading mode `[u]`, Cast, Translate, Create QR code, Print | Drop or route those rows with D6, D7, D8, D17, P9 | 0.6.6 `crates/wubble-ui/ui/components/context-menu.slint` | ½ | P2 |
| M2 | Field menus, shell and wubble pages' menus, the reload and history menus, the tab and Space menus, the extension row's menu, the download row's menu | right-click, long-press | own | — | — | — | P1 |
| M3 | Chrome's app menu (⋮) | none: its button is hidden, Alt+F and Alt+E are link hints, F10 and Alt do nothing | hidden; its entries are command bar rows | none | — | — | — |
| M4 | Chrome's tab strip, tab, bookmark bar and Helium's window-frame menus | none (under the host) | hidden | none | — | — | — |
| M5 | DevTools' own context menus | right-click in DevTools | through wubble's menu or Chrome's `[u]` | Leave either way (DevTools is Chrome's) | — | — | P3 |
| M6 | Menus in an extension's popup | right-click in a popup | Chrome's or wubble's `[u]` (the hook hands back a window it does not draw) | Check; route with M1 if Chrome's | — | ½ | P3 |
| M7 | Text field menus inside Chrome's native dialogs | right-click in a Views field | restyled (the skin) | Leave | — | — | P3 |
| M8 | The tray icon's menu while background apps run | Settings > System > background apps | system (`StatusIcon`) `[u]` | Leave as system UI | — | — | P3 |

## Finishing touches

Added 2026-12-10 at the owner's ask ("the hovering link preview / link name … and similar other small 'finishing touch'
items"). Small surfaces Chrome or Helium still draws that a user sees without opening anything.

| # | UI | Reached by | State | Porting takes | Source | Size | P |
|---|---|---|---|---|---|---|---|
| F1 | Status bubble: the white bubble at the page's bottom-left. A hovered link is already wubble's (`status-bubble.patch`: `g_wubble_target_url`, store row `StatusBubble`, `notices.cc`, `notices.tsx` `.wb-status`, in the windows wubble draws); what stays Chrome's is the loading text ("Loading…", "Waiting for…", "Establishing secure connection…", Chrome's `StatusBubble::SetStatus`, never hooked), and the link in little windows and popups `[u]` (which of the two the owner saw) | opening a page, a slow load, a link hover in a popup | stock Chrome (white `StatusBubbleViews`, in the page's view) | Hide Chrome's bubble in hosted windows and route `SetStatus`'s text (the tab's `CoreTabHelper::GetStatusText`) to the same store row, so TOP's capsule shows "Loading…" in the link's place (the row gains a `text` beside the link's `host` and `rest`; one capsule, the link wins while hovered, as Chrome's does). 0.6.6 had the link only, so the loading text is derived. Little windows: hide too, or leave | 0.6.6 `crates/wubble-ui/ui/components/status-bubble.slint` (1–16; the kit body `kit/overlay/a/a-status-bubble.slint`, `kit/chrome/split-view.slint` 176–190 under the pane's own controls; `wubble_core::hovercard::STATUS_BUBBLE`: 80 ms in, 250 ms out) | ½ | P1 |
| F2 | Page `title` tooltips, and tooltips in Chrome's own views and chrome:// pages | resting on a page element with a `title`, a Views button | wubble's own for the shell and pages: the store's Tooltip shows the shell's hints (`tipOf`, no `title` in BOTTOM or TOP) and a page's `title` by the pointer, chrome:// pages' too (`page-tooltips.patch`, `PageTip`; lane `tips`, unbuilt); Chromium's shows over none of them. Views buttons keep Chromium's, restyled (inverse tooltip colour, `native-colors.patch`; the 160 ms scale-and-drop, `native-motion.patch`) | Check the page tooltips after the build (`scripts/fixtures/tooltips.html`) | 0.6.6 `crates/wubble-ui/ui/components/tooltip.slint` (the kit Tooltip), `hovercard.rs` TOOLTIP (280/520 ms); design `pages/touch.tsx` DOCK | 1 | P2 |
| F3 | Scrollbars: the page's, chrome:// pages', the host's own lists | scrolling any page | stock Chrome: the page's root scrollbar follows the page's scheme (`native-dark.patch`, `page-theme.patch`), but is the classic one, not thin and not over the page `[u]`; the shell's lists and pages have their own (`scroller.tsx`) | Turn on Chromium's overlay and Fluent scrollbars for hosted windows (a default feature, as 0.6.6's "Thin scrollbars over the page" switch did, `OverlayScrollbar`); `scrollbar-color` and a thin `::-webkit-scrollbar` in the WebUI skin for chrome:// pages | 0.6.6 `crates/wubble-core/src/settings.rs` 520 (`OVERLAY_SCROLLBARS`: a switch there, off by default) | ½ | P1 |
| F4 | Link, image and selected-text drag image | dragging a link, image or text out of a page | stock Chrome (the platform's drag image of Chromium's `DragImage`) `[u]` | Leave, or draw one in the window as 0.6.6 did (the pointer, Chromium's image or the title and URL) | 0.6.6 `crates/wubble-ui/ui/kit/chrome/drag-ghost.slint`, `crates/wubble-core/src/pagedrag.rs`, model `PageGhost` | 1 | P3 |
| F5 | Text selection, find-in-page match and caret colours inside a page | selecting text, Ctrl+F | stock Chrome (selection from the renderer preferences' accent, the match colours Blink's orange and yellow, the caret the text's); the shell's own fields set theirs `[u]` | Pass the accent as the selection colour in the renderer preferences (the mixer already has it); leave the match colours (a page's content, legible on any page); selection handles are touch only | none in 0.6.6 (CEF's defaults) | ½ | P3 |
| F6 | Focus rings on chrome:// pages, web pages and Chrome's views | Tab | restyled for Views (`kColorSysStateFocusRing` is the accent, `native-colors.patch`); a web page's default `:focus-visible` ring is Blink's, and whether chrome:// pages' follow the accent `[u]` | Check; set `focus_ring_color` in the renderer preferences, and the WebUI skin's `--cr-focus-outline-color` | 0.6.6 split-view focus ring (`overlay.rs` 135) only | ½ | P3 |
| F7 | Spellcheck suggestions and "Add to dictionary" in the page context menu | right-click a misspelled word | in wubble's menu if Chrome's model carries them (M1 draws the model) `[u]`; Helium's spellcheck service is off, so only local suggestions exist `[u]` | Check once (with M1); no 0.6.6 equivalent | none | ½ | P2 |
| F8 | The page's background before first paint, a white flash on a dark page | opening a tab, navigating, a new window | `[u]` (the host's own pages set theirs with `WebContentsSetBackgroundColor`, `host_view.cc` 1347; a navigated page's first frame before it paints is unchecked) | Check with a slow dark page; set the initial `WebContents` background to the Space's dark ground (`SetBackgroundColor` on `RenderWidgetHostView`) | none in 0.6.6 | ½ | P2 |
| F9 | The "Open in app" chip, install-app chip | a site with an installable web app | hidden (the location bar's chips are under the host) `[u]` | Leave until wubble has a web-app story (P19) | none | — | P3 |

Checked and already wubble's own, so no row: the full-screen "Press Esc" and the pointer-lock bubbles (a toast,
`notice-toasts.patch`, `notices.cc` `kExclusive`), the page-zoom bubble (a toast, "110%"), the download bubble (the
downloads popover and its sidebar pulse, `download-bubble.patch`), `<select>` lists (`select-popups.patch`), date, time
and colour pickers (`picker-skin.patch`), JavaScript alert, confirm and prompt, beforeunload and the HTTP sign-in (the
sheet), the window's resize zones (`frame-resize.patch`, `linux-borderless-frame.patch`: a 4 DIP band, 16 DIP corners,
the resize cursor), the sidebar's tabs (no loading throbber in 0.6.6's rows either: the address field's beam and the
reload button's Stop show loading). The IME candidate window is the system's (leave). Text selection handles exist on
touch screens only.

## Helium-specific

Most of Helium's UI is Chrome's toolbar, tab strip and location bar, which the host hides. What is left:

| # | UI | State | Where it is handled |
|---|---|---|---|
| H1 | Onboarding (`wubble://setup`) | restyled | P11 |
| H2 | Layout, Appearance and Behavior settings (the owner's screenshot) | restyled; does nothing or conflicts | Settings table: **hide in hosted profiles** |
| H3 | New tab page (`ui/clean-new-tab-page.patch`, tiles, bangs) | own in normal and private windows (the start page); stock in guest and typed | P8, P13 |
| H4 | Pins, split view, vertical tabs, zen mode, tab search in the toolbar | hidden under the host; whether Helium's persistent pins restore Chrome pinned tabs the store does not know `[u]` | Settings table (hide); check once |
| H5 | Keyboard shortcuts page | restyled; edits the table wubble's keys use | Settings table, System |
| H6 | Helium services, fingerprinting noise, web push, clear data on exit | restyled | Settings table, Privacy: keep as linked sub-pages, with a "Wubble services" row in wubble's Privacy |
| H7 | Flags page | restyled | P15 |
| H8 | Crash report offer at launch (`ui/crash-dialog.patch`) | own as a toast offer; offers hundreds of reports after headless runs (open bug) | the roadmap's open bugs |
| H9 | PDF viewer | stock Helium | P10 |
| H10 | Find bar, status bubble, toasts, infobars, exclusive access bubble | find bar, toasts and the exclusive access bubble are replaced in normal windows (the last as a toast); the status bubble is replaced for a hovered link only (`status-bubble.patch`), while Chrome's loading text and the little windows' bubble are stock and white (F1); the find bar shows in little windows | F1, D18, D19, D23 |
| H11 | About, update status | restyled | P14 |
| H12 | Profile picker, custom avatars | stock Helium | P12 |
| H13 | Arc and Zen importers | own (wubble's Settings > Import runs them) | — |
| H14 | Protected content settings (one switch for all profiles that deletes Widevine when off; Widevine's ask or off, allowed and blocked lists) and page info's Widevine row (`settings/drm-settings.patch`, `ui/drm-page-info.patch`) | restyled (Chrome's Site settings sub-page), stock Chrome (page info) | Settings table, Privacy (a linked sub-page); D4 |

## Counts

75 rows above (20 pages, 12 errors and interstitials, 26 dialogs and bubbles, 8 menus, 9 finishing touches; the
Settings table counts as one row, P1):

| State | Rows | Which |
|---|---|---|
| own | 4 | E10 (by scheme only: it needs Chrome's security level), M1 (with Chrome's leftover rows), M2, F2 (pages and the shell; unbuilt; Views buttons restyled) |
| restyled | 23 | P1–P7, P9, P11, P14–P17, E1–E5, E8, D23, D25, M7, F6 |
| stock Chrome | 24 | P13, P18, P19, E9, E11, E12, D1–D5, D7, D8, D10–D14, D20, D22, F1, F3, F4, F5 |
| stock Helium | 7 | P8, P10, P12, D6, D15, D18, D26 |
| hidden | 8 | D9, D16, D17, D19 (in Chrome's container under the host), D21, M3, M4, F9 |
| system | 2 | D24, M8 |
| third-party | 2 | P20, E7 |
| not built | 1 | E6 |
| unknown | 4 | M5, M6, F7, F8 |

By what porting takes: 10 rows to leave as they are (P16, P18, P19, P20, E7, D24, M5, M7, M8, F9), 6 that need nothing
more (E2, E8, D21, M2, M3, M4), E6 not built, and 58 to port, hide, route or check.

In Chrome's Settings (P1), by section: 7 to hide whole or in part in hosted profiles (Layout; Appearance's theme,
toolbar and frame rows; Behavior; Profiles' Import; Performance; Accessibility's UI density; the nav's Extensions and
About links). 6 to port inline: Privacy's daily rows, Search engine, Default browser, On startup, Downloads, and
Appearance's zoom and home page. 1 to become wubble's own editor: System's keyboard shortcuts. 5 to keep as linked
sub-pages: Languages, Accessibility, System, Reset, and Privacy's deep pages. 1 with no page at all: Autofill.

## Suggested order

Sizes add up as lane-waves. Lanes run 5–6 at a time, so a round of lanes of at most 2 waves each takes about 2–2.5 h of
wall-clock time: code, a 10–15 min merge, one incremental build (10–30 min) and a ~25 min real-input check. Nothing
here needs a deep build.

**Round 1, P1 (8 lanes, about 11½ lane-waves, one round):**
1. `settingshide` (½): Chrome's Settings in hosted profiles. A loadTimeData flag and `page_visibility.ts` hide Layout,
   Appearance's theme, toolbar and frame rows, Behavior, Profiles' Import, Performance and UI density. The zoom
   indicator is pinned on, and the nav's Extensions and About open wubble's sections (P14). This alone answers the
   owner's screenshot.
2. `settingsgeneral` (2): inline in wubble's Settings: On startup, search engine and suggestions.
3. `settingsfiles` (2): inline: default browser, downloads folder and ask where, page zoom, home page.
4. `settingsprivacy` (2): inline: HTTPS mode, Do Not Track, the four permission defaults, a "More privacy settings" row
   to Chrome's sub-pages.
5. `cleardata` (1½): P2, Settings' Clear browsing data group; then the bare `chrome://settings` forwards to wubble's.
6. `securitychip` (1): E10, Chrome's security level in the address field.
7. `skinfix` (1½): E1's and P17's light pages, E11's folder listing, D13's white extension frame.
8. `finishing1` (1): the finishing touches seen daily: F1, the status bubble's loading text in TOP's capsule and Chrome's
   bubble hidden; F3, overlay and thin scrollbars on, `scrollbar-color` on chrome:// pages.

**Round 2, P2 (about 26 lane-waves, two rounds):**
- 2a: `print` (P9), `pdf` (P10, P15's flag rows), `siteinfo` (D4, D5), `sheet3` (E9, D14, D20), `notices2` (D18, D15,
  D19), `entrypoints` (M1, D17, D8, and the Performance decision row), `downloads2` (P5), `finishing2` (1½: F2 page tooltips, F7 spellcheck, F8 first-paint background; each starts as a
  check).
- 2b: `translate` (D6), `passwords2` (P4, D10), `extensions2` (P3), `keys` (the key editor, Settings table: System),
  `setup` (P11), `screenshare` (D3), `drmprompt` (D26). D22 only if the owner reverses "PiP window controls".

**Round 3, P3 (about 19 lane-waves, whenever):** `finishing3` (F4 drag image, F5 selection colour, F6 focus rings; F9
stays hidden); P6, P7, P8 forwards; P12 and P13 profiles and guest; D1, D2, D11, D12
(little windows' prompts, device choosers, passkeys, autofill offers); D7 QR; D16 site access; E12; M6; the autofill
list page.
