// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Boosts and SponsorBlock's skipping on the page (wubble-core boost.rs, sponsor.rs; the store's side: boosting.rs).
// Every document of the profile starts with two scripts (Effect::PageScripts): the Boosts' CSS, in an isolated world
// the page cannot reach, and their scripts, in the page's own world (a Boost's script is the user's, written for the
// page). They are Chrome's extension user scripts of wubble's own injection host (//wubble/script_host.h), run at
// document start in every frame. Both begin with the page kit (kKit in boost.cc); the host's calls (the editor's
// preview, the element picker, the jump table) run in the isolated world, where the kit keeps the Boost style sheet,
// and answer through the store (Action::BoostZapped, Action::SponsorSkipped).
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/assets/kit.js: css, ready, matches, zap, jumps), the owner's
// own; its zap selector is a port of Chromium DevTools' DOMPath.ts cssPath (BSD-3-Clause, credited there).

#ifndef WUBBLE_BOOST_H_
#define WUBBLE_BOOST_H_

#include <string>
#include <string_view>

#include "base/values.h"

class Profile;

namespace content {
class WebContents;
}

namespace wubble::boost {

// Effect::PageScripts: every new document of `profile` starts with `css` (isolated world) and `js` (main world).
void SetPageScripts(Profile* profile, std::string css, std::string js);
// Effect::BoostCss: `contents`' page shows this Boost CSS now; Effect::SelectionTint: its selection tint (`sheet`
// "tint"), in a sheet of its own.
void ShowCss(content::WebContents* contents, std::string_view css, std::string_view sheet = "boost");
// Effect::Zap: the element picker on `contents`' page (tab `tab` of `profile`'s store) on or off. Its end, a pick or
// not, is Action::BoostZapped.
void Zap(Profile* profile, content::WebContents* contents, int tab, bool on);
// Effect::Jumps: the page skips these ranges ([[id, from, to], ...]) of its videos, and each jump it takes is
// Action::SponsorSkipped.
void Jumps(Profile* profile, content::WebContents* contents, int tab, const base::ListValue& table);

}  // namespace wubble::boost

#endif  // WUBBLE_BOOST_H_
