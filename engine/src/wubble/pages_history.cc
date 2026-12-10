// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-history: wubble 0.6.6's History page (tag v0.6.6, crates/wubble-ui/ui/components/pages.slint
// HistoryPage, crates/wubble/src/host/pages.rs feed_fetch, history_clear) on Chrome's history (HistoryService, as
// Chrome's own history page reads it: chrome/browser/ui/webui/history/browsing_history_handler.cc, one row a page a
// day, newest first) and the store's undo list as its "Recently closed" (saved.closed: what Ctrl+Shift+T brings back).
// The page searches and pages on through Chrome; a delete or a clear honours Chrome's "allow deleting history" policy
// (prefs::kAllowDeletingBrowserHistory, as Chrome's page does).

#include <algorithm>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>

#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "components/history/core/browser/history_service.h"
#include "components/history/core/browser/history_types.h"
#include "components/history/core/common/pref_names.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/prefs/pref_service.h"
#include "url/gurl.h"
#include "wubble/page.h"
#include "wubble/pages.h"
#include "wubble/store.h"

namespace wubble {

namespace {

// Rows a query brings (0.6.6's HISTORY_PAGE).
constexpr int kPage = 100;

// The clear sheet's ranges (0.6.6 ClearRange): back from now; none is all time.
struct Range {
  std::string_view name;
  base::TimeDelta back;
};
constexpr Range kRanges[] = {
    {"hour", base::Hours(1)},
    {"day", base::Hours(24)},
    {"all", base::TimeDelta()},
};

// The visits the page shows: the last query's rows, and paging on from them.
class History : public PagePart {
 public:
  History(Profile* profile, base::RepeatingClosure changed)
      : history_(HistoryServiceFactory::GetForProfile(profile, ServiceAccessType::EXPLICIT_ACCESS)),
        changed_(std::move(changed)) {}

  // {q, rows: [{url, title, time}], more, loaded}.
  base::Value State() const {
    return base::Value(base::DictValue()
                           .Set("q", q_)
                           .Set("rows", rows_.Clone())
                           .Set("more", more_)
                           .Set("loaded", loaded_));
  }

  // Asks for the rows matching `q` (as Chrome's history search reads it): the first page, or the next after the
  // ones shown (`more`). `count`: rows to bring, at least a page (a refresh brings as many as are shown).
  Result Query(const std::string& q, bool more, size_t count) {
    if (!history_) {
      return base::unexpected("no history");
    }
    // A newer query wins: what an older one brings is dropped.
    queries_.TryCancelAll();
    history::QueryOptions options;
    options.max_count = static_cast<int>(std::max<size_t>(count, kPage));
    options.duplicate_policy = history::QueryOptions::REMOVE_DUPLICATES_PER_DAY;
    if (more) {
      options.end_time = oldest_;
    }
    history_->QueryHistory(base::UTF8ToUTF16(q), options,
                           base::BindOnce(&History::Arrived, weak_factory_.GetWeakPtr(), q, more), &queries_);
    return base::Value();
  }

  // Forgets every visit of `url`, or (empty) every visit since `since` (null: all time); then the shown rows again.
  void Delete(const GURL& url, base::Time since) {
    std::set<GURL> urls;
    if (url.is_valid()) {
      urls.insert(url);
    }
    history_->ExpireHistoryBetween(urls, history::kNoAppIdFilter, since, base::Time(), /*user_initiated=*/true,
                                   base::BindOnce(
                                       [](base::WeakPtr<History> self) {
                                         if (self) {
                                           std::ignore = self->Query(self->q_, false, self->rows_.size());
                                         }
                                       },
                                       weak_factory_.GetWeakPtr()),
                                   &deletes_);
  }

  bool ready() const { return !!history_; }

 private:
  void Arrived(const std::string& q, bool more, history::QueryResults results) {
    if (!more) {
      rows_.clear();
    }
    for (const history::URLResult& row : results) {
      rows_.Append(base::DictValue()
                       .Set("url", row.url().spec())
                       .Set("title", row.title())
                       .Set("time", static_cast<double>(row.visit_time().InMillisecondsSinceUnixEpoch())));
      oldest_ = row.visit_time();
    }
    q_ = q;
    more_ = results.has_more_results();
    loaded_ = true;
    changed_.Run();
  }

  raw_ptr<history::HistoryService> history_;
  base::RepeatingClosure changed_;
  std::string q_;
  base::ListValue rows_;
  // The oldest row's visit: the next page ends there.
  base::Time oldest_;
  bool more_ = false;
  bool loaded_ = false;
  base::CancelableTaskTracker queries_;
  base::CancelableTaskTracker deletes_;
  base::WeakPtrFactory<History> weak_factory_{this};
};

bool CanDelete(PageHandler& page) {
  return page.profile()->GetPrefs()->GetBoolean(prefs::kAllowDeletingBrowserHistory);
}

// History's slice: the visits, whether they may be deleted, and the store's undo list (newest last; only entries
// that name their row can be picked).
base::Value HistoryState(PageHandler& page) {
  base::DictValue out = std::move(page.part<History>().State().GetDict());
  base::ListValue closed;
  for (const base::Value& entry : StoreList(page, "saved.closed")) {
    const base::DictValue* dict = entry.GetIfDict();
    if (dict && dict->Find("row") && !dict->Find("row")->is_none()) {
      closed.Append(dict->Clone());
    }
  }
  return base::Value(std::move(out).Set("closed", std::move(closed)).Set("canDelete", CanDelete(page)));
}

constexpr Op kHistoryOps[] = {
    // {q, more}: the rows matching `q`; `more`: the next page after those shown.
    {"history.query",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* q = args.FindString("q");
       return page.part<History>().Query(q ? q->substr(0, 256) : std::string(), args.FindBool("more").value_or(false),
                                         kPage);
     }},
    // {url}: every visit of the page (0.6.6's row delete).
    {"history.delete",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* url = args.FindString("url");
       const GURL gurl(url ? *url : std::string());
       if (!CanDelete(page) || !page.part<History>().ready() || !gurl.is_valid()) {
         return base::unexpected("cannot delete");
       }
       page.part<History>().Delete(gurl, base::Time());
       return base::Value();
     }},
    // {range: "hour" | "day" | "all"}: the visits of the range ("Clear history"); all time forgets the undo list too.
    {"history.clear",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* name = args.FindString("range");
       const auto* range = std::ranges::find(kRanges, name ? *name : "", &Range::name);
       if (range == std::end(kRanges) || !CanDelete(page) || !page.part<History>().ready()) {
         return base::unexpected("cannot clear");
       }
       const bool all = range->back.is_zero();
       page.part<History>().Delete(GURL(), all ? base::Time() : base::Time::Now() - range->back);
       if (all) {
         Store::Of(page.profile()).Dispatch(Action("ForgetClosed").Set("row", base::Value()));
       }
       return base::Value();
     }},
    // {row}: a "Recently closed" entry comes back in the page's window.
    {"history.reopen",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       std::optional<base::Value> row = RowArg(args);
       if (!row) {
         return base::unexpected("no row");
       }
       return DispatchHere(page, Action("ReopenClosed").Set("row", std::move(*row)));
     }},
    // {row}: a "Recently closed" entry is forgotten.
    {"history.forget",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       std::optional<base::Value> row = RowArg(args);
       if (!row) {
         return base::unexpected("no row");
       }
       Store::Of(page.profile()).Dispatch(Action("ForgetClosed").Set("row", std::move(*row)));
       return base::Value();
     }},
};

}  // namespace

constexpr Page kHistoryPage = {kHistoryHost, &HistoryState, kHistoryOps, nullptr,
                               [](PageHandler& page, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                 return std::make_unique<History>(page.profile(), std::move(changed));
                               }};

}  // namespace wubble
