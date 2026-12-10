// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-archive: wubble 0.6.6's Archive page (tag v0.6.6, pages.slint HistoryPage as the archive, host
// pages.rs archive_restored, archive_deleted): the rows the store archived after they went unvisited
// (core archive.rs; the store's saved.archived, {url, title, archived_at_ms, row, space} each), newest first. A row
// opens again in the page's window, in its own Space when that still exists (Unarchive), or is forgotten
// (ClearArchive).

#include <memory>
#include <optional>
#include <utility>

#include "base/json/json_reader.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "wubble/page.h"
#include "wubble/pages.h"
#include "wubble/store.h"

namespace wubble {

namespace {

// {archived}: the store's archive (Store::ArchivedJson, the tabs lane's: newest first, capped), re-read on each change
// of the store's state, which carries only its count.
base::Value ArchiveState(PageHandler& page) {
  std::optional<base::Value> list =
      base::JSONReader::Read(Store::Of(page.profile()).ArchivedJson(), base::JSON_PARSE_RFC);
  return base::Value(base::DictValue().Set(
      "archived", list && list->is_list() ? std::move(*list) : base::Value(base::Value::Type::LIST)));
}

constexpr Op kArchiveOps[] = {
    // {row}: the archived row opens again.
    {"archive.open",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       std::optional<base::Value> row = RowArg(args);
       if (!row) {
         return base::unexpected("no row");
       }
       return DispatchHere(page, Action("Unarchive").Set("row", std::move(*row)));
     }},
    // {row}: forgets it (0.6.6's archive page clears no more than a row at a time).
    {"archive.delete",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       std::optional<base::Value> row = RowArg(args);
       if (!row) {
         return base::unexpected("no row");
       }
       Store::Of(page.profile()).Dispatch(Action("ClearArchive").Set("row", std::move(*row)));
       return base::Value();
     }},
};

}  // namespace

constexpr Page kArchivePage = {kArchiveHost, &ArchiveState, kArchiveOps};

}  // namespace wubble
