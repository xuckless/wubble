// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Agent sessions (docs/decisions.md "Agent hosting"). While a profile's store says so (Effect::Hosting, the setting
// Settings > Agents (MCP) > Host wubble's MCP server), Chrome's own remote debugging server listens on one Unix socket in
// the user-data directory (kSocketName, mode 0600, every peer of another uid dropped at accept) in Chrome's approval
// mode: each connection waits for the user's answer in wubble's sheet (Action::AgentAsked, Surface::Sheet, in the
// last active window; Chrome's "Allow remote debugging?" dialog where no wubble window can ask), and Chrome's infobar
// shows while one is open. No TCP port, no /json listing. The agent app's side is the relay (crates/wubble-mcp, `wubble-mcp`): MCP on
// stdio, DevTools' protocol on this socket. A tab DevTools' Target.createTarget opens meanwhile is an agent's
// (TabOpened {agent}: the Agent space), and agent tabs stay awake while a connection is open (AgentConnection); any tab
// a DevTools client is attached to stays awake (TabBusy DevTools) and drawn (WubbleHostView::Place). The relay's
// fill_secret is wubble's own DevTools command, Wubble.fillSecret (engine/patches/agent-secrets.patch): the tab's site's
// saved login from Chrome's password store, filled by Chrome's password autofill once the user allows the site for the
// connection (Asking::Fill in the same sheet), into a field Chrome's password manager parsed as that part of a login
// form; the value never goes to the client, and from the command on that connection's sessions send only commands that
// cannot read a page's fields back to tabs on that host. request_more is Wubble.requestMore (Asking::MoreSites).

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
inline constexpr base::FilePath::CharType kSocketName[] = FILE_PATH_LITERAL("mcp.sock");

// Installs the hooks and the DevTools observer; from wubble::Start.
void Start();

// `profile`'s store asks to host (`on`) or not (Effect::Hosting). The server runs while any profile asks: it serves the
// whole browser, as DevTools does. `profile` is only a key here, never read.
void SetHosting(const Profile* profile, bool on);

// The profile manager goes: the server stops while profiles still live (DevTools reads them as it stops), for good.
void Shutdown();

// The kill switch (Effect::StopAgents): every connection ends and the server listens again, so an agent app may connect
// (and ask) anew; nothing while the server is not running.
void Stop();

// Whether the tab Chrome inserts now is an agent session's (Target.createTarget while hosting).
bool Opening();

// The user answered `ask` in its sheet (Effect::AnswerAgent): a connection goes through (`allow`) or is refused; a fill
// (Wubble.fillSecret) fills with saved login `login` of those it listed, and the connection may fill that login on the
// site again without asking, until it closes; a request_more (Wubble.requestMore) is answered.
void Answer(int64_t ask, bool allow, std::optional<size_t> login);

// Settings shows: looks for the agent apps here (again), off the UI thread, and runs `changed` once Info has them,
// while the subscription lives.
base::CallbackListSubscription Look(base::RepeatingClosure changed);

// Reads the agent apps' files again (agent_apps.h), off the UI thread, and runs the Look callbacks once Info has them.
void Rescan();

// What Settings > Agents (MCP) shows beside the store's switch (pages.cc SettingsState): {status, command, apps: [{id,
// name, file, writable, added, foreign, out, error}]}, `on` being the store's setting and `mcp_apps` its Saved::mcp_apps
// (what wubble wrote, the apps it was taken out of); the apps are those Look found: added is an entry wubble wrote,
// foreign one it did not and leaves alone, out an app the owner took wubble out of.
base::Value Info(bool on, const base::DictValue* mcp_apps);

}  // namespace wubble::agents

#endif  // WUBBLE_AGENTS_H_
