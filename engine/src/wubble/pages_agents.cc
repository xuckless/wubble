// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-agent: wubble 0.6.6's Agent activity page (tag v0.6.6, pages.slint AgentLogPage), on what the
// store knows of agents now (docs/decisions.md "Agent hosting", "Agent tabs"): whether wubble hosts them
// (saved.agents.host), the agent apps connected now (session.connections) and the tabs their sessions opened
// (session.tabs with `agent`). Read only. 0.6.6's log of each call an agent made has no source here: sessions speak
// DevTools to Chrome over the socket. The log of each call comes from the relay (crates/wubble-mcp, activity.rs), which
// appends a line per call to <user-data-dir>/mcp-activity.jsonl: read here off the UI thread, and again whenever it
// changes while the page is open.

#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/files/file_path.h"
#include "base/files/file_path_watcher.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/strings/string_split.h"
#include "base/task/thread_pool.h"
#include "base/values.h"
#include "chrome/common/chrome_paths.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

// The relay's log (wubble_mcp::activity::FILE), and the newest lines the page shows.
constexpr char kLogName[] = "mcp-activity.jsonl";
constexpr size_t kShown = 200;
constexpr size_t kMaxLog = 4 << 20;

// The log's lines as the page shows them, newest first: {at, client, tool, target, failed}. Blocking.
base::ListValue ReadLog(const base::FilePath& file) {
  std::string text;
  base::ListValue rows;
  if (!base::ReadFileToStringWithMaxSize(file, &text, kMaxLog)) {
    return rows;
  }
  const std::vector<std::string_view> lines = base::SplitStringPiece(text, "\n", base::KEEP_WHITESPACE, base::SPLIT_WANT_NONEMPTY);
  for (auto line = lines.rbegin(); line != lines.rend() && rows.size() < kShown; ++line) {
    if (std::optional<base::Value> row = base::JSONReader::Read(*line, base::JSON_PARSE_RFC); row && row->is_dict()) {
      rows.Append(std::move(*row));
    }
  }
  return rows;
}

// The relay's log while the page is open: read when the page opens and each time the file changes.
class ActivityLog : public PagePart {
 public:
  explicit ActivityLog(base::RepeatingClosure changed) : changed_(std::move(changed)) {
    base::PathService::Get(chrome::DIR_USER_DATA, &file_);
    file_ = file_.AppendASCII(kLogName);
    Load();
    watcher_.Watch(file_, base::FilePathWatcher::Type::kNonRecursive,
                   base::BindRepeating(&ActivityLog::Load, weak_.GetWeakPtr()));
  }

  const base::ListValue& rows() const { return rows_; }

 private:
  void Load(const base::FilePath& = base::FilePath(), bool = false) {
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE}, base::BindOnce(&ReadLog, file_),
        base::BindOnce(
            [](base::WeakPtr<ActivityLog> self, base::ListValue rows) {
              if (self && rows != self->rows_) {
                self->rows_ = std::move(rows);
                self->changed_.Run();
              }
            },
            weak_.GetWeakPtr()));
  }

  base::RepeatingClosure changed_;
  base::FilePath file_;
  base::ListValue rows_;
  base::FilePathWatcher watcher_;
  base::WeakPtrFactory<ActivityLog> weak_{this};
};

// {host, connections, tabs: [{title, url}], log: [{at, client, tool, target, failed}]}.
base::Value AgentsState(PageHandler& page) {
  static const base::NoDestructor<base::DictValue> kNone;
  const base::DictValue* store = page.store();
  const base::DictValue* session = store ? store->FindDictByDottedPath("session.tabs") : nullptr;
  base::ListValue tabs;
  for (const auto [id, value] : session ? *session : *kNone) {
    const base::DictValue* tab = value.GetIfDict();
    if (tab && tab->FindBool("agent").value_or(false)) {
      const std::string* title = tab->FindStringByDottedPath("page.title");
      const std::string* url = tab->FindStringByDottedPath("page.url");
      tabs.Append(base::DictValue()
                      .Set("title", title ? *title : std::string())
                      .Set("url", url ? *url : std::string()));
    }
  }
  const std::optional<bool> host = store ? store->FindBoolByDottedPath("saved.agents.host") : std::nullopt;
  return base::Value(base::DictValue()
                         .Set("host", host.value_or(false))
                         .Set("connections", static_cast<int>(StoreList(page, "session.connections").size()))
                         .Set("tabs", std::move(tabs))
                         .Set("log", page.part<ActivityLog>().rows().Clone()));
}

}  // namespace

constexpr Page kAgentsPage = {kAgentsHost, &AgentsState, {}, nullptr,
                              [](PageHandler&, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                return std::make_unique<ActivityLog>(std::move(changed));
                              }};

}  // namespace wubble
