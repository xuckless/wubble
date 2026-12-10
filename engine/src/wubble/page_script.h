// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The scripts //wubble runs in pages (scripts/: reader mode with Mozilla's Readability, link hints, the click guard;
// embedded by embed.py as kScripts). Each run is one expression, `(function(){ <sources> return <call>(<args>); })()`,
// in the page's main frame, in Chrome's internal isolated world: the page's own scripts cannot reach it, and it shares
// only the DOM with them. Only the embedded sources and JSON go in, never page text. As wubble 0.6.6 built them (tag
// v0.6.6, crates/wubble/src/pagescripts.rs `wrap`), the owner's own; the world is the video controls' (video.cc).
#ifndef WUBBLE_PAGE_SCRIPT_H_
#define WUBBLE_PAGE_SCRIPT_H_

#include <string_view>

#include "base/containers/span.h"
#include "base/values.h"
#include "content/public/browser/render_frame_host.h"

namespace content {
class WebContents;
}

namespace wubble {

// Runs `script` in `contents`' main frame, in Chrome's internal isolated world: every script //wubble runs there (the
// page scripts below, the video controls' kit) goes through here. `done` hears its value (null when it threw).
void RunIsolated(content::WebContents* contents,
                 std::string_view script,
                 content::RenderFrameHost::JavaScriptResultCallback done);

// Runs `call`, a function the `sources` (paths under scripts/) declare, with `args` as JSON, in `contents`' main frame;
// `done` hears its value (null when it threw).
void RunPageScript(content::WebContents* contents,
                   base::span<const std::string_view> sources,
                   std::string_view call,
                   const base::ListValue& args,
                   content::RenderFrameHost::JavaScriptResultCallback done);

}  // namespace wubble

#endif  // WUBBLE_PAGE_SCRIPT_H_
