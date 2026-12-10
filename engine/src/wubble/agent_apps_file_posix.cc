// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// See agent_apps_file.h. Ported from wubble 0.6.6's crates/wubble/src/host/harness.rs (write_file).

#include "wubble/agent_apps_file.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <utility>

#include "base/files/file_util.h"
#include "base/files/scoped_file.h"
#include "base/posix/eintr_wrapper.h"

namespace wubble::agent_apps {

// The umask may only narrow the mode `open` makes, so it is set again.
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

int ModeOf(const base::FilePath& path) {
  int existing = 0;
  return base::GetPosixFilePermissions(path, &existing) ? (existing & 0777) : 0600;
}

base::FilePath RelayDefaultProfile() {
  return base::GetHomeDir().Append(".config/wubble");
}

base::FilePath RelayName() {
  return base::FilePath("wubble-mcp");
}

}  // namespace wubble::agent_apps
