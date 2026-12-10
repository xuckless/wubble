// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/busy.h"

#include <algorithm>
#include <initializer_list>
#include <memory>
#include <optional>

#include "base/memory/weak_ptr.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/public/common/download_item.h"
#include "components/performance_manager/public/graph/graph.h"
#include "components/performance_manager/public/graph/page_node.h"
#include "components/performance_manager/public/performance_manager.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/web_contents.h"
#include "wubble/host_view.h"
#include "wubble/store.h"

namespace wubble::busy {

namespace {

using performance_manager::PageNode;

// The reasons the page nodes tell, each from the source Chrome's own policies read. UnsavedInput is CanDiscard's
// kFormInteractions and kUserEdits (both reset when the main frame commits a new document); WebRtc is the freezing
// policy's kWebRTC. BeforeUnload has no notification in Chrome: it is asked of the page (NeedToFireBeforeUnload: a
// live frame of the primary page has a beforeunload handler) whenever the page node tells anything below, so a page
// that adds its handler on its first edit or as it loads is caught; one that adds it later while it sits idle is not.
// A reason the graph tells is a row; each event refreshes the rows it may change.
struct Reason {
  std::string_view name;
  bool (*on)(const PageNode& page, content::WebContents& contents);
};
constexpr Reason kWebRtc{"WebRtc", [](const PageNode& page, content::WebContents&) { return page.UsesWebRTC(); }};
constexpr Reason kUnsavedInput{"UnsavedInput", [](const PageNode& page, content::WebContents&) {
                                 return page.HadFormInteraction() || page.HadUserEdits();
                               }};
constexpr Reason kBeforeUnload{"BeforeUnload",
                               [](const PageNode&, content::WebContents& contents) {
                                 return contents.NeedToFireBeforeUnload();
                               }};

class PageObserver : public performance_manager::PageNodeObserver, public performance_manager::GraphOwned {
 private:
  static void Refresh(const PageNode* page, std::initializer_list<const Reason*> reasons) {
    const base::WeakPtr<content::WebContents> contents = page->GetWebContents();
    if (!contents) {
      return;
    }
    for (const Reason* reason : reasons) {
      Report(contents.get(), reason->name, reason->on(*page, *contents));
    }
  }

  // performance_manager::PageNodeObserver:
  void OnPageUsesWebRTCChanged(const PageNode* page) override { Refresh(page, {&kWebRtc}); }
  void OnHadFormInteractionChanged(const PageNode* page) override { Refresh(page, {&kUnsavedInput, &kBeforeUnload}); }
  void OnHadUserEditsChanged(const PageNode* page) override { Refresh(page, {&kUnsavedInput, &kBeforeUnload}); }
  void OnLoadingStateChanged(const PageNode* page, PageNode::LoadingState) override {
    Refresh(page, {&kBeforeUnload});
  }
  // Hidden is when the store starts counting towards sleep.
  void OnIsVisibleChanged(const PageNode* page) override { Refresh(page, {&kBeforeUnload}); }

  // performance_manager::GraphOwned:
  void OnPassedToGraph(performance_manager::Graph* graph) override { graph->AddPageNodeObserver(this); }
  void OnTakenFromGraph(performance_manager::Graph* graph) override { graph->RemovePageNodeObserver(this); }
};

}  // namespace

void Report(content::WebContents* contents, std::string_view reason, bool on) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!tab || !WubbleHostView::ForBrowser(tab->GetBrowserWindowInterface())) {
    return;
  }
  Store::Of(Profile::FromBrowserContext(contents->GetBrowserContext()))
      .Dispatch(Action("TabBusy").Set("tab", tab->GetHandle().raw_value()).Set("reason", reason).Set("on", on));
}

void Start() {
  if (performance_manager::PerformanceManager::IsAvailable()) {
    performance_manager::PerformanceManager::GetGraph()->PassToGraph(std::make_unique<PageObserver>());
  }
}

Downloads::Downloads(Profile* profile, Store& store)
    : store_(store), notifier_(profile->GetDownloadManager(), this) {}

Downloads::~Downloads() = default;

void Downloads::Update(download::DownloadItem* item, bool gone) {
  const auto old = running_.find(item->GetId());
  std::optional<int32_t> was = old == running_.end() ? std::nullopt : std::optional(old->second);
  content::WebContents* contents = content::DownloadItemUtils::GetOriginalWebContents(item);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  std::optional<int32_t> now = !gone && item->GetState() == download::DownloadItem::IN_PROGRESS && tab
                                   ? std::optional(tab->GetHandle().raw_value())
                                   : std::nullopt;
  if (was == now) {
    return;
  }
  if (now) {
    running_.insert_or_assign(item->GetId(), *now);
  } else {
    running_.erase(item->GetId());
  }
  // A tab stays busy while any of its downloads runs: told only when its first starts and its last ends.
  for (const std::optional<int32_t>& changed : {was, now}) {
    if (changed && std::ranges::count(running_, *changed, &decltype(running_)::value_type::second) ==
                       (changed == now ? 1 : 0)) {
      store_->Dispatch(Action("TabBusy").Set("tab", *changed).Set("reason", "Download").Set("on", changed == now));
    }
  }
}

void Downloads::OnDownloadCreated(content::DownloadManager*, download::DownloadItem* item) {
  Update(item, false);
}
void Downloads::OnDownloadUpdated(content::DownloadManager*, download::DownloadItem* item) {
  Update(item, false);
}
void Downloads::OnDownloadRemoved(content::DownloadManager*, download::DownloadItem* item) {
  Update(item, true);
}
void Downloads::OnDownloadDestroyed(content::DownloadManager*, download::DownloadItem* item) {
  Update(item, true);
}

}  // namespace wubble::busy
