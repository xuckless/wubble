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

#ifndef WUBBLE_MENUS_H_
#define WUBBLE_MENUS_H_

#include "base/values.h"

namespace wubble {

// Installs the context-menu hook; from wubble::Start.
void StartMenus();

// Effect::ChromeMenuDone {window, menu, item}: runs `item` of the window's Chrome menu `menu` (none: nothing), and
// closes it. A menu another one replaced is gone already, and its answer does nothing.
void ChromeMenuDone(const base::DictValue& effect);

}  // namespace wubble

#endif  // WUBBLE_MENUS_H_
