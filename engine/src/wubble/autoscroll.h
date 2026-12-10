// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Middle-click autoscroll's pointer (wubble-core autoscroll.rs; TOP draws it, browser/autoscroll.tsx). Chromium runs the
// autoscroll itself and says so through the cursor the page asks for (Blink's AutoscrollController: middle panning while
// the page holds still, a compass panning cursor while it scrolls); the host hears each cursor (g_wubble_cursor,
// engine/patches/middle-click-cursor.patch), hides the system pointer for a panning one, and tells the store the cursor,
// the pointer's place (its moves, from the page's mouse hook) and when a press or a key ends it. The store decides
// whether the pointer shows (Surface::Autoscroll); TOP only draws it.
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/host/autoscroll.rs and cursor.rs), the owner's own.

#ifndef WUBBLE_AUTOSCROLL_H_
#define WUBBLE_AUTOSCROLL_H_

namespace content {
class WebContents;
}

namespace wubble {

// Installs the cursor hook; from wubble::Start.
void StartAutoscroll();

// The pointer moved over `contents`' page: its new place, while its window's autoscroll runs.
void AutoscrollMoved(content::WebContents* contents);

// A button or a key went down in `contents`' page, or the page went out of view: Chromium ends autoscroll then, and
// asks for the page's cursor again only as the pointer next moves, so the store hears it here.
void AutoscrollEnds(content::WebContents* contents);

}  // namespace wubble

#endif  // WUBBLE_AUTOSCROLL_H_
