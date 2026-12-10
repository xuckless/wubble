// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// wubble's pages in tabs: chrome://wubble-start (the start page, which Chrome's new tab page is in hosted profiles),
// chrome://wubble-settings (wubble's settings) and the list pages (History, Bookmarks, Downloads, Passwords, Archive,
// Task manager, Agent activity), which stand in for Chrome's own where Chrome has one (webui.cc kHosts `takes`). Ordinary tabs of a hosted window, each on an origin of its own, with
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
// wubble 0.6.6's list pages, in its Settings nav's order (PAGE_LINKS), on Chrome's data (page.h, pages_<name>.cc).
inline constexpr char kHistoryHost[] = "wubble-history";
inline constexpr char kBookmarksHost[] = "wubble-bookmarks";
inline constexpr char kDownloadsHost[] = "wubble-downloads";
inline constexpr char kPasswordsHost[] = "wubble-passwords";
inline constexpr char kArchiveHost[] = "wubble-archive";
inline constexpr char kTasksHost[] = "wubble-tasks";
inline constexpr char kTasksUrl[] = "chrome://wubble-tasks/";
inline constexpr char kAgentsHost[] = "wubble-agent";

// The handler of the page served at chrome://`host`/, or null when it is not one of the pages.
std::unique_ptr<content::WebUIMessageHandler> PageHandlerFor(std::string_view host);

}  // namespace wubble

#endif  // WUBBLE_PAGES_H_
