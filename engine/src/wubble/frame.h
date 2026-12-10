// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's frame, one file per platform (frame_linux.cc, frame_win.cc, frame_mac.mm): wubble draws the whole window
// (g_wubble_frame, hooks.h) and the system keeps moving, snapping and resizing it. Linux rounds the window itself
// (linux-borderless-frame.patch, window-corners.patch); Windows leaves the corners and shadow to DWM and answers for the
// shell's maximize light, so that Windows 11 opens its Snap Layouts flyout there (win-borderless-frame.patch); macOS
// keeps its own corners, shadow and window buttons, which go to where the shell lays out its lights (mac-frame.patch).
// It also holds the launch's activation token, the other thing the window takes from the platform's window system.

#ifndef WUBBLE_FRAME_H_
#define WUBBLE_FRAME_H_

#include <optional>
#include <string>

#include "base/command_line.h"

class BrowserView;
struct BrowserWindowCreateParams;

namespace gfx {
class Rect;
}  // namespace gfx

namespace views {
class Widget;
}  // namespace views

namespace wubble {

// Sets the hooks only this platform's frame calls (Windows: g_wubble_maximize_button; Linux: none).
void InstallFrameHooks();

// The radius, in DIPs, the host rounds `view`'s window by (g_wubble_frame): `design` where this platform's frame is the
// host's to round, else 0.
float WindowRadius(const BrowserView& view, float design);

// Starts the system's move of `widget` with the pointer while its button is held: the window follows it and snaps as
// from a title bar. False when this window can't be moved so, or the button is up.
bool MoveWithPointer(views::Widget& widget);

// The shell laid out its traffic lights at `box` in `widget` (empty: not on screen): where this platform's own window
// buttons stand in for them (macOS), they go there; nothing where the shell draws its own.
void PlaceLights(views::Widget& widget, const gfx::Rect& box);

// The activation token of this launch (Linux: XDG activation, from the environment or the command line), none where
// the platform has none.
std::optional<std::string> LaunchTokenOf(const base::CommandLine& command_line);

// `params`' window takes `token` so the desktop lets it have the focus; nothing where the platform has no such thing.
void SetStartupId(BrowserWindowCreateParams& params, std::string token);

}  // namespace wubble

#endif  // WUBBLE_FRAME_H_
