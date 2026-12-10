// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The command bar's suggestions: Chrome's own omnibox providers (history URL, history quick, bookmarks, search,
// shortcuts, built-in) in an AutocompleteController per window, made as Chrome's omnibox makes its own
// (chrome/browser/ui/omnibox/omnibox_controller.cc: ChromeAutocompleteProviderClient, AutocompleteControllerConfig).
// The search provider asks the default engine for suggestions only when the user's search-suggest pref allows it (off
// by default in Helium), so nothing phones home unasked. Typing costs what it costs Chrome's omnibox: one Start per
// keystroke. Each time the result changes its matches go out as one list (Chrome's result is already deduped); a list
// equal to the last one sent is not sent again.

#ifndef WUBBLE_OMNIBOX_H_
#define WUBBLE_OMNIBOX_H_

#include <string>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "base/values.h"
#include "components/omnibox/browser/autocomplete_controller.h"
#include "components/omnibox/browser/autocomplete_match.h"

class GURL;
class Profile;

namespace wubble {

class Omnibox : public AutocompleteController::Observer {
 public:
  // `emit` gets each new list: {id, text, matches: [{type, contents, description, url, engine}]}.
  Omnibox(Profile* profile, base::RepeatingCallback<void(base::Value)> emit);
  Omnibox(const Omnibox&) = delete;
  Omnibox& operator=(const Omnibox&) = delete;
  ~Omnibox() override;

  // Text typed in the bar, over the page `page` (invalid when the pick opens a new row). Empty text stops the query
  // and empties the list.
  void Query(const std::u16string& text, const GURL& page);
  // The match at `index` of list `id`, while it is the last one sent; else null (a newer list is on its way).
  const AutocompleteMatch* Find(int id, size_t index) const;
  // `match` was opened: Chrome's shortcuts learn it from the text typed, as after the omnibox's navigations.
  void Learn(const AutocompleteMatch& match);

 private:
  // Sends `matches` for the text typed, unless they were the last ones sent.
  void Send(std::vector<AutocompleteMatch> matches);

  // AutocompleteController::Observer:
  void OnResultChanged(AutocompleteController* controller, bool default_match_changed) override;

  raw_ptr<Profile> profile_;
  base::RepeatingCallback<void(base::Value)> emit_;
  AutocompleteController controller_;
  base::ScopedObservation<AutocompleteController, AutocompleteController::Observer> observation_{this};
  std::u16string text_;
  // The last list sent: its id, its matches, and the text and matches as sent (without the id).
  int id_ = 0;
  std::vector<AutocompleteMatch> sent_;
  base::DictValue list_;
};

}  // namespace wubble

#endif  // WUBBLE_OMNIBOX_H_
