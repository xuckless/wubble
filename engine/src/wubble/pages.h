// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// wubble's pages in tabs: chrome://wubble-start (the start page, which Chrome's new tab page is in hosted profiles) and
// chrome://wubble-settings (wubble's settings). Ordinary tabs of a hosted window, each on an origin of its own, with
// none of the shell's ops (WubbleHostView::Call): a page has a narrow handler (kPages in pages.cc) that answers
// `page.state` with the slice of the store it shows, pushes that slice again as a `state` event when it changes, and
// runs only the page's own few ops. The same request protocol as the shell's (//wubble/webui.h), so the pages share
// the shell's bridge (shell/src/bridge.ts).

#ifndef WUBBLE_PAGES_H_
#define WUBBLE_PAGES_H_

#include <memory>
#include <string_view>

namespace content {
class WebUIMessageHandler;
}

namespace wubble {

inline constexpr char kStartHost[] = "wubble-start";
inline constexpr char kStartUrl[] = "chrome://wubble-start/";
inline constexpr char kSettingsHost[] = "wubble-settings";
inline constexpr char kSettingsUrl[] = "chrome://wubble-settings/";

// The handler of the page served at chrome://`host`/, or null when it is not one of the pages.
std::unique_ptr<content::WebUIMessageHandler> PageHandlerFor(std::string_view host);

}  // namespace wubble

#endif  // WUBBLE_PAGES_H_
