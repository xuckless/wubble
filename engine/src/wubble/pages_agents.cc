// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-agent: wubble 0.6.6's Agent activity page (tag v0.6.6, pages.slint AgentLogPage), on what the
// store knows of agents now (docs/decisions.md "Agent hosting", "Agent tabs"): whether wubble hosts them
// (saved.agents.host), the agent apps connected now (session.connections) and the tabs their sessions opened
// (session.tabs with `agent`). Read only. 0.6.6's log of each call an agent made has no source here: sessions speak
// DevTools to Chrome over the socket and the relay (crates/wubble-mcp) keeps no log the browser can read.

#include <optional>
#include <string>
#include <utility>

#include "base/no_destructor.h"
#include "base/values.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

// {host, connections, tabs: [{title, url}]}.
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
                         .Set("tabs", std::move(tabs)));
}

}  // namespace

constexpr Page kAgentsPage = {kAgentsHost, &AgentsState, {}};

}  // namespace wubble
