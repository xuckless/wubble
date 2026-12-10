// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/shell_view.h"

#include <utility>

#include "content/public/browser/page_navigator.h"
#include "content/public/common/drop_data.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/base/window_open_disposition.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace wubble {

ShellView::ShellView(Dropped dropped) : dropped_(std::move(dropped)) {}

ShellView::~ShellView() = default;

content::WebContents* ShellView::OpenURLFromTab(
    content::WebContents* source,
    const content::OpenURLParams& params,
    base::OnceCallback<void(content::NavigationHandle&)> navigation_handle_callback) {
  // A drop's navigation: a new tab from no page (Blink makes its initiator a unique opaque origin; with Chrome's
  // kOpenAllUrlsOrFilesOnDrop the rest of a drop's addresses come as background tabs).
  const bool new_tab = params.disposition == WindowOpenDisposition::NEW_FOREGROUND_TAB ||
                       params.disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
  if (params.is_renderer_initiated && new_tab && params.initiator_origin && params.initiator_origin->opaque()) {
    dropped_.Run(params.url, from_page_);
  }
  return nullptr;
}

bool ShellView::CanDragEnter(content::WebContents* source,
                             const content::DropData& data,
                             blink::DragOperationsMask operations_allowed) {
  from_page_ = data.did_originate_from_renderer;
  return true;
}

BEGIN_METADATA(ShellView)
END_METADATA

}  // namespace wubble
