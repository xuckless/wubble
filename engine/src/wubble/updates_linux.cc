// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/updates.h"

#include <sys/stat.h>

#include <string>
#include <string_view>
#include <utility>

#include "base/base_paths.h"
#include "base/files/file.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/location.h"
#include "base/path_service.h"
#include "base/task/thread_pool.h"

namespace wubble::updates {

namespace {

// The kernel's name for a running program whose path another file took since (what /proc/self/exe reads then).
constexpr std::string_view kDeleted = " (deleted)";

// Whether the file at wubble's path is another than the one running: a package manager put a new wubble there.
// /proc/self/exe is the running file whatever became of its name. Blocking.
bool Replaced() {
  base::FilePath exe;
  if (!base::PathService::Get(base::FILE_EXE, &exe)) {
    return false;
  }
  std::string path = exe.value();
  if (path.ends_with(kDeleted)) {
    path.erase(path.size() - kDeleted.size());
  }
  base::stat_wrapper_t running, on_disk;
  return base::File::Stat(base::FilePath("/proc/self/exe"), &running) == 0 &&
         base::File::Stat(base::FilePath(path), &on_disk) == 0 &&
         (running.st_ino != on_disk.st_ino || running.st_dev != on_disk.st_dev);
}

}  // namespace

// `Replaced`, off the UI thread.
void CheckReplaced(base::OnceCallback<void(bool)> reply) {
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE,
      {base::MayBlock(), base::TaskPriority::BEST_EFFORT, base::TaskShutdownBehavior::CONTINUE_ON_SHUTDOWN},
      base::BindOnce(&Replaced), std::move(reply));
}

}  // namespace wubble::updates
