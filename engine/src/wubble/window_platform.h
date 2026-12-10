// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// What the window host needs of the platform's window system, one implementation per platform
// (window_platform_linux.cc, window_platform_win.cc): the rest of //wubble never asks which platform it runs on.

#ifndef WUBBLE_WINDOW_PLATFORM_H_
#define WUBBLE_WINDOW_PLATFORM_H_

#include <optional>
#include <string>

#include "base/command_line.h"

struct BrowserWindowCreateParams;

namespace views {
class Widget;
}

namespace wubble {

// The system moves `widget` while the pointer button is held (the shell's drag area: window.drag); false when it cannot
// now (fullscreen, no button down, no system move on this window).
bool StartWindowDrag(views::Widget* widget);

// The activation token of this launch (Linux: XDG activation, from the environment or the command line), none where
// the platform has none.
std::optional<std::string> LaunchTokenOf(const base::CommandLine& command_line);

// `params`' window takes `token` so the desktop lets it have the focus; nothing where the platform has no such thing.
void SetStartupId(BrowserWindowCreateParams& params, std::string token);

}  // namespace wubble

#endif  // WUBBLE_WINDOW_PLATFORM_H_
