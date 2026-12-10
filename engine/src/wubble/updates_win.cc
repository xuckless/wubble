// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/updates.h"

#include <utility>

#include "base/functional/bind.h"
#include "chrome/browser/upgrade_detector/get_installed_version.h"
#include "components/version_info/version_info.h"

namespace wubble::updates {

// Windows keeps the running chrome.exe and the installer writes the new version beside it (new_chrome.exe, renamed on
// restart), so the installed version (the registry's `pv`, as Chrome's own poller reads it) differs from the running
// one. GetInstalledVersion reads on a thread pool task and replies on the caller's sequence.
void CheckReplaced(base::OnceCallback<void(bool)> reply) {
  GetInstalledVersion(base::BindOnce(
      [](base::OnceCallback<void(bool)> reply, InstalledAndCriticalVersion versions) {
        std::move(reply).Run(versions.installed_version.IsValid() &&
                             versions.installed_version != version_info::GetVersion());
      },
      std::move(reply)));
}

}  // namespace wubble::updates
