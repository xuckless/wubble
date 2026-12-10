// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-downloads: wubble 0.6.6's Downloads page (tag v0.6.6, pages.slint DownloadsPage, download-row.slint
// DownloadRow: pause, resume, cancel, retry, open, show in folder, remove from list) on Chrome's downloads
// (content::DownloadManager). The items listed and the acts run are downloads.h's, the sidebar popover's too. A file
// Chrome holds back as dangerous or insecure is only discarded here: keeping one is the popover's, or Chrome's own
// downloads page's (its warnings), which this page links to.

#include <algorithm>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/content/public/all_download_item_notifier.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/web_contents.h"
#include "wubble/downloads.h"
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

// {loaded, canDelete, items: [{id, name, url, status, received, total, speed, start, gone, dangerous, insecure}]},
// newest first; `id` is the download's GUID, `total` 0 when unknown, `gone` the finished file was deleted since.
base::Value DownloadsState(PageHandler& page) {
  content::DownloadManager* manager = page.part<Downloads>().manager();
  base::DictValue out = base::DictValue().Set("canDelete", dl::CanDelete(page.profile())).Set("loaded", !!manager);
  content::DownloadManager::DownloadVector items;
  if (manager) {
    manager->GetAllDownloads(&items);
  }
  std::erase_if(items, [&page](DownloadItem* item) { return !dl::Listed(page.profile(), *item); });
  std::ranges::sort(items, std::ranges::greater(), [](DownloadItem* item) { return item->GetStartTime(); });
  base::ListValue list;
  for (DownloadItem* item : items) {
    list.Append(base::DictValue()
                    .Set("id", item->GetGuid())
                    .Set("name", item->GetFileNameToReportUser().AsUTF8Unsafe())
                    .Set("url", item->GetURL().spec())
                    .Set("status", dl::StatusOf(*item))
                    .Set("received", static_cast<double>(item->GetReceivedBytes()))
                    .Set("total", static_cast<double>(std::max<int64_t>(item->GetTotalBytes(), 0)))
                    .Set("speed", static_cast<double>(item->CurrentSpeed()))
                    .Set("start", static_cast<double>(item->GetStartTime().InMillisecondsSinceUnixEpoch()))
                    .Set("gone", item->GetFileExternallyRemoved())
                    .Set("dangerous", item->IsDangerous())
                    .Set("insecure", item->IsInsecure()));
  }
  return base::Value(std::move(out).Set("items", std::move(list)));
}

// What the page's ask stands on: its tab, and its person's gesture.
dl::Ctx CtxOf(PageHandler& page) {
  return {page.profile(), page.part<Downloads>().manager(), page.contents(), page.contents()->HasRecentInteraction()};
}

constexpr Op kDownloadsOps[] = {
    // {id, act}: one of dl::Act's acts on the download, when it allows it.
    {"downloads.act",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* name = args.FindString("act");
       const dl::Ctx ctx = CtxOf(page);
       download::DownloadItem* item = dl::Find(ctx, args.FindString("id"));
       if (!name || !item || !dl::Act(ctx, *item, *name)) {
         return base::unexpected("not now");
       }
       return base::Value();
     }},
    // "Clear finished" (DownloadsDOMHandler::ClearAll).
    {"downloads.clear",
     [](PageHandler& page, const base::DictValue&) -> Result {
       return dl::ClearFinished(CtxOf(page)) ? Result(base::Value()) : base::unexpected("cannot clear");
     }},
};

}  // namespace

constexpr Page kDownloadsPage = {kDownloadsHost, &DownloadsState, kDownloadsOps, nullptr,
                                 [](PageHandler& page, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                   return std::make_unique<Downloads>(page.profile()->GetDownloadManager(),
                                                                      std::move(changed));
                                 }};

}  // namespace wubble
