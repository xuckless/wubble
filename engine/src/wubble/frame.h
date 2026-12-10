// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window's frame, one file per platform (frame_linux.cc, frame_win.cc): wubble draws the whole window
// (g_wubble_frame, hooks.h) and the system keeps moving, snapping and resizing it. Linux rounds the window itself
// (linux-borderless-frame.patch, window-corners.patch); Windows leaves the corners and shadow to DWM and answers for the
// shell's maximize light, so that Windows 11 opens its Snap Layouts flyout there (win-borderless-frame.patch).

#ifndef WUBBLE_FRAME_H_
#define WUBBLE_FRAME_H_

class BrowserView;

namespace views {
class Widget;
}  // namespace views

namespace wubble {

// Sets the hooks only this platform's frame calls (Windows: g_wubble_maximize_button; Linux: none).
void InstallFrameHooks();

// The radius, in DIPs, the host rounds `view`'s window by (g_wubble_frame): `design` where this platform's frame is the
// host's to round, else 0.
float WindowRadius(const BrowserView& view, float design);

// Starts the system's move of `widget` with the pointer, whose button is held: the window follows it and snaps as from
// a title bar. False when this window can't be moved so.
bool MoveWithPointer(views::Widget& widget);

}  // namespace wubble

#endif  // WUBBLE_FRAME_H_
