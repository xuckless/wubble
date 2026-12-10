// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-downloads: wubble 0.6.6's Downloads page (tag v0.6.6, pages.slint DownloadsPage, download-row.slint
// DownloadRow: pause, resume, cancel, retry, open, show in folder, remove from list) on Chrome's downloads
// (content::DownloadManager), each action as Chrome's own downloads page runs it
// (chrome/browser/ui/webui/downloads/downloads_dom_handler.cc, Copyright The Chromium Authors, BSD-3-Clause): the
// same items listed (DownloadsListTracker::ShouldShow), a file opened only on the user's gesture, a retry as Chrome's
// (its traffic annotation, under its own id, and the download's own initiator), a removal only while Chrome's "allow deleting history"
// policy allows it. A file Chrome holds back as dangerous or insecure is only discarded here: keeping one is Chrome's
// downloads page's (its warnings), which the page links to.

#include <algorithm>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/values.h"
#include "chrome/browser/download/download_crx_util.h"
#include "chrome/browser/download/download_item_model.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/content/public/all_download_item_notifier.h"
#include "components/download/public/common/download_item.h"
#include "components/download/public/common/download_source.h"
#include "components/download/public/common/download_url_parameters.h"
#include "components/history/core/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

using download::DownloadItem;

// Chrome's downloads while the page is open: each change of one is a change of the page's state.
class Downloads : public PagePart, public download::AllDownloadItemNotifier::Observer {
 public:
  Downloads(content::DownloadManager* manager, base::RepeatingClosure changed)
      : changed_(std::move(changed)), notifier_(manager, this) {}

  content::DownloadManager* manager() const { return notifier_.GetManager(); }

 private:
  // download::AllDownloadItemNotifier::Observer:
  void OnManagerGoingDown(content::DownloadManager*) override { changed_.Run(); }
  void OnDownloadCreated(content::DownloadManager*, DownloadItem*) override { changed_.Run(); }
  void OnDownloadUpdated(content::DownloadManager*, DownloadItem*) override { changed_.Run(); }
  void OnDownloadRemoved(content::DownloadManager*, DownloadItem*) override { changed_.Run(); }

  base::RepeatingClosure changed_;
  download::AllDownloadItemNotifier notifier_;
};

// 0.6.6's DownloadStatus: running, paused, interrupted (it can resume), failed (it cannot), complete, cancelled.
std::string_view StatusOf(DownloadItem& item) {
  switch (item.GetState()) {
    case DownloadItem::IN_PROGRESS:
      return item.IsPaused() ? "paused" : "running";
    case DownloadItem::COMPLETE:
      return "complete";
    case DownloadItem::CANCELLED:
      return "cancelled";
    case DownloadItem::INTERRUPTED:
    case DownloadItem::MAX_DOWNLOAD_STATE:
      return item.CanResume() ? "interrupted" : "failed";
  }
}

// The items Chrome's downloads page lists (DownloadsListTracker::ShouldShow, without its search).
bool Listed(Profile* profile, DownloadItem& item) {
  return !download_crx_util::IsTrustedExtensionDownload(profile, item) && !item.IsTemporary() &&
         !item.IsTransient() && !item.GetFileNameToReportUser().empty() && !item.GetTargetFilePath().empty() &&
         !item.GetURL().is_empty() && DownloadItemModel(&item).ShouldShowInUi();
}

bool CanDelete(PageHandler& page) {
  return page.profile()->GetPrefs()->GetBoolean(prefs::kAllowDeletingBrowserHistory);
}

// {loaded, canDelete, items: [{id, name, url, status, received, total, speed, start, gone, dangerous, insecure}]},
// newest first; `id` is the download's GUID, `total` 0 when unknown, `gone` the finished file was deleted since.
base::Value DownloadsState(PageHandler& page) {
  content::DownloadManager* manager = page.part<Downloads>().manager();
  base::DictValue out = base::DictValue().Set("canDelete", CanDelete(page)).Set("loaded", !!manager);
  content::DownloadManager::DownloadVector items;
  if (manager) {
    manager->GetAllDownloads(&items);
  }
  std::erase_if(items, [&page](DownloadItem* item) { return !Listed(page.profile(), *item); });
  std::ranges::sort(items, std::ranges::greater(), [](DownloadItem* item) { return item->GetStartTime(); });
  base::ListValue list;
  for (DownloadItem* item : items) {
    list.Append(base::DictValue()
                    .Set("id", item->GetGuid())
                    .Set("name", item->GetFileNameToReportUser().AsUTF8Unsafe())
                    .Set("url", item->GetURL().spec())
                    .Set("status", StatusOf(*item))
                    .Set("received", static_cast<double>(item->GetReceivedBytes()))
                    .Set("total", static_cast<double>(std::max<int64_t>(item->GetTotalBytes(), 0)))
                    .Set("speed", static_cast<double>(item->CurrentSpeed()))
                    .Set("start", static_cast<double>(item->GetStartTime().InMillisecondsSinceUnixEpoch()))
                    .Set("gone", item->GetFileExternallyRemoved())
                    .Set("dangerous", item->IsDangerous())
                    .Set("insecure", item->IsInsecure()));
  }
  return base::Value(std::move(out.Set("items", std::move(list))));
}

// The listed download `args` names by `id`.
DownloadItem* Find(PageHandler& page, const base::DictValue& args) {
  content::DownloadManager* manager = page.part<Downloads>().manager();
  const std::string* id = args.FindString("id");
  DownloadItem* item = manager && id ? manager->GetDownloadByGuid(*id) : nullptr;
  return item && Listed(page.profile(), *item) ? item : nullptr;
}

// What Chrome holds back until the user decides on its own page.
bool HeldBack(DownloadItem& item) {
  return item.IsDangerous() || item.IsInsecure();
}

// The page's per-download actions: whether `item` allows it, and what it does.
struct Act {
  std::string_view name;
  bool (*allows)(PageHandler& page, DownloadItem& item);
  void (*run)(PageHandler& page, DownloadItem& item);
};
constexpr Act kActs[] = {
    {"pause", [](PageHandler&, DownloadItem& item) { return item.GetState() == DownloadItem::IN_PROGRESS; },
     [](PageHandler&, DownloadItem& item) { item.Pause(); }},
    {"resume", [](PageHandler&, DownloadItem& item) { return item.CanResume() && !HeldBack(item); },
     [](PageHandler&, DownloadItem& item) { item.Resume(/*user_resume=*/true); }},
    {"cancel", [](PageHandler&, DownloadItem& item) { return !item.IsDone(); },
     [](PageHandler&, DownloadItem& item) { item.Cancel(/*user_cancel=*/true); }},
    // DownloadsDOMHandler::OpenFileRequiringGesture: only on the user's gesture.
    {"open",
     [](PageHandler& page, DownloadItem& item) {
       return page.contents()->HasRecentInteraction() && item.GetState() == DownloadItem::COMPLETE &&
              !item.GetFileExternallyRemoved() && item.CanOpenDownload();
     },
     [](PageHandler&, DownloadItem& item) { item.OpenDownload(); }},
    {"show",
     [](PageHandler&, DownloadItem& item) {
       return item.GetState() == DownloadItem::COMPLETE && !item.GetFileExternallyRemoved();
     },
     [](PageHandler&, DownloadItem& item) { item.ShowDownloadInShell(); }},
    // DownloadsDOMHandler::RetryDownload: the same URL again, as initiated by its first request.
    {"retry",
     [](PageHandler&, DownloadItem& item) {
       const DownloadItem::DownloadState state = item.GetState();
       return (state == DownloadItem::CANCELLED || state == DownloadItem::INTERRUPTED) && !HeldBack(item);
     },
     [](PageHandler& page, DownloadItem& item) {
       const net::NetworkTrafficAnnotationTag annotation = net::DefineNetworkTrafficAnnotation("wubble_downloads_retry",
                                                                                              R"(
        semantics {
          sender: "The downloads page."
          description: "Retrying a download."
          trigger:
            "The user selects the 'Retry' button for a cancelled download on "
            "the downloads page."
          data: "None."
          destination: WEBSITE
        }
        policy {
          cookies_allowed: YES
          cookies_store: "user"
          setting:
            "This feature cannot be disabled by settings, but it's only "
            "triggered by user request."
          policy_exception_justification: "Not implemented."
        })");
       auto params =
           page.contents()->GetPrimaryMainFrame()->CreateDownloadUrlParameters(item.GetURL(), annotation);
       params->set_content_initiated(true);
       params->set_initiator(item.GetRequestInitiator());
       params->set_download_source(download::DownloadSource::RETRY);
       page.part<Downloads>().manager()->DownloadUrl(std::move(params));
     }},
    // Remove from the list (its file stays); a file held back is discarded (DownloadsDOMHandler::DiscardDangerous).
    {"remove",
     [](PageHandler& page, DownloadItem& item) {
       return HeldBack(item) || (item.GetState() != DownloadItem::IN_PROGRESS && CanDelete(page));
     },
     [](PageHandler&, DownloadItem& item) { item.Remove(); }},
};

constexpr Op kDownloadsOps[] = {
    // {id, act}: one of kActs on the download, when it allows it.
    {"downloads.act",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* name = args.FindString("act");
       const auto* act = std::ranges::find(kActs, name ? *name : "", &Act::name);
       DownloadItem* item = Find(page, args);
       if (act == std::end(kActs) || !item || !act->allows(page, *item)) {
         return base::unexpected("not now");
       }
       act->run(page, *item);
       return base::Value();
     }},
    // "Clear finished": every listed download that is no longer running leaves the list (DownloadsDOMHandler::ClearAll).
    {"downloads.clear",
     [](PageHandler& page, const base::DictValue&) -> Result {
       content::DownloadManager* manager = page.part<Downloads>().manager();
       if (!manager || !CanDelete(page)) {
         return base::unexpected("cannot clear");
       }
       content::DownloadManager::DownloadVector items;
       manager->GetAllDownloads(&items);
       // By GUID: each removal destroys its item.
       std::vector<std::string> done;
       for (DownloadItem* item : items) {
         if (Listed(page.profile(), *item) && item->GetState() != DownloadItem::IN_PROGRESS) {
           done.push_back(item->GetGuid());
         }
       }
       items.clear();
       for (const std::string& id : done) {
         if (DownloadItem* item = manager->GetDownloadByGuid(id)) {
           item->Remove();
         }
       }
       return base::Value();
     }},
};

}  // namespace

constexpr Page kDownloadsPage = {kDownloadsHost, &DownloadsState, kDownloadsOps, nullptr,
                                 [](PageHandler& page, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                   return std::make_unique<Downloads>(page.profile()->GetDownloadManager(),
                                                                      std::move(changed));
                                 }};

}  // namespace wubble
