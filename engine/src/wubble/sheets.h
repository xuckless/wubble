// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A page's questions in wubble's sheet (TOP's Surface::Sheet; wubble-core Asking::Page), as wubble 0.6.6 asked them in
// its kit Sheet (crates/wubble-ui/ui/components/dialog-sheet.slint, extension-sheet.slint, the permission prompt's
// external-link and download rows): alert, confirm and prompt, leaving a page (beforeunload), signing in to a site
// (HTTP authentication), opening a link in another app, more automatic downloads, adding an extension. Chrome would ask
// each in a dialog of its own; its hooks (//wubble/sheet_hooks.h, install_hooks.h; engine/patches/sheets.patch) hand
// the question here when a wubble window shows the page. The host holds what asked (a pending question, by the id the
// store knows it by) and words it, Chrome's own strings where it has them; the store decides when the sheet shows it
// (Action::SheetAsked); TOP gives the answer with what the user typed (sheet.answer: Give, then Action::SheetAnswered),
// and the store's answer (Effect::AnswerSheet) runs it. A question whose page or dialog goes first tells the store
// (Action::SheetGone).

#ifndef WUBBLE_SHEETS_H_
#define WUBBLE_SHEETS_H_

#include <cstdint>

#include "base/values.h"

namespace wubble::sheets {

// Sets the hooks.
void Start();

// What TOP's sheet gave with its answer to page question `ask` ({text, username, password, remember}): kept until the
// store answers it.
void Give(int64_t ask, const base::DictValue& reply);

// The store's answer to page question `ask` (Effect::AnswerSheet): Chrome's accept (`allow`) or cancel.
void Answer(int64_t ask, bool allow);

}  // namespace wubble::sheets

#endif  // WUBBLE_SHEETS_H_
