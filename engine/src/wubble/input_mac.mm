// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// input.h on macOS, where there is no Aura and AppKit routes the events:
// - PassThrough: NSWindow sends a mouse, wheel or gesture event to -[contentView hitTest:]; BridgedContentView asks
//   views, and where views name a NativeViewHost it walks its subviews front to back (-[NSView hitTest:]), the first
//   non-nil one taking it. The holder's view answers nil where `takes` says no, so the view under it (the page's) has
//   the event; RenderWidgetHostViewCocoa's shouldIgnoreMouseEvent: hit-tests the same way for moves and enters.
//   hitTest: is added to the view's class once (over the one it inherits) and asks each view's own `takes`, kept on it
//   as an associated object; a view without one answers as before. The runtime method is mirrored from Chromium's
//   components/remote_cocoa/app_shim/override_ns_next_step_frame_hit_test.mm (Copyright 2025 The Chromium Authors,
//   BSD-3-Clause).
// - Interceptor: a local NSEvent monitor on the window's key and mouse-button events (they pass -[NSApplication
//   sendEvent:] before the window, its first responder and its key equivalents have them); held events are sent again
//   through -[NSApplication sendEvent:], which runs the monitor again. Mirrored from Chromium's
//   ui/views/event_monitor_mac.mm (EventMonitorMac, Copyright 2016 The Chromium Authors, BSD-3-Clause). The mask leaves
//   out swipe, magnify, smart magnify, rotate, pressure and scroll-wheel events: the trackpad's history swipe and pinch
//   stay Chromium's (HistorySwiper, RenderWidgetHostViewMac).
// - ShowPointer: NSCursor's arrow, set now; NativeWidgetMac::SetCursor only changes the content view's cursor rects,
//   which the page's view covers.

#include "wubble/input.h"

#import <AppKit/AppKit.h>
#import <objc/runtime.h>

#include <memory>
#include <utility>

#include "base/apple/owned_objc.h"
#include "base/memory/weak_ptr.h"
#include "base/numerics/safe_conversions.h"
#include "ui/events/event.h"
#include "ui/events/event_utils.h"
#include "ui/gfx/geometry/point.h"
#include "ui/views/controls/native/native_view_host.h"
#include "ui/views/widget/widget.h"

namespace wubble {

namespace {

// On a view: its `takes` (a block); on a class: that its hitTest: asks it.
char kTakesKey;
char kHookedKey;

using Takes = bool (^)(const gfx::Point&);

// Adds hitTest: to `cls` once, over what it has or inherits.
void HookHitTest(Class cls) {
  if (objc_getAssociatedObject(cls, &kHookedKey)) {
    return;
  }
  objc_setAssociatedObject(cls, &kHookedKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  const SEL selector = @selector(hitTest:);
  const Method method = class_getInstanceMethod(cls, selector);
  using Imp = NSView* (*)(id, SEL, NSPoint);
  const Imp before = reinterpret_cast<Imp>(method_getImplementation(method));
  const IMP hooked = imp_implementationWithBlock(^NSView*(NSView* view, NSPoint point) {
    NSView* hit = before(view, selector, point);
    const Takes takes = objc_getAssociatedObject(view, &kTakesKey);
    if (!hit || !takes) {
      return hit;
    }
    // `point` is in the superview; views count from the top left
    const NSPoint local = [view convertPoint:point fromView:view.superview];
    const CGFloat y = view.flipped ? local.y : NSHeight(view.bounds) - local.y;
    return takes(gfx::Point(base::ClampFloor(local.x), base::ClampFloor(y))) ? hit : nil;
  });
  class_replaceMethod(cls, selector, hooked, method_getTypeEncoding(method));
}

class MacInterceptor : public Interceptor {
 public:
  MacInterceptor(views::Widget& widget, Decide decide) : decide_(std::move(decide)) {
    NSWindow* window = widget.GetNativeWindow().GetNativeNSWindow();
    // keys (modifiers too, for their order) and button presses; never a gesture or a wheel phase
    static constexpr NSEventMask kMask = NSEventMaskKeyDown | NSEventMaskKeyUp | NSEventMaskFlagsChanged |
                                         NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp |
                                         NSEventMaskRightMouseDown | NSEventMaskRightMouseUp |
                                         NSEventMaskOtherMouseDown | NSEventMaskOtherMouseUp;
    // the window is held until the monitor goes, as EventMonitorMac holds its target
    const base::WeakPtr<MacInterceptor> alive = weak_factory_.GetWeakPtr();
    monitor_ = [NSEvent addLocalMonitorForEventsMatchingMask:kMask
                                                     handler:^NSEvent*(NSEvent* event) {
                                                       if (!alive || event.window != window) {
                                                         return event;
                                                       }
                                                       return alive->Decided(event);
                                                     }];
  }

  ~MacInterceptor() override { [NSEvent removeMonitor:monitor_]; }

  void Replay() override {
    NSArray<NSEvent*>* held = held_;
    held_ = [NSMutableArray array];
    const base::WeakPtr<MacInterceptor> alive = weak_factory_.GetWeakPtr();
    for (NSEvent* event in held) {
      if (!alive) {
        return;
      }
      [NSApp sendEvent:event];
    }
  }

 private:
  // The event on to the window, or nil.
  NSEvent* Decided(NSEvent* event) {
    const std::unique_ptr<ui::Event> ui_event = ui::EventFromNative(base::apple::OwnedNSEvent(event));
    if (!ui_event) {
      return event;
    }
    const Verdict verdict = decide_.Run(*ui_event);
    if (verdict == Verdict::kPass) {
      return event;
    }
    if (verdict == Verdict::kHold) {
      [held_ addObject:event];
    }
    return nil;
  }

  Decide decide_;
  NSMutableArray<NSEvent*>* held_ = [NSMutableArray array];
  id monitor_ = nil;
  base::WeakPtrFactory<MacInterceptor> weak_factory_{this};
};

}  // namespace

void PassThrough(views::NativeViewHost& holder, base::RepeatingCallback<bool(const gfx::Point&)> takes) {
  NSView* view = holder.native_view().GetNativeNSView();
  if (!view) {
    return;
  }
  HookHitTest([view class]);
  const Takes block = ^bool(const gfx::Point& point) {
    return takes.Run(point);
  };
  objc_setAssociatedObject(view, &kTakesKey, block, OBJC_ASSOCIATION_COPY_NONATOMIC);
}

std::unique_ptr<Interceptor> Interceptor::Watch(views::Widget& widget, Decide decide) {
  return std::make_unique<MacInterceptor>(widget, std::move(decide));
}

void ShowPointer(gfx::NativeView) {
  [NSCursor.arrowCursor set];
}

}  // namespace wubble
