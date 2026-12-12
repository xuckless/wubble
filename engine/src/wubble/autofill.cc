// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/autofill.h"

#include <algorithm>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <variant>

#include "base/functional/bind.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/autofill/autofill_popup_controller.h"
#include "chrome/browser/ui/autofill/autofill_popup_view.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/passwords/bubble_controllers/password_bubble_controller_base.h"
#include "chrome/browser/ui/passwords/bubble_controllers/save_update_bubble_controller.h"
#include "chrome/browser/ui/passwords/passwords_model_delegate.h"
#include "components/autofill/content/browser/content_autofill_driver.h"
#include "components/autofill/core/browser/filling/filling_product.h"
#include "components/autofill/core/browser/metrics/autofill_metrics.h"
#include "components/autofill/core/browser/suggestions/suggestion.h"
#include "components/autofill/core/browser/suggestions/suggestion_hiding_reason.h"
#include "components/autofill/core/browser/suggestions/suggestion_type.h"
#include "components/autofill/core/common/aliases.h"
#include "components/autofill/core/common/unique_ids.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/password_manager/content/browser/content_password_manager_driver.h"
#include "components/password_manager/core/browser/password_form.h"
#include "components/password_manager/core/browser/password_form_cache.h"
#include "components/password_manager/core/browser/password_form_manager.h"
#include "components/password_manager/core/browser/password_manager_interface.h"
#include "components/password_manager/core/common/password_manager_ui.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "ui/events/keycodes/keyboard_codes.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/point_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/views/view.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/notices.h"
#include "wubble/store.h"

namespace wubble {

namespace {

using autofill::AutofillPopupController;
using autofill::Suggestion;
using autofill::SuggestionType;
using Icon = autofill::Suggestion::Icon;

// The shell's glyph (browser/icons.tsx names) for a suggestion: by its type first (0.6.6 drew a key on every login,
// where Chrome puts the site's favicon over a globe), then by Chrome's icon; none for the rest. A glyph is a row.
struct TypeGlyph {
  SuggestionType type;
  std::string_view glyph;
};
constexpr TypeGlyph kTypeGlyphs[] = {
    {SuggestionType::kPasswordEntry, "key"},
    {SuggestionType::kAccountStoragePasswordEntry, "key"},
    {SuggestionType::kBackupPasswordEntry, "key"},
    {SuggestionType::kPasswordFieldByFieldFilling, "key"},
    {SuggestionType::kFillPassword, "key"},
    {SuggestionType::kAllSavedPasswordsEntry, "settings"},
    {SuggestionType::kGeneratePasswordEntry, "wand"},
    {SuggestionType::kCreditCardEntry, "card"},
    {SuggestionType::kVirtualCreditCardEntry, "card"},
    {SuggestionType::kSaveAndFillCreditCardEntry, "card"},
    {SuggestionType::kScanCreditCard, "card"},
    {SuggestionType::kManageCreditCard, "settings"},
    {SuggestionType::kIbanEntry, "bank"},
    {SuggestionType::kManageIban, "settings"},
};

// A payment row: its texts are Chrome's masked ones (last four digits), and the store scrubs them again
// (autofill.rs Row::pay).
constexpr SuggestionType kPaymentTypes[] = {
    SuggestionType::kCreditCardEntry, SuggestionType::kVirtualCreditCardEntry,
    SuggestionType::kSaveAndFillCreditCardEntry, SuggestionType::kIbanEntry,
};
struct IconGlyph {
  Icon icon;
  std::string_view glyph;
};
constexpr IconGlyph kIconGlyphs[] = {
    {Icon::kKey, "key"},       {Icon::kGlobe, "globe"},   {Icon::kSettings, "settings"}, {Icon::kAccount, "user"},
    {Icon::kMagic, "wand"},    {Icon::kOpenInNew, "open"}, {Icon::kHome, "home"},         {Icon::kWork, "briefcase"},
    {Icon::kLocation, "location"}, {Icon::kEmail, "mail"}, {Icon::kEdit, "edit"},         {Icon::kDelete, "trash"},
    {Icon::kIdCard, "id"},     {Icon::kIban, "bank"},      {Icon::kScanCreditCard, "card"},
};
// Chrome's card icons (a run of the enum, kCardGeneric to kCardVisa) are the one glyph.
bool IsCardIcon(Icon icon) {
  return icon >= Icon::kCardGeneric && icon <= Icon::kCardVisa;
}

std::string_view GlyphOf(const Suggestion& suggestion) {
  if (const auto* row = std::ranges::find(kTypeGlyphs, suggestion.type, &TypeGlyph::type);
      row != std::end(kTypeGlyphs)) {
    return row->glyph;
  }
  if (IsCardIcon(suggestion.icon)) {
    return "card";
  }
  const auto* row = std::ranges::find(kIconGlyphs, suggestion.icon, &IconGlyph::icon);
  return row != std::end(kIconGlyphs) ? row->glyph : std::string_view();
}

// A row of the store's dropdown (autofill.rs Row) for a suggestion: Chrome's main text, the first of its labels (the
// masked password, an affiliated login's site), its glyph, and whether it is a choice. Never its payload: the store's
// state reaches every shell page. Chrome's labels never hold a password (password_suggestion_generator.cc masks it);
// still, a text that is the suggestion's own password goes blank.
base::DictValue RowOf(const Suggestion& suggestion) {
  const auto* login = std::get_if<Suggestion::PasswordSuggestionDetails>(&suggestion.payload);
  const auto shown = [login](const std::u16string& text) {
    const bool secret = login && !text.empty() &&
                        (text == login->password || (login->backup_password && text == *login->backup_password));
    return base::UTF16ToUTF8(secret ? std::u16string() : text);
  };
  const std::u16string& detail = !suggestion.labels.empty() && !suggestion.labels[0].empty()
                                     ? suggestion.labels[0][0].value
                                 : !suggestion.minor_texts.empty() ? suggestion.minor_texts[0].value
                                                                   : suggestion.additional_label;
  // a row that only opens its sub-popup (an address's fields) is lit but not filled
  const std::string_view kind = suggestion.type == SuggestionType::kSeparator ? "Separator"
                                : suggestion.IsAcceptable()                    ? "Choice"
                                : suggestion.IsSelectable() && !suggestion.children.empty() ? "Group"
                                                                               : "Inert";
  return base::DictValue()
      .Set("label", shown(suggestion.main_text.value))
      .Set("detail", shown(detail))
      .Set("icon", GlyphOf(suggestion))
      .Set("kind", kind)
      .Set("sub", !suggestion.children.empty())
      .Set("pay", std::ranges::contains(kPaymentTypes, suggestion.type));
}

// The keys Chrome's popup takes from the field (PopupViewViews::HandleKeyPressEvent), as autofill.rs Key, and whether
// the page then never has them: arrows and paging always; Enter and Tab only on a lit row (they fill it); Escape
// always; Right only on a lit row with a sub-popup (it enters it); Left only inside one (it leaves); Shift+Delete only
// on a lit row (it forgets it). Chrome's Tab fills and moves on at once; the store's fill comes a task later, after
// the page could have moved the focus and closed the popup, so a Tab that fills stays here (the next one moves). A
// key with Ctrl, Alt or Meta stays the page's.
enum class Swallow { kAlways, kWhenLit, kWhenEnterable, kWhenInside };
struct KeyRow {
  int code;
  std::string_view key;
  Swallow swallow;
  bool needs_shift = false;
};
constexpr KeyRow kKeys[] = {
    {ui::VKEY_UP, "Up", Swallow::kAlways},         {ui::VKEY_DOWN, "Down", Swallow::kAlways},
    {ui::VKEY_PRIOR, "PageUp", Swallow::kAlways},  {ui::VKEY_NEXT, "PageDown", Swallow::kAlways},
    {ui::VKEY_RETURN, "Enter", Swallow::kWhenLit}, {ui::VKEY_TAB, "Tab", Swallow::kWhenLit},
    {ui::VKEY_ESCAPE, "Escape", Swallow::kAlways}, {ui::VKEY_RIGHT, "Right", Swallow::kWhenEnterable},
    {ui::VKEY_LEFT, "Left", Swallow::kWhenInside}, {ui::VKEY_DELETE, "Delete", Swallow::kWhenLit, true},
};
constexpr int kChords = blink::WebInputEvent::kControlKey | blink::WebInputEvent::kAltKey |
                        blink::WebInputEvent::kMetaKey;

// Row `row`'s children as a sub-popup of `popup` (Chrome's OpenSubPopup makes the view: Dropdown::CreateSubPopupView);
// the anchor is the field's, TOP puts the sub-popup beside the row.
void OpenSub(AutofillPopupController& popup, std::optional<int> row, bool first) {
  if (row) {
    popup.OpenSubPopup(popup.element_bounds(), popup.GetSuggestionAt(*row).children,
                       autofill::AutoselectFirstSuggestion(first));
  }
}

// What the store's command (autofill.rs Command, as serde writes it: "Dismiss", {"Select": i | null}, {"Accept": i})
// does to Chrome's popup, by name; `row` is its index, checked against the popup's rows as they are now.
struct CommandRow {
  std::string_view name;
  void (*run)(AutofillPopupController& popup, std::optional<int> row);
};
constexpr CommandRow kCommands[] = {
    {"Select",
     [](AutofillPopupController& popup, std::optional<int> row) {
       row ? popup.SelectSuggestion(*row) : popup.UnselectSuggestion();
     }},
    {"Accept",
     [](AutofillPopupController& popup, std::optional<int> row) {
       if (row) {
         popup.AcceptSuggestion(*row, autofill::AutofillMetrics::SuggestionAcceptedMethod::kMouse,
                                /*was_obscured=*/false);
       }
     }},
    {"Dismiss",
     [](AutofillPopupController& popup, std::optional<int>) {
       popup.Hide(autofill::SuggestionHidingReason::kUserAborted);
     }},
    {"OpenSub", [](AutofillPopupController& popup, std::optional<int> row) { OpenSub(popup, row, false); }},
    {"EnterSub", [](AutofillPopupController& popup, std::optional<int> row) { OpenSub(popup, row, true); }},
    {"CloseSub", [](AutofillPopupController& popup, std::optional<int>) { popup.HideSubPopup(); }},
    {"Remove",
     [](AutofillPopupController& popup, std::optional<int> row) {
       if (row) {
         popup.RemoveSuggestion(*row);
       }
     }},
};

class Dropdown;
// The popups wubble draws now, by the id the store's rows and commands name.
std::map<int, Dropdown*>& Dropdowns() {
  static base::NoDestructor<std::map<int, Dropdown*>> dropdowns;
  return *dropdowns;
}
int g_next_popup = 0;

// Chrome's popup as wubble draws it: the store's dropdown in its window (autofill.rs Dropdown), its rows the
// controller's suggestions. It never takes the focus or the keys: the controller hands it the field's.
class Dropdown : public autofill::AutofillPopupView {
 public:
  // `parent`: the id of the dropdown this is the sub-popup of, 0 for a dropdown itself.
  Dropdown(base::WeakPtr<AutofillPopupController> controller, Profile* profile, int window, int parent = 0)
      : controller_(std::move(controller)),
        profile_(profile),
        window_(window),
        parent_(parent),
        id_(++g_next_popup) {
    Dropdowns()[id_] = this;
  }
  Dropdown(const Dropdown&) = delete;
  Dropdown& operator=(const Dropdown&) = delete;
  ~Dropdown() override { Dropdowns().erase(id_); }

  // The live popup the store's `popup` of `window` in `profile` is, if it still shows.
  static AutofillPopupController* Find(Profile* profile, std::optional<int> window, std::optional<int> popup) {
    const auto found = popup ? Dropdowns().find(*popup) : Dropdowns().end();
    const Dropdown* dropdown = found != Dropdowns().end() ? found->second : nullptr;
    return dropdown && dropdown->profile_ == profile && dropdown->window_ == window ? dropdown->controller_.get()
                                                                                   : nullptr;
  }
  // `window`'s popups: TOP drew their dropdown.
  static void Presented(int window) {
    for (const auto& [id, dropdown] : Dropdowns()) {
      if (dropdown->window_ == window && dropdown->controller_) {
        dropdown->controller_->OnPopupPainted();
      }
    }
  }

  // autofill::AutofillPopupView:
  bool Show(autofill::AutoselectFirstSuggestion autoselect_first_suggestion) override {
    Report(*autoselect_first_suggestion);
    return true;
  }
  void Hide() override {
    controller_ = nullptr;
    Send(base::DictValue().Set("Hidden", base::DictValue().Set("popup", id_)));
    // the controller lets go of its view as it hides it (AutofillPopupControllerImpl::HideViewAndDie)
    base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, this);
  }
  bool HandleKeyPressEvent(const input::NativeWebKeyboardEvent& event) override {
    // The controller offers a key to its sub-popup's view first, then to its own: the dropdown's takes them all (the
    // store knows which popup the keys are in).
    const auto* key = std::ranges::find(kKeys, event.windows_key_code, &KeyRow::code);
    if (parent_ || key == std::end(kKeys) || (event.GetModifiers() & kChords) ||
        (key->needs_shift && !(event.GetModifiers() & blink::WebInputEvent::kShiftKey))) {
      return false;
    }
    // whether the key is the popup's as it comes (the store hears it after this returns)
    const bool takes = Takes(key->swallow);
    Send(base::DictValue().Set("Key", base::DictValue().Set("popup", id_).Set("key", key->key)));
    return takes;
  }
  void OnSuggestionsChanged(bool prefer_prev_arrow_side) override { Report(/*first=*/false); }
  bool OverlapsWithPictureInPictureWindow() const override { return false; }
  void AxAnnounce(const std::u16string& text) override {}
  std::optional<int32_t> GetAxUniqueId() override { return std::nullopt; }
  // A row's children are a sub-popup: its own view, drawn beside the row; one level, as Chrome's address popups go.
  base::WeakPtr<autofill::AutofillPopupView> CreateSubPopupView(
      base::WeakPtr<AutofillPopupController> sub_controller) override {
    if (parent_) {
      return nullptr;
    }
    // the sub-popup's own tree is the controller's: it deletes this view as it hides (Hide)
    return (new Dropdown(std::move(sub_controller), profile_, window_, id_))->GetWeakPtr();
  }
  std::optional<size_t> GetIndexOfSubPopupAnchorSuggestion() const override {
    const base::DictValue* dropdown = Rows().dropdown;
    return dropdown ? dropdown->FindInt("open_sub") : std::nullopt;
  }
  bool HasFocus() const override { return false; }
  base::WeakPtr<autofill::AutofillPopupView> GetWeakPtr() override { return weak_factory_.GetWeakPtr(); }

 private:
  // autofill.rs Input, as serde writes it, into the store.
  void Send(base::DictValue input) {
    Store::Of(profile_).Dispatch(Action("AutofillInput").Set("window", window_).Set("input", std::move(input)));
  }
  // The rows as they are now, under the field (its screen bounds, in the window: TOP's px).
  void Report(bool first) {
    WubbleHostView* host = WubbleHostView::ForWindow(window_);
    if (!controller_ || !host) {
      return;
    }
    const gfx::RectF& bounds = controller_->element_bounds();
    gfx::Point at = gfx::ToRoundedPoint(bounds.origin());
    views::View::ConvertPointFromScreen(host, &at);
    base::ListValue rows;
    for (const Suggestion& suggestion : controller_->GetSuggestions()) {
      rows.Append(RowOf(suggestion));
    }
    Send(base::DictValue().Set("Shown", base::DictValue()
                                            .Set("popup", id_)
                                            .Set("field", base::DictValue()
                                                              .Set("x", at.x())
                                                              .Set("y", at.y())
                                                              .Set("w", bounds.width())
                                                              .Set("h", bounds.height()))
                                            .Set("rows", std::move(rows))
                                            .Set("first", first)
                                            .Set("parent", parent_ ? base::Value(parent_) : base::Value())));
  }
  // This window's autofill rows in the store (Session::autofill): its dropdown, and the popup the keys are in.
  struct StoreRows {
    const base::DictValue* dropdown;
    const base::DictValue* keys;  // the popup the keys are in: the sub-popup once they entered it, else the dropdown
  };
  StoreRows Rows() const {
    const base::Value& state = Store::Of(profile_).state();
    const base::DictValue* autofill =
        state.is_dict() ? state.GetDict().FindDictByDottedPath(base::StrCat({"session.autofill.", base::NumberToString(window_)}))
                        : nullptr;
    const base::DictValue* dropdown = autofill ? autofill->FindDict("dropdown") : nullptr;
    const base::DictValue* sub = autofill ? autofill->FindDict("sub") : nullptr;
    return {dropdown, sub && autofill->FindBool("in_sub").value_or(false) ? sub : dropdown};
  }
  // Whether the key `swallow` names is the popup's now, by the store's rows: a row lit where the keys are; one with a
  // sub-popup lit, the keys not in a sub-popup; the keys in one.
  bool Takes(Swallow swallow) const {
    const StoreRows rows = Rows();
    const base::DictValue* dropdown = rows.dropdown;
    const auto lit = [](const base::DictValue* popup) { return popup ? popup->FindInt("selected") : std::nullopt; };
    const std::optional<int> lit_root = lit(dropdown);
    const bool inside = rows.keys != dropdown;
    switch (swallow) {
      case Swallow::kAlways:
        return true;
      case Swallow::kWhenLit:
        return lit(rows.keys).has_value();
      case Swallow::kWhenEnterable: {
        const base::ListValue* list = dropdown ? dropdown->FindList("rows") : nullptr;
        const base::DictValue* row = list && lit_root && *lit_root >= 0 && *lit_root < static_cast<int>(list->size())
                                         ? (*list)[*lit_root].GetIfDict()
                                         : nullptr;
        return !inside && row && row->FindBool("sub").value_or(false);
      }
      case Swallow::kWhenInside:
        return inside;
    }
    return false;
  }

  base::WeakPtr<AutofillPopupController> controller_;
  raw_ptr<Profile> profile_;
  const int window_;
  const int parent_;
  const int id_;
  base::WeakPtrFactory<Dropdown> weak_factory_{this};
};

// Chrome's offer to save or update a login while wubble shows it: the save bubble's own controller lives as long as
// the prompt, so Chrome counts it shown (OnBubbleShown) until it goes (OnBubbleClosing).
struct Offer {
  int window;
  bool update;
  base::WeakPtr<content::WebContents> contents;
  std::unique_ptr<SaveUpdateBubbleController> controller;
};
std::map<int, Offer>& Offers() {
  static base::NoDestructor<std::map<int, Offer>> offers;
  return *offers;
}
int g_next_offer = 0;

password_manager::ui::State StateOf(content::WebContents* contents) {
  const base::WeakPtr<PasswordsModelDelegate> delegate = PasswordsModelDelegateFromWebContents(contents);
  return delegate ? delegate->GetState() : password_manager::ui::INACTIVE_STATE;
}

bool Offering(password_manager::ui::State state) {
  return state == password_manager::ui::PENDING_PASSWORD_STATE ||
         state == password_manager::ui::PENDING_PASSWORD_UPDATE_STATE;
}

// The offer goes, and Chrome hears its bubble closed; `gone`: the store hears it too (it did not close it itself).
void Withdraw(std::map<int, Offer>::iterator offer, bool gone) {
  const int id = offer->first;
  std::unique_ptr<SaveUpdateBubbleController> controller = std::move(offer->second.controller);
  WubbleHostView* host = WubbleHostView::ForWindow(offer->second.window);
  Offers().erase(offer);
  if (gone && host && host->browser()) {
    Store::Of(host->browser()->GetProfile())
        .Dispatch(Action("AutofillInput")
                      .Set("window", host->window())
                      .Set("input", base::DictValue().Set("PromptGone", base::DictValue().Set("prompt", id))));
  }
  LOG(WARNING) << "wubble: password prompt " << id << " withdrawn (gone=" << gone << ")";
  controller->OnBubbleClosing();
}

// g_wubble_password_bubble: an offer to save or update, in a window wubble draws, is the store's prompt.
bool ShowPrompt(content::WebContents* contents, bool automatic) {
  WubbleHostView* host = DrawnHost(contents);
  base::WeakPtr<PasswordsModelDelegate> delegate = PasswordsModelDelegateFromWebContents(contents);
  if (!host || !delegate || !Offering(delegate->GetState())) {
    LOG(WARNING) << "wubble: password prompt not drawn (host=" << (host ? 1 : 0)
                 << " delegate=" << (delegate ? 1 : 0)
                 << " state=" << (delegate ? delegate->GetState() : -1) << ")";
    return false;
  }
  // a page makes one offer at a time: a new one takes the old one's place
  for (auto offer = Offers().begin(); offer != Offers().end();) {
    const auto next = std::next(offer);
    if (offer->second.contents.get() == contents) {
      Withdraw(offer, /*gone=*/true);
    }
    offer = next;
  }
  auto controller = std::make_unique<SaveUpdateBubbleController>(
      delegate, automatic ? PasswordBubbleControllerBase::DisplayReason::kAutomatic
                          : PasswordBubbleControllerBase::DisplayReason::kUserAction);
  const int id = ++g_next_offer;
  const bool update = controller->IsCurrentStateUpdate();
  Store::Of(host->browser()->GetProfile())
      .Dispatch(Action("AutofillInput")
                    .Set("window", host->window())
                    .Set("input", base::DictValue().Set(
                                      "Prompt", base::DictValue()
                                                    .Set("prompt", id)
                                                    .Set("title", base::UTF16ToUTF8(controller->GetTitle()))
                                                    .Set("username", base::UTF16ToUTF8(
                                                                         controller->pending_password().username_value))
                                                    .Set("update", update))));
  Offers().emplace(id, Offer{host->window(), update, contents->GetWeakPtr(), std::move(controller)});
  LOG(WARNING) << "wubble: password prompt " << id << " drawn (update=" << update << ")";
  return true;
}

// After a change of a page's passwords state (g_wubble_passwords_changed, run after Chrome's own update): offers whose
// page went, or no longer offers, go; and the store hears whether the page has saved logins (the key chip).
void Follow(base::WeakPtr<content::WebContents> contents) {
  for (auto offer = Offers().begin(); offer != Offers().end();) {
    const auto next = std::next(offer);
    content::WebContents* page = offer->second.contents.get();
    if (!page || (page == contents.get() && !Offering(StateOf(page)))) {
      Withdraw(offer, /*gone=*/true);
    }
    offer = next;
  }
  WubbleHostView* host = contents ? DrawnHost(contents.get()) : nullptr;
  tabs::TabInterface* tab = host ? tabs::TabInterface::MaybeGetFromContents(contents.get()) : nullptr;
  if (tab) {
    Store::Of(host->browser()->GetProfile())
        .Dispatch(Action("PasswordLogins")
                      .Set("tab", tab->GetHandle().raw_value())
                      .Set("on", StateOf(contents.get()) == password_manager::ui::MANAGE_STATE));
  }
}

}  // namespace

void StartAutofill() {
  g_wubble_autofill_popup =
      [](base::WeakPtr<AutofillPopupController> controller) -> base::WeakPtr<autofill::AutofillPopupView> {
    // The products wubble's dropdown draws, sub-popups included (autofill.rs): passwords, a <datalist>'s options (a
    // field's own, first, before any of Chrome's, as 0.6.6's datalist.rs listed them under the field), addresses, cards,
    // IBANs and past entries. The rest (promo codes, Autofill AI, passkeys...) and any popup with a search bar or tabs
    // (autofill-popup.patch) keep Chrome's own.
    static constexpr autofill::FillingProduct kDrawn[] = {
        autofill::FillingProduct::kPassword, autofill::FillingProduct::kDataList,
        autofill::FillingProduct::kAddress,  autofill::FillingProduct::kCreditCard,
        autofill::FillingProduct::kIban,     autofill::FillingProduct::kAutocomplete,
    };
    WubbleHostView* host = controller && std::ranges::contains(kDrawn, controller->GetMainFillingProduct())
                               ? DrawnHost(controller->GetWebContents())
                               : nullptr;
    if (!host || !host->browser()) {
      return nullptr;
    }
    return (new Dropdown(std::move(controller), host->browser()->GetProfile(), host->window()))->GetWeakPtr();
  };
  g_wubble_password_bubble = &ShowPrompt;
  // Chrome calls it from inside its controller, which an offer's close calls back into: after it, in a task.
  g_wubble_passwords_changed = [](content::WebContents* contents) {
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE,
                                                             base::BindOnce(&Follow, contents->GetWeakPtr()));
  };
}

void RunAutofill(Profile* profile, const base::DictValue& effect) {
  AutofillPopupController* popup = Dropdown::Find(profile, effect.FindInt("window"), effect.FindInt("popup"));
  const base::Value* command = effect.Find("command");
  if (!popup || !command) {
    return;
  }
  // a unit command is its name; the others {name: argument}
  std::string_view named;
  std::optional<int> row;
  if (const std::string* name = command->GetIfString()) {
    named = *name;
  } else if (const base::DictValue* call = command->GetIfDict(); call && call->size() == 1) {
    const auto [key, argument] = *call->begin();
    named = key;
    row = argument.GetIfInt();
  }
  const auto* run = std::ranges::find(kCommands, named, &CommandRow::name);
  // the rows may have changed since the store saw them: an index past them is no row
  if (run == std::end(kCommands) || (row && (*row < 0 || *row >= popup->GetLineCount()))) {
    return;
  }
  run->run(*popup, row);
}

void AnswerPassword(const base::DictValue& effect) {
  const std::optional<int> id = effect.FindInt("prompt");
  const std::string* answer = effect.FindString("answer");
  const auto offer = id ? Offers().find(*id) : Offers().end();
  if (offer == Offers().end() || !answer || offer->second.window != effect.FindInt("window")) {
    return;
  }
  // 0.6.6's buttons as Chrome's save bubble answers them (password_save_update_view.cc): an update has no Never, and
  // its Not now is No thanks. Each answer is a row.
  struct AnswerRow {
    std::string_view answer;
    bool update;
    void (SaveUpdateBubbleController::*run)();
  };
  static constexpr AnswerRow kAnswers[] = {
      {"Save", false, &SaveUpdateBubbleController::OnSaveClicked},
      {"Save", true, &SaveUpdateBubbleController::OnSaveClicked},
      {"Never", false, &SaveUpdateBubbleController::OnNeverForThisSiteClicked},
      {"NotNow", false, &SaveUpdateBubbleController::OnNotNowClicked},
      {"Never", true, &SaveUpdateBubbleController::OnNoThanksClicked},
      {"NotNow", true, &SaveUpdateBubbleController::OnNoThanksClicked},
  };
  const auto* row = std::ranges::find_if(kAnswers, [&](const AnswerRow& entry) {
    return entry.answer == *answer && entry.update == offer->second.update;
  });
  if (row != std::end(kAnswers)) {
    (offer->second.controller.get()->*row->run)();
  }
  // the store closed its prompt with the answer
  Withdraw(offer, /*gone=*/false);
}

void ShowLogins(content::WebContents* contents) {
  content::RenderFrameHost* frame = contents->GetPrimaryMainFrame();
  password_manager::ContentPasswordManagerDriver* passwords =
      password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(frame);
  autofill::ContentAutofillDriver* driver = autofill::ContentAutofillDriver::GetForRenderFrameHost(frame);
  password_manager::PasswordManagerInterface* manager = passwords ? passwords->GetPasswordManager() : nullptr;
  password_manager::PasswordFormCache* cache = manager ? manager->GetPasswordFormCache() : nullptr;
  if (!driver || !cache) {
    return;
  }
  // The main frame's first sign-in form Chrome parsed (a sign-up form has no current password): its username field,
  // else its password field, as if clicked, so Chrome's dropdown shows there and fills that form.
  for (const std::unique_ptr<password_manager::PasswordFormManager>& form : cache->GetFormManagers()) {
    const password_manager::PasswordForm* parsed = form->GetParsedObservedForm();
    if (form->GetDriver().get() != passwords || !parsed || !parsed->password_element_renderer_id) {
      continue;
    }
    const autofill::FieldRendererId field = parsed->username_element_renderer_id
                                                ? parsed->username_element_renderer_id
                                                : parsed->password_element_renderer_id;
    // Chrome shows suggestions only in a focused page
    contents->Focus();
    // ContentAutofillDriver keeps its override private: the call goes through AutofillDriver's, which is public
    static_cast<autofill::AutofillDriver*>(driver)->RendererShouldTriggerSuggestions(
        {driver->GetFrameToken(), field}, autofill::AutofillSuggestionTriggerSource::kFormControlElementClicked);
    return;
  }
}

void AutofillPresented(int window) {
  Dropdown::Presented(window);
}

}  // namespace wubble
