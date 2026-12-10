// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/updates.h"

namespace wubble::updates {

// Windows keeps the running chrome.exe and the installer writes new_chrome.exe: the answer is installed version against
// running version (lane win-services). Nothing is claimed until then.
bool Replaced() {
  return false;
}

}  // namespace wubble::updates
