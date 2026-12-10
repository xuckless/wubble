// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <string_view>
#include <utility>

#include "base/files/file_util.h"
#include "base/files/scoped_file.h"
#include "base/posix/eintr_wrapper.h"
#include "wubble/agent_apps_file.h"
#include "wubble/paths.h"

namespace wubble::agent_apps {

// A new file with exactly `mode` from its creation (never wider, not even briefly; the umask may only narrow it, so it
// is set again), or an invalid file: one that is there already is never opened.
base::File CreateNew(const base::FilePath& path, int mode) {
  base::ScopedFD fd(HANDLE_EINTR(open(path.value().c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, mode)));
  if (!fd.is_valid() || fchmod(fd.get(), static_cast<mode_t>(mode)) != 0) {
    if (fd.is_valid()) {
      fd.reset();
      base::DeleteFile(path);
    }
    return base::File();
  }
  return base::File(std::move(fd));
}

int ModeOf(const base::FilePath& file) {
  int existing = 0;
  return base::GetPosixFilePermissions(file, &existing) ? existing & 0777 : 0600;
}

std::string_view RelayFile() {
  return "wubble-mcp";
}

base::FilePath RelayProfile() {
  return Under(base::GetHomeDir(), ".config/wubble");
}

}  // namespace wubble::agent_apps
