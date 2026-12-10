// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The sheet's hooks into Chromium (engine/patches/sheets.patch): a page's questions that Chrome would ask in a dialog
// of its own go to wubble's sheet instead (//wubble/sheets.h; wubble-core Asking::Page, Surface::Sheet). As
// //wubble/hooks.h's: function pointers defined in the Chrome file that calls them, set by //wubble/sheets.cc, unset
// (stock Chrome) under --wubble-stock; each hands the question back (null, false) where no wubble window shows the page,
// and Chrome asks as stock. Apart from hooks.h so the files that include it need nothing beyond base and url.

#ifndef WUBBLE_SHEET_HOOKS_H_
#define WUBBLE_SHEET_HOOKS_H_

#include <memory>
#include <optional>
#include <string>

#include "base/functional/callback_forward.h"
#include "base/memory/weak_ptr.h"
#include "content/public/common/javascript_dialog_type.h"

class GURL;
class LoginHandler;

namespace content {
class WeakDocumentPtr;
class WebContents;
}  // namespace content
namespace javascript_dialogs {
class AppModalDialogController;
class AppModalDialogView;
class TabModalDialogView;
}  // namespace javascript_dialogs
namespace url {
class Origin;
}  // namespace url

// A page in tab `contents` runs alert, confirm or prompt (`type`), titled by Chrome (`title`: "<site> says"): the
// dialog when //wubble asks in its sheet, having taken `answered` (OK or Cancel, and a prompt's text) and `closed`
// (gone unanswered), else null. Defined in chrome/browser/ui/views/javascript_tab_modal_dialog_view_views.cc.
extern base::WeakPtr<javascript_dialogs::TabModalDialogView> (*g_wubble_js_dialog)(
    content::WebContents* contents,
    const std::u16string& title,
    content::JavaScriptDialogType type,
    const std::u16string& message,
    const std::u16string& default_prompt,
    base::OnceCallback<void(bool, const std::u16string&)>& answered,
    base::OnceClosure& closed);

// Chrome shows an app-modal JavaScript dialog (beforeunload, and the dialogs of pages outside a tab's own manager): the
// dialog when //wubble asks in its sheet, having taken `controller` (which it then owns, as a view does), else null.
// Defined in chrome/browser/ui/views/chrome_javascript_app_modal_view_factory_views.cc.
extern javascript_dialogs::AppModalDialogView* (*g_wubble_app_modal_dialog)(
    std::unique_ptr<javascript_dialogs::AppModalDialogController>& controller);

// A site in `contents` asks for a username and password (HTTP authentication), worded by Chrome (`authority`: "<site>
// requires a username and password", `explanation`: that the connection is not private, or empty): true when //wubble
// asks in its sheet and answers `handler` (SetAuth, CancelAuth). `handler` closes its question
// (g_wubble_sign_in_closed) when it is answered, cancelled or goes: //wubble never touches it after. Defined in
// chrome/browser/ui/views/login_handler_views.cc.
extern bool (*g_wubble_sign_in)(LoginHandler* handler,
                                content::WebContents* contents,
                                const std::u16string& authority,
                                const std::u16string& explanation);
extern void (*g_wubble_sign_in_closed)(LoginHandler* handler);

// A link in `contents` from `initiating_origin` (none: an opaque one) would open `url` in another app (`program`): true
// when //wubble asks in its sheet, and opens it there on Allow as Chrome's dialog does. Defined in
// chrome/browser/ui/views/external_protocol_dialog.cc.
extern bool (*g_wubble_open_app)(const GURL& url,
                                 content::WebContents* contents,
                                 const std::optional<url::Origin>& initiating_origin,
                                 const content::WeakDocumentPtr& initiator_document,
                                 const std::u16string& program);

// `origin`'s page in `contents` starts more downloads than Chrome lets a page start unasked: true when //wubble asks in
// its sheet and answers `allow` (true: Chrome's Allow, kept for the site; false: not this time), having taken it.
// Defined in chrome/browser/download/download_request_limiter.cc.
extern bool (*g_wubble_downloads)(content::WebContents* contents,
                                  const url::Origin& origin,
                                  base::OnceCallback<void(bool)>& allow);

#endif  // WUBBLE_SHEET_HOOKS_H_
