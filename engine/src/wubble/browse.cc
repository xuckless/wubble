// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/browse.h"

#include <memory>
#include <set>
#include <string>

#include "base/functional/callback_helpers.h"
#include "base/supports_user_data.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/time/time.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "components/history/core/browser/history_service.h"
#include "components/history/core/browser/history_types.h"
#include "url/gurl.h"
#include "wubble/store.h"

namespace wubble::browse {

namespace {

// The deletes in flight, owned by the profile (they end with it).
struct Deletes : base::SupportsUserData::Data {
  base::CancelableTaskTracker tracker;
};
constexpr char kDeletesKey[] = "wubble.browse.deletes";

const base::DictValue* Browse(Profile* profile) {
  Store* store = Store::Find(profile);
  const base::DictValue* state = store ? store->state().GetIfDict() : nullptr;
  return state ? state->FindDictByDottedPath("saved.browse") : nullptr;
}

}  // namespace

void ExpireHistory(Profile* profile, int days) {
  history::HistoryService* history =
      HistoryServiceFactory::GetForProfile(profile, ServiceAccessType::EXPLICIT_ACCESS);
  if (!history || days <= 0) {
    return;
  }
  auto* deletes = static_cast<Deletes*>(profile->GetUserData(kDeletesKey));
  if (!deletes) {
    auto made = std::make_unique<Deletes>();
    deletes = made.get();
    profile->SetUserData(kDeletesKey, std::move(made));
  }
  // everything before the cutoff: an unbounded start, the end exclusive
  history->ExpireHistoryBetween(std::set<GURL>(), history::kNoAppIdFilter, base::Time(),
                                base::Time::Now() - base::Days(days), /*user_initiated=*/false, base::DoNothing(),
                                &deletes->tracker);
}

bool Flag(Profile* profile, std::string_view key, bool fallback) {
  const base::DictValue* browse = Browse(profile);
  return browse ? browse->FindBool(key).value_or(fallback) : fallback;
}

std::string Word(Profile* profile, std::string_view key) {
  const base::DictValue* browse = Browse(profile);
  const std::string* word = browse ? browse->FindString(key) : nullptr;
  return word ? *word : std::string();
}

}  // namespace wubble::browse
