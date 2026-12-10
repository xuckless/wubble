// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Password autofill as wubble 0.6.6 drew it (tag v0.6.6, crates/wubble/src/host/autofill.rs and
// crates/wubble-ui/ui/components/autofill-menu.slint, the owner's own), over Chrome's password manager, which stays the
// store, the filler and the judge (docs/decisions.md "Passwords"). In a window wubble draws:
//   - Chrome's password popup (its AutofillPopupController) gets wubble's view (g_wubble_autofill_popup,
//     engine/patches/autofill-popup.patch): its suggestions become the store's dropdown rows (wubble-core autofill.rs),
//     drawn in TOP under the field; the field's keys still reach the controller, which hands them here, and every
//     choice, light and dismissal goes back to the controller (Effect::Autofill).
//   - Chrome's offer to save or update a login (g_wubble_password_bubble, engine/patches/password-prompt.patch) is the
//     store's prompt, answered through Chrome's SaveUpdateBubbleController (Effect::PasswordAnswer).
//   - Whether a page has saved logins (ManagePasswordsUIController's MANAGE_STATE: the key icon Chrome would show) is
//     the store's (Action::PasswordLogins): it shows the key chip, whose click asks Chrome for the dropdown on the
//     page's login form (Effect::ShowLogins).
//   - The same view draws Chrome's other plain popups (addresses, cards, IBANs, past entries): a row's children are a
//     sub-popup (Dropdown::CreateSubPopupView), and a payment row's texts are scrubbed again in the store (Row::pay).
// TOP never takes the focus for these (host_view.cc kNoFocus), so the page's field keeps the keys and Chrome's popup
// stays open, as Chrome's own popup widget is never activated.

#ifndef WUBBLE_AUTOFILL_H_
#define WUBBLE_AUTOFILL_H_

#include "base/values.h"

class Profile;

namespace content {
class WebContents;
}

namespace wubble {

// Installs the hooks; from wubble::Start.
void StartAutofill();

// Effect::Autofill {window, popup, command}: runs the command on that popup of `profile`'s, if it still shows.
void RunAutofill(Profile* profile, const base::DictValue& effect);
// Effect::PasswordAnswer {window, prompt, answer}: answers that offer, if Chrome still makes it.
void AnswerPassword(const base::DictValue& effect);
// Effect::ShowLogins: Chrome's dropdown of saved logins on the login form of `contents`' main frame.
void ShowLogins(content::WebContents* contents);
// TOP drew `window`'s dropdown (its surface is open): Chrome's guard against a choice made too soon starts now.
void AutofillPresented(int window);

}  // namespace wubble

#endif  // WUBBLE_AUTOFILL_H_
