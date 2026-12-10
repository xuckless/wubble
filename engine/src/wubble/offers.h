// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Chrome's questions that hang from views wubble hides, said in wubble's toast until answered (wubble-core offers.rs):
// the crash-restore bubble ("Restore pages?", wubble 0.6.6's notice of the same words) and the infobars of the pages
// (automation, unsupported flags, default browser, session restore, ...; every ConfirmInfoBarDelegate of a tab in a
// window wubble draws). The store queues them and shows the head (Action::Offered); its answer (Effect::AnswerOffer)
// is Chrome's own accept or dismissal, run here on the delegate that asked.

#ifndef WUBBLE_OFFERS_H_
#define WUBBLE_OFFERS_H_

#include <string>

#include "base/memory/raw_ref.h"
#include "base/scoped_observation.h"
#include "components/infobars/core/infobar_manager.h"

namespace content {
class WebContents;
}

namespace wubble {

class Store;

namespace offers {

// Sets the crash-restore hook (g_wubble_crashed).
void Start();

// The store's answer to the question `origin` ("Restore", "InfoBar") `id`: `accept` presses its button, else Chrome's
// dismissal (Effect::AnswerOffer).
void Answer(const std::string& origin, int id, const std::string& pick);

// Watches the infobars of one tab (its window `window` in the store), offering each. Owned by the tab's watch.
class InfoBarWatch : public infobars::InfoBarManager::Observer {
 public:
  InfoBarWatch(content::WebContents* contents, int window, Store& store);
  InfoBarWatch(const InfoBarWatch&) = delete;
  InfoBarWatch& operator=(const InfoBarWatch&) = delete;
  ~InfoBarWatch() override;

  // infobars::InfoBarManager::Observer:
  void OnInfoBarAdded(infobars::InfoBar* infobar) override;
  void OnInfoBarRemoved(infobars::InfoBar* infobar, bool animate) override;
  void OnInfoBarReplaced(infobars::InfoBar* old_infobar, infobars::InfoBar* new_infobar) override;
  void OnManagerWillBeDestroyed(infobars::InfoBarManager* manager) override;

 private:
  void Forget();

  const int window_;
  raw_ref<Store> store_;
  base::ScopedObservation<infobars::InfoBarManager, infobars::InfoBarManager::Observer> observation_{this};
};

}  // namespace offers
}  // namespace wubble

#endif  // WUBBLE_OFFERS_H_
