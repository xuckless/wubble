// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Agent sessions (docs/decisions.md "Agent hosting"). While a profile's store says so (Effect::Hosting, the setting
// Settings > Agents (MCP) > Host wubble's MCP server), Chrome's own remote debugging server listens on one Unix socket in
// the user-data directory (kSocketName, mode 0600, every peer of another uid dropped at accept) in Chrome's approval
// mode: each connection waits for the user's answer in wubble's sheet (Action::AgentAsked, Surface::AgentSheet, in the
// last active window; Chrome's "Allow remote debugging?" dialog where no wubble window can ask), and Chrome's infobar
// shows while one is open. No TCP port, no /json listing. The agent app's side is the relay (crates/wubble-mcp, `wubble-mcp`): MCP on
// stdio, DevTools' protocol on this socket. A tab DevTools' Target.createTarget opens meanwhile is an agent's
// (TabOpened {agent}: the Agent space), and agent tabs stay awake while a connection is open (AgentConnection); any tab
// a DevTools client is attached to stays awake (TabBusy DevTools) and drawn (WubbleHostView::Place).

#ifndef WUBBLE_AGENTS_H_
#define WUBBLE_AGENTS_H_

#include <cstdint>
#include <optional>

#include "base/auto_reset.h"
#include "base/callback_list.h"
#include "base/files/file_path.h"
#include "base/values.h"

class Profile;

namespace wubble::agents {

// The socket's name in the user-data directory; the relay finds it there.
inline constexpr char kSocketName[] = "mcp.sock";

// Installs the hooks and the DevTools observer; from wubble::Start.
void Start();

// `profile`'s store asks to host (`on`) or not (Effect::Hosting). The server runs while any profile asks: it serves the
// whole browser, as DevTools does. `profile` is only a key here, never read.
void SetHosting(const Profile* profile, bool on);

// The profile manager goes: the server stops while profiles still live (DevTools reads them as it stops), for good.
void Shutdown();

// Whether the tab Chrome inserts now is an agent session's (Target.createTarget while hosting).
bool Opening();

// The user answered connection `ask` in its sheet (Effect::AnswerAgent): it goes through (`allow`) or is refused.
void Answer(int64_t ask, bool allow);

// Settings shows: looks for the agent apps here (again), off the UI thread, and runs `changed` once Info has them,
// while the subscription lives.
base::CallbackListSubscription Look(base::RepeatingClosure changed);

// What Settings > Agents (MCP) shows beside the store's switch (pages.cc SettingsState): {status, command, entry, apps:
// [{id, name, file, found}]}, `on` being the store's setting. Reads which agent apps' folders exist (no file's content).
base::Value Info(bool on);

}  // namespace wubble::agents

#endif  // WUBBLE_AGENTS_H_
