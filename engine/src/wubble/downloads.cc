// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See downloads.h. The acts are moved here from the downloads page (pages_downloads.cc), which uses them as the popover
// does: wubble 0.6.6's pause, resume, cancel, retry, open, show in folder and remove, each as Chrome's downloads page
// runs it (downloads_dom_handler.cc, BSD-3-Clause): a file opened only on a person's gesture, a retry as Chrome's (its
// traffic annotation, under its own id, and the download's own initiator), a removal only while Chrome's "allow
// deleting history" policy allows it. The popover's rows read Chrome's own words (DownloadItemModel).

#include "wubble/downloads.h"

#include <algorithm>
#include <utility>
#include <vector>

#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/download/download_commands.h"
#include "chrome/browser/download/download_crx_util.h"
#include "chrome/browser/download/download_item_model.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/public/common/download_item.h"
#include "components/download/public/common/download_source.h"
#include "components/download/public/common/download_url_parameters.h"
#include "components/history/core/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "wubble/hooks.h"  // nogncheck
#include "wubble/host_view.h"

namespace wubble::dl {

using download::DownloadItem;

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

bool Listed(Profile* profile, DownloadItem& item) {
  return !download_crx_util::IsTrustedExtensionDownload(profile, item) && !item.IsTemporary() &&
         !item.IsTransient() && !item.GetFileNameToReportUser().empty() && !item.GetTargetFilePath().empty() &&
         !item.GetURL().is_empty() && DownloadItemModel(&item).ShouldShowInUi();
}

bool CanDelete(Profile* profile) {
  return profile->GetPrefs()->GetBoolean(prefs::kAllowDeletingBrowserHistory);
}

bool HeldBack(DownloadItem& item) {
  return item.IsDangerous() || item.IsInsecure();
}

DownloadItem* Find(const Ctx& ctx, const std::string* id) {
  DownloadItem* item = ctx.manager && id ? ctx.manager->GetDownloadByGuid(*id) : nullptr;
  return item && Listed(ctx.profile, *item) ? item : nullptr;
}

namespace {

// Chrome's own command on `item`, as its bubble's buttons run it.
bool CommandAllows(DownloadItem& item, DownloadCommands::Command command) {
  DownloadItemModel model(&item);
  return DownloadCommands(model.GetWeakPtr()).IsCommandEnabled(command);
}

// One act: whether `item` allows it, and what it does.
struct ActRow {
  std::string_view name;
  bool (*allows)(const Ctx& ctx, DownloadItem& item);
  void (*run)(const Ctx& ctx, DownloadItem& item);
};
constexpr ActRow kActs[] = {
    {"pause", [](const Ctx&, DownloadItem& item) { return item.GetState() == DownloadItem::IN_PROGRESS; },
     [](const Ctx&, DownloadItem& item) { item.Pause(); }},
    {"resume", [](const Ctx&, DownloadItem& item) { return item.CanResume() && !HeldBack(item); },
     [](const Ctx&, DownloadItem& item) { item.Resume(/*user_resume=*/true); }},
    {"cancel", [](const Ctx&, DownloadItem& item) { return !item.IsDone(); },
     [](const Ctx&, DownloadItem& item) { item.Cancel(/*user_cancel=*/true); }},
    // DownloadsDOMHandler::OpenFileRequiringGesture: only on the user's gesture.
    {"open",
     [](const Ctx& ctx, DownloadItem& item) {
       return ctx.gesture && item.GetState() == DownloadItem::COMPLETE && !item.GetFileExternallyRemoved() &&
              item.CanOpenDownload();
     },
     [](const Ctx&, DownloadItem& item) { item.OpenDownload(); }},
    {"show",
     [](const Ctx&, DownloadItem& item) {
       return item.GetState() == DownloadItem::COMPLETE && !item.GetFileExternallyRemoved();
     },
     [](const Ctx&, DownloadItem& item) { item.ShowDownloadInShell(); }},
    // DownloadsDOMHandler::RetryDownload: the same URL again, as initiated by its first request.
    {"retry",
     [](const Ctx& ctx, DownloadItem& item) {
       const DownloadItem::DownloadState state = item.GetState();
       return ctx.page && (state == DownloadItem::CANCELLED || state == DownloadItem::INTERRUPTED) && !HeldBack(item);
     },
     [](const Ctx& ctx, DownloadItem& item) {
       const net::NetworkTrafficAnnotationTag annotation = net::DefineNetworkTrafficAnnotation("wubble_downloads_retry",
                                                                                              R"(
        semantics {
          sender: "The downloads page and popover."
          description: "Retrying a download."
          trigger:
            "The user selects the 'Retry' button for a cancelled download in "
            "the downloads page or the sidebar's downloads popover."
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
       auto params = ctx.page->GetPrimaryMainFrame()->CreateDownloadUrlParameters(item.GetURL(), annotation);
       params->set_content_initiated(true);
       params->set_initiator(item.GetRequestInitiator());
       params->set_download_source(download::DownloadSource::RETRY);
       ctx.manager->DownloadUrl(std::move(params));
     }},
    // Keeping a file Chrome holds back is Chrome's command (its bubble's security page runs the same): its own rules
    // decide whether the file may be kept at all (a malware verdict or a policy block leaves it disabled).
    {"keep",
     [](const Ctx& ctx, DownloadItem& item) {
       return ctx.gesture && HeldBack(item) && CommandAllows(item, DownloadCommands::KEEP);
     },
     [](const Ctx&, DownloadItem& item) {
       DownloadItemModel model(&item);
       DownloadCommands(model.GetWeakPtr()).ExecuteCommand(DownloadCommands::KEEP);
     }},
    // Remove from the list (its file stays); a file held back is discarded (DownloadsDOMHandler::DiscardDangerous).
    {"remove",
     [](const Ctx& ctx, DownloadItem& item) {
       return HeldBack(item) || (item.GetState() != DownloadItem::IN_PROGRESS && CanDelete(ctx.profile));
     },
     [](const Ctx&, DownloadItem& item) { item.Remove(); }},
};

// The size of the popover's list.
constexpr size_t kPopoverRows = 30;
// Progress ticks come many a second; the popover is told this often at most.
constexpr base::TimeDelta kTick = base::Milliseconds(150);

}  // namespace

bool Act(const Ctx& ctx, DownloadItem& item, std::string_view name) {
  const auto* act = std::ranges::find(kActs, name, &ActRow::name);
  if (act == std::end(kActs) || !act->allows(ctx, item)) {
    return false;
  }
  act->run(ctx, item);
  return true;
}

bool ClearFinished(const Ctx& ctx) {
  if (!ctx.manager || !CanDelete(ctx.profile)) {
    return false;
  }
  content::DownloadManager::DownloadVector items;
  ctx.manager->GetAllDownloads(&items);
  // By GUID: each removal destroys its item.
  std::vector<std::string> done;
  for (DownloadItem* item : items) {
    if (Listed(ctx.profile, *item) && item->GetState() != DownloadItem::IN_PROGRESS) {
      done.push_back(item->GetGuid());
    }
  }
  items.clear();
  for (const std::string& id : done) {
    if (DownloadItem* item = ctx.manager->GetDownloadByGuid(id)) {
      item->Remove();
    }
  }
  return true;
}

DownloadsStrip::DownloadsStrip(Profile* profile, base::RepeatingCallback<void(base::Value)> emit)
    : profile_(profile), emit_(std::move(emit)), notifier_(profile->GetDownloadManager(), this) {}

DownloadsStrip::~DownloadsStrip() = default;

Ctx DownloadsStrip::Of(content::WebContents* page) const {
  return {profile_, notifier_.GetManager(), page, /*gesture=*/true};
}

base::Value DownloadsStrip::List() const {
  base::ListValue list;
  content::DownloadManager* manager = notifier_.GetManager();
  content::DownloadManager::DownloadVector items;
  if (manager) {
    manager->GetAllDownloads(&items);
  }
  std::erase_if(items, [this](DownloadItem* item) { return !Listed(profile_, *item); });
  std::ranges::sort(items, std::ranges::greater(), [](DownloadItem* item) { return item->GetStartTime(); });
  items.resize(std::min(items.size(), kPopoverRows));
  const bool can_delete = CanDelete(profile_);
  for (DownloadItem* item : items) {
    DownloadItemModel model(item);
    const bool held = HeldBack(*item);
    size_t at = 0;
    const std::u16string name = item->GetFileNameToReportUser().LossyDisplayName();
    // A file held back says why in Chrome's words; its Keep button is Chrome's label for it.
    list.Append(base::DictValue()
                    .Set("id", item->GetGuid())
                    .Set("name", base::UTF16ToUTF8(name))
                    .Set("status", StatusOf(*item))
                    .Set("progress", item->GetTotalBytes() > 0
                                         ? static_cast<double>(item->GetReceivedBytes()) / item->GetTotalBytes()
                                         : -1.0)
                    .Set("detail", base::UTF16ToUTF8(held ? model.GetWarningText(name, &at) : model.GetStatusText()))
                    .Set("held", held)
                    .Set("keep", held && CommandAllows(*item, DownloadCommands::KEEP)
                                     ? base::UTF16ToUTF8(model.GetWarningConfirmButtonText())
                                     : std::string())
                    .Set("gone", item->GetFileExternallyRemoved())
                    .Set("canDelete", can_delete));
  }
  return base::Value(std::move(list));
}

bool DownloadsStrip::Act(const std::string* id, std::string_view name, content::WebContents* page) {
  const Ctx ctx = Of(page);
  DownloadItem* item = Find(ctx, id);
  return item && dl::Act(ctx, *item, name);
}

bool DownloadsStrip::Clear(content::WebContents* page) {
  return ClearFinished(Of(page));
}

void DownloadsStrip::OnManagerGoingDown(content::DownloadManager*) {
  Changed();
}

void DownloadsStrip::OnDownloadCreated(content::DownloadManager*, download::DownloadItem*) {
  Changed();
}

void DownloadsStrip::OnDownloadUpdated(content::DownloadManager*, download::DownloadItem*) {
  Changed();
}

void DownloadsStrip::OnDownloadRemoved(content::DownloadManager*, download::DownloadItem*) {
  Changed();
}

void DownloadsStrip::Changed() {
  if (!send_.IsRunning()) {
    send_.Start(FROM_HERE, kTick, base::BindOnce(&DownloadsStrip::Send, base::Unretained(this)));
  }
}

void DownloadsStrip::Send() {
  base::Value list = List();
  if (list == sent_) {
    return;
  }
  sent_ = list.Clone();
  emit_.Run(std::move(list));
}

void Start() {
  // Chrome would show its download bubble (a partial one as a download starts or ends, the whole list when it is asked
  // for, a file's security page) from the toolbar's hidden button: a hosted window says it in the sidebar instead.
  g_wubble_download_bubble = [](BrowserWindowInterface* browser, bool complete) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    if (host) {
      host->DownloadsBubble(complete);
    }
    return !!host;
  };
}

}  // namespace wubble::dl
