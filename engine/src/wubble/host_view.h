// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The window host: the last child of a normal BrowserView, covering it, drawing the window in three layers:
//   BOTTOM  chrome://wubble/, opaque, the whole window (frame, gradient, sidebar, toolbar, split seams);
//   MIDDLE  the active tab's page, in the content rect the shell reports, clipped to rounded corners; in a split, one
//           page per pane, each in the pane's box the shell reports (by row), the focused pane Chrome's active tab;
//   TOP     only while a popover, the command bar, a peek or a video's controls are open: chrome://wubble/overlay.html,
//           transparent, with native blur (GlassView) under its popovers' panels; while it shows only a video's
//           controls it takes the pointer only over them (TopTakes) and never the focus. Its surfaces' phases are the store's (Effect::Overlay steps run
//           here). A peek's page is a card of its own over TOP (under it while the command bar is open), in the box
//           TOP reports; TOP draws its scrim, shadow and controls around it.
// A little window (Kind::kLittle: a page from another app, in a small window of its own) has the same layers with
// chrome://wubble/little.html as BOTTOM and no TOP.
// The host reports its window's and its tabs' events into the profile's store (//wubble/store.h) and runs the effects
// the store gives it.
// The page is above the shell, so it gets stock hit-testing; nothing is drawn above it during normal browsing.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_host.cc (ShellHostView: constructor,
// LayoutOverlay, RoundWindowCorners, ApplyWindowCorners, HideCaptionButtons, Trusted; ViewportView), Copyright 2026
// Mantra Patel, Apache-2.0. Ardia's stack is inverted (its transparent shell sits above the pages); this one drops
// its input regions, page holes and curtain.

#ifndef WUBBLE_HOST_VIEW_H_
#define WUBBLE_HOST_VIEW_H_

#include <array>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/auto_reset.h"
#include "base/callback_list.h"
#include "base/containers/span.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/timer/timer.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/events/event.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/views/bubble/bubble_border.h"
#include "ui/views/view.h"
#include "ui/views/view_observer.h"
#include "wubble/glass.h"
#include "wubble/input.h"

struct AutocompleteMatch;
class BrowserView;
class BrowserWindowInterface;
class Profile;

namespace content {
class WebContents;
class WebUI;
}  // namespace content

namespace views {
class WebView;
}  // namespace views

namespace wubble {

class ExtensionsStrip;
namespace dl {
class DownloadsStrip;
}
class BookmarkWatch;
class ExtPanes;
class Omnibox;
class PeekThumb;
class TabWatch;
class ViewportView;
class WubbleHandler;

class WubbleHostView : public views::View,
                       public views::ViewObserver,
                       public TabStripModelObserver {
  METADATA_HEADER(WubbleHostView, views::View)

 public:
  // A normal window shows a space (sidebar, split, peek); a little window one page under a slim bar.
  enum class Kind { kWindow, kLittle };

  WubbleHostView(BrowserWindowInterface* browser, BrowserView* browser_view);
  WubbleHostView(const WubbleHostView&) = delete;
  WubbleHostView& operator=(const WubbleHostView&) = delete;
  ~WubbleHostView() override;

  // Whether wubble draws `browser`: the normal windows of a regular profile and of its incognito profile (private
  // windows, with a private store: wubble-core private.rs), and its little windows (every popup of a regular profile:
  // the ones wubble opens and the ones a page makes with window.open).
  static bool Hosted(const BrowserWindowInterface* browser);
  // Puts a host on `browser` when wubble draws it and it has none yet (its BrowserView must be in its widget).
  // `fit_page`: a popup a page made is grown around its page (the size window.open asked is the page's, as in 0.6.6).
  static void Attach(BrowserWindowInterface* browser, bool fit_page = true);
  // A new little window of `opener`'s profile, hosted and not shown yet, centred on `opener`'s display at the design's
  // size (Effect::OpenTab's LittleWindow host).
  static BrowserWindowInterface* OpenLittle(WubbleHostView& opener);
  // The window of `profile` showing a space that was active last: where links from other apps open little windows
  // from, and where a little window's page goes (little.adopt).
  static WubbleHostView* LastWindow(const Profile* profile);
  // The activation token of a launch from another app (g_wubble_external_urls): the next little window takes it as its
  // startup id, so the desktop lets it take the focus (one token a launch, as stock gives it to the launch's window).
  static void SetLaunchToken(std::string token);

  // The host whose BOTTOM or TOP page is `contents`.
  static WubbleHostView* ForContents(const content::WebContents* contents);
  // The host attached to `browser`, until the browser closes.
  static WubbleHostView* ForBrowser(const BrowserWindowInterface* browser);
  // The host of the store's window `window` (the browser's session id).
  static WubbleHostView* ForWindow(int window);
  // The hosts of a profile's windows.
  static std::vector<WubbleHostView*> ForProfile(const Profile* profile);
  // The view of any host showing `contents` (MIDDLE or the peek's card), where Chrome puts its sad tab
  // (g_wubble_page_view).
  static views::WebView* PageViewOf(const content::WebContents* contents);

  // Null once the browser closes.
  BrowserWindowInterface* browser() const { return browser_; }
  Kind kind() const { return kind_; }
  // The store's id of this window.
  int window() const { return window_; }
  // A surface's phase in this window as the store has it: closed, opening, open, closing.
  std::string Phase(std::string_view surface = "CommandBar") const;

  // The browser is closing: stop following it. The view goes with its BrowserView.
  void DetachBrowser();
  // While the result lives, the tab this window's strip inserts next is the peek (g_wubble_open_url): reported as
  // OpenPeek and stamped as one (kPeekStamp).
  base::AutoReset<bool> Peeking() { return base::AutoReset<bool>(&peeking_, true); }

  // A request may come only from this host's own shell page: a live primary main frame at chrome://wubble.
  bool Trusted(content::WebUI* web_ui) const;
  // Events for `contents` go to `handler` from now on.
  void Listen(const content::WebContents* contents, base::WeakPtr<WubbleHandler> handler);
  // Runs one op from a trusted page.
  base::expected<base::Value, std::string> Call(std::string_view op, const base::DictValue& args);
  // Opens the command bar: `command` is what opened it, for TOP ({mode, from, q}: `from` where it grows out of, in the
  // window's CSS px, or in `page`'s when one is given: the start page's search; `q` the text it starts with).
  void OpenCommand(base::DictValue command, const content::WebContents* page = nullptr);
  // `rect` in `page`'s view (its CSS px) in the window's CSS px, or nothing while this window does not show `page`.
  std::optional<gfx::RectF> InWindow(const gfx::RectF& rect, const content::WebContents* page) const;
  // Runs one of TOP's steps for `surface` (Effect::Overlay): Show, Glass, ClearGlass, Hide.
  void Overlay(std::string_view surface, std::string_view step);
  // The store's state changed: the shell hears it (`state`), and the pages are placed again (a pane's tab arrived).
  void StateChanged();
  // Chrome is about to run command `id` (g_wubble_command): true when the host ran its own instead.
  bool Command(int id);
  // A page of wubble's in a new row; the next or previous window; the next or previous focus region (F6).
  void OpenPage(std::string_view url);
  void CycleWindow(int step);
  void CycleRegion(int step);
  // TOP takes the keyboard focus (the find bar asked for again while the page has it).
  void FocusOverlay();
  // Where the active page is, in the widget, clear of its scrollbar: Chrome's UI over the page lies in it (the find
  // bar).
  gfx::Rect PageBox() const;
  // `contents`'s page box in the widget (its pane, or the peek card), else the active page's.
  gfx::Rect PageBoxFor(const content::WebContents* contents) const;
  // The shell's maximize light in the widget, as BOTTOM last reported it; empty while it is not on screen
  // (g_wubble_maximize_button: Windows' frame answers HTMAXBUTTON there, for Snap Layouts).
  gfx::Rect MaximizeButton() const;
  // The window's extension side panels, kept in panes beside the pages (extpanel.h).
  ExtPanes& ExtensionPanes() { return *extpanes_; }
  // g_wubble_devtools: Chrome docked, closed or undocked the DevTools of `inspected`, a page of this window: the store
  // hears it and the pane follows.
  void DevToolsDocked(content::WebContents* inspected);
  // g_wubble_download_bubble: Chrome would show its download bubble. The whole list (`complete`) opens the popover over
  // the sidebar's downloads button; else the store hears DownloadNoticed and pulses the button or toasts (downloads.cc).
  void DownloadsBubble(bool complete);
  // Where Chrome's bubbles for the shell's buttons hang from (the extensions menu, an action's popup: the rect the
  // shell last gave), and their arrow.
  views::View* Anchor(views::BubbleBorder::Arrow* arrow) const;
  // The pointer moved over the page the status bubble shows a link of (`pointer_near`: by the bubble's corner) or left it: the
  // bubble moves to the page's other corner out of its way, and back (notices.cc).
  void AvoidPointer(bool pointer_near);

  // Where Chrome's bubbles of its location icon hang from (page info, permission prompts, the zoom bubble: the site icon
  // of the shell's address field, as the shell last gave it), and their arrow; null while the address field is not on
  // screen (the sidebar hidden, a page fullscreen) or in a window without one.
  views::View* SiteAnchor(views::BubbleBorder::Arrow* arrow) const;
  // The view at the page's top right corner, where Chrome's toolbar bubbles hang from (g_wubble_page_anchor); its arrow
  // is the bubble's own (top right).
  views::View* PageAnchor() const;
  // The `state` event: {window, state}, the store's state and which window this is.
  base::Value StateEvent() const;
  void Emit(std::string_view topic, const base::Value& payload);

 private:
  enum Surface : size_t { kBottom, kTop, kSurfaces };

  std::optional<Surface> SurfaceOf(const content::WebContents* contents) const;
  // Adds a BOTTOM or TOP WebView: its own WebContents in the shared shell renderer, at `url`.
  views::WebView* AddSurface(SkColor background, const char* url);
  // Sizes the host to the BrowserView and hides what it covers.
  void Fit();
  // Shows the pages: the active tab in the shell's rect (content_), or the split's panes in theirs (panes_), or the
  // active tab over the whole window, the shell hidden, while it is fullscreen; and the peek's page in its card while
  // the store has the peek open, never in MIDDLE too. Chrome never attaches them to its own contents view
  // (g_wubble_hosted).
  void Place();
  // The id of the extension whose side panel the store shows in this window, or empty.
  std::string PanelId() const;
  // The tab of this window that shows store row `row` (its stamp), if any.
  content::WebContents* RowContents(int64_t row) const;
  // The page of this window's peek, while the store has one here.
  content::WebContents* PeekContents() const;
  // The MIDDLE view showing `contents`, if any.
  ViewportView* ViewOf(const content::WebContents* contents) const;
  // A press in tab `tab`'s page: a pane of the split that is not the focused one is focused, through the store.
  void Pressed(int tab);
  // Into the profile's store.
  void Report(base::DictValue action);
  // The window and its tabs, as when it opens (`fresh`) or again, after a close was cancelled.
  void Announce(bool fresh);
  // A tab is in this window's strip: TabRestored when it has a row, else StartPage for a fresh window's only tab (its
  // start page), else TabOpened; and watch it.
  void Opened(tabs::TabInterface* tab, bool start);
  // Opens `match` (a pick in the command bar, or typed text as Chrome reads it) through the store (Action::Open) in
  // `mode` (Here, NewTab, Beside), with the match's transition; an error for a page the store does not open (Opens).
  base::expected<base::Value, std::string> Open(const AutocompleteMatch& match, std::string_view mode);
  // An event of a surface (CommandBar, Peek): Open, Presented, Close, Closed.
  void SurfaceEvent(std::string_view surface, std::string_view event);
  // Escape closes the topmost surface open (the command bar or the Spaces popup over a peek).
  void Escape();
  // Whether any of `surfaces` is not closed in this window.
  bool AnyOpen(base::span<const std::string_view> surfaces) const;
  // The ask this window's sheet shows (the store's first for it: {ask, client, window}), or null.
  const base::DictValue* Ask() const;
  // The keys typed while a command bar opens are held (Hold, from what opened it) until its field has the focus
  // (overlay.focused), then sent again in order (Release): the focus reaches TOP's field only after a store task and
  // TOP's renderer, and keys meanwhile went to the page or to TOP's empty document. A bar already shown has them.
  void Hold();
  void Release();
  base::Value OverlayState() const;
  // The video controls' video in this window, for TOP: {tab, box: {x, y, width, height} in the window, video, ui}
  // (video.rs VideoState and Ui) and the speeds offered (rates), or null while they do not show.
  base::Value StripVideo() const;
  // The notices' part of the `overlay` event, for TOP: {status: {box, mirrored}, thumb: {row, src}}: the page box of the
  // tab whose link the status bubble shows (null without one) and which corner it takes; the tab peek's picture.
  base::Value NoticeState() const;
  // Whether TOP takes a pointer event at `point` (in TOP): anywhere while a surface other than those over the page (the
  // video controls, the notices) is open, else only over their panels.
  bool TopTakes(const gfx::Point& point) const;
  // Draws TOP over the open panels alone while only surfaces over panels are open and at rest (ClipTop in .cc).
  void ClipTop();
  // The page tools for TOP (pagetools.rs): {reader, prefs, shot, page: {x, y, width, height}}: the reader's dock's
  // and the screenshot picker's phases, the saved settings the dock writes, and the selected page's box in the window.
  base::Value PageToolsState() const;
  // A key while this window's link hints show: Action::HintKey, and the page never has it; false for a key they do not
  // take.
  bool HintKey(const ui::KeyEvent& event);
  // Action::PageTool for `tool` (pagetools.rs Tool, as serde writes it) on this window's selected page.
  void UseTool(std::string_view tool);
  // A TabWatch for `tab`, a tab of this window's strip.
  std::unique_ptr<TabWatch> Watch(tabs::TabInterface* tab);
  // What only Chrome knows of each tab, by the store's tab id (the tab's handle): favicon, loading, audible, history.
  base::Value Tabs() const;

  // views::View:
  void AddedToWidget() override;
  void RemovedFromWidget() override;
  // Escape while a peek is open, wherever the focus is (the peek's page gets it first otherwise), and the page tools'
  // keys (kToolKeys).
  bool AcceleratorPressed(const ui::Accelerator& accelerator) override;
  void OnMouseExited(const ui::MouseEvent& event) override;
  // views::ViewObserver (the BrowserView):
  void OnViewBoundsChanged(views::View* observed_view) override;
  void OnViewIsDeleting(views::View* observed_view) override;
  // TabStripModelObserver:
  void OnTabStripModelChanged(TabStripModel* tab_strip_model,
                              const TabStripModelChange& change,
                              const TabStripSelectionChange& selection) override;
  void OnTabChangedAt(tabs::TabInterface* tab, TabChangeType change_type) override;
  void WillCloseAllTabs(TabStripModel* tab_strip_model) override;
  void CloseAllTabsStopped(TabStripModel* tab_strip_model, CloseAllStoppedReason reason) override;
  // An event of the window before anything in it has it (interceptor_): the link hints' letters, a press on a surface
  // that never takes the focus, the keys while holding_.
  Verdict Intercept(const ui::Event& event);

  raw_ptr<BrowserWindowInterface> browser_;
  raw_ptr<BrowserView> browser_view_;
  raw_ptr<Profile> profile_;
  // The store's id of this window: the browser's session id.
  const int window_;
  const Kind kind_;
  // In z-order: the kept pages (kept_), BOTTOM, MIDDLE (one view per pane, made as needed), glass, TOP (made on first
  // open), the peek's card (made on first peek; under the glass while the command bar is open).
  std::array<raw_ptr<views::WebView>, kSurfaces> surfaces_ = {};
  std::vector<raw_ptr<ViewportView>> viewports_;
  // Under BOTTOM: pages a DevTools client is attached to that are not shown (Place), made as needed.
  std::vector<raw_ptr<ViewportView>> kept_;
  raw_ptr<ViewportView> peek_ = nullptr;
  raw_ptr<GlassView> glass_ = nullptr;
  // Under BOTTOM, where Chrome's bubbles for the shell's buttons anchor (the extensions menu).
  raw_ptr<views::View> anchor_ = nullptr;
  // Under BOTTOM, on the address field's site icon (anchor.site): Chrome's location-icon bubbles anchor here.
  raw_ptr<views::View> site_ = nullptr;
  raw_ptr<views::View> corner_ = nullptr;
  // The page's rect and corners as the shell reports them (layout.content), and the split's panes in it, by row
  // (empty without a split).
  Pane content_;
  std::vector<std::pair<int64_t, Pane>> panes_;
  // The maximize light's box as the shell reports it (layout.content {maximize}): MaximizeButton.
  gfx::Rect maximize_;
  // The peek's card as TOP reports it.
  Pane card_;
  // Escape is registered while a peek is open.
  bool escape_ = false;
  // Set while Chrome opens the peek's tab (Peeking).
  bool peeking_ = false;
  base::CallbackListSubscription fullscreen_;
  // What opened the command bar ({mode, from} from overlay.open; empty from Ctrl+K), and TOP's panels on screen.
  base::DictValue command_;
  // The box of the button a popover opened from (the Spaces switcher, the extensions button: {x, y, width, height} in
  // the window, overlay.open {anchor}).
  base::DictValue popup_anchor_;
  std::vector<Pane> panels_;
  // A context menu's panels (the Menu surface, over the transient layer's).
  std::vector<Pane> menu_panels_;
  // The panels on screen of each surface over the page (the video controls', a toast's, the hidden sidebar's button
  // and peek), by surface: TOP takes the pointer over them alone while they are all it shows, and draws only them
  // (ClipTop).
  std::map<std::string, std::vector<Pane>, std::less<>> over_panels_;
  // The status bubble keeps to the page's right corner while the pointer is by its left one (AvoidPointer).
  bool status_mirrored_ = false;
  // The picture of the row the tab peek shows (notices.h).
  std::unique_ptr<PeekThumb> thumb_;
  // The shown pages' background colours as CSS, in BOTTOM's order (Place; layout.content's reply).
  base::ListValue grounds_;
  // The command bar's suggestions and the extensions strip, made on the shell's first request.
  std::unique_ptr<Omnibox> omnibox_;
  std::unique_ptr<BookmarkWatch> bookmark_watch_;
  std::unique_ptr<ExtensionsStrip> extensions_;
  // Chrome's downloads for the sidebar's popover (downloads.h), made on the shell's first request.
  std::unique_ptr<dl::DownloadsStrip> downloads_;
  // The downloads button's box as the shell last gave it (empty: not on screen), where the popover hangs (OverlayState `downloadsAnchor`).
  base::DictValue downloads_anchor_;
  // The extension side panels, and where the shell puts the one the store shows (layout.content {panel}).
  std::unique_ptr<ExtPanes> extpanes_;
  Pane panel_;
  // Where the shell puts the docked DevTools (layout.content {devtools}).
  Pane dock_;
  // Each tab of the strip's observer, by its handle.
  std::map<int32_t, std::unique_ptr<TabWatch>> watches_;
  std::array<base::WeakPtr<WubbleHandler>, kSurfaces> handlers_;
  base::ScopedObservation<views::View, views::ViewObserver> browser_view_observation_{this};
  // Whether the keys are held while a command bar opens (Hold); interceptor_ keeps them, in order. `hold_limit_` gives
  // them back if the bar never reports its field (the store did not open it, TOP's renderer went away).
  bool holding_ = false;
  base::OneShotTimer hold_limit_;
  // The buttons whose press Intercept dropped (a kNoFocus surface's click, ui::EventFlags): it drops their release too.
  int taken_buttons_ = 0;
  std::unique_ptr<Interceptor> interceptor_;
  base::WeakPtrFactory<WubbleHostView> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_HOST_VIEW_H_
