// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's input before Chrome has it, one body per platform: input_aura.cc (Linux, Windows: Aura's window
// targeter, event rewriter and cursor client) and input_mac.mm (AppKit's hitTest:, a local NSEvent monitor and
// NSCursor). The host decides (TopTakes, Intercept, autoscroll's end); this says how the platform asks it.
// Views' own targeting (views::ViewTargeter) is not enough on either: a WebContents' native view sits above the views
// in its window's native stack (an aura::Window, an NSView), and the platform hit-tests those before views do.

#ifndef WUBBLE_INPUT_H_
#define WUBBLE_INPUT_H_

#include <memory>

#include "base/functional/callback.h"
#include "ui/gfx/native_ui_types.h"

namespace gfx {
class Point;
}  // namespace gfx

namespace ui {
class Event;
}  // namespace ui

namespace views {
class NativeViewHost;
class Widget;
}  // namespace views

namespace wubble {

// Where `holder`'s native view (a WebContents' view) does not take a point (`takes` false; the point in `holder`), the
// pointer, wheel and trackpad events there go to the native views under it. Call it again as `holder` gets a native
// view anew (a new renderer).
void PassThrough(views::NativeViewHost& holder, base::RepeatingCallback<bool(const gfx::Point&)> takes);

// What the window does with an event before anything in it has it.
enum class Verdict {
  kPass,
  kDrop,
  // dropped now and kept, in order, for Interceptor::Replay
  kHold,
};

// Asks the host about each key and mouse-button event of one window before the window has it (before its input method,
// its focus and its accelerators). Other events may pass unasked: trackpad swipes, pinches and wheel phases are
// Chromium's and never reach `decide` on macOS.
class Interceptor {
 public:
  using Decide = base::RepeatingCallback<Verdict(const ui::Event&)>;

  // Until the result is gone.
  static std::unique_ptr<Interceptor> Watch(views::Widget& widget, Decide decide);

  virtual ~Interceptor() = default;

  // Sends the held events through the window again, in order, as if typed now: each is decided again, so one that makes
  // the host hold holds the ones after it. Stops if the interceptor goes meanwhile.
  virtual void Replay() = 0;
};

// Shows the pointer cursor over `view`'s window now, until the next pointer move asks the page for its own.
void ShowPointer(gfx::NativeView view);

}  // namespace wubble

#endif  // WUBBLE_INPUT_H_
