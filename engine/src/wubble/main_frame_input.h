// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The input events of a page's main frame (its RenderWidgetHost's), for a host part that watches the pointer or keys
// over the page (PageVideo, PageTools). The widget is followed to the new one as a navigation swaps the main frame's,
// and dropped as it goes. A frame's deletion says nothing of it: a same-site subframe has the main frame's widget,
// and pages remove such frames as they load (YouTube an about:blank one), which once left the video controls deaf.

#ifndef WUBBLE_MAIN_FRAME_INPUT_H_
#define WUBBLE_MAIN_FRAME_INPUT_H_

#include "base/memory/raw_ptr.h"
#include "base/memory/raw_ref.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_observer.h"
#include "content/public/browser/web_contents_observer.h"

namespace wubble {

class MainFrameInput : public content::WebContentsObserver, public content::RenderWidgetHostObserver {
 public:
  // `observer` hears `contents`' main frame's input events while this lives.
  MainFrameInput(content::WebContents* contents, content::RenderWidgetHost::InputEventObserver& observer);
  MainFrameInput(const MainFrameInput&) = delete;
  MainFrameInput& operator=(const MainFrameInput&) = delete;
  ~MainFrameInput() override;

 private:
  void Follow(content::RenderWidgetHost* widget);

  // content::WebContentsObserver:
  void RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) override;
  // content::RenderWidgetHostObserver:
  void RenderWidgetHostDestroyed(content::RenderWidgetHost* widget) override;

  raw_ref<content::RenderWidgetHost::InputEventObserver> observer_;
  raw_ptr<content::RenderWidgetHost> widget_ = nullptr;
};

}  // namespace wubble

#endif  // WUBBLE_MAIN_FRAME_INPUT_H_
