// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/omnibox.h"

#include <memory>
#include <utility>

#include "chrome/browser/autocomplete/chrome_autocomplete_provider_client.h"
#include "chrome/browser/autocomplete/chrome_autocomplete_scheme_classifier.h"
#include "chrome/browser/autocomplete/shortcuts_backend_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/search_engines/template_url_service_factory.h"
#include "components/omnibox/browser/autocomplete_controller_config.h"
#include "components/omnibox/browser/autocomplete_enums.h"
#include "components/omnibox/browser/autocomplete_input.h"
#include "components/omnibox/browser/autocomplete_match_type.h"
#include "components/omnibox/browser/autocomplete_provider.h"
#include "components/omnibox/browser/autocomplete_result.h"
#include "components/omnibox/browser/shortcuts_backend.h"
#include "components/search_engines/template_url.h"
#include "components/search_engines/template_url_service.h"
#include "url/gurl.h"

namespace wubble {

namespace {

using Type = AutocompleteProvider::Type;

// The providers the command bar runs: what the omnibox suggests for typed text, without zero-suggest, documents,
// clipboard, calculator, history clusters or anything else Chrome's DefaultOmniboxProviders adds.
constexpr int kProviders = static_cast<int>(Type::kHistoryUrl | Type::kHistoryQuick | Type::kBookmark |
                                            Type::kSearch | Type::kShortcuts | Type::kBuiltin);

}  // namespace

Omnibox::Omnibox(Profile* profile, base::RepeatingCallback<void(base::Value)> emit)
    : profile_(profile),
      emit_(std::move(emit)),
      controller_(std::make_unique<ChromeAutocompleteProviderClient>(profile),
                  AutocompleteControllerConfig{.provider_types = kProviders}) {
  observation_.Observe(&controller_);
}

Omnibox::~Omnibox() = default;

void Omnibox::Query(const std::u16string& text, const GURL& page) {
  text_ = text;
  if (text_.empty()) {
    controller_.Stop(AutocompleteStopReason::kClobbered);
    Send({});
    return;
  }
  // As the omnibox reads it: over a page (OTHER, with that page), or as on a new tab page.
  AutocompleteInput input(text_, text_.size(),
                          page.is_valid() ? metrics::OmniboxEventProto::OTHER
                                          : metrics::OmniboxEventProto::INSTANT_NTP_WITH_OMNIBOX_AS_STARTING_FOCUS,
                          ChromeAutocompleteSchemeClassifier(profile_));
  if (page.is_valid()) {
    input.set_current_url(page);
  }
  controller_.Start(input);
}

const AutocompleteMatch* Omnibox::Find(int id, size_t index) const {
  return id == id_ && index < sent_.size() ? &sent_[index] : nullptr;
}

void Omnibox::Learn(const AutocompleteMatch& match) {
  if (scoped_refptr<ShortcutsBackend> shortcuts = ShortcutsBackendFactory::GetForProfile(profile_)) {
    shortcuts->AddOrUpdateShortcut(text_, match);
  }
}

void Omnibox::Send(std::vector<AutocompleteMatch> matches) {
  // a match with neither contents nor description renders as a blank globe row nobody can read
  // (and could be opened by index): drop it here, where sent_ and the payload stay aligned
  std::erase_if(matches, [](const AutocompleteMatch& match) {
    return match.contents.empty() && match.description.empty();
  });
  const TemplateURLService* engines = TemplateURLServiceFactory::GetForProfile(profile_);
  base::ListValue payload;
  for (const AutocompleteMatch& match : matches) {
    const TemplateURL* engine = engines ? match.GetTemplateURL(engines) : nullptr;
    payload.Append(base::DictValue()
                       .Set("type", omnibox::AutocompleteMatchTypeToString(match.type))
                       .Set("contents", match.contents)
                       .Set("description", match.description)
                       .Set("url", match.destination_url.spec())
                       .Set("engine", engine ? engine->short_name() : std::u16string()));
  }
  base::DictValue list = base::DictValue().Set("text", text_).Set("matches", std::move(payload));
  if (list == list_) {
    return;
  }
  list_ = list.Clone();
  sent_ = std::move(matches);
  list.Set("id", ++id_);
  emit_.Run(base::Value(std::move(list)));
}

void Omnibox::OnResultChanged(AutocompleteController* controller, bool default_match_changed) {
  const AutocompleteResult& result = controller->result();
  Send(std::vector<AutocompleteMatch>(result.begin(), result.end()));
}

}  // namespace wubble
