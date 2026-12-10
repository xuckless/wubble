// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The settings of wubble-core's prefs.rs that act on Chrome: history kept for a number of days (Effect::ExpireHistory)
// and what the host reads of the saved BrowsePrefs (a Shift+click peeks, pages' motion and contrast).

#ifndef WUBBLE_BROWSE_H_
#define WUBBLE_BROWSE_H_

#include <optional>
#include <string_view>

#include "base/values.h"

class Profile;

namespace wubble::browse {

// Deletes `profile`'s history older than `days` days (Chrome's HistoryService, as its Clear browsing data does).
void ExpireHistory(Profile* profile, int days);

// `saved.browse.<key>` of the profile's store (a bool), `fallback` until it is read.
bool Flag(Profile* profile, std::string_view key, bool fallback);
// `saved.browse.<key>` (a word), empty until the store is read.
std::string Word(Profile* profile, std::string_view key);

}  // namespace wubble::browse

#endif  // WUBBLE_BROWSE_H_
