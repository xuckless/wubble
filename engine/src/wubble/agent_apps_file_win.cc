// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See agent_apps_file.h. Windows has no mode to set: a file made here inherits its folder's ACL (an app's config folder
// under the user's profile: the user's alone), and FLAG_CREATE (CREATE_NEW) fails on any existing file, link included.
// Not compiled or run: the lane that wrote it had no Windows toolchain.

#include "wubble/agent_apps_file.h"

#include "base/files/file_util.h"

namespace wubble::agent_apps {

base::File CreateNew(const base::FilePath& path, int) {
  return base::File(path, base::File::FLAG_CREATE | base::File::FLAG_WRITE);
}

int ModeOf(const base::FilePath&) {
  return 0600;
}

base::FilePath RelayName() {
  return base::FilePath(FILE_PATH_LITERAL("wubble-mcp.exe"));
}

}  // namespace wubble::agent_apps
