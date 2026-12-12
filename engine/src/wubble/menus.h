// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Chrome's context menus drawn by wubble, as wubble 0.6.6 drew the page's (tag v0.6.6, crates/wubble/src/menu.rs and
// the kit's PointMenu, crates/wubble-ui/ui/kit/controls/menu.slint): in a window wubble draws, a right-click's menu is
// Chrome's own model (RenderViewContextMenu, built as usual: extensions' items and icons, spellcheck, Inspect), taken
// from Chrome before its Views menu shows (g_wubble_context_menu, engine/patches/context-menu.patch) and shown as the
// store's menu (wubble-core tabmenu.rs Target::Chrome; TOP draws it with the tab menu, browser/tab-menu.tsx). The pick
// comes back as Effect::ChromeMenuDone and runs through the model, as Chrome's menu runs it.
//
// wubble's own UI (BOTTOM, TOP, a little window's bar, wubble's pages in tabs) never shows Chrome's page menu: an
// editable field there has the menu with Cut, Copy, Paste and Select All (0.6.6's field menu), with their keys, and
// anywhere else a right-click shows nothing (the tab rows and folders have their own menus, which the shell opens).
//
// The same path shows Chrome's other menus there (ShowMenu: an extension's, from its row in the extensions popover) and
// wubble's own menus of its UI (the sidebar's, the reload button's: ShowOwnMenu). The find bar is TOP's (find.h), so its
// field has TOP's field menu.

#ifndef WUBBLE_MENUS_H_
#define WUBBLE_MENUS_H_

#include <map>
#include <optional>
#include <string_view>

#include "base/containers/span.h"
#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/values.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect.h"

namespace content {
class WebContents;
}  // namespace content

namespace ui {
class MenuModel;
}  // namespace ui

namespace wubble {

class WubbleHostView;

// Installs the context-menu hooks (a right-click's menu, the find bar's field); from wubble::Start.
void StartMenus();

// A menu for the store to show: Chrome's model of it, and what its owner does around a pick.
struct MenuSource {
  base::WeakPtr<ui::MenuModel> model;
  // Only these of the model's commands (wubble's UI: a field's), or all.
  base::span<const int> only;
  // Each row with its key (a field's menu, wubble's own); a page's has none, as 0.6.6's had none.
  bool keys = false;
  // A glyph by command, where the model has no Chrome command (wubble's own rows).
  std::map<int, std::string_view> glyphs;
  // Before a pick runs, or null: the focus back where the menu was opened (TOP took it).
  base::OnceClosure focus;
  // Once, as the menu goes, picked or not, or null: Chrome's "menu closed". It may own the model, which lives till then.
  base::OnceClosure closed;
  // A page's `<select>` list (pickers.h): its field (the host's DIPs), which the list hangs from (the store's List),
  // its checked option lit. `at` is then the field's bottom-left corner.
  std::optional<gfx::Rect> field;
};

// Shows `source` as `host`'s menu out of `at` (the host's DIPs): the store opens it (Action::ChromeMenu) and its pick
// comes back as Effect::ChromeMenuDone. The window's menu before it closes unanswered. `page`: the page it is of, which
// it goes with (it goes with the window in any case).
void ShowMenu(WubbleHostView& host, gfx::Point at, MenuSource source, content::WebContents* page = nullptr);

// wubble's own menu `name` of its UI, as 0.6.6 had it: `sidebar` (a right-click on its empty glass) or `reload` (on
// the reload button), out of `at` (the host's DIPs); false for no such menu.
bool ShowOwnMenu(WubbleHostView& host, std::string_view name, gfx::Point at);

// Closes `host`'s menu if it still shows `model`, as a click away would (its owner ended: a page took its list back).
void CloseMenu(WubbleHostView& host, const ui::MenuModel& model);

// Closes `host`'s shown menu, if any, in the store and here (the window switched tabs under it: the menu
// was of the tab left behind, and `Forget` alone would leave its panel drawn over the new tab).
void CloseShownMenu(WubbleHostView& host);

// Effect::ChromeMenuDone {window, menu, item}: runs `item` of the window's Chrome menu `menu` (none: nothing), and
// closes it. A menu another one replaced is gone already, and its answer does nothing.
void ChromeMenuDone(const base::DictValue& effect);

}  // namespace wubble

#endif  // WUBBLE_MENUS_H_
