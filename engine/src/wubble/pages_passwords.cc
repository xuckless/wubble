// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-passwords: wubble 0.6.6's Passwords page (tag v0.6.6, pages.slint PasswordsPage: the saved logins,
// Show, Copy, Edit, hold to Delete, Add) on Chrome's password manager, the one password store (docs/decisions.md
// "Passwords"), through the delegate Chrome's own password manager page uses (extensions::PasswordsPrivateDelegate,
// chrome/browser/extensions/api/passwords_private): the same list, the same re-authentication before a password is
// shown, copied or edited (PasswordsPrivateDelegateImpl::AuthenticateUser: the OS's on macOS, Windows and ChromeOS;
// none on Linux, as in Chrome), a copy written by Chrome and cleared from the clipboard by it, never handed to the page.
// 0.6.6's vault states (locked, keyring lost) are its own vault's and gone with it; its CSV import is Settings > Import.
// Its switch is Chrome's "Offer to save passwords" (kCredentialsEnableService). Checkup, passkeys' details and the
// rest of Chrome's password settings stay on Chrome's page, which this one links to.

#include <memory>
#include <optional>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/strings/utf_string_conversions.h"
#include "base/values.h"
#include "chrome/browser/extensions/api/passwords_private/passwords_private_delegate.h"
#include "chrome/browser/extensions/api/passwords_private/passwords_private_delegate_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/extensions/api/passwords_private.h"
#include "components/password_manager/core/browser/ui/saved_passwords_presenter.h"
#include "components/password_manager/core/common/password_manager_pref_names.h"
#include "components/prefs/pref_change_registrar.h"
#include "components/prefs/pref_service.h"
#include "wubble/page.h"
#include "wubble/pages.h"

namespace wubble {

namespace {

namespace api = extensions::api::passwords_private;
using extensions::PasswordsPrivateDelegate;
using password_manager::SavedPasswordsPresenter;

// The longest site, username or password the page sends.
constexpr size_t kFieldMax = 4096;

// Chrome's saved logins while the page is open, as its password manager page lists them.
class Passwords : public PagePart, public SavedPasswordsPresenter::Observer {
 public:
  Passwords(Profile* profile, base::RepeatingClosure changed)
      : delegate_(extensions::PasswordsPrivateDelegateFactory::GetForBrowserContext(profile, /*create=*/true)),
        changed_(std::move(changed)) {
    prefs_.Init(profile->GetPrefs());
    prefs_.Add(password_manager::prefs::kCredentialsEnableService, changed_);
    if (delegate_) {
      observation_.Observe(delegate_->GetSavedPasswordsPresenter());
      Load();
    }
  }

  PasswordsPrivateDelegate* delegate() { return delegate_.get(); }

  // {loaded, logins: [{id, site, url, username, passkey, federated}]}: no password ever.
  base::Value State() const { return base::Value(base::DictValue().Set("loaded", loaded_).Set("logins", logins_.Clone())); }

 private:
  void Load() {
    delegate_->GetSavedPasswordsList(base::BindOnce(&Passwords::Listed, weak_factory_.GetWeakPtr()));
  }

  void Listed(const PasswordsPrivateDelegate::UiEntries& entries) {
    logins_.clear();
    for (const api::PasswordUiEntry& entry : entries) {
      const bool domain = !entry.affiliated_domains.empty();
      logins_.Append(base::DictValue()
                         .Set("id", entry.id)
                         .Set("site", domain ? entry.affiliated_domains[0].name : std::string())
                         .Set("url", domain ? entry.affiliated_domains[0].url : std::string())
                         .Set("username", entry.username)
                         .Set("passkey", entry.is_passkey)
                         .Set("federated", entry.federation_text.has_value()));
    }
    loaded_ = true;
    changed_.Run();
  }

  // SavedPasswordsPresenter::Observer: the delegate (an observer from before this one) has its list again by now.
  void OnSavedPasswordsChanged(const password_manager::PasswordStoreChangeList&) override { Load(); }

  scoped_refptr<PasswordsPrivateDelegate> delegate_;
  base::RepeatingClosure changed_;
  // Chrome's "Offer to save passwords", which the page shows and switches.
  PrefChangeRegistrar prefs_;
  base::ListValue logins_;
  bool loaded_ = false;
  base::ScopedObservation<SavedPasswordsPresenter, SavedPasswordsPresenter::Observer> observation_{this};
  base::WeakPtrFactory<Passwords> weak_factory_{this};
};

// The logins (Passwords::State) and {saving: {on, managed}}: Chrome's "Offer to save passwords"
// (password_manager::prefs::kCredentialsEnableService; `managed`: a policy sets it), 0.6.6's vault switch.
base::Value PasswordsState(PageHandler& page) {
  const PrefService::Preference* saving =
      page.profile()->GetPrefs()->FindPreference(password_manager::prefs::kCredentialsEnableService);
  base::Value state = page.part<Passwords>().State();
  state.GetDict().Set("saving", base::DictValue()
                                    .Set("on", saving && saving->GetValue()->GetIfBool().value_or(false))
                                    .Set("managed", saving && saving->IsManaged()));
  return state;
}

std::string Field(const base::DictValue& args, std::string_view key) {
  const std::string* value = args.FindString(key);
  return value ? value->substr(0, kFieldMax) : std::string();
}

// Asks Chrome for login `id`'s password for `reason` (its re-authentication first); `then` hears it, or none.
Result Plaintext(PageHandler& page,
                 const base::DictValue& args,
                 api::PlaintextReason reason,
                 base::OnceCallback<void(base::WeakPtr<PageHandler>, int, std::optional<std::u16string>)> then) {
  PasswordsPrivateDelegate* delegate = page.part<Passwords>().delegate();
  const std::optional<int> id = args.FindInt("id");
  if (!delegate || !id) {
    return base::unexpected("no login");
  }
  delegate->RequestPlaintextPassword(*id, reason, base::BindOnce(std::move(then), page.weak(), *id));
  return base::Value();
}

constexpr Op kPasswordsOps[] = {
    // {id}: the password comes as a `revealed` event {id, password}; none when Chrome said no.
    {"passwords.reveal",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       return Plaintext(page, args, api::PlaintextReason::kView,
                        base::BindOnce([](base::WeakPtr<PageHandler> page, int id, std::optional<std::u16string> text) {
                          if (page) {
                            page->Emit("revealed", base::Value(base::DictValue().Set("id", id).Set(
                                                       "password", text ? base::Value(*text) : base::Value())));
                          }
                        }));
     }},
    // {id}: Chrome puts the password on the clipboard (and takes it off later); a `copied` event {id, ok} says so.
    {"passwords.copy",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       return Plaintext(page, args, api::PlaintextReason::kCopy,
                        base::BindOnce([](base::WeakPtr<PageHandler> page, int id, std::optional<std::u16string> text) {
                          if (page) {
                            page->Emit("copied", base::Value(base::DictValue().Set("id", id).Set("ok", text.has_value())));
                          }
                        }));
     }},
    // {id, username, password}: after Chrome's re-authentication; an empty password keeps the old one.
    {"passwords.edit",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       api::PasswordUiEntry change;
       change.username = Field(args, "username");
       if (std::string password = Field(args, "password"); !password.empty()) {
         change.password = std::move(password);
       }
       return Plaintext(page, args, api::PlaintextReason::kEdit,
                        base::BindOnce(
                            [](api::PasswordUiEntry change, base::WeakPtr<PageHandler> page, int id,
                               std::optional<std::u16string> text) {
                              if (!page) {
                                return;
                              }
                              change.id = id;
                              const bool ok = text && page->part<Passwords>().delegate()->ChangeCredential(change);
                              page->Emit("edited", base::Value(base::DictValue().Set("id", id).Set("ok", ok)));
                            },
                            std::move(change)));
     }},
    // {on}: Chrome's "Offer to save passwords", unless a policy sets it.
    {"passwords.saving",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       PrefService* prefs = page.profile()->GetPrefs();
       const std::optional<bool> on = args.FindBool("on");
       if (!on || prefs->IsManagedPreference(password_manager::prefs::kCredentialsEnableService)) {
         return base::unexpected("cannot change it");
       }
       prefs->SetBoolean(password_manager::prefs::kCredentialsEnableService, *on);
       return base::Value();
     }},
    // {id}: from every store it is in.
    {"passwords.delete",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       PasswordsPrivateDelegate* delegate = page.part<Passwords>().delegate();
       const std::optional<int> id = args.FindInt("id");
       if (!delegate || !id) {
         return base::unexpected("no login");
       }
       delegate->RemoveCredential(*id, api::PasswordStoreSet::kDeviceAndAccount);
       return base::Value();
     }},
    // {site, username, password}: saved on this device; Chrome refuses a bad site, an empty password, a login it has,
    // and any while a policy turns saving off.
    {"passwords.add",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       PasswordsPrivateDelegate* delegate = page.part<Passwords>().delegate();
       if (!delegate || !delegate->AddPassword(Field(args, "site"), base::UTF8ToUTF16(Field(args, "username")),
                                               base::UTF8ToUTF16(Field(args, "password")), std::u16string(),
                                               /*use_account_store=*/false)) {
         return base::unexpected("not saved");
       }
       return base::Value();
     }},
};

}  // namespace

constexpr Page kPasswordsPage = {kPasswordsHost, &PasswordsState, kPasswordsOps, nullptr,
                                 [](PageHandler& page, base::RepeatingClosure changed) -> std::unique_ptr<PagePart> {
                                   return std::make_unique<Passwords>(page.profile(), std::move(changed));
                                 }};

}  // namespace wubble
