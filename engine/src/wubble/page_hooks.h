// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The page tools' hooks into Chromium (engine/patches/click-guard.patch, page-theme.patch), as //wubble/hooks.h's:
// function pointers defined in the Chrome file that calls them, set by //wubble/page_tools.cc while wubble hosts, unset
// (stock Chrome) under --wubble-stock. Apart from hooks.h so the component that includes it (blocked_content) needs no
// header beyond the standard library's.

#ifndef WUBBLE_PAGE_HOOKS_H_
#define WUBBLE_PAGE_HOOKS_H_

#include <optional>

class GURL;

namespace content {
class WebContents;
}  // namespace content

namespace blink::web_pref {
struct WebPreferences;
}  // namespace blink::web_pref

// A window `opener` opens at `to`, from its page at `from`, that Chrome's popup blocker lets through: true when //wubble
// holds it (wubble-core click_guard.rs `opened`: the click that led to it went to an invisible overlay, or to a link to
// another site), and Chrome blocks it as abusive (its blocked pop-ups). Defined in
// components/blocked_content/popup_blocker.cc.
extern bool (*g_wubble_hold_popup)(content::WebContents* opener, const GURL& from, const GURL& to);

// What a download gets (click_guard.rs Start), or Chrome's own rules.
enum class WubbleDownload { kStock, kGo, kAsk, kRefuse };
// A download `contents` starts at `url`, its site's automatic-downloads choice `allowed` (nullopt: none, Chrome asks),
// the tab having downloaded before (`before`). Defined in chrome/browser/download/download_request_limiter.cc.
extern WubbleDownload (*g_wubble_download)(content::WebContents* contents,
                                           const GURL& url,
                                           std::optional<bool> allowed,
                                           bool before);

// The theme of the page `contents` shows (wubble-core pagetheme.rs): true dark (`prefers-color-scheme: dark` and
// Blink's forced dark), false light (neither), nullopt as the site shows it. Defined in
// chrome/browser/chrome_content_browser_client.cc.
extern std::optional<bool> (*g_wubble_page_dark)(content::WebContents* contents);

// The scheme the page `contents` shows is told to prefer where its theme leaves it (wubble-core state.rs Scheme,
// Settings > Appearance): true dark, false light, nullopt the device's. Never Blink's forced dark: that is the page
// theme's (g_wubble_page_dark, which wins). Defined in chrome/browser/chrome_content_browser_client.cc
// (engine/patches/page-scheme.patch).
extern std::optional<bool> (*g_wubble_page_scheme)(content::WebContents* contents);

// The motion and contrast Settings asks pages to be shown with (wubble-core prefs.rs, engine/patches/page-media.patch):
// sets `prefs`' prefers_reduced_motion, preferred_contrast and in_forced_colors for the page `contents` shows, true when
// it changed one. Defined in chrome/browser/chrome_content_browser_client.cc.
extern bool (*g_wubble_page_media)(content::WebContents* contents, blink::web_pref::WebPreferences* prefs);

#endif  // WUBBLE_PAGE_HOOKS_H_
