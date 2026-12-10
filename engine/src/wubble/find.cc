// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/find.h"

#include <algorithm>
#include <memory>

#include "base/memory/raw_ptr.h"
#include "base/strings/utf_string_conversions.h"
#include "base/supports_user_data.h"
#include "chrome/browser/profiles/profile.h"
#include "components/find_in_page/find_notification_details.h"
#include "components/find_in_page/find_result_observer.h"
#include "components/find_in_page/find_tab_helper.h"
#include "components/find_in_page/find_types.h"
#include "content/public/browser/web_contents.h"
#include "wubble/store.h"

namespace wubble::find {

namespace {

const char kWatchKey[] = "wubble-find";

// Reports a page's counts to the store, from its FindTabHelper until the page goes (held by the WebContents).
class Watch : public base::SupportsUserData::Data, public find_in_page::FindResultObserver {
 public:
  Watch(Profile* profile, int tab, find_in_page::FindTabHelper* helper)
      : profile_(profile), tab_(tab), helper_(helper) {
    helper_->AddObserver(this);
  }
  ~Watch() override {
    if (helper_) {
      helper_->RemoveObserver(this);
    }
  }

  // find_in_page::FindResultObserver:
  void OnFindResultAvailable(content::WebContents*) override {
    const find_in_page::FindNotificationDetails& result = helper_->find_result();
    // -1: not counted yet
    Store::Of(profile_.get()).Dispatch(Action("FindResult")
                                     .Set("tab", tab_)
                                     .Set("count", std::max(0, result.number_of_matches()))
                                     .Set("active", std::max(0, result.active_match_ordinal()))
                                     .Set("done", result.final_update()));
  }
  void OnFindTabHelperDestroyed(find_in_page::FindTabHelper*) override { helper_ = nullptr; }

 private:
  raw_ptr<Profile> profile_;
  int tab_;
  raw_ptr<find_in_page::FindTabHelper> helper_;
};

}  // namespace

void Start(Profile* profile, int tab, content::WebContents* contents, const std::string& text, bool forward) {
  find_in_page::FindTabHelper* helper = find_in_page::FindTabHelper::FromWebContents(contents);
  if (!helper) {
    return;
  }
  if (!contents->GetUserData(kWatchKey)) {
    contents->SetUserData(kWatchKey, std::make_unique<Watch>(profile, tab, helper));
  }
  // new text searches from the top of the page, not from where the last text's match was selected (else the first
  // match shown is the one after it, and the count reads "6 of 6")
  if (helper->find_text() != base::UTF8ToUTF16(text)) {
    helper->StopFinding(find_in_page::SelectionAction::kClear);
  }
  // as Chrome's bar does for typed text and Enter (find_bar_controller / FindBarHost): a match found and shown
  helper->StartFinding(base::UTF8ToUTF16(text), forward, /*case_sensitive=*/false, /*find_match=*/true);
}

void Stop(content::WebContents* contents, bool clear) {
  if (find_in_page::FindTabHelper* helper = find_in_page::FindTabHelper::FromWebContents(contents)) {
    helper->StopFinding(clear ? find_in_page::SelectionAction::kClear : find_in_page::SelectionAction::kKeep);
  }
}

}  // namespace wubble::find
