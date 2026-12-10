// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The crash bubble's answers are Chrome's own SessionCrashedBubbleDelegate's (session_crashed_bubble_view.cc:
// RestorePreviousSession calls SessionRestore::RestoreSessionAfterCrash and then lets go of the ExitTypeService's
// crashed lock, which the bubble held while it asked); the infobars' are ConfirmInfoBar's (confirm_infobar.cc:
// Accept/Cancel remove the bar when the delegate says so, and the close button calls InfoBarDismissed and removes it).
// Chromium 159, BSD-3-Clause. The notice's words are wubble 0.6.6's (crates/wubble-core/src/startup.rs RESTORE_NOTICE).

#include "wubble/offers.h"

#include <algorithm>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/location.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/sessions/exit_type_service.h"
#include "chrome/browser/sessions/session_restore.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/infobars/content/content_infobar_manager.h"
#include "components/infobars/core/confirm_infobar_delegate.h"
#include "components/infobars/core/infobar.h"
#include "components/infobars/core/infobar_delegate.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/window_open_disposition.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/store.h"

namespace wubble::offers {
namespace {

// "Restore pages? Wubble did not quit properly" with "Restore": 0.6.6's notice (startup.rs RESTORE_NOTICE).
constexpr char kRestoreText[] = "Restore pages? Wubble did not quit properly";
constexpr char kRestoreLabel[] = "Restore";
// How often and how long the crash notice waits for its window to be the store's (the bubble is asked as the window
// opens, before the host attaches).
constexpr int kTries = 40;
constexpr base::TimeDelta kRetry = base::Milliseconds(250);

// The crash bubble's wait, by the window (the question's id): the browser, and the crashed lock Chrome's bubble would
// have held, so the exit type service waits for the answer.
struct Crash {
  base::WeakPtr<BrowserWindowInterface> browser;
  std::unique_ptr<ExitTypeService::CrashedLock> lock;
};
std::map<int, Crash>& Crashes() {
  static base::NoDestructor<std::map<int, Crash>> crashes;
  return *crashes;
}

// An infobar offered, by its id here: what to press, and its words (a global infobar is mirrored into every tab of the
// window: one asks).
struct Bar {
  raw_ptr<infobars::InfoBar> bar;
  raw_ptr<InfoBarWatch> watch;
  int window;
  std::string text;
};
std::map<int, Bar>& Bars() {
  static base::NoDestructor<std::map<int, Bar>> bars;
  return *bars;
}
int g_next_bar = 0;

// What an infobar's toast buttons press, a row each, in this order: the toast's button presses the first the infobar
// has, its second button the next. A link (session restore's "Settings.", which its message ends on: "To turn this
// off, go to") is pressed as Chrome's InfoBarView presses it (LinkClicked, a new foreground tab), its words without the
// sentence's stop. With none the button is "OK", the close.
using Confirm = ConfirmInfoBarDelegate;
struct Press {
  bool (*has)(const Confirm& confirm);
  std::u16string (*label)(const Confirm& confirm);
  // true: the infobar is done with
  bool (*press)(Confirm& confirm);
};
constexpr Press kPresses[] = {
    {[](const Confirm& c) { return !!(c.GetButtons() & Confirm::BUTTON_OK); },
     [](const Confirm& c) { return c.GetButtonLabel(Confirm::BUTTON_OK); }, [](Confirm& c) { return c.Accept(); }},
    {[](const Confirm& c) { return !!(c.GetButtons() & Confirm::BUTTON_CANCEL); },
     [](const Confirm& c) { return c.GetButtonLabel(Confirm::BUTTON_CANCEL); }, [](Confirm& c) { return c.Cancel(); }},
    {[](const Confirm& c) { return !c.GetLinkText().empty(); },
     [](const Confirm& c) { return std::u16string(base::TrimString(c.GetLinkText(), u" .", base::TRIM_ALL)); },
     [](Confirm& c) { return c.LinkClicked(WindowOpenDisposition::kNewForegroundTab); }},
};
std::vector<const Press*> PressesOf(const Confirm& confirm) {
  std::vector<const Press*> presses;
  for (const Press& press : kPresses) {
    if (press.has(confirm)) {
      presses.push_back(&press);
    }
  }
  return presses;
}

// The infobars wubble's own surface already asks: the agent connection's sheet.
bool Skipped(infobars::InfoBarDelegate::InfoBarIdentifier id) {
  return id == infobars::InfoBarDelegate::DEV_TOOLS_REMOTE_DEBUGGING_INFOBAR_DELEGATE;
}

void Offered(Store& store, int window, const char* origin, int id, const std::string& text, const std::string& label,
             const std::string& alt = std::string()) {
  store.Dispatch(Action("Offered")
                     .Set("window", window)
                     .Set("origin", origin)
                     .Set("id", id)
                     .Set("text", text)
                     .Set("label", label)
                     .Set("alt", alt.empty() ? base::Value() : base::Value(alt))
                     .Set("now", NowMs()));
}

void OfferCrash(int window, base::WeakPtr<BrowserWindowInterface> browser, int tries) {
  if (!browser) {
    Crashes().erase(window);
    return;
  }
  if (!WubbleHostView::ForBrowser(browser.get())) {
    if (tries > 0) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
          FROM_HERE, base::BindOnce(&OfferCrash, window, browser, tries - 1), kRetry);
    } else {
      Crashes().erase(window);
    }
    return;
  }
  Offered(Store::Of(browser->GetProfile()), window, "Restore", window, kRestoreText, kRestoreLabel);
}

}  // namespace

void Start() {
  g_wubble_crashed = [](BrowserWindowInterface* browser) {
    if (!WubbleHostView::Hosted(browser) || browser->GetProfile()->IsOffTheRecord()) {
      return false;
    }
    Crash crash{browser->GetWeakPtr(), nullptr};
    if (ExitTypeService* service = ExitTypeService::GetInstanceForProfile(browser->GetProfile())) {
      crash.lock = service->CreateCrashedLock();
    }
    const int window = browser->GetSessionID().id();
    Crashes()[window] = std::move(crash);
    OfferCrash(window, browser->GetWeakPtr(), kTries);
    return true;
  };
}

void Answer(const std::string& origin, int id, const std::string& pick) {
  const bool accept = pick == "Accept";
  if (origin == "Restore") {
    auto it = Crashes().find(id);
    if (it == Crashes().end()) {
      return;
    }
    Crash crash = std::move(it->second);
    Crashes().erase(it);
    if (accept && crash.browser) {
      SessionRestore::RestoreSessionAfterCrash(crash.browser.get());
    }
    return;  // the lock goes with `crash`, after the restore has begun
  }
  auto it = Bars().find(id);
  if (it == Bars().end()) {
    return;
  }
  infobars::InfoBar* bar = it->second.bar;
  Bars().erase(it);
  infobars::InfoBarDelegate* delegate = bar->delegate();
  ConfirmInfoBarDelegate* confirm = delegate ? delegate->AsConfirmInfoBarDelegate() : nullptr;
  const std::vector<const Press*> presses = confirm ? PressesOf(*confirm) : std::vector<const Press*>();
  // the toast's button presses the first, its second button the next (Helium's "Do not ask" on the default browser
  // prompt is its Cancel); the close, or a press it has none for, is Chrome's dismissal
  const size_t at = pick == "Accept" ? 0 : pick == "Alt" ? 1 : presses.size();
  if (at < presses.size()) {
    if (presses[at]->press(*confirm)) {
      bar->RemoveSelf();
    }
  } else if (delegate && bar->owner()) {
    delegate->InfoBarDismissed();
    bar->RemoveSelf();
  }
}

InfoBarWatch::InfoBarWatch(content::WebContents* contents, int window, Store& store)
    : window_(window), store_(store) {
  if (infobars::InfoBarManager* manager = infobars::ContentInfoBarManager::FromWebContents(contents)) {
    observation_.Observe(manager);
    for (infobars::InfoBar* bar : std::vector<infobars::InfoBar*>(manager->infobars().begin(), manager->infobars().end())) {
      OnInfoBarAdded(bar);
    }
  }
}

InfoBarWatch::~InfoBarWatch() {
  Forget();
}

// Its tab is going: what it offered is no more.
void InfoBarWatch::Forget() {
  for (auto it = Bars().begin(); it != Bars().end();) {
    if (it->second.watch != this) {
      ++it;
      continue;
    }
    store_->Dispatch(Action("OfferGone").Set("window", window_).Set("origin", "InfoBar").Set("id", it->first));
    it = Bars().erase(it);
  }
}

void InfoBarWatch::OnInfoBarAdded(infobars::InfoBar* infobar) {
  ConfirmInfoBarDelegate* confirm = infobar->delegate()->AsConfirmInfoBarDelegate();
  if (!confirm || Skipped(infobar->GetIdentifier())) {
    return;
  }
  const std::string text = base::UTF16ToUTF8(confirm->GetMessageText());
  if (text.empty() || std::ranges::any_of(Bars(), [&](const auto& row) {
        return row.second.window == window_ && row.second.text == text;
      })) {
    return;
  }
  const std::vector<const Press*> presses = PressesOf(*confirm);
  const auto label = [&](size_t at) { return base::UTF16ToUTF8(presses[at]->label(*confirm)); };
  const int id = ++g_next_bar;
  Bars()[id] = {infobar, this, window_, text};
  Offered(*store_, window_, "InfoBar", id, text, presses.empty() ? "OK" : label(0),
          presses.size() > 1 ? label(1) : std::string());
}

void InfoBarWatch::OnInfoBarRemoved(infobars::InfoBar* infobar, bool) {
  for (auto it = Bars().begin(); it != Bars().end(); ++it) {
    if (it->second.bar == infobar) {
      store_->Dispatch(Action("OfferGone")
                           .Set("window", window_)
                           .Set("origin", "InfoBar")
                           .Set("id", it->first));
      Bars().erase(it);
      return;
    }
  }
}

void InfoBarWatch::OnInfoBarReplaced(infobars::InfoBar* old_infobar, infobars::InfoBar* new_infobar) {
  OnInfoBarRemoved(old_infobar, false);
  OnInfoBarAdded(new_infobar);
}

void InfoBarWatch::OnManagerWillBeDestroyed(infobars::InfoBarManager*) {
  Forget();
  observation_.Reset();
}

}  // namespace wubble::offers
