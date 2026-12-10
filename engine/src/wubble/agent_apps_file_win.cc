// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See agent_apps_file.h. Windows has no mode to set: a file made here inherits its folder's ACL (an app's config folder
// under the user's profile: the user's alone), and FLAG_CREATE (CREATE_NEW) fails on any existing file, link included.
// Not compiled or run: the lane that wrote it had no Windows toolchain.

#include "wubble/agent_apps_file.h"

#include "base/files/file_util.h"
#include "base/path_service.h"
#include "base/base_paths_win.h"

namespace wubble::agent_apps {

base::File CreateNew(const base::FilePath& path, int) {
  return base::File(path, base::File::FLAG_CREATE | base::File::FLAG_WRITE);
}

int ModeOf(const base::FilePath&) {
  return 0600;
}

// chrome_paths_win.cc: %LOCALAPPDATA%\<product>\User Data, the product being Wubble (win-branding.patch).
base::FilePath RelayDefaultProfile() {
  base::FilePath local;
  base::PathService::Get(base::DIR_LOCAL_APP_DATA, &local);
  return local.Append(FILE_PATH_LITERAL("Wubble")).Append(FILE_PATH_LITERAL("User Data"));
}

base::FilePath RelayName() {
  return base::FilePath(FILE_PATH_LITERAL("wubble-mcp.exe"));
}

}  // namespace wubble::agent_apps
