// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The permission prompt's hook into Chromium (engine/patches/hosted-permission-prompt.patch), as //wubble/hooks.h's;
// apart from it because its types are Chrome's permission prompt's, which only the prompt factory's file includes.

#ifndef WUBBLE_PROMPT_HOOKS_H_
#define WUBBLE_PROMPT_HOOKS_H_

#include <memory>

#include "components/permissions/permission_prompt.h"

namespace content {
class WebContents;
}

// //wubble's prompt for `delegate`'s requests in `web_contents`' window, or null for Chrome's: Chrome's
// PermissionRequestManager owns it and drops it when the requests are decided or the prompt must go
// (//wubble/prompts.h). Defined in chrome/browser/ui/views/permissions/permission_prompt_factory.cc.
extern std::unique_ptr<permissions::PermissionPrompt> (*g_wubble_permission_prompt)(
    content::WebContents* web_contents,
    permissions::PermissionPrompt::Delegate* delegate);

#endif  // WUBBLE_PROMPT_HOOKS_H_
