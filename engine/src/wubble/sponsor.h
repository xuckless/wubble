// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// SponsorBlock's lookups (wubble-core sponsor.rs, the store's side: boosting.rs). The store asks only while the user
// has the setting on (off by default: nothing phones home), for the URL sponsor::lookup builds (a hash prefix of the
// video id, so the server never learns which video); the host fetches it through the profile's network service, with
// no cookies, and gives the store the body (Action::SponsorFound). Ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble/src/host/videos.rs), the owner's own.

#ifndef WUBBLE_SPONSOR_H_
#define WUBBLE_SPONSOR_H_

#include <string>

class GURL;
class Profile;

namespace wubble::sponsor {

// Effect::SponsorLookup: fetches `url` for video `video` of tab `tab`; the answer (the body, or none) is
// Action::SponsorFound into `profile`'s store.
void Lookup(Profile* profile, int tab, std::string video, const GURL& url);

}  // namespace wubble::sponsor

#endif  // WUBBLE_SPONSOR_H_
