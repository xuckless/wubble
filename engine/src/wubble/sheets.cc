// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// What each question does on its answer is Chrome's own dialog's, ported: JavaScriptTabModalDialogViewViews and
// AppModalDialogViewViews (the dialog manager's callbacks), LoginHandlerViewsDialog (SetAuth, CancelAuth),
// ExternalProtocolDialog::OnDialogAccepted (the per-site "always" and the launch), DownloadPermissionRequest (Accept),
// ExtensionInstallDialogView::OnDialogAccepted and OnDialogCanceled; Chromium 159, BSD-3-Clause. The wording of the
// link and download questions is wubble 0.6.6's (crates/wubble/src/prompt.rs permission_text).

#include "wubble/sheets.h"

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/strcat.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/types/optional_util.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/extensions/extension_install_prompt.h"
#include "chrome/browser/extensions/extension_install_prompt_show_params.h"
#include "chrome/browser/external_protocol/external_protocol_handler.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/bookmarks/bookmark_stats.h"
#include "chrome/browser/ui/bookmarks/bookmark_utils.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/login/login_handler.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/common/pref_names.h"
#include "components/bookmarks/browser/bookmark_client.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/bookmarks/browser/bookmark_utils.h"
#include "components/bookmarks/common/bookmark_metrics.h"
#include "components/bookmarks/common/bookmark_pref_names.h"
#include "components/javascript_dialogs/app_modal_dialog_controller.h"
#include "components/javascript_dialogs/app_modal_dialog_view.h"
#include "components/javascript_dialogs/tab_modal_dialog_view.h"
#include "components/prefs/pref_service.h"
#include "components/tabs/public/tab_interface.h"
#include "components/url_formatter/elide_url.h"
#include "content/public/browser/page.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_delegate.h"
#include "content/public/browser/web_contents_observer.h"
#include "extensions/browser/install_prompt_data.h"
#include "ui/gfx/text_elider.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "wubble/host_view.h"
#include "wubble/install_hooks.h"
#include "wubble/sheet_hooks.h"
#include "wubble/store.h"

namespace wubble::sheets {

namespace {

// The longest link a question shows whole (0.6.6's LINK_CHARS): the middle of a longer one is elided.
constexpr size_t kLinkChars = 80;

// What TOP's sheet gave with the answer (Give).
struct Reply {
  std::u16string text;
  std::u16string username;
  std::u16string password;
  bool remember = false;
  // The bookmark sheet's: the folder picked (its id), and Remove bookmark.
  int64_t folder = -1;
  bool remove = false;
};

// A page's question in a window's sheet: what asked waits here until the store answers it (Answer), or goes first
// (Gone). One per kind of question below.
class Pending : public content::WebContentsObserver {
 public:
  // `page`: the tab whose going takes the question with it (none: it lives until answered).
  explicit Pending(content::WebContents* page) : content::WebContentsObserver(page) {}
  ~Pending() override = default;

  // The user accepted (`allow`) or cancelled, with `reply`.
  virtual void Answer(bool allow) = 0;

  int64_t id = 0;
  // The store's window that asks.
  int window = 0;
  Reply reply;

 protected:
  // content::WebContentsObserver:
  void WebContentsDestroyed() override;
};

// Every question waiting, by the store's id for it.
std::map<int64_t, std::unique_ptr<Pending>>& Asks() {
  static base::NoDestructor<std::map<int64_t, std::unique_ptr<Pending>>> asks;
  return *asks;
}

// Never inline: a question goes or is answered from inside Chrome's own calls into it (a dialog manager closing its
// dialog, the dialog queue showing the next), which still use it after.
void Drop(std::unique_ptr<Pending> pending) {
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(pending));
}

// Question `id` went unanswered: the store's sheet stops asking it (a closed window's store dropped it already).
void Gone(int64_t id) {
  auto node = Asks().extract(id);
  if (node.empty()) {
    return;
  }
  WubbleHostView* host = WubbleHostView::ForWindow(node.mapped()->window);
  if (host && host->browser()) {
    Store::Of(host->browser()->GetProfile()).Dispatch(Action("SheetGone").Set("ask", static_cast<double>(id)));
  }
  Drop(std::move(node.mapped()));
}

void Pending::WebContentsDestroyed() {
  Gone(id);
}

// The wubble window that asks about `page`: the normal window whose strip holds it (a little window has no TOP), or
// null, and Chrome asks.
WubbleHostView* WindowOf(content::WebContents* page) {
  tabs::TabInterface* tab = page ? tabs::TabInterface::MaybeGetFromContents(page) : nullptr;
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  WubbleHostView* host = browser ? WubbleHostView::ForBrowser(browser) : nullptr;
  return host && host->kind() == WubbleHostView::Kind::kWindow ? host : nullptr;
}

// Asks `question` (state.rs Question) in `window`'s sheet for `pending`, which waits from now on.
void Ask(WubbleHostView& window, base::DictValue question, std::unique_ptr<Pending> pending) {
  static int64_t last = 0;
  const int64_t id = ++last;
  pending->id = id;
  pending->window = window.window();
  Asks().emplace(id, std::move(pending));
  Store::Of(window.browser()->GetProfile())
      .Dispatch(Action("SheetAsked")
                    .Set("ask", static_cast<double>(id))
                    .Set("window", window.window())
                    .Set("question", std::move(question)));
}

// An alert, confirm or prompt as the sheet asks it: Chrome's title ("<site> says") over the page's message, OK, and
// Cancel but for an alert; a prompt's field starts with the page's text. Enter accepts, as in 0.6.6's dialog sheet.
base::DictValue DialogQuestion(const std::u16string& title,
                               content::JavaScriptDialogType type,
                               const std::u16string& message,
                               const std::u16string& default_prompt) {
  base::DictValue question = base::DictValue()
                                 .Set("title", title)
                                 .Set("message", message)
                                 .Set("accept", "OK")
                                 .Set("cancel", type == content::JAVASCRIPT_DIALOG_TYPE_ALERT ? "" : "Cancel")
                                 .Set("enter", true);
  if (type == content::JAVASCRIPT_DIALOG_TYPE_PROMPT) {
    question.Set("field", base::DictValue().Set("Text", base::DictValue().Set("text", default_prompt)));
  }
  return question;
}

// A site's origin as a question names it, or "This page" for an opaque one.
std::u16string SiteName(const std::optional<url::Origin>& origin) {
  return origin && !origin->opaque()
             ? url_formatter::FormatOriginForSecurityDisplay(*origin, url_formatter::SchemeDisplay::OMIT_CRYPTOGRAPHIC)
             : u"This page";
}

// ----- alert, confirm, prompt: the tab's dialog manager (javascript_dialogs::TabModalDialogManager) holds it as its
// dialog's view.
class TabDialog final : public Pending, public javascript_dialogs::TabModalDialogView {
 public:
  TabDialog(content::WebContents* page,
            content::JavaScriptDialogType type,
            std::u16string default_prompt,
            base::OnceCallback<void(bool, const std::u16string&)> answered,
            base::OnceClosure closed)
      : Pending(page),
        type_(type),
        default_prompt_(std::move(default_prompt)),
        answered_(std::move(answered)),
        closed_(std::move(closed)) {}

  base::WeakPtr<TabDialog> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }

  // Pending:
  void Answer(bool allow) override {
    if (answered_) {
      std::move(answered_).Run(allow,
                               allow && type_ == content::JAVASCRIPT_DIALOG_TYPE_PROMPT ? reply.text : std::u16string());
    }
  }

  // javascript_dialogs::TabModalDialogView: the manager closes it (another dialog, a navigation, its tab hidden).
  void CloseDialogWithoutCallback() override {
    answered_.Reset();
    closed_.Reset();
    Gone(id);
  }
  std::u16string GetUserInput() override { return default_prompt_; }

 private:
  // content::WebContentsObserver: its page hidden (another row shown, the window minimized), the sheet no longer asks
  // about the page it covers; the manager hears the dialog closed (an alert's page went on already).
  void OnVisibilityChanged(content::Visibility visibility) override {
    if (visibility != content::Visibility::HIDDEN || !Asks().contains(id)) {
      return;
    }
    base::OnceClosure closed = std::move(closed_);
    answered_.Reset();
    Gone(id);
    if (closed) {
      std::move(closed).Run();
    }
  }

  const content::JavaScriptDialogType type_;
  const std::u16string default_prompt_;
  base::OnceCallback<void(bool, const std::u16string&)> answered_;
  base::OnceClosure closed_;
  base::WeakPtrFactory<TabDialog> weak_factory_{this};
};

// ----- beforeunload, and the dialogs of pages outside a tab's manager: the app-modal dialog queue's view, which owns
// its controller (as AppModalDialogViewViews does); the controller watches the page.
class AppDialog final : public Pending, public javascript_dialogs::AppModalDialogView {
 public:
  explicit AppDialog(std::unique_ptr<javascript_dialogs::AppModalDialogController> controller)
      : Pending(nullptr), controller_(std::move(controller)) {}

  // Pending:
  void Answer(bool allow) override {
    if (allow) {
      controller_->OnAccept(reply.text, /*suppress_js_messages=*/false);
    } else {
      controller_->OnCancel(/*suppress_js_messages=*/false);
    }
  }

  // javascript_dialogs::AppModalDialogView: the sheet shows it from the store; the queue closes it (the page went,
  // its dialogs cancelled), or DevTools answers it.
  void ShowAppModalDialog() override {}
  void ActivateAppModalDialog() override {}
  void CloseAppModalDialog() override {
    controller_->OnClose();
    Gone(id);
  }
  void AcceptAppModalDialog() override {
    controller_->OnAccept(controller_->default_prompt_text(), false);
    Gone(id);
  }
  void CancelAppModalDialog() override {
    controller_->OnCancel(false);
    Gone(id);
  }
  bool IsShowing() const override { return true; }

 private:
  std::unique_ptr<javascript_dialogs::AppModalDialogController> controller_;
};

// ----- HTTP authentication: the login handler (LoginHandlerViews) asks, and says when its question closes.
class SignIn;
std::map<const LoginHandler*, SignIn*>& Logins() {
  static base::NoDestructor<std::map<const LoginHandler*, SignIn*>> logins;
  return *logins;
}

class SignIn final : public Pending {
 public:
  SignIn(content::WebContents* page, LoginHandler* handler) : Pending(page), handler_(handler) {
    Logins().emplace(handler, this);
  }
  ~SignIn() override {
    if (handler_) {
      Logins().erase(handler_);
    }
  }

  // The handler closes its question (answered here or in another tab of its realm, cancelled, gone): never touched
  // after.
  static void Closed(LoginHandler* handler) {
    auto node = Logins().extract(handler);
    if (!node.empty()) {
      node.mapped()->handler_ = nullptr;
      Gone(node.mapped()->id);
    }
  }

  // Pending: (the handler closes its question meanwhile)
  void Answer(bool allow) override {
    LoginHandler* handler = handler_;
    if (handler && allow) {
      handler->SetAuth(reply.username, reply.password);
    } else if (handler) {
      handler->CancelAuth(/*notify_others=*/true);
    }
  }

 private:
  raw_ptr<LoginHandler> handler_;
};

// ----- a link to another app (ExternalProtocolDialog).
class OpenApp final : public Pending {
 public:
  OpenApp(content::WebContents* page,
          const GURL& url,
          const std::optional<url::Origin>& origin,
          const content::WeakDocumentPtr& document)
      : Pending(page), url_(url), origin_(origin), document_(document) {}

  // Pending: opened, and with "always" ticked (offered only where Chrome would) its site's links of the scheme open
  // without asking from now on.
  void Answer(bool allow) override {
    if (!allow || !web_contents()) {
      return;
    }
    if (reply.remember && ExternalProtocolHandler::MayRememberAllowDecisionsForThisOrigin(base::OptionalToPtr(origin_))) {
      ExternalProtocolHandler::SetBlockState(url_.GetScheme(), *origin_, ExternalProtocolHandler::DONT_BLOCK,
                                             Profile::FromBrowserContext(web_contents()->GetBrowserContext()));
    }
    ExternalProtocolHandler::LaunchUrlWithoutSecurityCheck(url_, web_contents(), document_);
  }

 private:
  const GURL url_;
  const std::optional<url::Origin> origin_;
  const content::WeakDocumentPtr document_;
};

// ----- more automatic downloads (DownloadRequestLimiter's prompt).
class Downloads final : public Pending {
 public:
  Downloads(content::WebContents* page, base::OnceCallback<void(bool)> allow)
      : Pending(page), allow_(std::move(allow)) {}

  // Pending:
  void Answer(bool allow) override {
    if (allow_) {
      std::move(allow_).Run(allow);
    }
  }

 private:
  base::OnceCallback<void(bool)> allow_;
};

// ----- adding an extension (ExtensionInstallDialogView). Its answer must come (ExtensionInstallPrompt::ShowDialog):
// one that goes unanswered cancels.
class Install final : public Pending {
 public:
  Install(content::WebContents* page,
          std::unique_ptr<ExtensionInstallPromptShowParams> params,
          ExtensionInstallPrompt::DoneCallback done,
          std::unique_ptr<extensions::InstallPromptData> prompt)
      : Pending(page), params_(std::move(params)), done_(std::move(done)), prompt_(std::move(prompt)) {
    prompt_->OnDialogOpened();
  }
  ~Install() override { Answer(false); }

  // Pending:
  void Answer(bool allow) override {
    if (!done_) {
      return;
    }
    if (allow) {
      prompt_->OnDialogAccepted();
    } else {
      prompt_->OnDialogCanceled();
    }
    std::move(done_).Run(ExtensionInstallPrompt::DoneCallbackPayload(
        allow ? ExtensionInstallPrompt::Result::ACCEPTED : ExtensionInstallPrompt::Result::USER_CANCELED));
  }

 private:
  std::unique_ptr<ExtensionInstallPromptShowParams> params_;
  ExtensionInstallPrompt::DoneCallback done_;
  std::unique_ptr<extensions::InstallPromptData> prompt_;
};

// The prompts the sheet asks: an install, a re-enable, more permissions, each a plain Add or Cancel. Chrome keeps the
// others (an enterprise request with its justification, a parent's approval, the site access choice of withheld
// permissions, an external or remote install).
bool Plain(const extensions::InstallPromptData& prompt) {
  using Type = extensions::InstallPromptData::PromptType;
  const Type type = prompt.type();
  return (type == Type::INSTALL_PROMPT || type == Type::RE_ENABLE_PROMPT || type == Type::PERMISSIONS_PROMPT) &&
         !prompt.requires_parent_permission() && !prompt.ShouldWithheldPermissionsOnDialogAccept() &&
         !prompt.GetAcceptButtonLabel().empty();
}

// The window an install asks in: its page's, its window's, else the window last active (Chrome's dialog would stand
// alone); null when that is not a wubble window.
WubbleHostView* InstallWindow(ExtensionInstallPromptShowParams& params) {
  if (content::WebContents* page = params.GetParentWebContents()) {
    return WindowOf(page);
  }
  if (gfx::NativeWindow parent = params.GetParentWindow()) {
    for (WubbleHostView* host : WubbleHostView::ForProfile(params.profile())) {
      if (host->kind() == WubbleHostView::Kind::kWindow && host->browser() && host->GetWidget() &&
          host->GetWidget()->GetNativeWindow() == parent) {
        return host;
      }
    }
    return nullptr;
  }
  WubbleHostView* last = WubbleHostView::LastWindow(params.profile());
  return last && last->browser() ? last : nullptr;
}


// ----- a page's bookmark (0.6.6's bookmark sheet, on Chrome's bookmark model): Ctrl+D and the address field's star.
// The sheet's answer is what Chrome's bubble did on its close (BookmarkBubbleView): Save adds the page or changes its
// bookmark's name and folder, Remove removes every bookmark of the page; Cancel and the page going leave things as
// they were.
class Bookmark final : public Pending {
 public:
  Bookmark(content::WebContents* page, GURL url, std::u16string title)
      : Pending(page), url_(std::move(url)), title_(std::move(title)) {}

  // Pending:
  void Answer(bool allow) override {
    content::WebContents* page = web_contents();
    bookmarks::BookmarkModel* model =
        page ? BookmarkModelFactory::GetForBrowserContext(page->GetBrowserContext()) : nullptr;
    if (!model || !model->loaded()) {
      return;
    }
    if (reply.remove) {
      bookmarks::RemoveAllBookmarks(model, url_, FROM_HERE);
      return;
    }
    if (!allow) {
      return;
    }
    const bookmarks::BookmarkNode* chosen = bookmarks::GetBookmarkNodeByID(model, reply.folder);
    const bookmarks::BookmarkNode* parent =
        chosen && bookmarks::PruneFoldersForDisplay(model, chosen) ? chosen
                                                                   : bookmarks::GetParentForNewNodes(model, url_);
    const std::u16string name = reply.text.empty() ? title_ : reply.text;
    if (const bookmarks::BookmarkNode* bookmark = model->GetMostRecentlyAddedUserNodeForURL(url_)) {
      if (bookmark->GetTitle() != name) {
        model->SetTitle(bookmark, name, bookmarks::metrics::BookmarkEditSource::kUser);
      }
      if (bookmark->parent() != parent) {
        model->Move(bookmark, parent, parent->children().size());
      }
      return;
    }
    model->AddURL(parent, parent->children().size(), name, url_, nullptr, std::nullopt, std::nullopt,
                  /*added_by_user=*/true);
    RecordBookmarksAdded(Profile::FromBrowserContext(page->GetBrowserContext()));
  }

 private:
  // content::WebContentsObserver: a new page, or this one hidden (another row shown), is not what was asked about.
  void PrimaryPageChanged(content::Page&) override { Gone(id); }
  void OnVisibilityChanged(content::Visibility visibility) override {
    if (visibility == content::Visibility::HIDDEN) {
      Gone(id);
    }
  }

  const GURL url_;
  const std::u16string title_;
};

// Chrome's folders the sheet offers (visible, not managed: PruneFoldersForDisplay), flattened in the tree's order.
void AddFolders(const bookmarks::BookmarkModel* model, const bookmarks::BookmarkNode* node, int depth,
                base::ListValue& out) {
  for (const auto& child : node->children()) {
    if (child->is_folder() && bookmarks::PruneFoldersForDisplay(model, child.get())) {
      out.Append(base::DictValue().Set("id", static_cast<double>(child->id())).Set("label", child->GetTitle()).Set(
          "depth", depth));
      AddFolders(model, child.get(), depth + 1, out);
    }
  }
}

}  // namespace

void Start() {
  g_wubble_js_dialog = [](content::WebContents* contents, const std::u16string& title,
                          content::JavaScriptDialogType type, const std::u16string& message,
                          const std::u16string& default_prompt,
                          base::OnceCallback<void(bool, const std::u16string&)>& answered,
                          base::OnceClosure& closed) -> base::WeakPtr<javascript_dialogs::TabModalDialogView> {
    WubbleHostView* window = WindowOf(contents);
    if (!window) {
      return nullptr;
    }
    auto dialog =
        std::make_unique<TabDialog>(contents, type, default_prompt, std::move(answered), std::move(closed));
    base::WeakPtr<TabDialog> view = dialog->GetWeakPtr();
    Ask(*window, DialogQuestion(title, type, message, default_prompt), std::move(dialog));
    return view;
  };
  g_wubble_app_modal_dialog =
      [](std::unique_ptr<javascript_dialogs::AppModalDialogController>& controller)
      -> javascript_dialogs::AppModalDialogView* {
    content::WebContents* page = controller->web_contents();
    WubbleHostView* window = WindowOf(page);
    if (!window) {
      return nullptr;
    }
    // As Chrome's: the page asking comes to the front first.
    if (page->GetDelegate()) {
      page->GetDelegate()->ActivateContents(page);
    }
    // beforeunload: Chrome's "Leave site?" or "Reload site?" and its message; Leave or Reload, as 0.6.6's sheet.
    base::DictValue question =
        controller->is_before_unload_dialog()
            ? base::DictValue()
                  .Set("title", controller->title())
                  .Set("message", controller->message_text())
                  .Set("accept", controller->is_reload() ? "Reload" : "Leave")
                  .Set("cancel", "Cancel")
                  .Set("enter", true)
            : DialogQuestion(controller->title(), controller->javascript_dialog_type(), controller->message_text(),
                             controller->default_prompt_text());
    auto dialog = std::make_unique<AppDialog>(std::move(controller));
    AppDialog* view = dialog.get();
    Ask(*window, std::move(question), std::move(dialog));
    return view;
  };
  g_wubble_sign_in = [](LoginHandler* handler, content::WebContents* contents, const std::u16string& authority,
                        const std::u16string& explanation) {
    WubbleHostView* window = WindowOf(contents);
    if (!window) {
      return false;
    }
    // Chrome's words (IDS_LOGIN_DIALOG_TITLE, its authority and explanation), 0.6.6's labelled fields.
    Ask(*window,
        base::DictValue()
            .Set("title", "Sign in")
            .Set("message", authority)
            .Set("note", explanation)
            .Set("accept", "Sign in")
            .Set("cancel", "Cancel")
            .Set("field", "SignIn")
            .Set("enter", true),
        std::make_unique<SignIn>(contents, handler));
    return true;
  };
  g_wubble_sign_in_closed = &SignIn::Closed;
  g_wubble_open_app = [](const GURL& url, content::WebContents* contents,
                         const std::optional<url::Origin>& initiating_origin,
                         const content::WeakDocumentPtr& initiator_document, const std::u16string&) {
    WubbleHostView* window = WindowOf(contents);
    if (!window) {
      return false;
    }
    // 0.6.6's question (wubble does not name the app: on Linux Chrome's is xdg-open); "always" where Chrome's dialog
    // offers its checkbox.
    const std::u16string site = SiteName(initiating_origin);
    const std::u16string scheme = base::UTF8ToUTF16(url.GetScheme());
    const bool rememberable = Profile::FromBrowserContext(contents->GetBrowserContext())
                                  ->GetPrefs()
                                  ->GetBoolean(prefs::kExternalProtocolDialogShowAlwaysOpenCheckbox) &&
                              ExternalProtocolHandler::MayRememberAllowDecisionsForThisOrigin(
                                  base::OptionalToPtr(initiating_origin));
    std::u16string link;
    gfx::ElideString(base::UTF8ToUTF16(url.possibly_invalid_spec()), kLinkChars, &link);
    Ask(*window,
        base::DictValue()
            .Set("title", base::StrCat({u"Open ", scheme, u" link?"}))
            .Set("message", base::StrCat({site, u" wants to open this link in another app:"}))
            .Set("lines", base::ListValue().Append(link))
            .Set("remember", rememberable ? base::StrCat({u"Always for ", site, u" and ", scheme, u" links"})
                                          : std::u16string())
            .Set("accept", "Open")
            .Set("cancel", "Cancel"),
        std::make_unique<OpenApp>(contents, url, initiating_origin, initiator_document));
    return true;
  };
  g_wubble_downloads = [](content::WebContents* contents, const url::Origin& origin,
                          base::OnceCallback<void(bool)>& allow) {
    WubbleHostView* window = WindowOf(contents);
    if (!window) {
      return false;
    }
    // 0.6.6's question (Safari's); Allow is Chrome's, kept in its site settings.
    const std::u16string site = SiteName(origin);
    Ask(*window,
        base::DictValue()
            .Set("title", base::StrCat({u"Allow ", site, u" to download files?"}))
            .Set("message", base::StrCat({site, u" wants to download several files."}))
            .Set("note", "Allowed, it downloads without asking again (Automatic downloads, in the site's settings).")
            .Set("accept", "Allow")
            .Set("cancel", "Don't Allow"),
        std::make_unique<Downloads>(contents, std::move(allow)));
    return true;
  };
  g_wubble_extension_install = [](std::unique_ptr<ExtensionInstallPromptShowParams>& params,
                                  ExtensionInstallPrompt::DoneCallback& done,
                                  std::unique_ptr<extensions::InstallPromptData>& prompt) {
    WubbleHostView* window = Plain(*prompt) ? InstallWindow(*params) : nullptr;
    if (!window) {
      return false;
    }
    content::WebContents* page = params->GetParentWebContents();
    if (page && page->GetDelegate()) {
      page->GetDelegate()->ActivateContents(page);
    }
    // Chrome's words: "Add <name>?", what it can do, Add extension and Cancel (0.6.6's extension sheet said the same).
    base::ListValue lines;
    for (size_t i = 0; i < prompt->GetPermissionCount(); ++i) {
      lines.Append(prompt->GetPermission(i));
    }
    base::DictValue question = base::DictValue()
                                   .Set("title", prompt->GetDialogTitle())
                                   .Set("message", lines.empty() ? std::u16string() : prompt->GetPermissionsHeading())
                                   .Set("lines", std::move(lines))
                                   .Set("accept", prompt->GetAcceptButtonLabel())
                                   .Set("cancel", prompt->GetAbortButtonLabel());
    Ask(*window, std::move(question),
        std::make_unique<Install>(page, std::move(params), std::move(done), std::move(prompt)));
    return true;
  };
}

void Give(int64_t ask, const base::DictValue& reply) {
  const auto pending = Asks().find(ask);
  if (pending == Asks().end()) {
    return;
  }
  const auto text = [&reply](const char* key) {
    const std::string* value = reply.FindString(key);
    return value ? base::UTF8ToUTF16(*value) : std::u16string();
  };
  pending->second->reply = {text("text"),
                            text("username"),
                            text("password"),
                            reply.FindBool("remember").value_or(false),
                            static_cast<int64_t>(reply.FindDouble("folder").value_or(-1)),
                            reply.FindBool("remove").value_or(false)};
}

void AskBookmark(WubbleHostView& window) {
  BrowserWindowInterface* browser = window.browser();
  content::WebContents* page = browser ? browser->GetTabStripModel()->GetActiveWebContents() : nullptr;
  bookmarks::BookmarkModel* model = page ? BookmarkModelFactory::GetForBrowserContext(page->GetBrowserContext()) : nullptr;
  GURL url;
  std::u16string title;
  // As Chrome's star: nothing before the model is loaded, nothing for a page it does not bookmark, nothing while a
  // policy keeps the bookmarks as they are.
  if (!model || !model->loaded() || !chrome::GetURLAndTitleToBookmark(page, &url, &title) ||
      !browser->GetProfile()->GetPrefs()->GetBoolean(bookmarks::prefs::kEditBookmarksEnabled)) {
    return;
  }
  const bookmarks::BookmarkNode* bookmark = model->GetMostRecentlyAddedUserNodeForURL(url);
  base::ListValue folders;
  AddFolders(model, model->root_node(), 0, folders);
  const bookmarks::BookmarkNode* parent = bookmark ? bookmark->parent() : bookmarks::GetParentForNewNodes(model, url);
  Ask(window,
      base::DictValue()
          .Set("title", bookmark ? "Edit bookmark" : "Add bookmark")
          .Set("accept", "Save")
          .Set("cancel", "Cancel")
          .Set("enter", true)
          .Set("field", base::DictValue().Set(
                            "Bookmark", base::DictValue()
                                            .Set("name", bookmark ? bookmark->GetTitle() : title)
                                            .Set("folder", static_cast<double>(parent->id()))
                                            .Set("folders", std::move(folders))
                                            .Set("can_remove", bookmark != nullptr))),
      std::make_unique<Bookmark>(page, std::move(url), std::move(title)));
}

void Answer(int64_t ask, bool allow) {
  auto node = Asks().extract(ask);
  if (node.empty()) {
    return;
  }
  // Out of the table first: what the answer runs may close the question (Gone finds nothing).
  node.mapped()->Answer(allow);
  Drop(std::move(node.mapped()));
}

}  // namespace wubble::sheets
