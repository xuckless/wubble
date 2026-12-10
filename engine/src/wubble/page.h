// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The kit of wubble's pages in tabs (//wubble/pages.h): a page is a row (Page) of its host, the slice of state it
// shows, its ops and what it watches; PageHandler serves it. The start page and Settings are in pages.cc; each of
// the list pages (0.6.6's History, Archive, Bookmarks, Downloads, Passwords, Task manager, Agent activity) is a
// pages_<name>.cc of its own.

#ifndef WUBBLE_PAGE_H_
#define WUBBLE_PAGE_H_

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/callback_list.h"
#include "base/containers/span.h"
#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "content/public/browser/web_ui_message_handler.h"

class Profile;

namespace content {
class WebContents;
}

namespace wubble {

class PageHandler;
class WubbleHostView;

using Result = base::expected<base::Value, std::string>;

struct Op {
  std::string_view name;
  Result (*run)(PageHandler& page, const base::DictValue& args);
};

// What a page keeps while it is open, beside the store: the Chrome models it observes (each change runs the
// `changed` it was made with) and what they answered. Owned by the page's handler, so it goes with the tab, before
// the profile's services.
class PagePart {
 public:
  virtual ~PagePart() = default;
};

// A page of ours in a tab: its host, the slice of the store's state it shows (and of whatever else `watch` or its
// part hears change), and what else it may ask.
struct Page {
  std::string_view host;
  base::Value (*state)(PageHandler& page);
  base::span<const Op> ops;
  // What beside the store the page's state reads, or null.
  std::vector<base::CallbackListSubscription> (*watch)(PageHandler& page, base::RepeatingClosure changed) = nullptr;
  // The page's part (PagePart), or null.
  std::unique_ptr<PagePart> (*part)(PageHandler& page, base::RepeatingClosure changed) = nullptr;
};

class PageHandler : public content::WebUIMessageHandler {
 public:
  explicit PageHandler(const Page& page);
  PageHandler(const PageHandler&) = delete;
  PageHandler& operator=(const PageHandler&) = delete;
  ~PageHandler() override;

  Profile* profile();
  content::WebContents* contents();
  // The hosted window the page's tab is in, if any.
  WubbleHostView* host();
  // The store's state (wubble-core's, as JSON), or none before its file is read.
  const base::DictValue* store();
  void Emit(std::string_view topic, base::Value payload);
  base::WeakPtr<PageHandler> weak() { return weak_factory_.GetWeakPtr(); }
  // The page's part, as the type its row makes (Page::part).
  template <typename T>
  T& part() {
    return static_cast<T&>(*part_);
  }

 private:
  void RegisterMessages() override;
  // chrome.send('wubbleRequest', [id, op, args]), answered by __wubbleReply(id, ok, value): only from the page itself,
  // the tab's main frame at the page's own origin.
  void Request(const base::ListValue& args);
  // The store changed: the page hears its slice when that changed.
  void Changed();
  // The page's slice (Page::state) with `space`, {name, theme}: the Space of the window the page shows in, whose
  // colours every page takes (its accent; the start page's liquid its dyes, strength and grain).
  base::Value State();

  const Page& page_;
  // The slice the page has.
  base::Value sent_;
  base::CallbackListSubscription changes_;
  std::vector<base::CallbackListSubscription> watched_;
  std::unique_ptr<PagePart> part_;
  base::WeakPtrFactory<PageHandler> weak_factory_{this};
};

// The pages in pages_<name>.cc, each served at its host (pages.h).
extern const Page kHistoryPage;
extern const Page kArchivePage;
extern const Page kBookmarksPage;
extern const Page kDownloadsPage;
extern const Page kPasswordsPage;
extern const Page kTasksPage;
extern const Page kAgentsPage;

// The store's list at `path` in `page`'s store, or an empty one.
const base::ListValue& StoreList(PageHandler& page, std::string_view path);

// Runs the store's `action` in the page's window (its `window`): only while the page is in a hosted window.
Result DispatchHere(PageHandler& page, base::DictValue action);

// The row id `args` names (`row`), as the store's JSON has it, or none.
std::optional<base::Value> RowArg(const base::DictValue& args);

}  // namespace wubble

#endif  // WUBBLE_PAGE_H_
