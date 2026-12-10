// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's frame on Windows (frame.h, engine/patches/win-borderless-frame.patch). Not compiled on Linux: written
// against Chromium 159's Windows headers, first built by the Windows cross-build.

#include "wubble/frame.h"

#include <windows.h>

#include "chrome/browser/ui/views/frame/browser_view.h"
#include "ui/aura/env.h"
#include "ui/base/hit_test.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/views/widget/widget.h"
#include "ui/views/win/hwnd_util.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"

namespace wubble {

void InstallFrameHooks() {
  g_wubble_maximize_button = [](const BrowserView* view) {
    WubbleHostView* host = view ? WubbleHostView::ForBrowser(view->browser()) : nullptr;
    return host ? host->MaximizeButton() : gfx::Rect();
  };
}

// DWM rounds the window (Windows 11's ~8 px; owner, 2026-12-10) and Windows 10 is square: nothing for the host.
float WindowRadius(const BrowserView&, float) {
  return 0;
}

// As a press on a title bar: Windows' own move loop (SC_MOVE from the caption, as Chrome's
// HWNDMessageHandler::RunMoveLoop sends it), which keeps Aero Snap, the snap bar at the top edge and shaking. Posted,
// so the loop runs from the message loop rather than inside the shell's op.
bool MoveWithPointer(views::Widget& widget) {
  const HWND hwnd = views::HWNDForWidget(&widget);
  POINT cursor;
  if (!hwnd || !aura::Env::GetInstance()->IsMouseButtonDown() || !::GetCursorPos(&cursor)) {
    return false;
  }
  ::ReleaseCapture();
  return ::PostMessage(hwnd, WM_SYSCOMMAND, SC_MOVE | HTCAPTION, MAKELPARAM(cursor.x, cursor.y));
}

// The shell draws its own lights (Windows' frame answers on its maximize light: InstallFrameHooks).
void PlaceLights(views::Widget&, const gfx::Rect&) {}

// Windows has no launch activation token and no startup id.
std::optional<std::string> LaunchTokenOf(const base::CommandLine&) {
  return std::nullopt;
}

void SetStartupId(BrowserWindowCreateParams&, std::string) {}

}  // namespace wubble
