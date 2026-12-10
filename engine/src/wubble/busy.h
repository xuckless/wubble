// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Why a tab must stay awake, as Chrome knows it: the reasons the store's sleep policy reads (TabBusy, sleep.rs Busy)
// that Chrome's own tab discarding and freezing read too, from the same sources of truth. Chromium's
// chrome/browser/performance_manager/policies/discard_eligibility_policy.cc (CanDiscard: form interactions and user
// edits) and components/performance_manager/freezing/freezing_policy.cc (WebRTC) read the performance manager's page
// nodes; the observer's shape is chrome/browser/tab_contents/form_interaction_tab_helper.cc's GraphObserver
// (BSD-3-Clause). Downloads per tab are DownloadManager items by their WebContents (DownloadItemUtils).
// Loading, Audible and PictureInPicture are host_view.cc's TabWatch; Capture the store's capture indicator; DevTools
// agents.cc.

#ifndef WUBBLE_BUSY_H_
#define WUBBLE_BUSY_H_

#include <cstdint>
#include <map>
#include <string_view>

#include "base/memory/raw_ref.h"
#include "components/download/content/public/all_download_item_notifier.h"

class Profile;

namespace content {
class WebContents;
}

namespace wubble {
class Store;
}

namespace wubble::busy {

// `contents`' tab, while it is in a hosted window, is (`on`) or is no longer busy for `reason` (a sleep.rs Busy): its
// profile's store hears it. Anything else (an extension's page, a tab of a window wubble does not draw) is left out.
void Report(content::WebContents* contents, std::string_view reason, bool on);

// Hands the page observer to Chrome's performance manager graph, which owns it (from wubble::Start).
void Start();

// A profile's downloads: a running download keeps the tab it came from awake (TabBusy Download). The profile's store
// owns it; it stops hearing the downloads when the download manager goes down (AllDownloadItemNotifier). The tab is
// the one that started the download (GetOriginalWebContents), whatever it shows since.
class Downloads : public download::AllDownloadItemNotifier::Observer {
 public:
  Downloads(Profile* profile, Store& store);
  Downloads(const Downloads&) = delete;
  Downloads& operator=(const Downloads&) = delete;
  ~Downloads() override;

 private:
  // A download changed: it runs for its tab, or no longer does.
  void Update(download::DownloadItem* item, bool gone);

  // download::AllDownloadItemNotifier::Observer:
  void OnDownloadCreated(content::DownloadManager*, download::DownloadItem* item) override;
  void OnDownloadUpdated(content::DownloadManager*, download::DownloadItem* item) override;
  void OnDownloadRemoved(content::DownloadManager*, download::DownloadItem* item) override;
  void OnDownloadDestroyed(content::DownloadManager*, download::DownloadItem* item) override;

  // The running downloads (DownloadItem::GetId) and the tab each came from (its handle).
  std::map<uint32_t, int32_t> running_;
  const raw_ref<Store> store_;
  download::AllDownloadItemNotifier notifier_;
};

}  // namespace wubble::busy

#endif  // WUBBLE_BUSY_H_
