// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Chrome's downloads as wubble shows them (wubble 0.6.6, tag v0.6.6: components/downloads-popover.slint and
// download-row.slint, host/downloads.rs; there the host kept the list, here Chrome's content::DownloadManager is its
// one owner). Two views read them: the downloads page (pages_downloads.cc) and the sidebar's popover (DownloadsStrip,
// shown in TOP, browser/downloads-popover.tsx). Both list the same items and run the same acts, as Chrome's own
// downloads page runs them (chrome/browser/ui/webui/downloads/downloads_dom_handler.cc, Copyright The Chromium
// Authors, BSD-3-Clause). A file Chrome holds back as dangerous or insecure keeps Chrome's verdict: it stays held until
// the user keeps it through Chrome's own command (DownloadCommands::KEEP, as its bubble's security page does) or
// discards it; nothing here clears a warning by itself.

#ifndef WUBBLE_DOWNLOADS_H_
#define WUBBLE_DOWNLOADS_H_

#include <memory>
#include <string>
#include <string_view>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "components/download/content/public/all_download_item_notifier.h"

class Profile;

namespace content {
class DownloadManager;
class WebContents;
}  // namespace content

namespace download {
class DownloadItem;
}

namespace wubble::dl {

// Who asks: the profile and its manager, the tab a retry starts from (null: none), and whether a person's gesture
// stands behind the ask (a page's HasRecentInteraction; always true for the shell's own click).
struct Ctx {
  Profile* profile;
  content::DownloadManager* manager;
  content::WebContents* page;
  bool gesture;
};

// 0.6.6's DownloadStatus: running, paused, interrupted (it can resume), failed (it cannot), complete, cancelled.
std::string_view StatusOf(download::DownloadItem& item);
// The items Chrome's downloads page lists (DownloadsListTracker::ShouldShow, without its search).
bool Listed(Profile* profile, download::DownloadItem& item);
// Chrome's "allow deleting history" policy.
bool CanDelete(Profile* profile);
// What Chrome holds back until the user decides.
bool HeldBack(download::DownloadItem& item);
// The listed download whose GUID is `id`, or null.
download::DownloadItem* Find(const Ctx& ctx, const std::string* id);
// Runs act `name` (pause, resume, cancel, open, show, retry, keep, remove) on `item` when its state allows it.
bool Act(const Ctx& ctx, download::DownloadItem& item, std::string_view name);
// "Clear finished": every listed download that is no longer running leaves the list. False when the policy forbids.
bool ClearFinished(const Ctx& ctx);

// The sidebar popover's list, for one window: Chrome's downloads newest first, as
// [{id, name, status, progress (0 to 1, -1 unknown), detail, held, keep, gone, canDelete}]. `detail` is Chrome's own
// status line (DownloadItemModel::GetStatusText: speed, amount, time left) or, for a file held back, Chrome's warning;
// `keep` is Chrome's label of the button that keeps it. A burst of changes goes out once, and only when the list
// changed.
class DownloadsStrip : public download::AllDownloadItemNotifier::Observer {
 public:
  DownloadsStrip(Profile* profile, base::RepeatingCallback<void(base::Value)> emit);
  DownloadsStrip(const DownloadsStrip&) = delete;
  DownloadsStrip& operator=(const DownloadsStrip&) = delete;
  ~DownloadsStrip() override;

  base::Value List() const;
  // Act `name` on download `id`, from the tab `page`.
  bool Act(const std::string* id, std::string_view name, content::WebContents* page);
  bool Clear(content::WebContents* page);

 private:
  Ctx Of(content::WebContents* page) const;
  void Changed();
  void Send();

  // download::AllDownloadItemNotifier::Observer:
  // Each says the list changed (out of line, as chromium-style asks of virtual methods with bodies).
  void OnManagerGoingDown(content::DownloadManager*) override;
  void OnDownloadCreated(content::DownloadManager*, download::DownloadItem*) override;
  void OnDownloadUpdated(content::DownloadManager*, download::DownloadItem*) override;
  void OnDownloadRemoved(content::DownloadManager*, download::DownloadItem*) override;

  raw_ptr<Profile> profile_;
  base::RepeatingCallback<void(base::Value)> emit_;
  base::OneShotTimer send_;
  base::Value sent_;
  download::AllDownloadItemNotifier notifier_;
};

// Installs the hook that hands Chrome's download bubble of a hosted window to the shell's popover (engine/patches/
// download-bubble.patch); from wubble::Start.
void Start();

}  // namespace wubble::dl

#endif  // WUBBLE_DOWNLOADS_H_
