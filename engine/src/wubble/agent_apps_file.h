// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// What agent_apps.cc needs from the OS beyond Chromium's portable file API: the platform seam, agent_apps_file_posix.cc
// and agent_apps_file_win.cc.

#ifndef WUBBLE_AGENT_APPS_FILE_H_
#define WUBBLE_AGENT_APPS_FILE_H_

#include "base/files/file.h"
#include "base/files/file_path.h"

namespace wubble::agent_apps {

// A new file with exactly `mode` (a POSIX mode; Windows has none and inherits the folder's ACL) from its creation, never
// wider, not even briefly; or an invalid file. One that is there already, or a link, is never opened.
base::File CreateNew(const base::FilePath& path, int mode);

// The mode a rewritten `path` keeps: its own (POSIX), else 0600.
int ModeOf(const base::FilePath& path);

// Where the relay (crates/wubble-mcp) looks for the profile when told nothing: its default user-data directory.
base::FilePath RelayDefaultProfile();

// The relay's file name beside the browser.
base::FilePath RelayName();

}  // namespace wubble::agent_apps

#endif  // WUBBLE_AGENT_APPS_FILE_H_
