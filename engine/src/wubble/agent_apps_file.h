// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// What agent_apps.cc needs of the platform: agent_apps_posix.cc and agent_apps_win.cc.

#ifndef WUBBLE_AGENT_APPS_FILE_H_
#define WUBBLE_AGENT_APPS_FILE_H_

#include <string_view>

#include "base/files/file.h"
#include "base/files/file_path.h"

namespace wubble::agent_apps {

// A new file with exactly `mode` from its creation (POSIX; Windows has the folder's ACL), never wider, not even
// briefly, or an invalid file: one that is there already (a link too) is never opened.
base::File CreateNew(const base::FilePath& path, int mode);

// The mode a rewritten file keeps: an existing file's permissions (POSIX), else 0600. Windows keeps the folder's ACL.
int ModeOf(const base::FilePath& file);

// The relay's file name beside the browser.
std::string_view RelayFile();

// The user-data folder the relay opens unless told (crates/wubble-mcp's default profile).
base::FilePath RelayProfile();

}  // namespace wubble::agent_apps

#endif  // WUBBLE_AGENT_APPS_FILE_H_
