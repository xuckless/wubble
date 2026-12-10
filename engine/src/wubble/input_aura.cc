// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// input.h on Aura (Linux, Windows): a window targeter on the holder's native view container, an event rewriter on the
// window's WindowTreeHost (the first thing an event meets, before the input method), the root window's cursor client.

#include "wubble/input.h"

#include <memory>
#include <tuple>
#include <utility>
#include <vector>

#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "ui/aura/client/cursor_client.h"
#include "ui/aura/window.h"
#include "ui/aura/window_targeter.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/cursor/cursor.h"
#include "ui/base/cursor/mojom/cursor_type.mojom-shared.h"
#include "ui/events/event.h"
#include "ui/events/event_rewriter.h"
#include "ui/events/event_source.h"
#include "ui/views/controls/native/native_view_host.h"
#include "ui/views/widget/widget.h"

namespace wubble {

namespace {

// An event the window does not take goes on to the windows under it. As Ardia's
// BrowserView::ShouldDescendIntoChildForEventHandling did with its shell's input regions.
class PassThroughTargeter : public aura::WindowTargeter {
 public:
  explicit PassThroughTargeter(base::RepeatingCallback<bool(const gfx::Point&)> takes) : takes_(std::move(takes)) {}

  bool SubtreeShouldBeExploredForEvent(aura::Window* window, const ui::LocatedEvent& event) override {
    return aura::WindowTargeter::SubtreeShouldBeExploredForEvent(window, event) &&
           takes_.Run(ConvertEventLocationToWindowCoordinates(window, event));
  }

 private:
  base::RepeatingCallback<bool(const gfx::Point&)> takes_;
};

class AuraInterceptor : public Interceptor, public ui::EventRewriter {
 public:
  AuraInterceptor(views::Widget& widget, Decide decide) : decide_(std::move(decide)) {
    observation_.Observe(widget.GetNativeWindow()->GetHost());
  }

  void Replay() override {
    const std::vector<std::unique_ptr<ui::Event>> held = std::exchange(held_, {});
    const base::WeakPtr<AuraInterceptor> alive = weak_factory_.GetWeakPtr();
    // through the window's rewriters again, this one first
    for (const std::unique_ptr<ui::Event>& event : held) {
      if (!alive || !observation_.IsObserving()) {
        return;
      }
      std::ignore = observation_.GetSource()->SendEventToSink(event.get());
    }
  }

  ui::EventDispatchDetails RewriteEvent(const ui::Event& event, const Continuation continuation) override {
    const Verdict verdict = decide_.Run(event);
    if (verdict == Verdict::kPass) {
      return SendEvent(continuation, &event);
    }
    if (verdict == Verdict::kHold) {
      held_.push_back(event.Clone());
    }
    return DiscardEvent(continuation);
  }

 private:
  Decide decide_;
  std::vector<std::unique_ptr<ui::Event>> held_;
  base::ScopedObservation<ui::EventSource, ui::EventRewriter> observation_{this};
  base::WeakPtrFactory<AuraInterceptor> weak_factory_{this};
};

}  // namespace

void PassThrough(views::NativeViewHost& holder, base::RepeatingCallback<bool(const gfx::Point&)> takes) {
  if (aura::Window* window = holder.GetNativeViewContainer()) {
    window->SetEventTargeter(std::make_unique<PassThroughTargeter>(std::move(takes)));
  }
}

std::unique_ptr<Interceptor> Interceptor::Watch(views::Widget& widget, Decide decide) {
  return std::make_unique<AuraInterceptor>(widget, std::move(decide));
}

void ShowPointer(gfx::NativeView view) {
  if (aura::Window* root = view->GetRootWindow()) {
    if (aura::client::CursorClient* client = aura::client::GetCursorClient(root)) {
      client->SetCursor(ui::Cursor(ui::mojom::CursorType::kPointer));
    }
  }
}

}  // namespace wubble
