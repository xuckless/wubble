// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's frame on Linux (frame.h). The move is ported from Ardia v0.2.50,
// engine/ardiacore-linux/src/ardia/linux/ac_linux_window_caption.cc (StartCaptionMove), Copyright 2026 Mantra Patel,
// Apache-2.0.

#include "wubble/frame.h"

#include <utility>

#include "base/nix/xdg_util.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "chrome/browser/ui/views/frame/browser_widget.h"
#include "ui/aura/client/screen_position_client.h"
#include "ui/aura/env.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/hit_test.h"
#include "ui/gfx/geometry/point.h"
#include "ui/platform_window/platform_window.h"
#include "ui/platform_window/wm/wm_move_resize_handler.h"
#include "ui/views/widget/desktop_aura/desktop_window_tree_host_platform.h"
#include "ui/views/widget/widget.h"

namespace wubble {

void InstallFrameHooks() {}

// Square while tiled or without a compositing window manager (no transparent corners to round into).
float WindowRadius(const BrowserView& view, float design) {
  const bool tiled = view.browser_widget() && view.browser_widget()->tiled();
  return views::Widget::IsWindowCompositingSupported() && !tiled ? design : 0;
}

// The window manager moves it (xdg_toplevel.move on Wayland, _NET_WM_MOVERESIZE on X11), from the pointer's place in
// the screen's pixels.
bool MoveWithPointer(views::Widget& widget) {
  if (!aura::Env::GetInstance()->IsMouseButtonDown()) {
    return false;
  }
  aura::Window* root = widget.GetNativeWindow()->GetRootWindow();
  views::DesktopWindowTreeHostPlatform* desktop =
      root ? views::DesktopWindowTreeHostPlatform::GetHostForWidget(root->GetHost()->GetAcceleratedWidget()) : nullptr;
  ui::PlatformWindow* platform = desktop ? desktop->platform_window() : nullptr;
  ui::WmMoveResizeHandler* mover = platform ? ui::GetWmMoveResizeHandler(*platform) : nullptr;
  if (!mover) {
    return false;
  }
  gfx::Point location = aura::Env::GetInstance()->last_mouse_location();
  if (aura::client::ScreenPositionClient* screen = aura::client::GetScreenPositionClient(root)) {
    screen->ConvertPointFromScreen(root, &location);
  }
  desktop->ConvertDIPToScreenInPixels(&location);
  mover->DispatchHostWindowDragMovement(HTCAPTION, location);
  return true;
}

// The shell draws its own lights.
void PlaceLights(views::Widget&, const gfx::Rect&) {}

std::optional<std::string> LaunchTokenOf(const base::CommandLine& command_line) {
  // As stock: the token the launch handed over, unless its command line gives one.
  std::optional<std::string> token = base::nix::TakeXdgActivationToken();
  if (std::optional<std::string> given = base::nix::GetXdgActivationTokenFromCommandLine(command_line)) {
    token = std::move(given);
  }
  return token;
}

// The startup_id field exists only on Linux in BrowserWindowCreateParams.
void SetStartupId(BrowserWindowCreateParams& params, std::string token) {
  params.startup_id = std::move(token);
}

}  // namespace wubble
