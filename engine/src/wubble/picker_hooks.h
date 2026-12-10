// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The `<select>` lists' hooks into Chromium (engine/patches/select-popups.patch), as //wubble/hooks.h's: function
// pointers defined in the Chromium file that calls them, set by //wubble/pickers.cc while wubble hosts, unset (stock
// Chrome: Blink draws its own list) under --wubble-stock. Apart from hooks.h so content/ includes nothing of chrome/.

#ifndef WUBBLE_PICKER_HOOKS_H_
#define WUBBLE_PICKER_HOOKS_H_

#include <vector>

#include "mojo/public/cpp/bindings/pending_remote.h"
#include "third_party/blink/public/mojom/choosers/popup_menu.mojom.h"
#include "ui/gfx/geometry/rect.h"

namespace content {
class RenderFrameHost;
class WebContents;
}  // namespace content

// Whether //wubble draws the `<select>` lists of `contents`' pages (a tab of a window it draws): Blink then hands them
// to the browser (an external popup menu, as on macOS) instead of drawing its own list. Asked as Chrome computes
// `contents`' web preferences and after each of its navigations. Defined in
// chrome/browser/chrome_content_browser_client.cc.
extern bool (*g_wubble_select_lists)(content::WebContents* contents);

// A page in `frame` opens its `<select>` list: `items` (the options, group labels and dividers Blink lists; the chosen
// option checked), hanging from the field at `bounds` (DIPs in the page's view). //wubble answers `client` once,
// DidAcceptIndices or DidCancel. Defined in content/browser/web_contents/web_contents_view_aura.cc; unset, the list
// is cancelled.
extern void (*g_wubble_select_list)(content::RenderFrameHost* frame,
                                    mojo::PendingRemote<blink::mojom::PopupMenuClient> client,
                                    const gfx::Rect& bounds,
                                    std::vector<blink::mojom::MenuItemPtr> items);

#endif  // WUBBLE_PICKER_HOOKS_H_
