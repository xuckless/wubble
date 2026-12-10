// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The page's pickers in a window wubble draws, as wubble 0.6.6 drew the engine's popups in its own layer (tag v0.6.6,
// crates/wubble-ui/ui/components/popup-layer.slint). A `<select>` list is Blink's external popup menu
// (engine/patches/select-popups.patch, picker_hooks.h), shown as the store's menu in TOP (menus.h ShowMenu, the store's
// List: it hangs from the field, its chosen option lit; tab-menu.tsx draws it with the menu's keys, type-ahead and a
// listbox's roles). The rest stay Blink's: the date, time and colour pickers are page popups the renderer draws from
// its own resources (no browser route on desktop), restyled to wubble's look (engine/patches/picker-skin.patch); a
// `<datalist>`'s suggestions are Chrome's autofill dropdown, which wubble draws (autofill.h).

#ifndef WUBBLE_PICKERS_H_
#define WUBBLE_PICKERS_H_

namespace wubble {

// Installs the `<select>` lists' hooks; from wubble::Start.
void StartPickers();

}  // namespace wubble

#endif  // WUBBLE_PICKERS_H_
