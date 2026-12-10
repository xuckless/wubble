// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// agent_apps_file.h on Windows. The new file inherits its folder's ACL (the user's own under the user's profile);
// FLAG_CREATE fails on a file that is there, a link too. Lane win-agents checks the ACL reasoning by hand.

#include <string_view>
#include <utility>

#include "base/base_paths.h"
#include "base/files/file_util.h"
#include "base/path_service.h"
#include "wubble/agent_apps_file.h"

namespace wubble::agent_apps {

base::File CreateNew(const base::FilePath& path, int) {
  base::File file(path, base::File::FLAG_CREATE | base::File::FLAG_WRITE);
  return file.IsValid() ? std::move(file) : base::File();
}

int ModeOf(const base::FilePath&) {
  return 0600;
}

std::string_view RelayFile() {
  return "wubble-mcp.exe";
}

// %LOCALAPPDATA%\Wubble\User Data, where chrome_paths puts the user data folder.
base::FilePath RelayProfile() {
  base::FilePath dir;
  base::PathService::Get(base::DIR_LOCAL_APP_DATA, &dir);
  return dir.Append(FILE_PATH_LITERAL("Wubble")).Append(FILE_PATH_LITERAL("User Data"));
}

}  // namespace wubble::agent_apps
