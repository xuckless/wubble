// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// updates_linux.cc's check on macOS: an update replaces the whole Wubble.app (a new bundle moved over the old one), so
// the program file at wubble's path is another file than the one running. macOS has no /proc/self/exe; the kernel names
// the file a mapped region comes from instead (proc_pidinfo PROC_PIDREGIONPATHINFO), and the main executable's Mach-O
// header is mapped from the running file whatever became of its name. Not compiled or run: the lane that wrote it had no
// Mac.

#include "wubble/updates.h"

#include <libproc.h>
#include <mach-o/dyld.h>
#include <sys/proc_info.h>
#include <unistd.h>

#include <cstdint>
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

// Whether the file at wubble's path is another than the one running: an update put a new Wubble.app there. Blocking.
bool Replaced() {
  base::FilePath exe;
  if (!base::PathService::Get(base::FILE_EXE, &exe)) {
    return false;
  }
  proc_regionwithpathinfo running = {};
  const uint64_t header = reinterpret_cast<uintptr_t>(_dyld_get_image_header(0));
  base::stat_wrapper_t on_disk;
  constexpr int kSize = sizeof(running);
  return proc_pidinfo(getpid(), PROC_PIDREGIONPATHINFO, header, &running, kSize) == kSize &&
         base::File::Stat(exe, &on_disk) == 0 &&
         (running.prp_vip.vip_vi.vi_stat.vst_ino != static_cast<uint64_t>(on_disk.st_ino) ||
          running.prp_vip.vip_vi.vi_stat.vst_dev != static_cast<uint32_t>(on_disk.st_dev));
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
