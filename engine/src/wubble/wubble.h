// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#ifndef WUBBLE_WUBBLE_H_
#define WUBBLE_WUBBLE_H_

namespace wubble {

// Installs the window host: the hooks, chrome://wubble and a host on every normal browser window. With
// --wubble-stock it does nothing, so the same binary runs as stock Helium. Called once, from
// ChromeBrowserMainParts::PreBrowserStart, before the first browser window exists.
void Start();

}  // namespace wubble

#endif  // WUBBLE_WUBBLE_H_
