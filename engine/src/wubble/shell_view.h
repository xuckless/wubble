// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The shell's WebView (BOTTOM and TOP, WubbleHostView::AddSurface): a link or a file dropped on it, from another app or
// from a page, opens as a new row, as 0.6.6 opened a drop on its sidebar (tag v0.6.6, crates/wubble-core/src/dnd.rs and
// crates/wubble/src/host/drag.rs) and Chrome's tab strip opens one (BrowserRootView::OnPerformDrop). Blink opens a drop
// no page took in a new foreground tab (DragController::PerformDrop: kNavigationPolicyNewForegroundTab, an opaque
// initiator), so it reaches this delegate's OpenURLFromTab; the shell's own navigations carry its origin and stay out.
// Blink cannot tell a drag from a page from one from another app; the browser can, as the drag enters
// (DropData::did_originate_from_renderer: Chrome marks the data a renderer gives), and the host opens fewer schemes
// from a page (Droppable, store.h).

#ifndef WUBBLE_SHELL_VIEW_H_
#define WUBBLE_SHELL_VIEW_H_

#include "base/functional/callback.h"
#include "third_party/blink/public/common/page/drag_operation.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/views/controls/webview/webview.h"

class GURL;

namespace content {
class NavigationHandle;
class WebContents;
struct DropData;
struct OpenURLParams;
}  // namespace content

namespace wubble {

class ShellView : public views::WebView {
  METADATA_HEADER(ShellView, views::WebView)

 public:
  // `dropped` hears each address a drop asks to open, and whether a page's drag carried it.
  using Dropped = base::RepeatingCallback<void(const GURL& url, bool from_page)>;
  explicit ShellView(Dropped dropped);
  ShellView(const ShellView&) = delete;
  ShellView& operator=(const ShellView&) = delete;
  ~ShellView() override;

  // content::WebContentsDelegate:
  content::WebContents* OpenURLFromTab(
      content::WebContents* source,
      const content::OpenURLParams& params,
      base::OnceCallback<void(content::NavigationHandle&)> navigation_handle_callback) override;
  bool CanDragEnter(content::WebContents* source,
                    const content::DropData& data,
                    blink::DragOperationsMask operations_allowed) override;

 private:
  Dropped dropped_;
  // Whether the drag over the shell came from a page; a page's until a drag says otherwise.
  bool from_page_ = true;
};

}  // namespace wubble

#endif  // WUBBLE_SHELL_VIEW_H_
