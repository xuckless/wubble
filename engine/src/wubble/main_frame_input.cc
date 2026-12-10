// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/main_frame_input.h"

#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"

namespace wubble {

MainFrameInput::MainFrameInput(content::WebContents* contents,
                               content::RenderWidgetHost::InputEventObserver& observer)
    : content::WebContentsObserver(contents), observer_(observer) {
  Follow(contents->GetPrimaryMainFrame()->GetRenderWidgetHost());
}

MainFrameInput::~MainFrameInput() {
  Follow(nullptr);
}

void MainFrameInput::Follow(content::RenderWidgetHost* widget) {
  if (widget_) {
    widget_->RemoveInputEventObserver(&*observer_);
    widget_->RemoveObserver(this);
  }
  widget_ = widget;
  if (widget_) {
    widget_->AddInputEventObserver(&*observer_);
    widget_->AddObserver(this);
  }
}

void MainFrameInput::RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) {
  if (new_host && new_host->IsInPrimaryMainFrame()) {
    Follow(new_host->GetRenderWidgetHost());
  }
}

void MainFrameInput::RenderWidgetHostDestroyed(content::RenderWidgetHost* widget) {
  if (widget == widget_) {
    Follow(nullptr);
  }
}

}  // namespace wubble
