// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Hooks Chromium calls into //wubble. Each is a function pointer defined in the Chrome file that calls it, declared
// here once and included on both sides with `// nogncheck`, so a signature drift is a compile error. Unset (the
// default, and always under --wubble-stock) means stock Chrome behaviour.
//
// The pattern is ported from Ardia v0.2.50 (engine/ardiacore/src/ardia/core/ac_hooks.h, docs/engine-build.md),
// Copyright 2026 Mantra Patel, Apache-2.0.

#ifndef WUBBLE_HOOKS_H_
#define WUBBLE_HOOKS_H_

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "base/auto_reset.h"
#include "base/containers/span.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_bubble_type.h"
#include "base/memory/weak_ptr.h"
#include "content/public/browser/devtools_manager_delegate.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/views/bubble/bubble_border.h"

class BrowserView;
class BrowserWindowInterface;
class RenderViewContextMenuBase;
class GURL;
class Profile;
struct StartupTab;

namespace autofill {
class AutofillPopupController;
class AutofillPopupView;
}  // namespace autofill

namespace base {
class CommandLine;
}  // namespace base

namespace content {
class DevToolsAgentHostClientChannel;
class BrowserContext;
struct OpenURLParams;
class RenderFrameHost;
class WebContents;
}  // namespace content
namespace extensions {
class Extension;
}  // namespace extensions
namespace network {
class URLLoaderFactoryBuilder;
}  // namespace network
namespace url {
class Origin;
}  // namespace url

namespace ui {
class Cursor;
class Event;
}  // namespace ui

namespace views {
class View;
class WebView;
}  // namespace views

// The borderless frame //wubble draws a browser view in: its top corner radius in DIPs, or nullopt for Chrome's own
// frame. Borderless: no border, shadow or frame painting, and a thin resize band; the client gets every other point.
// Defined in chrome/browser/ui/views/frame/browser_frame_view_layout_linux.cc, and on Windows in
// chrome/browser/ui/views/frame/browser_frame_view_win.cc (engine/patches/win-borderless-frame.patch), where DWM rounds
// the window and the radius is unused.
extern std::optional<float> (*g_wubble_frame)(const BrowserView* browser_view);
// Whether //wubble draws `browser_view`'s frame (g_wubble_frame).
inline bool WubbleFramed(const BrowserView* browser_view) {
  return g_wubble_frame && g_wubble_frame(browser_view).has_value();
}
// Windows' Snap Layouts (engine/patches/win-borderless-frame.patch): the shell's maximize light in `browser_view`'s
// widget, empty while it is not on screen. Windows' frame answers HTMAXBUTTON there, so hovering it opens Windows 11's
// flyout, and a click maximizes or restores the window. Defined in chrome/browser/ui/views/frame/browser_frame_view_win.cc.
extern gfx::Rect (*g_wubble_maximize_button)(const BrowserView* browser_view);

// Session restore (engine/patches/session-row.patch). The sidebar row a tab shows is kept in its session data under
// this key (SessionService::AddTabExtraData), so Chrome's session restore brings the tab back as that row.
inline constexpr char kWubbleRowKey[] = "wubble.row";
// The row stamped on `contents`, if any: written again when Chrome rebuilds its session file, which drops extra data
// otherwise. Defined in chrome/browser/sessions/session_service_base.cc.
extern std::optional<std::string> (*g_wubble_tab_row)(content::WebContents* contents);
// A tab Chrome restores (its last session, a closed tab or window) with its extra data, before it joins a strip.
// Defined in chrome/browser/ui/browser_tabrestore.cc.
extern void (*g_wubble_tab_restored)(content::WebContents* contents,
                                     const std::map<std::string, std::string>& extra_data);

// Chrome's commands (engine/patches/browser-commands.patch): Chrome is about to run command `id` (an IDC_*) in
// `browser`, from a key, a menu or a call; true when //wubble ran its own instead. Defined in
// chrome/browser/ui/browser_command_controller.cc.
extern bool (*g_wubble_command)(BrowserWindowInterface* browser, int id);

// Chrome's UI around the page (engine/patches/hosted-chrome-ui.patch). The page's box in `browser_view`'s widget where
// //wubble shows it, or nullopt for Chrome's own: the find bar hangs from its top, and tab-modal dialogs sit centred at
// its top (engine/patches/hosted-anchors.patch). Defined in
// chrome/browser/ui/views/frame/find_bar_owner_views.cc.
extern std::optional<gfx::Rect> (*g_wubble_page_box)(const BrowserView* browser_view);
// As above, for one page (`contents`): a tab-modal dialog is centred over its own tab's pane
// (a split's second pane, the peek), not over whichever page is active. Defined in
// chrome/browser/ui/views/frame/tab_modal_dialog_host.cc.
extern std::optional<gfx::Rect> (*g_wubble_page_box_for)(const BrowserView* browser_view,
                                                          const content::WebContents* contents);
// Whether //wubble draws `browser`. Its pages are in //wubble's views, never in Chrome's contents view: BrowserView
// attaches none there (nor a split of Chrome's) and leaves the focus among them to //wubble; DevTools docks in
// //wubble's pane (engine/patches/devtools-pane.patch); the page's menu has no "Open link in split view" (the split is
// //wubble's). Defined in chrome/browser/devtools/devtools_window.cc.
extern bool (*g_wubble_hosted)(const BrowserWindowInterface* browser);

// Extension popups (engine/patches/extension-popup.patch). The view an action's popup in `browser` hangs from where
// //wubble shows the window's actions, and its arrow (written to `arrow`), or null for Chrome's toolbar button. The
// view follows the action's place in the shell. Defined in
// chrome/browser/ui/views/extensions/extension_action_delegate_desktop.cc.
extern views::View* (*g_wubble_popup_anchor)(BrowserWindowInterface* browser, views::BubbleBorder::Arrow* arrow);

// Extension side panels (engine/patches/extension-side-panel.patch). Chrome built `extension`'s side panel view for
// `browser` (an ExtensionViewViews): in a window //wubble draws it keeps the view in its split's pane and returns what
// Chrome shows in its own, hidden side panel instead; else (no host) it is unset and Chrome keeps the view. Defined in
// chrome/browser/ui/extensions/extension_side_panel_coordinator_views.cc.
extern std::unique_ptr<views::View> (*g_wubble_panel_view)(BrowserWindowInterface* browser,
                                                           const extensions::Extension& extension,
                                                           std::unique_ptr<views::View> view);
// Chrome's side panel shows `extension`'s entry in `browser` (`shown`) or is about to hide it (closed, replaced by
// another, the tab left): the pane follows. Defined in chrome/browser/ui/extensions/extension_side_panel_coordinator.cc.
extern void (*g_wubble_panel_shown)(BrowserWindowInterface* browser,
                                    const extensions::Extension& extension,
                                    bool shown);

// Docked DevTools (engine/patches/devtools-pane.patch). Chrome docked, closed or undocked the DevTools of the page
// `inspected` (DevtoolsUIController::UpdateDevtools): in a window //wubble draws, its pane shows the page's
// DevToolsWindow::GetInTabWebContents. Defined in chrome/browser/devtools/devtools_ui_controller.cc.
extern void (*g_wubble_devtools)(content::WebContents* inspected);

// Chrome's UI placed by its hidden location bar and contents view (engine/patches/hosted-anchors.patch). The view on the
// site icon of the shell's address field in `browser`'s window, where Chrome's location-icon bubbles hang from (page
// info, permission prompts, the zoom bubble), and their arrow (written to `arrow`), or null for Chrome's own anchor (no
// host, no address field on screen). Defined in chrome/browser/ui/views/bubble_anchor_util_views.cc.
extern views::View* (*g_wubble_site_anchor)(const BrowserWindowInterface* browser, views::BubbleBorder::Arrow* arrow);
// Chrome's toolbar bubbles (engine/patches/page-anchor.patch): the view at the top right corner of the page in `browser`'s
// window, where every bubble Chrome hangs from its toolbar or location bar hangs instead (a login, translate, cookie
// controls, a page action's), or null for Chrome's own. Defined in chrome/browser/ui/views/toolbar/toolbar_view.cc.
extern views::View* (*g_wubble_page_anchor)(const BrowserWindowInterface* browser);
// The host's view showing `contents`, where Chrome puts its sad tab when the page's renderer dies, or null. Defined in
// chrome/browser/ui/sad_tab_controller.cc.
extern views::WebView* (*g_wubble_page_view)(const content::WebContents* contents);

// Links (engine/patches/link-peek.patch). A page in `browser` (`source`) asks to open `params` elsewhere than in itself,
// and Chrome's popup blocker let it. A value when //wubble shows it as a peek (a Shift+click): Chrome then opens it as
// a background tab, with all of `params` (Navigate), while the value lives, and //wubble takes the tab it inserts.
// Defined in chrome/browser/ui/browser_web_contents_delegate/browser_web_contents_delegate.cc.
extern std::optional<base::AutoReset<bool>> (*g_wubble_open_url)(BrowserWindowInterface* browser,
                                                                 content::WebContents* source,
                                                                 const content::OpenURLParams& params);

// The status bubble (engine/patches/status-bubble.patch). `source`'s page hovers the link `url` (empty: none), and its
// mouse moves or leaves it (`event`): true when //wubble shows the page, whose status bubble is //wubble's. Defined in
// chrome/browser/ui/browser_web_contents_delegate/browser_web_contents_delegate.cc.
extern bool (*g_wubble_target_url)(content::WebContents* source, const GURL& url);
extern bool (*g_wubble_page_mouse)(content::WebContents* source, const ui::Event& event);

// Links from other apps (engine/patches/external-links.patch). The running browser was asked by `command_line` to open
// `tabs` (its URLs) in `profile`: another app opened a link with it. True when //wubble opened them (little windows).
// Defined in chrome/browser/ui/startup/startup_browser_creator_impl.cc.
extern bool (*g_wubble_external_urls)(Profile* profile,
                                      const base::CommandLine& command_line,
                                      const std::vector<StartupTab>& tabs);

// Agent sessions (engine/patches/agent-hosting.patch). DevTools' Target.createTarget is about to open a tab: a value
// while //wubble hosts agent sessions, and the tab Chrome inserts while it lives is an agent's. Defined in
// chrome/browser/devtools/protocol/target_handler.cc.
extern std::optional<base::AutoReset<bool>> (*g_wubble_agent_tab)();
// The page "Turn off in settings" opens from Chrome's remote-debugging dialog and infobar: wubble's setting while
// //wubble hosts, else null (chrome://inspect, Chrome's own server). Defined in
// chrome/browser/devtools/devtools_connection_dialog.cc.
extern const char* (*g_wubble_debugging_settings)();
// An agent app's connection asks for DevTools' browser target (approval mode; engine/patches/agent-sheet.patch), its
// request path naming the app: //wubble keeps `callback` and asks in its own sheet (an empty callback back), or hands
// it back for Chrome's dialog. Defined in content/browser/devtools/devtools_http_handler.cc.
extern content::DevToolsManagerDelegate::AcceptCallback (*g_wubble_accept_debugging)(
    const std::string& path,
    content::DevToolsManagerDelegate::AcceptCallback callback);

// wubble's own DevTools commands (engine/patches/agent-secrets.patch). A client's command on `channel`, before Chrome
// handles it: true when //wubble takes it (its Wubble.* domain, or one it refuses where a fill could be read back) and
// answers on `channel` itself, while it lives. Called for every command: it allocates nothing for those it lets by.
// `channel` goes (g_wubble_devtools_detached): nothing is sent on it after. Defined in
// chrome/browser/devtools/chrome_devtools_manager_delegate.cc.
extern bool (*g_wubble_devtools_command)(content::DevToolsAgentHostClientChannel* channel,
                                         base::span<const uint8_t> message);
extern void (*g_wubble_devtools_detached)(content::DevToolsAgentHostClientChannel* channel);

// The media downloader (engine/patches/media-hook.patch). A page's subresource URLLoaderFactory (`frame` its frame) or a
// service worker's (`worker`, `frame` null; `request_initiator` the worker's origin) is being made in `browser_context`:
// //wubble may Append a proxy to `factory_builder` that watches the responses. Defined in
// chrome/browser/chrome_content_browser_client.cc.
extern void (*g_wubble_media_factory)(content::BrowserContext* browser_context,
                                      content::RenderFrameHost* frame,
                                      bool worker,
                                      const url::Origin& request_initiator,
                                      network::URLLoaderFactoryBuilder& factory_builder);

// A browser navigation to `url` (typed, Ctrl+H, the menus): true when //wubble's page stands in for Chrome's and `url` is
// rewritten to it (webui.cc TakeOver). Defined in chrome/browser/chrome_content_browser_client.cc
// (engine/patches/url-takeover.patch), ahead of Chrome's WebUI URL handler.
extern bool (*g_wubble_take_over)(GURL* url, content::BrowserContext* context);

// Middle-click autoscroll's pointer (engine/patches/middle-click-cursor.patch). The page of `contents` asks for `cursor`:
// true when //wubble draws it itself (a panning cursor: Chromium's autoscroll), and the system pointer is hidden over the
// page. Called for every cursor a page asks for: it allocates nothing for those it lets by. Defined in
// content/browser/renderer_host/render_widget_host_view_aura.cc.
extern bool (*g_wubble_cursor)(content::WebContents* contents, const ui::Cursor& cursor);

// Page tooltips (engine/patches/page-tooltips.patch). The page of `contents` shows `text` under the pointer as its
// tooltip (a `title`; empty: none): true when //wubble shows it in its own (a page of a window it draws) or shows none
// (its own UI, BOTTOM and TOP, whose hints are the store's), and Chromium's tooltip is not drawn. Called on every
// pointer move over a `title`: it allocates nothing for those it lets by. Defined in
// content/browser/renderer_host/render_widget_host_impl.cc.
extern bool (*g_wubble_tooltip)(content::WebContents* contents, const std::u16string& text);

// Context menus (engine/patches/context-menu.patch). Chrome built `menu` (its whole model: extensions' items, spellcheck,
// Inspect) for a right-click in `contents`, its page or wubble's own UI: //wubble takes it to show as its own menu (null
// back), or hands it back for Chrome's Views menu. Defined in
// chrome/browser/ui/views/tab_contents/chrome_web_contents_view_delegate_views.cc.
extern std::unique_ptr<RenderViewContextMenuBase> (*g_wubble_context_menu)(
    content::WebContents* contents,
    std::unique_ptr<RenderViewContextMenuBase> menu);
// Zoom and fullscreen as the toast (engine/patches/notice-toasts.patch). A page in `browser` was zoomed by the user:
// //wubble says its percent in the window's toast, where Chrome's bubble would hang. Defined in
// chrome/browser/ui/views/zoom/zoom_view_controller.cc.
extern void (*g_wubble_zoomed)(BrowserWindowInterface* browser, content::WebContents* contents);
// Chrome would show (or, `EXCLUSIVE_ACCESS_BUBBLE_TYPE_NONE`, remove) its exclusive-access bubble ("Press Esc to exit
// full screen") in `browser`'s window: true when //wubble draws it and says it in its toast instead. Defined in
// chrome/browser/ui/views/frame/browser_view.cc.
extern bool (*g_wubble_exclusive_access)(const BrowserWindowInterface* browser, ExclusiveAccessBubbleType type);
// Password autofill (engine/patches/autofill-popup.patch). Chrome is about to make the view of `controller`'s popup, a
// plain one (no search bar, no tabs): //wubble's, which draws its suggestions in TOP (a password popup in a window it
// draws), or null for Chrome's own. Defined
// in chrome/browser/ui/views/autofill/popup/popup_view_views.cc.
extern base::WeakPtr<autofill::AutofillPopupView> (*g_wubble_autofill_popup)(
    base::WeakPtr<autofill::AutofillPopupController> controller);

// Chrome's save bubble (engine/patches/password-prompt.patch). Chrome is about to show its passwords bubble for
// `web_contents` (`automatic`: by itself, not from the user's click): true when //wubble shows its own (an offer to
// save or update a login, in a window it draws). Defined in chrome/browser/ui/views/passwords/password_bubble_view_base.cc.
extern bool (*g_wubble_password_bubble)(content::WebContents* web_contents, bool automatic);
// The passwords state of `web_contents` may have changed (ManagePasswordsUIController::UpdateBubbleAndIconVisibility:
// a form with saved logins, an offer to save, an offer taken back). Defined in
// chrome/browser/ui/passwords/manage_passwords_ui_controller.cc.
extern void (*g_wubble_passwords_changed)(content::WebContents* web_contents);
// The location bar's content setting icons (engine/patches/location-bar-indicators.patch): Chrome refreshes
// `web_contents`' icons. Defined in chrome/browser/content_settings/chrome_content_settings_utils.cc.
extern void (*g_wubble_location_bar_ui)(content::WebContents* web_contents);
// Private windows (engine/patches/private-windows.patch). The new tab page of `profile`, off the record, when //wubble
// draws its windows (wubble's start page), or null for Chrome's. Defined in
// chrome/browser/chrome_content_browser_client.cc.
extern const char* (*g_wubble_private_new_tab)(Profile* profile);
// Whether chrome://`host` is one of //wubble's pages a private window never shows (they read the profile's own data):
// Chrome opens it in a normal window, as its own Settings and History. Defined in
// chrome/browser/ui/incognito_allowed_url.cc.
extern bool (*g_wubble_normal_page)(std::string_view host);
// What //wubble adds to the title of `browser`'s window (a private window's " (Private)"), or null. Defined in
// chrome/browser/ui/window_metadata/window_metadata_controller.cc.
extern const char16_t* (*g_wubble_title_mark)(const BrowserWindowInterface* browser);
// Chrome's download bubble (engine/patches/download-bubble.patch). The toolbar's download controller of `browser` would
// show its bubble: `complete`, the whole list (the button, a file's security page); else the partial one, as a download
// starts or ends. True when //wubble says it in the sidebar's downloads button and popover instead. Defined in
// chrome/browser/ui/views/download/bubble/download_toolbar_ui_controller.cc.
extern bool (*g_wubble_download_bubble)(BrowserWindowInterface* browser, bool complete);
// The crash-restore bubble (engine/patches/crash-bubble.patch): Chrome is about to show "Restore pages?" over `browser`.
// True when //wubble says it in its toast instead (offers.cc), and no bubble is made. Defined in
// chrome/browser/ui/views/session_crashed_bubble_view.cc.
extern bool (*g_wubble_crashed)(BrowserWindowInterface* browser);

#endif  // WUBBLE_HOOKS_H_
