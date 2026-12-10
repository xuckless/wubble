// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// window_platform.h on Windows. The drag is lane win-frame's (ReleaseCapture, then WM_NCLBUTTONDOWN with HTCAPTION to
// the window's HWND: the system's move loop, which keeps Aero Snap); nothing moves until then.

#include "wubble/window_platform.h"

namespace wubble {

bool StartWindowDrag(views::Widget*) {
  return false;
}

std::optional<std::string> LaunchTokenOf(const base::CommandLine&) {
  return std::nullopt;
}

void SetStartupId(BrowserWindowCreateParams&, std::string) {}

}  // namespace wubble
