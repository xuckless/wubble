// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Wubble's entry in the agent apps' MCP files (wubble 0.6.6's host/harness.rs, on wubble-core's harness.rs: which apps
// are here, what each file's entry would be, the ownership rule). The store decides (Effect::McpApps: hosting turned on
// or off, a start with it on, Settings' Add and Remove on one app); this reads and writes the files, off the UI thread:
// a backup beside a file before wubble's first write to it (kept, never overwritten), the new text written whole and
// replaced atomically, with the original's mode (0600 for a new file) from its creation, a symlink written at its
// target, and nothing written when the file changed since it was read. What wubble owns afterwards goes back to the
// store (Action::AgentAppRecorded).

#ifndef WUBBLE_AGENT_APPS_H_
#define WUBBLE_AGENT_APPS_H_

#include <optional>
#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/values.h"

class Profile;

namespace wubble::agent_apps {

// An agent app found on this computer.
struct App {
  std::string id, name;
  // Whether wubble writes its file (its format is verified); an app it does not write is offered an entry to copy.
  bool writable = false;
  base::FilePath file;
  // Wubble's entry in its file now, if it has one; `error` when the file does not parse or cannot be read.
  std::optional<base::Value> entry;
  std::string error;
};

// The apps found here, in the table's order (wubble-core's HARNESSES), with their files read: blocking, so not on the
// UI thread.
std::vector<App> Scan();

// The relay's command as an app starts it: the relay beside the browser, else the npm launcher; `--profile` when the
// user-data directory is not the default. Blocking.
std::vector<std::string> Command();

// Effect::McpApps: runs on the thread pool, then tells `profile`'s store what wubble owns (Action::AgentAppRecorded) and
// has Settings read the files again.
void Apply(Profile* profile, const base::DictValue& effect);

// Why the last attempt at app `id`'s file left it as it is; empty when it went through.
std::string Note(const std::string& id);

}  // namespace wubble::agent_apps

#endif  // WUBBLE_AGENT_APPS_H_
