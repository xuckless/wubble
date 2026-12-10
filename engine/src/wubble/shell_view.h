// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The shell's WebView (BOTTOM and TOP, WubbleHostView::AddSurface): a link or a file dropped on it, from another app or
// from a page, opens as a new row, as 0.6.6 opened a drop on its sidebar (tag v0.6.6, crates/wubble-core/src/dnd.rs and
// crates/wubble/src/host/drag.rs) and Chrome's tab strip opens one (BrowserRootView::OnPerformDrop). Blink opens a drop
// no page took in a new foreground tab (DragController::PerformDrop: kNavigationPolicyNewForegroundTab, an opaque
// initiator), so it reaches this delegate's OpenURLFromTab; the shell's own navigations carry its origin and stay out.

#ifndef WUBBLE_SHELL_VIEW_H_
#define WUBBLE_SHELL_VIEW_H_

#include "base/functional/callback.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/views/controls/webview/webview.h"

class GURL;

namespace content {
class NavigationHandle;
class WebContents;
struct OpenURLParams;
}  // namespace content

namespace wubble {

class ShellView : public views::WebView {
  METADATA_HEADER(ShellView, views::WebView)

 public:
  // `dropped` hears each address a drop asks to open.
  explicit ShellView(base::RepeatingCallback<void(const GURL&)> dropped);
  ShellView(const ShellView&) = delete;
  ShellView& operator=(const ShellView&) = delete;
  ~ShellView() override;

  // content::WebContentsDelegate:
  content::WebContents* OpenURLFromTab(
      content::WebContents* source,
      const content::OpenURLParams& params,
      base::OnceCallback<void(content::NavigationHandle&)> navigation_handle_callback) override;

 private:
  base::RepeatingCallback<void(const GURL&)> dropped_;
};

}  // namespace wubble

#endif  // WUBBLE_SHELL_VIEW_H_
