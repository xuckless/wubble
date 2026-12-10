// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's frame on macOS (frame.h, engine/patches/mac-frame.patch): a titled window with a full-size content
// view, whose corners, shadow and window buttons stay macOS's own. Not compiled on Linux: written against Chromium
// 159's macOS sources, first built on the Mac.

#include "wubble/frame.h"

#import <AppKit/AppKit.h>

#include "base/apple/foundation_util.h"
#import "components/remote_cocoa/app_shim/browser_native_widget_window_mac.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/views/widget/widget.h"

namespace wubble {

void InstallFrameHooks() {}

// macOS rounds the window itself, with its shadow: nothing for the host.
float WindowRadius(const BrowserView&, float) {
  return 0;
}

// AppKit's own move (performWindowDragWithEvent:, as Chrome's frame view starts it from a press on its background), which
// keeps macOS's snapping to the screen's edges and tiling. The shell asks once the pointer has travelled, from a message
// of its page, so the event AppKit last handled is seldom the press: a left-button press at the pointer stands in for
// it, as tao (tauri-apps/tao, MIT or Apache-2.0) does for a drag a webview asks for. Sent from the run loop, as Windows'
// move is posted, so the drag runs after the shell's op returns.
bool MoveWithPointer(views::Widget& widget) {
  NSWindow* window = widget.GetNativeWindow().GetNativeNSWindow();
  if (!window || !(NSEvent.pressedMouseButtons & 1)) {
    return false;
  }
  NSEvent* press = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
                                      location:window.mouseLocationOutsideOfEventStream
                                 modifierFlags:NSEvent.modifierFlags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:1
                                      pressure:1];
  [window performSelector:@selector(performWindowDragWithEvent:) withObject:press afterDelay:0];
  return true;
}

// macOS's own close, minimize and zoom buttons go to the shell's box (mac-frame.patch: centred in it, hidden while it is
// empty). A window in an app shim's process has no NSWindow here and keeps its buttons where they are.
void PlaceLights(views::Widget& widget, const gfx::Rect& box) {
  [base::apple::ObjCCast<BrowserNativeWidgetWindow>(widget.GetNativeWindow().GetNativeNSWindow())
      setWubbleLights:box.ToCGRect()];
}

// macOS has no launch activation token and no startup id.
std::optional<std::string> LaunchTokenOf(const base::CommandLine&) {
  return std::nullopt;
}

void SetStartupId(BrowserWindowCreateParams&, std::string) {}

}  // namespace wubble
