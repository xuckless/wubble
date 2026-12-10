// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The extension install sheet's hook into Chromium (engine/patches/sheets.patch), as //wubble/sheet_hooks.h's; apart
// from it because its types are Chrome's extension prompt's, which only the install dialog's file includes.

#ifndef WUBBLE_INSTALL_HOOKS_H_
#define WUBBLE_INSTALL_HOOKS_H_

#include <memory>

#include "chrome/browser/extensions/extension_install_prompt.h"

// Chrome asks whether to add (or re-enable, or give more permissions to) an extension, as `prompt` says, for `params`'
// page or window: true when //wubble asks in its sheet, having taken all three (it answers `done` as Chrome's dialog
// does). Defined in chrome/browser/ui/views/extensions/extension_install_dialog_view.cc.
extern bool (*g_wubble_extension_install)(std::unique_ptr<ExtensionInstallPromptShowParams>& params,
                                          ExtensionInstallPrompt::DoneCallback& done,
                                          std::unique_ptr<extensions::InstallPromptData>& prompt);

#endif  // WUBBLE_INSTALL_HOOKS_H_
