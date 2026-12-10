// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Find in page (wubble-core find.rs; TOP draws the bar, browser/find-bar.tsx). Chromium's FindTabHelper runs the search
// and counts the matches as the page's frames are scoped; the store decides what the bar shows and says when to search
// (Effect::FindStart, FindStop); this reports each count back (Action::FindResult). Chrome's own find bar never shows in
// a hosted window: IDC_FIND is a page tool (host_view.cc Command).

#ifndef WUBBLE_FIND_H_
#define WUBBLE_FIND_H_

#include <string>

class Profile;

namespace content {
class WebContents;
}

namespace wubble::find {

// Searches `contents`' page (the store's tab `tab`) for `text`: a new text from the top, the same text again going on to
// the next match (`forward`) or the previous. The counts come back as Action::FindResult.
void Start(Profile* profile, int tab, content::WebContents* contents, const std::string& text, bool forward);

// Ends the search of `contents`' page; `clear`: its matches lose their highlight and the selection goes, else the active
// match stays selected (what Chrome's bar does on Escape).
void Stop(content::WebContents* contents, bool clear);

}  // namespace wubble::find

#endif  // WUBBLE_FIND_H_
