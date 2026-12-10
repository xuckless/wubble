// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A site's permission requests and the location bar's icons in the windows wubble draws (wubble-core prompts.rs; TOP
// draws the prompt, browser/prompt.tsx; BOTTOM the badges, browser/chrome.tsx). Chrome keeps deciding: its
// PermissionRequestManager makes a prompt through its view factory, which in a window wubble draws makes this one
// (g_wubble_permission_prompt, engine/patches/hosted-permission-prompt.patch); the prompt tells the store what it asks
// (PermissionAsked, with Chrome's own line for each request) and that it went (PermissionGone, as Chrome drops it), and
// the store's answer is one of the delegate's calls (Effect::Permission). The location bar's content setting icons are
// Chrome's models (ContentSettingImageModel), read as Chrome refreshes them (g_wubble_location_bar_ui,
// engine/patches/location-bar-indicators.patch) and as a new page commits, for the store (Indicators); the site menu's
// acts on them run here (Effect::SiteAct).
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/prompt.rs and host/popups.rs: the prompt, its answers, the
// pop-up chip's menu), the owner's own; Chromium's calls as its own prompt bubble and content setting bubbles make them
// (chrome/browser/ui/views/permissions/permission_prompt_bubble_base_view.cc,
// chrome/browser/ui/content_settings/content_setting_bubble_model.cc, BSD-3-Clause).

#ifndef WUBBLE_PROMPTS_H_
#define WUBBLE_PROMPTS_H_

#include <string_view>

namespace content {
class WebContents;
}

namespace tabs {
class TabInterface;
}

namespace wubble {

// Installs the prompt and location bar hooks; from wubble::Start.
void StartPrompts();

// Reports `contents`' location bar icons to its store, when a window wubble draws has it: a new page has none of the
// old one's (Chrome refreshes its location bar then by another way than the hook).
void ReportIndicators(content::WebContents* contents);

// Effect::Permission: Chrome's `call` (prompts.rs PermissionCall, by name) on `tab`'s prompt `prompt`, while Chrome
// still has it.
void CallPermission(tabs::TabInterface* tab, int prompt, std::string_view call);

// Effect::SiteAct: the site menu's `act` (prompts.rs SiteAct, by name) on `tab`'s page.
void RunSiteAct(tabs::TabInterface* tab, std::string_view act);

}  // namespace wubble

#endif  // WUBBLE_PROMPTS_H_
