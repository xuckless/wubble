// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_host.cc (ViewportView,
// CreateShellContents, ShellHostView::{ShellHostView, LayoutOverlay, RoundWindowCorners, ApplyWindowCorners,
// HideCaptionButtons, Trusted, ReattachViewports}), Copyright 2026 Mantra Patel, Apache-2.0. The window's move is
// frame.h's.

#include "wubble/host_view.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <initializer_list>
#include <iterator>
#include <memory>
#include <set>
#include <tuple>
#include <utility>
#include <vector>

#include "base/auto_reset.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_reader.h"
#include "base/logging.h"
#include "base/memory/raw_ref.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/strings/strcat.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/types/expected_macros.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/autocomplete/autocomplete_classifier_factory.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/recently_audible_helper.h"
#include "chrome/browser/tab_list/tab_removed_reason.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/bubble_anchor_util.h"
#include "chrome/browser/ui/page_info/page_info_dialog.h"
#include "chrome/browser/ui/sad_tab_helper.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_manager.h"
#include "chrome/browser/ui/exclusive_access/fullscreen_controller.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/tabs/tab_change_type.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/ui_features.h"
#include "chrome/browser/ui/views/extensions/extensions_menu_view.h"
#include "chrome/browser/ui/views/extensions/extensions_toolbar_desktop.h"
#include "chrome/browser/ui/views/frame/toolbar_button_provider.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "components/bookmarks/browser/base_bookmark_model_observer.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/favicon/content/content_favicon_driver.h"
#include "components/omnibox/browser/autocomplete_classifier.h"
#include "components/omnibox/browser/autocomplete_match.h"
#include "components/tabs/public/tab_interface.h"
#include "components/web_modal/web_contents_modal_dialog_host.h"
#include "chrome/browser/ui/views/frame/browser_frame_view.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "chrome/browser/ui/views/frame/browser_widget.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_ui.h"
#include "content/public/common/url_constants.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "ui/events/event.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/base/base_window.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/base/models/menu_model.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/webui/web_ui_util.h"
#include "ui/base/window_open_disposition.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_delegate.h"
#include "ui/compositor/layer_textured.h"
#include "ui/compositor/paint_context.h"
#include "ui/compositor/paint_recorder.h"
#include "ui/display/display.h"
#include "ui/display/screen.h"
#include "ui/events/event.h"
#include "ui/events/keycodes/keyboard_codes.h"
#include "ui/gfx/geometry/point_conversions.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "cc/paint/paint_flags.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "third_party/skia/include/core/SkPath.h"
#include "third_party/skia/include/core/SkPathBuilder.h"
#include "ui/gfx/canvas.h"
#include "ui/gfx/color_utils.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/scrollbar_size.h"
#include "ui/views/bubble/bubble_dialog_delegate_view.h"
#include "ui/views/controls/native/native_view_host.h"
#include "ui/views/controls/webview/web_contents_set_background_color.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "wubble/agents.h"
#include "wubble/autofill.h"
#include "wubble/autoscroll.h"
#include "wubble/edge_mask.h"
#include "wubble/downloads.h"
#include "wubble/extensions.h"
#include "wubble/frame.h"
#include "wubble/menus.h"
#include "wubble/extpanel.h"
#include "wubble/notices.h"
#include "wubble/offers.h"
#include "wubble/omnibox.h"
#include "wubble/prompts.h"
#include "wubble/sheets.h"
#include "wubble/sites.h"
#include "wubble/skin.h"
#include "wubble/page_tools.h"
#include "wubble/pages.h"
#include "wubble/shell_view.h"
#include "wubble/store.h"
#include "wubble/video.h"
#include "wubble/webui.h"

namespace wubble {

namespace {

// BOTTOM and TOP of every window share one privileged renderer per profile (Ardia's kSharedShellRendererFeature;
// ours spells "Wubb").
constexpr int32_t kShellRendererFeature = 0x57756262;

// The shell's buttons that Chrome's bubbles hang from (the extensions strip, Settings) sit in the sidebar's bottom bar,
// at the window's left edge: the bubbles open up and to the right.
constexpr views::BubbleBorder::Arrow kAnchorArrow = views::BubbleBorder::BOTTOM_LEFT;
// The address field sits at the sidebar's top, at the window's left edge: its bubbles open down and to the right (as
// Chrome's location icon's do).
constexpr views::BubbleBorder::Arrow kSiteArrow = views::BubbleBorder::TOP_LEFT;

// tokens.ts color.abyss: what BOTTOM shows before its first paint.
constexpr SkColor kAbyss = SkColorSetRGB(0x08, 0x09, 0x0D);

// A view of the host took `contents`: Chrome's sad tab follows a crashed page there (SadTabController finds the view
// through g_wubble_page_view), as BrowserView reinstalls it when it shows a tab.
void SadTabFollows(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (SadTabHelper* sad_tab = tab ? SadTabHelper::From(tab) : nullptr) {
    sad_tab->ReinstallInWebView();
  }
}

std::vector<WubbleHostView*>& Hosts() {
  static base::NoDestructor<std::vector<WubbleHostView*>> hosts;
  return *hosts;
}

// A little window is a popup of a regular profile: the ones wubble opens (OpenLittle) and the ones a page makes
// (window.open, an extension's windows.create): the type is the whole test, so a window's frame and kind never wait on
// an id.
bool IsLittle(const BrowserWindowInterface* browser) {
  return browser->GetType() == BrowserWindowInterface::TYPE_POPUP && !browser->GetProfile()->IsOffTheRecord();
}
// The launch's activation token the next little window takes (SetLaunchToken).
std::string& LaunchToken() {
  static base::NoDestructor<std::string> token;
  return *token;
}

// A little window's size: Zen's (src/zen/little-window/ZenLittleWindow.sys.mjs, LITTLE_WINDOW_WIDTH and _HEIGHT,
// MPL-2.0), as the design has no little window; within this share of the display's work area, so it stays little
// beside the window it comes from.
constexpr gfx::Size kLittleSize(1200, 800);
constexpr float kLittleShare = 2.f / 3;

// The surfaces of TOP the shell may name (overlay.open, overlay.close): surface.rs Surface, as serde writes it. Those
// over the page come last, from the video controls on (kOverPage: the video controls, the notices, the hidden
// sidebar's button and peek, the Boost editor, the reader's dock, the find bar, the permission prompt take TOP's pointer
// only over their panels, the autoscroll's pointer none: it has no panel); the others
// take all of it (kTakeAll).
constexpr std::string_view kSurfaceNames[] = {
    "CommandBar",   "Peek",  "Sheet",         "Spaces",      "Extensions", "Menu",      "SiteMenu",
    "Downloads",    "ShotPicker",   "VideoStrip", "TabCard",  "Tooltip",     "StatusBubble", "Toast",   "SidebarButton",
    "SidebarPeek",  "Boost", "ReaderDock",    "Autoscroll",  "Find",       "TabDrag",   "Autofill",
    "PasswordChip", "PasswordPrompt", "Permission"};
constexpr size_t kFirstOverPage = 9;
static_assert(kSurfaceNames[kFirstOverPage] == "VideoStrip");
constexpr auto kTakeAll = base::span(kSurfaceNames).first<kFirstOverPage>();
constexpr auto kOverPage = base::span(kSurfaceNames).subspan<kFirstOverPage>();
// The surfaces only the store closes: the sheet with its answer, the notices by their own timing (notices.rs), the
// page tools' surfaces with their tools (PageTool), the autoscroll's pointer with its autoscroll, a dragged row's ghost
// with its drag (tabdrag.rs), the permission prompt with its answer or Chrome dropping it.
constexpr std::string_view kStoreCloses[] = {"Sheet",      "TabCard",    "Tooltip",   "StatusBubble",
                                             "Toast",      "ReaderDock", "ShotPicker", "Autoscroll", "Find",       "TabDrag",
                                             // password autofill: Chrome's popup, the page's logins, Chrome's offer
                                             "Autofill",   "PasswordChip", "PasswordPrompt",
                                             "Permission"};
// The surfaces over the page a press never focuses (//wubble/autofill.h): the press stays out of TOP and the page, so
// the page's field keeps the focus and Chrome's popup stays (it hides as the page loses the focus), and TOP hears it
// as `overlay.press {x, y}`, where the shell clicks.
constexpr std::string_view kNoFocus[] = {"Autofill", "PasswordChip", "PasswordPrompt"};
// The page tools' keys (wubble 0.6.6's keymap, crates/wubble-core/src/keymap.rs: Mod+Alt+R reader mode, Mod+Shift+S a
// region's screenshot; Alt+F, link hints, is Chrome's app menu key: Command takes it), each with its tool
// (pagetools.rs Tool, as serde writes it), or the docked DevTools pane's (0.6.6's Mod+Alt+Shift+Left/Right, DockWider
// and DockNarrower: devtools.rs Event, as serde writes it). A window registers them as it is made.
//
// A key's modifiers on each keyboard (0.6.6's keys.rs DEFAULTS: its Mod rows, Ctrl on Linux and Windows and Command on
// macOS, and its LW and MAC rows): Linux's and Windows' (`ctrl`), and macOS's (`command`), where Option types
// characters and Command+Z is the Edit menu's Undo. kNone: no such key on that keyboard. One table for every platform:
// a key that differs on one is a column here, never a second table.
constexpr int kNone = -1;
struct Modifiers {
  int ctrl;
  int command;
  // This build's keyboard: Chromium's shortcut modifier (ui::EF_PLATFORM_ACCELERATOR) is Command on macOS only.
  constexpr int Here() const { return ui::EF_PLATFORM_ACCELERATOR == ui::EF_COMMAND_DOWN ? command : ctrl; }
};
struct ToolKey {
  ui::KeyboardCode key;
  Modifiers modifiers;
  std::string_view tool;
  // or the store's Action::Shortcut (`shortcut`, as serde writes it)
  std::string_view shortcut = {};
  // or a page of wubble's, opened in a new row
  std::string_view url = {};
  // or the next (+1) or previous (-1) window
  int window = 0;
  // or the docked DevTools pane's event (devtools.rs Event, as serde writes it)
  std::string_view dock = {};
  // or an action of the store with only {window, now}
  std::string_view action = {};
};
// Also 0.6.6's keys (crates/wubble-core/src/keys.rs DEFAULTS) that Chrome has no command for: Alt+1-9, Alt+0 the Spaces
// (over Chrome's own Alt+1-8 tabs; Control+1-9, 0 on macOS), Ctrl+Alt+arrows around them, Ctrl+\ and Ctrl+| the split,
// Ctrl+Alt+Z (Control+Z on macOS) and Ctrl+Alt+S the sidebar, Ctrl+, Settings, Ctrl+Z undo close, Ctrl+` and Ctrl+~ the
// windows; Ctrl+Q quits through the store's guard (quit.rs), as Chrome's Exit does (on Linux Chrome has no key for it:
// its Ctrl+Q is Android's; on macOS Command+Q is the app menu's Quit, IDC_EXIT, which WubbleHostView::Command takes);
// and on macOS what Chrome binds only elsewhere: Option+F link hints and Shift+Esc the Tasks page (on Linux and Windows
// Chrome's app menu and task manager keys, which WubbleHostView::Command takes).
constexpr int kCtrl = ui::EF_CONTROL_DOWN;
constexpr int kAlt = ui::EF_ALT_DOWN;
constexpr int kShift = ui::EF_SHIFT_DOWN;
constexpr int kCmd = ui::EF_COMMAND_DOWN;
constexpr ToolKey kToolKeys[] = {
    {ui::VKEY_R, {kCtrl | kAlt, kCmd | kAlt}, R"("Reader")"},
    {ui::VKEY_S, {kCtrl | kShift, kCmd | kShift}, R"({"Shot":"Region"})"},
    {ui::VKEY_1, {kAlt, kCtrl}, {}, R"({"Space":0})"},
    {ui::VKEY_2, {kAlt, kCtrl}, {}, R"({"Space":1})"},
    {ui::VKEY_3, {kAlt, kCtrl}, {}, R"({"Space":2})"},
    {ui::VKEY_4, {kAlt, kCtrl}, {}, R"({"Space":3})"},
    {ui::VKEY_5, {kAlt, kCtrl}, {}, R"({"Space":4})"},
    {ui::VKEY_6, {kAlt, kCtrl}, {}, R"({"Space":5})"},
    {ui::VKEY_7, {kAlt, kCtrl}, {}, R"({"Space":6})"},
    {ui::VKEY_8, {kAlt, kCtrl}, {}, R"({"Space":7})"},
    {ui::VKEY_9, {kAlt, kCtrl}, {}, R"({"Space":8})"},
    {ui::VKEY_0, {kAlt, kCtrl}, {}, R"({"Space":9})"},
    // macOS: Chrome's own Command+Option+arrows (next and previous tab) give way to these (mac-keys.patch)
    {ui::VKEY_RIGHT, {kCtrl | kAlt, kCmd | kAlt}, {}, R"("NextSpace")"},
    {ui::VKEY_LEFT, {kCtrl | kAlt, kCmd | kAlt}, {}, R"("PreviousSpace")"},
    {ui::VKEY_OEM_5, {kCtrl, kCmd}, {}, R"("Split")"},
    {ui::VKEY_OEM_5, {kCtrl | kShift, kCmd | kShift}, {}, R"("Unsplit")"},
    {ui::VKEY_Z, {kCtrl | kAlt, kCtrl}, {}, R"("Sidebar")"},
    {ui::VKEY_S, {kCtrl | kAlt, kCmd | kAlt}, {}, R"("Sidebar")"},
    // not on macOS: Blink leaves Command+Z to the Edit menu's Undo even in a field, so a key here would take every undo
    // (Command+Shift+T reopens there, Chrome's IDC_RESTORE_TAB)
    {ui::VKEY_Z, {kCtrl, kNone}, {}, R"("Reopen")"},
    {ui::VKEY_OEM_COMMA, {kCtrl, kCmd}, {}, {}, kSettingsUrl},
    {ui::VKEY_OEM_3, {kCtrl, kCmd}, {}, {}, {}, 1},
    {ui::VKEY_OEM_3, {kCtrl | kShift, kCmd | kShift}, {}, {}, {}, -1},
    {ui::VKEY_LEFT, {kCtrl | kAlt | kShift, kCmd | kAlt | kShift}, {}, {}, {}, 0, "Wider"},
    {ui::VKEY_RIGHT, {kCtrl | kAlt | kShift, kCmd | kAlt | kShift}, {}, {}, {}, 0, "Narrower"},
    {ui::VKEY_Q, {kCtrl, kNone}, {}, {}, {}, 0, {}, "QuitPressed"},
    {ui::VKEY_F, {kNone, kAlt}, R"("Hints")"},
    {ui::VKEY_ESCAPE, {kNone, kShift}, {}, {}, kTasksUrl},
};
// Those of the transient layer (surface.rs LAYERS), in the order Escape closes them: they take TOP's focus and lie over
// the peek.
// A context menu (Menu) first: it opens over the others (Escape closes the topmost first).
constexpr std::string_view kTransient[] = {"Menu", "CommandBar", "Spaces", "Extensions", "SiteMenu", "Downloads"};
// How long keys wait for a command bar's field (WubbleHostView::Hold) before they go where the focus is: longer than
// TOP's first load, which a bar's field reports within (overlay.focused).
constexpr base::TimeDelta kHoldLimit = base::Seconds(2);

// Tabs on their way from a hosted strip into another (TabRemovedReason::kInsertedIntoOtherTabStrip), by handle: a
// hosted window they arrive in reports TabMoved; the store hears TabClosed for one that is not hosted (a popup, an
// app) once the move is done.
std::set<int32_t>& InTransit() {
  static base::NoDestructor<std::set<int32_t>> tabs;
  return *tabs;
}

// A bowed edge from a page: {step, offset: [px, ...]} (bow.ts EdgeTable). At most 256 samples (bow.ts MAX_SAMPLES), at
// least 1 px apart; anything else reads as straight, a non-finite sample as 0.
Edge ParseEdge(const base::DictValue* value) {
  constexpr size_t kMaxSamples = 256;
  const base::ListValue* offset = value ? value->FindList("offset") : nullptr;
  const std::optional<double> step = value ? value->FindDouble("step") : std::nullopt;
  if (!offset || offset->size() > kMaxSamples || !step || !std::isfinite(*step) || *step < 1) {
    return {};
  }
  Edge edge{.step = static_cast<float>(*step)};
  for (const base::Value& sample : *offset) {
    const std::optional<double> x = sample.GetIfDouble();
    edge.offset.push_back(x && std::isfinite(*x) ? static_cast<float>(*x) : 0.f);
  }
  return edge;
}

// A rect from a page, in DIPs: {rect: {x, y, width, height}, radii: {upperLeft, upperRight, lowerRight, lowerLeft},
// blur, left, right}: a page's edges may bow (ParseEdge). Missing or non-finite numbers read as 0.
Pane ParsePane(const base::DictValue& value) {
  const auto number = [](const base::DictValue* dict, std::string_view key) {
    const std::optional<double> found = dict ? dict->FindDouble(key) : std::nullopt;
    return found && std::isfinite(*found) ? static_cast<float>(*found) : 0.f;
  };
  const base::DictValue* rect = value.FindDict("rect");
  const base::DictValue* radii = value.FindDict("radii");
  const auto radius = [&](std::string_view key) { return std::max(number(radii, key), 0.f); };
  return {.rect = gfx::ToEnclosingRect(
              gfx::RectF(number(rect, "x"), number(rect, "y"), number(rect, "width"), number(rect, "height"))),
          .radii = gfx::RoundedCornersF(radius("upperLeft"), radius("upperRight"), radius("lowerRight"),
                                        radius("lowerLeft")),
          .blur = std::max(number(&value, "blur"), 0.f),
          .left = ParseEdge(value.FindDict("left")),
          .right = ParseEdge(value.FindDict("right"))};
}

// {x, y}: a point in the window (the shell's CSS px, the host's DIPs).
gfx::Point ParsePoint(const base::DictValue& value) {
  return gfx::ToRoundedPoint(gfx::PointF(value.FindDouble("x").value_or(0), value.FindDouble("y").value_or(0)));
}

using Result = base::expected<base::Value, std::string>;

// The window's extensions toolbar (hidden under the host): its model drives the shell's strip and Chrome's extensions
// menu. Null with the WebUI container (a flag, off), which has neither here yet.
ExtensionsToolbarDesktop* ToolbarOf(BrowserWindowInterface* browser) {
  return features::IsWebUIExtensionsContainerEnabled()
             ? nullptr
             : static_cast<ExtensionsToolbarDesktop*>(
                   ToolbarButtonProvider::From(browser)->GetExtensionsContainerViews());
}

// What the notice `name` of `window` shows (notices.rs Notices: card, tip, status, toast; `of`): its `field` (the row
// of the card, the tab of the status bubble).
std::optional<int64_t> NoticeOf(const base::Value& state, int window, std::string_view name, std::string_view field) {
  const std::optional<double> key =
      state.is_dict() ? state.GetDict().FindDoubleByDottedPath(
                            base::StrCat({"session.notices.", base::NumberToString(window), ".", name, ".of.", field}))
                      : std::nullopt;
  return key ? std::optional(static_cast<int64_t>(*key)) : std::nullopt;
}

// A tab's page as the store has it (state::Page). The title is the page's own: where Chrome has none (a restored tab
// not loaded yet, a page loading) it shows the address instead (NavigationEntry::GetTitleForDisplay), which the row
// must not keep as its title; none then, and the store keeps the title it had for the address (Page::titled).
base::DictValue PageOf(content::WebContents* contents) {
  const std::u16string& title = contents->GetTitle();
  content::NavigationController& history = contents->GetController();
  const std::array entries{history.GetLastCommittedEntry(), history.GetVisibleEntry()};
  const bool address = std::ranges::any_of(entries, [&title](const content::NavigationEntry* entry) {
    // a restored entry's stand-in title is its URL, stored as its title: that is still no title
    return entry && title == entry->GetTitleForDisplay() &&
           (entry->GetTitle().empty() ||
            entry->GetTitle() == base::UTF8ToUTF16(entry->GetURL().spec()));
  });
  return base::DictValue()
      .Set("url", contents->GetVisibleURL().spec())
      .Set("title", address ? std::u16string() : title);
}

}  // namespace

// What a tab's page does that the store's sleep policy reads: shown or hidden, and the reasons to stay awake Chrome
// tells per page (TabBusy: Loading, Audible, PictureInPicture; Capture is the store's, from the capture indicator).
class TabWatch : public content::WebContentsObserver {
 public:
  // `pressed` hears a press in the page (WubbleHostView::Pressed); `media` that it started or stopped playing, or went
  // into picture in picture or out (the `tabs` event says so). `window`: the store's window the tab is in.
  TabWatch(tabs::TabInterface* tab,
           int window,
           Store& store,
           base::RepeatingCallback<void(int)> pressed,
           base::RepeatingClosure media)
      : content::WebContentsObserver(tab->GetContents()),
        tab_(tab->GetHandle().raw_value()),
        store_(store),
        pressed_(std::move(pressed)),
        media_(std::move(media)),
        video_(tab->GetContents(), tab_, window, store),
        tools_(tab->GetContents(), tab_, store),
        infobars_(tab->GetContents(), window, store),
        preview_(tab->GetContents()) {
    // Chrome's own grace period: a page between two sounds stays audible.
    if (RecentlyAudibleHelper* audible = RecentlyAudibleHelper::FromWebContents(tab->GetContents())) {
      audible_ = audible->RegisterRecentlyAudibleChangedCallback(
          base::BindRepeating(&TabWatch::Busy, base::Unretained(this), "Audible"));
    }
  }

  // The favicon Chrome shows for the tab, as a PNG data: URL (empty while it has none): encoded again only when it
  // changes, since every change of any tab (a ticking title) sends the window's list.
  // Whether any of its media plays (muted too: Chrome's media session leaves a muted video out).
  bool Playing() const { return !playing_.empty(); }

  const std::string& Favicon() {
    const favicon::ContentFaviconDriver* driver =
        web_contents() ? favicon::ContentFaviconDriver::FromWebContents(web_contents()) : nullptr;
    const gfx::Image image = driver && driver->FaviconIsValid() ? driver->GetFavicon() : gfx::Image();
    const uint32_t generation = image.IsEmpty() ? 0 : image.ToSkBitmap()->getGenerationID();
    if (generation != favicon_generation_) {
      favicon_generation_ = generation;
      favicon_ = image.IsEmpty() ? std::string() : webui::GetPngDataUrl(base::span(*image.As1xPNGBytes()));
    }
    return favicon_;
  }

 private:
  void Busy(const char* reason, bool on) {
    store_->Dispatch(Action("TabBusy").Set("tab", tab_).Set("reason", reason).Set("on", on));
  }

  // content::WebContentsObserver:
  void OnVisibilityChanged(content::Visibility visibility) override {
    // the page out of view ends its autoscroll
    if (visibility != content::Visibility::VISIBLE) {
      AutoscrollEnds(web_contents());
    }
    store_->Dispatch(visibility == content::Visibility::VISIBLE
                         ? Action("TabShown").Set("tab", tab_)
                         : Action("TabHidden").Set("tab", tab_).Set("now", NowMs()).Set("wall", WallMs()));
  }
  void DidStartLoading() override { Busy("Loading", true); }
  void DidStopLoading() override { Busy("Loading", false); }
  void MediaPictureInPictureChanged(bool is_picture_in_picture) override {
    Busy("PictureInPicture", is_picture_in_picture);
    media_.Run();
  }
  void MediaStartedPlaying(const MediaPlayerInfo&, const content::MediaPlayerId& id) override {
    playing_.insert(id);
    media_.Run();
  }
  void MediaStoppedPlaying(const MediaPlayerInfo&, const content::MediaPlayerId& id, MediaStoppedReason) override {
    playing_.erase(id);
    media_.Run();
  }
  void MediaDestroyed(const content::MediaPlayerId& id) override {
    if (playing_.erase(id)) {
      media_.Run();
    }
  }
  // A new page has none of the old one's location bar icons (Chrome refreshes its own location bar by another way).
  void PrimaryPageChanged(content::Page&) override { ReportIndicators(web_contents()); }
  // A press, not a wheel or a key: scrolling a pane beside the focused one leaves the focus where it is. A button or a
  // key ends the page's autoscroll (Chromium's EventHandler does), which the store hears of too.
  void DidGetUserInteraction(const blink::WebInputEvent& event) override {
    if (event.GetType() == blink::WebInputEvent::Type::kMouseDown ||
        event.GetType() == blink::WebInputEvent::Type::kRawKeyDown) {
      AutoscrollEnds(web_contents());
    }
    // any of them (a press, a key, a scroll's start, a touch) takes the page's tooltip away
    PageInput(web_contents());
    if (event.GetType() == blink::WebInputEvent::Type::kMouseDown ||
        event.GetType() == blink::WebInputEvent::Type::kTouchStart) {
      pressed_.Run(tab_);
    }
  }

  const int tab_;
  raw_ref<Store> store_;
  base::RepeatingCallback<void(int)> pressed_;
  base::RepeatingClosure media_;
  std::set<content::MediaPlayerId> playing_;
  PageVideo video_;
  PageTools tools_;
  // Chrome's infobars of the page, in the window's toast (offers.cc).
  offers::InfoBarWatch infobars_;
  // The tab peek's picture of a page loaded behind (notices.h).
  PreviewWant preview_;
  base::CallbackListSubscription audible_;
  // The favicon's bitmap (its generation; 0: none) and its data: URL.
  uint32_t favicon_generation_ = 0;
  std::string favicon_;
};

// Chrome's bookmark model while the window lives: a bookmark added or removed changes the pill's star (Tabs()).
class BookmarkWatch : public bookmarks::BaseBookmarkModelObserver {
 public:
  BookmarkWatch(bookmarks::BookmarkModel* model, base::RepeatingClosure changed) : changed_(std::move(changed)) {
    if (model) {
      observation_.Observe(model);
    }
  }

 private:
  // bookmarks::BaseBookmarkModelObserver:
  void BookmarkModelChanged() override { changed_.Run(); }
  void BookmarkModelBeingDeleted() override { observation_.Reset(); }

  base::RepeatingClosure changed_;
  base::ScopedObservation<bookmarks::BookmarkModel, bookmarks::BookmarkModelObserver> observation_{this};
};


// A page in the MIDDLE layer (the active tab, a pane of the split) or the peek's card, clipped to rounded corners.
// Ported from Ardia's ViewportView
// (ApplyCornerRadii); the page fills the view, so Ardia's pane and content rects are one here.
class ViewportView : public views::WebView {
  METADATA_HEADER(ViewportView, views::WebView)

 public:
  ViewportView() {
    SetPaintToLayer(ui::LAYER_NOT_DRAWN);
    layer()->SetFillsBoundsOpaquely(false);
  }
  ~ViewportView() override { SetWebContents(nullptr); }

  // Ardia also handles a holder whose layer views doesn't manage; that is ChromeOS-only, so on Linux the clip is
  // always this view's layer.
  void SetCornerRadii(const gfx::RoundedCornersF& radii) {
    layer()->SetMasksToBounds(true);
    layer()->SetRoundedCornerRadius(radii);
    layer()->SetIsFastRoundedCorner(true);
  }

  void SetEdges(const Pane& pane) { wubble::SetEdges(*this, mask_, pane); }

 private:
  std::unique_ptr<EdgeMask> mask_;
};

BEGIN_METADATA(ViewportView)
END_METADATA

WubbleHostView::WubbleHostView(BrowserWindowInterface* browser, BrowserView* browser_view)
    : browser_(browser),
      browser_view_(browser_view),
      profile_(browser->GetProfile()),
      window_(browser->GetSessionID().id()),
      kind_(IsLittle(browser) ? Kind::kLittle : Kind::kWindow) {
  SetPaintToLayer(ui::LAYER_NOT_DRAWN);
  layer()->SetFillsBoundsOpaquely(false);
  anchor_ = AddChildView(std::make_unique<views::View>());
  anchor_->SetCanProcessEventsWithinSubtree(false);
  site_ = AddChildView(std::make_unique<views::View>());
  site_->SetCanProcessEventsWithinSubtree(false);
  corner_ = AddChildView(std::make_unique<views::View>());
  corner_->SetCanProcessEventsWithinSubtree(false);
  surfaces_[kBottom] = AddSurface(kAbyss, kind_ == Kind::kLittle ? kLittleUrl : kShellUrl);
  viewports_.push_back(AddChildView(std::make_unique<ViewportView>()));
  glass_ = AddChildView(std::make_unique<GlassView>());
  extpanes_ = std::make_unique<ExtPanes>(this, glass_, profile_, window_);
  thumb_ = std::make_unique<PeekThumb>(base::BindRepeating(
      [](WubbleHostView* host) { host->Emit("overlay", host->OverlayState()); }, base::Unretained(this)));
  Hosts().push_back(this);
  bookmark_watch_ = std::make_unique<BookmarkWatch>(
      BookmarkModelFactory::GetForBrowserContext(profile_),
      base::BindRepeating([](WubbleHostView* host) { host->Emit("tabs", host->Tabs()); }, base::Unretained(this)));
  browser_view_observation_.Observe(browser_view);
  browser->GetTabStripModel()->AddObserver(this);
  fullscreen_ = ExclusiveAccessManager::From(browser)->fullscreen_controller()->RegisterOnFullscreenStateChanged(
      base::BindRepeating(&WubbleHostView::Place, base::Unretained(this)));
  if (kind_ == Kind::kWindow) {
    for (const ToolKey& key : kToolKeys) {
      if (key.modifiers.Here() != kNone) {
        AddAccelerator(ui::Accelerator(key.key, key.modifiers.Here()));
      }
    }
  }
}

WubbleHostView::~WubbleHostView() {
  std::erase(Hosts(), this);
}

// static
bool WubbleHostView::Hosted(const BrowserWindowInterface* browser) {
  // A normal window: the profile's own, or a private window (an incognito profile's: its store is a private one). Not a
  // guest's or another off-the-record profile's.
  const Profile* profile = browser->GetProfile();
  return (browser->GetType() == BrowserWindowInterface::TYPE_NORMAL &&
          (!profile->IsOffTheRecord() || profile->IsIncognitoProfile())) ||
         IsLittle(browser);
}

// static
void WubbleHostView::Attach(BrowserWindowInterface* browser, bool fit_page) {
  if (!Hosted(browser) || ForBrowser(browser)) {
    return;
  }
  BrowserView* view = BrowserView::GetBrowserViewForBrowser(browser);
  if (view && view->GetWidget()) {
    view->AddChildView(std::make_unique<WubbleHostView>(browser, view));
    if (fit_page && IsLittle(browser)) {
      // window.open's width and height are the page's (0.6.6 grew the window by its frame, crates/wubble-core
      // window.rs popup_window): the window gets the bar and the inset on top, within the display.
      gfx::Rect bounds = browser->GetWindow()->GetBounds();
      bounds.set_size({bounds.width() + 2 * skin::kLittleInset, bounds.height() + skin::kLittleBar + skin::kLittleInset});
      bounds.AdjustToFit(display::Screen::Get()->GetDisplayNearestWindow(view->GetWidget()->GetNativeWindow()).work_area());
      browser->GetWindow()->SetBounds(bounds);
    }
  }
}

// static
BrowserWindowInterface* WubbleHostView::OpenLittle(WubbleHostView& opener) {
  // A popup: no tab strip of its own, and as Zen's, never part of the session.
  BrowserWindowCreateParams params(BrowserWindowInterface::TYPE_POPUP, opener.profile_.get(), /*from_user_gesture=*/true);
  const gfx::Rect area =
      display::Screen::Get()->GetDisplayNearestWindow(opener.GetWidget()->GetNativeWindow()).work_area();
  const float scale = std::min({1.f, kLittleShare * area.width() / kLittleSize.width(),
                                kLittleShare * area.height() / kLittleSize.height()});
  gfx::Rect bounds = area;
  bounds.ClampToCenteredSize(gfx::ScaleToFlooredSize(kLittleSize, scale));
  params.initial_bounds = bounds;
  params.initial_origin_specified = BrowserWindowCreateParams::ValueSpecified::kSpecified;
  params.omit_from_session_restore = true;
  SetStartupId(params, std::exchange(LaunchToken(), std::string()));
  BrowserWindowInterface* little = CreateBrowserWindow(std::move(params));
  // Its size even where --window-size sets every new window's.
  little->GetWindow()->SetBounds(bounds);
  Attach(little, /*fit_page=*/false);
  return little;
}

// static
void WubbleHostView::SetLaunchToken(std::string token) {
  LaunchToken() = std::move(token);
}

// static
WubbleHostView* WubbleHostView::LastWindow(const Profile* profile) {
  WubbleHostView* found = nullptr;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation([&found, profile](BrowserWindowInterface* browser) {
    WubbleHostView* host = ForBrowser(browser);
    found = host && host->kind_ == Kind::kWindow && host->profile_.get() == profile ? host : nullptr;
    return !found;
  });
  return found;
}

// static
WubbleHostView* WubbleHostView::ForContents(const content::WebContents* contents) {
  const auto found =
      std::ranges::find_if(Hosts(), [contents](WubbleHostView* host) { return host->SurfaceOf(contents).has_value(); });
  return found == Hosts().end() ? nullptr : *found;
}

// static
WubbleHostView* WubbleHostView::ForBrowser(const BrowserWindowInterface* browser) {
  const auto found = std::ranges::find_if(Hosts(), [browser](WubbleHostView* host) { return host->browser_ == browser; });
  return found == Hosts().end() ? nullptr : *found;
}

// static
WubbleHostView* WubbleHostView::ForWindow(int window) {
  const auto found = std::ranges::find_if(
      Hosts(), [window](WubbleHostView* host) { return host->browser_ && host->window_ == window; });
  return found == Hosts().end() ? nullptr : *found;
}

// static
std::vector<WubbleHostView*> WubbleHostView::ForProfile(const Profile* profile) {
  std::vector<WubbleHostView*> hosts;
  std::ranges::copy_if(Hosts(), std::back_inserter(hosts),
                       [profile](WubbleHostView* host) { return host->browser_ && host->profile_ == profile; });
  return hosts;
}

void WubbleHostView::DetachBrowser() {
  Report(Action("WindowClosed").Set("window", window_));
  omnibox_.reset();
  extensions_.reset();
  TabStripModelObserver::StopObservingAll(this);
  fullscreen_ = {};
  watches_.clear();
  for (ViewportView* view : viewports_) {
    view->SetWebContents(nullptr);
  }
  if (peek_) {
    peek_->SetWebContents(nullptr);
  }
  browser_ = nullptr;
}

bool WubbleHostView::Trusted(content::WebUI* web_ui) const {
  content::WebContents* contents = web_ui->GetWebContents();
  content::RenderFrameHost* frame = contents->GetPrimaryMainFrame();
  return browser_ && SurfaceOf(contents).has_value() && frame->IsRenderFrameLive() &&
         web_ui->GetRenderFrameHost() == frame && frame->GetWebUI() == web_ui &&
         frame->GetLastCommittedOrigin() == url::Origin::Create(GURL(kShellUrl));
}

void WubbleHostView::Listen(const content::WebContents* contents, base::WeakPtr<WubbleHandler> handler) {
  if (const std::optional<Surface> surface = SurfaceOf(contents)) {
    handlers_[*surface] = std::move(handler);
  }
}

Result WubbleHostView::Call(std::string_view op, const base::DictValue& args) {
  // Chrome's own commands on the active tab, run as its toolbar runs them (a disabled one does nothing).
  static constexpr std::pair<std::string_view, int> kChromeCommands[] = {
      {"tab.back", IDC_BACK},
      {"tab.forward", IDC_FORWARD},
      {"tab.reload", IDC_RELOAD},
      {"tab.stop", IDC_STOP},
      // the command bar's rows for what Chrome keeps in its hidden app menu and accelerators (shell/src/browser/command.tsx
      // CHROME): a command its state disables does nothing, as in the menu
      // also the address pill's star: the bookmark sheet (Command takes the command)
      {"cmd.bookmark", IDC_BOOKMARK_THIS_TAB},
      {"cmd.cast", IDC_ROUTE_MEDIA},
      {"cmd.caret", IDC_CARET_BROWSING_TOGGLE},
      {"cmd.clear-data", IDC_CLEAR_BROWSING_DATA},
      {"cmd.console", IDC_DEV_TOOLS_CONSOLE},
      // the sidebar foot's developer tools button: docks or closes DevTools of the shown page (F12's toggle)
      {"cmd.devtools", IDC_DEV_TOOLS_TOGGLE},
      {"cmd.duplicate", IDC_DUPLICATE_TAB},
      {"cmd.find", IDC_FIND},
      {"cmd.hard-reload", IDC_RELOAD_CLEARING_CACHE},
      {"cmd.help", IDC_HELP_PAGE_VIA_MENU},
      {"cmd.home", IDC_HOME},
      {"cmd.install", IDC_INSTALL_PWA},
      {"cmd.minimize", IDC_MINIMIZE_WINDOW},
      {"cmd.open-file", IDC_OPEN_FILE},
      {"cmd.print", IDC_PRINT},
      {"cmd.private", IDC_NEW_INCOGNITO_WINDOW},
      {"cmd.qr", IDC_QRCODE_GENERATOR},
      {"cmd.save", IDC_SAVE_PAGE},
      {"cmd.shortcut", IDC_CREATE_SHORTCUT},
      {"cmd.translate", IDC_SHOW_TRANSLATE},
      {"cmd.view-source", IDC_VIEW_SOURCE},
  };
  // {op: shortcut text}: Chrome's own accelerator for each of those commands, as its menus write it (the table the
  // keys run through, so a rebinding shows), for the hints on the command bar's rows; a command without one is left out
  if (op == "cmd.accelerators") {
    base::DictValue shown;
    for (const auto& [name, command] : kChromeCommands) {
      ui::Accelerator accelerator;
      if (browser_view_ && browser_view_->GetAccelerator(command, &accelerator)) {
        shown.Set(name, base::UTF16ToUTF8(accelerator.GetShortcutText()));
      }
    }
    return base::Value(std::move(shown));
  }
  for (const auto& [name, command] : kChromeCommands) {
    if (name == op) {
      chrome::ExecuteCommand(browser_, command);
      return base::Value();
    }
  }
  // Every other op is a row here; add new ones as rows, not branches.
  struct Op {
    std::string_view name;
    Result (*run)(WubbleHostView& host, const base::DictValue& args);
  };
  static constexpr Op kOps[] = {
      // {rect, radii, left, right, panes: [{row, rect, radii, left, right}], panel: {rect, radii}}: where the page goes,
      // and in a split each pane's row and box, with their bowed edges (the seams' springs are the shell's), and where
      // the extension's side panel goes (none: no panel), from BOTTOM on load and whenever they move. Replies with the shown pages' background colours, in that order.
      {"layout.content",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         host.content_ = ParsePane(args);
         host.panes_.clear();
         if (const base::ListValue* panes = args.FindList("panes")) {
           for (const base::Value& pane : *panes) {
             const std::optional<double> row = pane.is_dict() ? pane.GetDict().FindDouble("row") : std::nullopt;
             if (row) {
               host.panes_.emplace_back(static_cast<int64_t>(*row), ParsePane(pane.GetDict()));
             }
           }
         }
         const base::DictValue* panel = args.FindDict("panel");
         host.panel_ = panel ? ParsePane(*panel) : Pane();
         const base::DictValue* devtools = args.FindDict("devtools");
         host.dock_ = devtools ? ParsePane(*devtools) : Pane();
         // {maximize}: the maximize light's box, for Windows' Snap Layouts (MaximizeButton)
         const base::DictValue* maximize = args.FindDict("maximize");
         host.maximize_ = maximize ? ParsePane(*maximize).rect : gfx::Rect();
         // {lights}: the traffic lights' box, where macOS's own window buttons go (frame.h PlaceLights)
         if (views::Widget* widget = host.GetWidget()) {
           const base::DictValue* lights = args.FindDict("lights");
           PlaceLights(*widget, lights ? host.ConvertRectToWidget(ParsePane(*lights).rect) : gfx::Rect());
         }
         host.Place();
         // Chrome's tab-modal dialogs sit over the page (hosted-anchors.patch): they follow it
         content::WebContents* active = host.browser_ ? host.browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
         if (web_modal::WebContentsModalDialogHost* dialogs =
                 active ? host.browser_view_->GetWebContentsModalDialogHostFor(active) : nullptr) {
           dialogs->NotifyPositionRequiresUpdate();
         }
         // TOP lays the command bar, the peek and the Boost editor over the page: they follow its rect while shown
         if (host.Phase() != "closed" || host.Phase("Peek") != "closed" || host.Phase("Boost") != "closed" ||
             host.Phase("Find") != "closed") {
           host.Emit("overlay", host.OverlayState());
         }
         // the shown pages' background colours (Place), for the bulge of a bowing string
         return base::Value(host.grounds_.Clone());
       }},
      // From BOTTOM, without panels: open a surface the shell opens (kOpeners). From TOP with
      // {surface, panels: [{rect, radii, blur}]}: the surface's panels are on screen: blur under the command bar's and
      // the Spaces popup's; the peek's one panel is its card, where its page goes. `surface` is CommandBar when missing.
      {"overlay.open",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* named = args.FindString("surface");
         const std::string_view surface = named ? std::string_view(*named) : kSurfaceNames[0];
         if (std::ranges::find(kSurfaceNames, surface) == std::end(kSurfaceNames)) {
           return base::unexpected("no such surface");
         }
         const base::ListValue* panels = args.FindList("panels");
         if (!panels) {
           // The surfaces BOTTOM opens, a row each; the others open from the store (the peek, the sheet).
           struct Opener {
             std::string_view surface;
             void (*open)(WubbleHostView& host, const base::DictValue& args);
           };
           static constexpr Opener kOpeners[] = {
               // {command: {mode, from}}: what opened the bar, for TOP
               {"CommandBar",
                [](WubbleHostView& opener, const base::DictValue& given) {
                  const base::DictValue* command = given.FindDict("command");
                  opener.OpenCommand(command ? command->Clone() : base::DictValue());
                }},
               // {anchor: {x, y, width, height}}: the switcher's box in the window (TOP's page), where the popup opens
               // above
               {"Spaces",
                [](WubbleHostView& opener, const base::DictValue& given) {
                  const base::DictValue* anchor = given.FindDict("anchor");
                  opener.popup_anchor_ = anchor ? anchor->Clone() : base::DictValue();
                  opener.SurfaceEvent("Spaces", "Open");
                }},
               // {}: the pointer at the window's left edge over a hidden sidebar (the store refuses it otherwise)
               {"SidebarPeek",
                [](WubbleHostView& opener, const base::DictValue&) { opener.SurfaceEvent("SidebarPeek", "Open"); }},
               // {anchor}: the extensions button's box, where the extensions popover opens beside
               {"Extensions",
                [](WubbleHostView& opener, const base::DictValue& given) {
                  const base::DictValue* anchor = given.FindDict("anchor");
                  opener.popup_anchor_ = anchor ? anchor->Clone() : base::DictValue();
                  opener.SurfaceEvent("Extensions", "Open");
                }},
               // {}: the downloads popover (its anchor is OverlayState's `downloadsAnchor`)
               {"Downloads", [](WubbleHostView& opener, const base::DictValue&) { opener.SurfaceEvent("Downloads", "Open"); }},
               // {anchor}: the site button's box, where the site menu opens below
               {"SiteMenu",
                [](WubbleHostView& opener, const base::DictValue& given) {
                  const base::DictValue* anchor = given.FindDict("anchor");
                  opener.popup_anchor_ = anchor ? anchor->Clone() : base::DictValue();
                  opener.SurfaceEvent("SiteMenu", "Open");
                }},
           };
           const auto* opener = std::ranges::find(kOpeners, surface, &Opener::surface);
           if (opener == std::end(kOpeners)) {
             return base::unexpected("opens from the store");
           }
           opener->open(host, args);
           return host.OverlayState();
         }
         std::vector<Pane> parsed;
         for (const base::Value& panel : *panels) {
           if (const base::DictValue* dict = panel.GetIfDict()) {
             parsed.push_back(ParsePane(*dict));
           }
         }
         if (surface == "Peek") {
           host.card_ = parsed.empty() ? Pane() : parsed.front();
         } else if (std::ranges::find(kOverPage, surface) != kOverPage.end()) {
           host.over_panels_.insert_or_assign(std::string(surface), std::move(parsed));
         } else if (surface == "Menu") {
           // a context menu opens over the command bar, which keeps its own panels
           host.menu_panels_ = std::move(parsed);
         } else if (surface == "ShotPicker") {
           // no blur: TOP draws its backdrop, and the transient layer's panels stay its own
         } else {
           host.panels_ = std::move(parsed);
         }
         host.SurfaceEvent(surface, "Presented");
         return host.OverlayState();
       }},
      // {surface}: close it (CommandBar when missing); {done: true} from TOP once its close animation has ended.
      {"overlay.close",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* named = args.FindString("surface");
         const std::string_view surface = named ? std::string_view(*named) : kSurfaceNames[0];
         if (std::ranges::find(kSurfaceNames, surface) == std::end(kSurfaceNames)) {
           return base::unexpected("no such surface");
         }
         const bool done = args.FindBool("done").value_or(false);
         // the sheet goes with its answer (SheetAnswered), a notice when its time is up, never by themselves
         if (std::ranges::find(kStoreCloses, surface) != std::end(kStoreCloses) && !done) {
           return base::unexpected("the store closes it");
         }
         host.SurfaceEvent(surface, done ? "Closed" : "Close");
         return host.OverlayState();
       }},
      // {}: from TOP, the command bar's field has the focus: the keys typed since the bar was asked for follow (Hold).
      {"overlay.focused",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         host.Release();
         return base::Value();
       }},
      // {state, command, content, glass}: TOP reads it when it first loads (it hears `overlay` events after its first
      // request).
      {"overlay.state", [](WubbleHostView& host, const base::DictValue&) -> Result { return host.OverlayState(); }},
      // {a: {x, y}, b: {x, y}}: the screenshot picker's drag, in TOP: into the selected page's view (its logical px),
      // as Action::ShotPicked with the view's size (the store clamps the region to it).
      {"shot.pick",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         content::WebContents* page = host.browser_ ? host.browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
         const views::View* view = host.ViewOf(page);
         const base::DictValue* a = args.FindDict("a");
         const base::DictValue* b = args.FindDict("b");
         if (!view || !a || !b) {
           return base::unexpected("no page to pick on");
         }
         const gfx::Rect bounds = view->bounds();
         const auto point = [&bounds](const base::DictValue& at) {
           return base::ListValue()
               .Append(at.FindDouble("x").value_or(0) - bounds.x())
               .Append(at.FindDouble("y").value_or(0) - bounds.y());
         };
         host.Report(Action("ShotPicked")
                         .Set("window", host.window_)
                         .Set("a", point(*a))
                         .Set("b", point(*b))
                         .Set("size", base::ListValue().Append(bounds.width()).Append(bounds.height()))
                         .Set("now", NowMs()));
         return base::Value();
       }},
      // {ask, allow, login, text, username, password, remember}: TOP's sheet answers the ask it shows (the window's
      // first): a page's question keeps what the user gave (//wubble/sheets.h), and the store hears the answer
      // (SheetAnswered; an agent's fill with the login picked).
      {"sheet.answer",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const base::DictValue* shown = host.Ask();
         const std::optional<double> ask = args.FindDouble("ask");
         if (!shown || !ask || shown->FindDouble("ask") != ask) {
           return base::unexpected("not the sheet's question");
         }
         const base::DictValue* asking = shown->FindDict("asking");
         if (asking && asking->contains("Page")) {
           sheets::Give(static_cast<int64_t>(*ask), args);
         }
         host.Report(Action("SheetAnswered")
                         .Set("ask", *ask)
                         .Set("window", host.window_)
                         .Set("allow", args.FindBool("allow").value_or(false))
                         .Set("login", std::max(0, args.FindInt("login").value_or(0))));
         return base::Value();
       }},
      // {action}: a shell request into the store (an Action, serde-tagged by `type`), one of kShellActions; its window
      // is this one, whatever the page says. What follows comes back as `state` events.
      {"store.dispatch",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         // What the shell asks the store for (model.ts `act`): its rows, spaces and sidebar. Never Chrome's events,
         // which only the host reports, nor an action that carries a URL: the shell opens pages through the host
         // (tab.navigate, omnibox.open). A request the shell gains is a row here.
         static constexpr std::string_view kShellActions[] = {
             "Activate",       "ActivateSpace", "Close",         "CreateFolder", "CreateSpace",
             "ExpandPeek",     "Move",          "SetSidebarMode", "SetSplitStops", "SplitNext",   "SplitWith",
             "SetSidebarWidth", "StopAgents",
             // the extension panel pane's close button (extpanel.rs)
             "CloseExtPanel", "SetExtPanelWidth",
             // the docked DevTools pane's seam and buttons (devtools.rs)
             "DockPane",
             "ToggleFolder",   "Unsplit",       "VideoCommand",   "VideoPointer",
             // the tab list's tools (//wubble/sites.h has tidy's own op, tabs.tidy)
             "CloseDuplicates", "MenuPick",     "OpenMenu",       "RenameFolder",  "ToggleMute",   "ToggleMuteSite",
             // a context menu's submenus (tabmenu.rs Menu::open); a new Space or folder (action.rs Shortcut)
             "MenuSub",        "Shortcut",
             // a drag dropped onto a line: a folder of two rows, or into a folder (reduce/tabs.rs drop_onto)
             "DropOnto",
             // the notices and touch input (notices.rs): where the pointer is, a toast's answer
             "DismissHover",   "Hover",         "Pointer",        "SidebarScroll", "ToastAnswered",
             // Boosts (boosting.rs)
             "BoostEdit",      "EditBoost",     "NewBoost",       "ToggleBoost",
             // the page tools (pagetools.rs): the command bar's rows, the address bar's reader glyph, the reader's dock
             // and the screenshot picker's buttons
             "PageTool",       "SetPageTools",
             // find in page (find.rs): the bar's field, its steps and its close button
             "FindQuery",      "FindStep",      "FindClose",
             // the video controls' save button and menu (media/downloader.rs)
             "MediaPress",     "MediaSave",     "MediaSaveSubtitle", "MediaCommand",
             // a Space row's menu in the Spaces popup and Settings > Spaces: rename, icon, colour, delete
             "DeleteSpace",    "RenameSpace",   "SetSpaceIcon",   "SetSpaceTheme",
             // the back and forward buttons' history menu (listed by tab.history)
             "OpenHistory",
             // the command bar's recently closed rows
             "ReopenClosed",
             // the command bar's Undo tidy tabs (the toast's own button is the store's)
             "UndoTidyTabs",
             // password autofill (autofill.rs): a row, the prompt's buttons, the key chip
             "AutofillUse",
             // the permission prompt, its quiet badge and the site menu's indicator rows (prompts.rs)
             "AnswerPermission", "ShowQuietPermission", "SiteAct",
             // the Space colour editor (theme.rs Edit): swatches, the field, the harmony, intensity and grain
             "EditSpaceTheme",
         };
         ASSIGN_OR_RETURN(base::DictValue action, ActionOf(args, kShellActions));
         // the time is the store's clock, whatever the page says (the video controls' hold)
         host.Report(std::move(action).Set("window", host.window_).Set("now", NowMs()));
         return base::Value();
       }},
      // A little window's page into a space: the window last active takes it (Action::LittleToSpace, then the move,
      // Effect::MoveTab).
      {"little.adopt",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         WubbleHostView* to = LastWindow(host.profile_);
         tabs::TabInterface* tab = host.browser_->GetTabStripModel()->GetActiveTab();
         if (host.kind_ != Kind::kLittle || !to || !tab || tab->GetContents()->HasOpener()) {
           return base::unexpected("no window to open it in");
         }
         host.Report(Action("LittleToSpace").Set("tab", tab->GetHandle().raw_value()).Set("window", to->window_));
         return base::Value();
       }},
      // Whether the little window's page may move into a space: not a popup its opener still talks to (a sign-in
      // popup posts its result back and closes itself).
      {"little.adoptable",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         tabs::TabInterface* tab = host.browser_->GetTabStripModel()->GetActiveTab();
         return base::Value(tab && !tab->GetContents()->HasOpener());
       }},
      // {window, state}: what the `state` event carries, for a page that just loaded.
      {"store.state", [](WubbleHostView& host, const base::DictValue&) -> Result { return host.StateEvent(); }},
      {"tabs.list", [](WubbleHostView& host, const base::DictValue&) -> Result { return host.Tabs(); }},
      // Tidy the window's Space by site: the store groups its rows by the registrable domains the host reads for their
      // addresses (Action::TidyTabs, //wubble/sites.h).
      {"tabs.tidy",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         host.Report(Action("TidyTabs")
                         .Set("window", host.window_)
                         .Set("now", NowMs())
                         .Set("sites", SitesOf(Store::Of(host.profile_).state())));
         return base::Value();
       }},
      // {url, mode: Here | NewTab | Beside}: typed text, read as Chrome reads it when Enter is pressed in the omnibox
      // (AutocompleteClassifier: an address, or a search with the default engine), opened by the store (Open).
      {"tab.navigate",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* text = args.FindString("url");
         const std::string* mode = args.FindString("mode");
         AutocompleteMatch match;
         if (text) {
           AutocompleteClassifierFactory::GetForProfile(host.profile_)
               ->Classify(base::UTF8ToUTF16(*text), false, false, metrics::OmniboxEventProto::OTHER, &match, nullptr);
         }
         return host.Open(match, mode ? *mode : "Here");
       }},
      // {forward}: the active tab's history before (or after) the current entry, nearest first, as [{title, offset}]:
      // the shell hands it back as Action::OpenHistory (at most 12, as Chrome's own back button menu lists).
      {"tab.history",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         content::WebContents* contents = host.browser_->GetTabStripModel()->GetActiveWebContents();
         if (!contents) {
           return base::unexpected("no page");
         }
         content::NavigationController& controller = contents->GetController();
         const int step = args.FindBool("forward").value_or(false) ? 1 : -1;
         base::ListValue list;
         for (int offset = step; list.size() < 12 && controller.GetEntryAtOffset(offset); offset += step) {
           list.Append(base::DictValue()
                           .Set("title", base::UTF16ToUTF8(controller.GetEntryAtOffset(offset)->GetTitleForDisplay()))
                           .Set("offset", offset));
         }
         return base::Value(std::move(list));
       }},
      // {text}: the answer the command bar's text asks for, computed here with no request (core/answer.rs: a calculation
      // or a unit conversion) as {kind: Math | Unit, title, copy}; null when it asks for none.
      {"answer.query",
       [](WubbleHostView&, const base::DictValue& args) -> Result {
         const std::string* text = args.FindString("text");
         const std::string json = text ? std::string(core::answer_json(Bytes(*text))) : std::string();
         return json.empty() ? base::Value()
                             : base::JSONReader::Read(json, base::JSON_PARSE_RFC).value_or(base::Value());
       }},
      // {text, mode: Here | NewTab | Beside}: the command bar's text; Chrome's suggestions for it come as `suggestions`
      // events ({id, text, matches}), as they arrive. Over the page in Here, as on a new tab page otherwise.
      {"omnibox.query",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* text = args.FindString("text");
         const std::string* mode = args.FindString("mode");
         if (!host.omnibox_) {
           host.omnibox_ = std::make_unique<Omnibox>(
               host.profile_, base::BindRepeating(
                                  [](WubbleHostView* host, base::Value list) { host->Emit("suggestions", list); },
                                  base::Unretained(&host)));
         }
         content::WebContents* page = host.browser_->GetTabStripModel()->GetActiveWebContents();
         host.omnibox_->Query(base::UTF8ToUTF16(text ? *text : ""),
                              mode && *mode == "Here" && page ? page->GetVisibleURL() : GURL());
         return base::Value();
       }},
      // {id, index, mode}: opens match `index` of suggestions `id` (the last sent) in `mode`.
      {"omnibox.open",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::optional<int> id = args.FindInt("id");
         const std::optional<int> index = args.FindInt("index");
         const std::string* mode = args.FindString("mode");
         const AutocompleteMatch* match =
             host.omnibox_ && id && index && *index >= 0 ? host.omnibox_->Find(*id, *index) : nullptr;
         if (!match) {
           return base::unexpected("no such suggestion");
         }
         host.omnibox_->Learn(*match);
         return host.Open(*match, mode ? *mode : "Here");
       }},
      // The window's extension actions (ExtensionsStrip::List); changes come as `extensions` events.
      {"extensions.list",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         ExtensionsToolbarDesktop* toolbar = ToolbarOf(host.browser_);
         if (!toolbar) {
           return base::unexpected("no extensions container");
         }
         if (!host.extensions_) {
           host.extensions_ = std::make_unique<ExtensionsStrip>(
               host.browser_, toolbar,
               base::BindRepeating([](WubbleHostView* host) { return host->layer()->device_scale_factor(); },
                                   base::Unretained(&host)),
               base::BindRepeating([](WubbleHostView* host, base::Value list) { host->Emit("extensions", list); },
                                   base::Unretained(&host)));
         }
         return host.extensions_->List();
       }},
      // {id, rect}: a click on action `id`, whose button is at `rect`: its popup hangs from there.
      {"extensions.run",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* id = args.FindString("id");
         host.anchor_->SetBoundsRect(ParsePane(args).rect);
         if (!host.extensions_ || !id || !host.extensions_->Run(*id)) {
           return base::unexpected("no such action");
         }
         return base::Value();
       }},
      // {input, anchor?}: a sidebar row dragged out of the tab list (BOTTOM, browser/tab-drag.tsx), or the open Spaces
      // popup's line under it (TOP): Action::TabDrag. With the Spaces switcher's box while the row is over it, where a
      // rest opens the popup (as overlay.open {surface: Spaces, anchor} does).
      {"tabs.drag",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const base::Value* input = args.Find("input");
         if (!input) {
           return base::unexpected("no input");
         }
         if (const base::DictValue* anchor = args.FindDict("anchor")) {
           host.popup_anchor_ = anchor->Clone();
         }
         host.Report(
             Action("TabDrag").Set("window", host.window_).Set("input", input->Clone()).Set("now", NowMs()));
         return base::Value();
       }},
      // Chrome's downloads for the sidebar's button and popover (dl::DownloadsStrip::List); changes come as `downloads`
      // events, a download starting or ending as `downloads.pulse`.
      {"downloads.list",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         if (!host.downloads_) {
           host.downloads_ = std::make_unique<dl::DownloadsStrip>(
               host.profile_, base::BindRepeating([](WubbleHostView* host, base::Value list) { host->Emit("downloads", list); },
                                                  base::Unretained(&host)));
         }
         return host.downloads_->List();
       }},
      // {id, act}: one of the popover's row buttons on a download (downloads.cc kActs), from the shown tab.
      {"downloads.act",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* act = args.FindString("act");
         if (!host.downloads_ || !act ||
             !host.downloads_->Act(args.FindString("id"), *act, host.browser_->GetTabStripModel()->GetActiveWebContents())) {
           return base::unexpected("not now");
         }
         return base::Value();
       }},
      {"downloads.clear",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         if (!host.downloads_ || !host.downloads_->Clear(host.browser_->GetTabStripModel()->GetActiveWebContents())) {
           return base::unexpected("cannot clear");
         }
         return base::Value();
       }},
      // {rect}: the downloads button moved (or, no rect, left the screen): where a popover Chrome asks for opens.
      {"downloads.anchor",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const base::DictValue* rect = args.FindDict("rect");
         host.downloads_anchor_ = rect ? rect->Clone() : base::DictValue();
         return base::Value();
       }},
      // {rect}: the button a popup or the menu hangs from moved (the sidebar moved, the window resized); an empty
      // rect: it is not on screen (Anchor falls back to the page's corner).
      {"extensions.anchor",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         host.anchor_->SetBoundsRect(ParsePane(args).rect);
         return base::Value();
       }},
      // {menu, x, y}: a right-click on the sidebar's empty glass (`sidebar`) or the reload button (`reload`): wubble's
      // own menu there (menus.h ShowOwnMenu), out of the pointer.
      {"menu.open",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* menu = args.FindString("menu");
         if (!menu || !ShowOwnMenu(host, *menu, ParsePoint(args))) {
           return base::unexpected("no such menu");
         }
         return base::Value();
       }},
      // {rect}: the address field's site icon moved, or (no rect) is not on screen.
      {"anchor.site",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         host.site_->SetBoundsRect(ParsePane(args).rect);
         // the permission prompt hangs under it
         if (host.Phase("Permission") != "closed") {
           host.Emit("overlay", host.OverlayState());
         }
         return base::Value();
       }},
      // Chrome's page info for the active page (its location icon's bubble), from the site icon or the command bar.
      {"page.info",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         content::WebContents* page = host.browser_ ? host.browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
         if (!ShowPageInfoDialog(page, base::DoNothing(), bubble_anchor_util::Anchor::kLocationBar)) {
           return base::unexpected("no page info for this page");
         }
         return base::Value();
       }},
      // {id, x, y}: a right-click on action `id`'s row in the extensions popover: Chrome's menu of the extension, as
      // its row in Chrome's extensions menu has it, shown as the window's menu (menus.h ShowMenu).
      {"extensions.menu",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* id = args.FindString("id");
         ui::MenuModel* menu = host.extensions_ && id ? host.extensions_->Menu(*id) : nullptr;
         if (!menu) {
           return base::unexpected("no such action");
         }
         ShowMenu(host, ParsePoint(args),
                  {.model = menu->AsWeakPtr(), .closed = base::BindOnce(&ui::MenuModel::MenuWillClose, menu->AsWeakPtr())});
         return base::Value();
       }},
      // {id, pinned}: the extensions popover's pin: the action joins the strip, or leaves it.
      {"extensions.pin",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         const std::string* id = args.FindString("id");
         if (!host.extensions_ || !id || !host.extensions_->Pin(*id, args.FindBool("pinned").value_or(false))) {
           return base::unexpected("no such action");
         }
         return base::Value();
       }},
      // {tab, command: play | pause | close}: the sidebar's card of a tab's video in Chrome's picture in picture.
      {"media.pip",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         // Each command is a row: the video controls' play and pause (PageVideo), Chrome's window manager closes it.
         struct Command {
           std::string_view name;
           void (*run)(content::WebContents* contents);
         };
         static constexpr Command kCommands[] = {
             {"play", [](content::WebContents* contents) { PageVideo::Command(contents, base::Value("Play")); }},
             {"pause", [](content::WebContents* contents) { PageVideo::Command(contents, base::Value("Pause")); }},
             {"close", [](content::WebContents*) { PictureInPictureWindowManager::GetInstance()->ExitPictureInPicture(); }},
         };
         const std::optional<int> id = args.FindInt("tab");
         const std::string* name = args.FindString("command");
         tabs::TabInterface* tab = id ? tabs::TabHandle(*id).Get() : nullptr;
         const auto* row = name ? std::ranges::find(kCommands, *name, &Command::name) : std::end(kCommands);
         if (!tab || tab->GetBrowserWindowInterface() != host.browser_ || !tab->GetContents()->HasPictureInPictureVideo() ||
             row == std::end(kCommands)) {
           return base::unexpected("no such video in picture in picture");
         }
         row->run(tab->GetContents());
         return base::Value();
       }},
      // {rect}: Chrome's extensions menu (the toolbar's is hidden), above the shell's button at `rect`.
      {"extensions.menu",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         ExtensionsToolbarDesktop* toolbar = ToolbarOf(host.browser_);
         if (!toolbar) {
           return base::unexpected("no extensions container");
         }
         ExtensionsMenuView::Hide();
         host.anchor_->SetBoundsRect(ParsePane(args).rect);
         views::Widget* menu = ExtensionsMenuView::ShowBubble(views::BubbleAnchor(host.anchor_.get()), host.browser_,
                                                              toolbar->GetToolbarViewModel(), toolbar);
         if (views::BubbleDialogDelegate* bubble = menu ? menu->widget_delegate()->AsBubbleDialogDelegate() : nullptr) {
           bubble->SetArrow(kAnchorArrow);
         }
         return base::Value();
       }},
      // On a pointer press in the shell's drag area: the system moves the window while the button is held (frame.h).
      {"window.drag",
       [](WubbleHostView& host, const base::DictValue&) -> Result {
         views::Widget* widget = host.GetWidget();
         if (!widget || widget->IsFullscreen() || !MoveWithPointer(*widget)) {
           return base::unexpected("the window can't be dragged now");
         }
         return base::Value();
       }},
      // {command: close | minimize | maximize}: the shell's window controls (Chrome's are laid out nowhere:
      // caption-buttons.patch).
      {"window.command",
       [](WubbleHostView& host, const base::DictValue& args) -> Result {
         struct Command {
           std::string_view name;
           void (*run)(views::Widget* widget);
         };
         static constexpr Command kCommands[] = {
             {"close", [](views::Widget* widget) { widget->Close(); }},
             {"minimize", [](views::Widget* widget) { widget->Minimize(); }},
             {"maximize",
              [](views::Widget* widget) { widget->IsMaximized() ? widget->Restore() : widget->Maximize(); }},
         };
         const std::string* command = args.FindString("command");
         for (const Command& entry : kCommands) {
           if (command && entry.name == *command && host.GetWidget()) {
             entry.run(host.GetWidget());
             return base::Value();
           }
         }
         return base::unexpected("unknown window command");
       }},
  };
  for (const Op& entry : kOps) {
    if (entry.name == op) {
      return entry.run(*this, args);
    }
  }
  return base::unexpected("unknown op " + std::string(op));
}

std::optional<WubbleHostView::Surface> WubbleHostView::SurfaceOf(const content::WebContents* contents) const {
  for (Surface surface : {kBottom, kTop}) {
    if (surfaces_[surface] && surfaces_[surface]->web_contents() == contents) {
      return surface;
    }
  }
  return std::nullopt;
}

views::WebView* WubbleHostView::AddSurface(SkColor background, const char* url) {
  content::WebContents::CreateParams params(browser_->GetProfile());
  params.privileged_params = content::WebContents::PrivilegedParams{.feature_id = kShellRendererFeature};
  std::unique_ptr<content::WebContents> contents = content::WebContents::Create(params);
  views::WebContentsSetBackgroundColor::CreateForWebContentsWithColor(contents.get(), background);
  // A link or a file dropped on the shell opens as a new row (Dropped), if a drop may open it (Droppable: never a
  // browser page, a local file only from another app).
  auto dropped = base::BindRepeating(
      [](WubbleHostView* host, const GURL& url, bool from_page) {
        if (!Droppable(url, from_page)) {
          return;
        }
        AutocompleteMatch match;
        match.destination_url = url;
        match.transition = TransitionOf("Dropped");
        std::ignore = host->Open(match, "NewTab");
      },
      base::Unretained(this));
  views::WebView* view = AddChildView(std::make_unique<ShellView>(std::move(dropped)));
  view->SetOwnedWebContents(std::move(contents));
  view->SetAcceleratorHandling(views::WebContentsAcceleratorHandling::kEnabled);
  view->SetBoundsRect(GetLocalBounds());
  view->LoadInitialURL(GURL(url));
  return view;
}

void WubbleHostView::Fit() {
  SetBoundsRect(browser_view_->GetLocalBounds());
  for (views::View* layer : std::initializer_list<views::View*>{surfaces_[kBottom], glass_, surfaces_[kTop]}) {
    if (layer) {
      layer->SetBoundsRect(GetLocalBounds());
    }
  }
  Place();
  browser_view_->GetActiveContentsWebView()->SetVisible(false);

  // Round the window as its frame says: wubble's borderless frame gives the top radius, and none when maximized,
  // tiled, fullscreen or without a compositing window manager.
  BrowserFrameView* frame = browser_view_->browser_widget()->GetFrameView();
  if (!frame) {
    return;
  }
  const gfx::RoundedCornersF corners = frame->GetWindowRoundedCorners();
  if (!browser_view_->layer() && !corners.IsEmpty()) {
    browser_view_->SetPaintToLayer();
    browser_view_->layer()->SetFillsBoundsOpaquely(false);
  }
  if (browser_view_->layer()) {
    browser_view_->layer()->SetRoundedCornerRadius(corners);
    browser_view_->layer()->SetIsFastRoundedCorner(true);
  }
  surfaces_[kBottom]->holder()->SetNativeViewCornerRadii(corners);
}

void WubbleHostView::Place() {
  TabStripModel* strip = browser_ ? browser_->GetTabStripModel() : nullptr;
  content::WebContents* active = strip ? strip->GetActiveWebContents() : nullptr;
  // An HTML5 fullscreen page covers the window, the shell hidden; Esc gives the shell's rect back. A browser fullscreen
  // (F11) keeps the shell.
  const bool fullscreen =
      browser_ && ExclusiveAccessManager::From(browser_)->fullscreen_controller()->IsWindowFullscreenForTabOrPending();
  // The split's panes while the focused one is the active tab (the store selects a pane's row; a row outside the split
  // shows alone), else the active tab alone.
  std::vector<std::pair<content::WebContents*, Pane>> shown;
  for (const auto& [row, pane] : panes_) {
    shown.emplace_back(RowContents(row), pane);
  }
  if (fullscreen || !active || std::ranges::find(shown, active, &std::pair<content::WebContents*, Pane>::first) ==
                                    shown.end()) {
    shown = {{active, fullscreen ? Pane{.rect = GetLocalBounds()} : content_}};
  }
  // Each shown page's background colour, in BOTTOM's order (its content, or its panes): what a bowing string shows
  // past the page's box (chrome.tsx .wb-bulge; layout.content's reply). Blink's default, white, until the page has one.
  grounds_.clear();
  for (const auto& [contents, pane] : shown) {
    const std::optional<SkColor> color = contents ? contents->GetBackgroundColor() : std::nullopt;
    grounds_.Append(color_utils::SkColorToRgbaString(color.value_or(SK_ColorWHITE)));
  }
  // The peek's page is in its card only: a native view has one parent, and a second view would take it from the first
  // (Chrome made the peek its active tab; the store expands it into a row next).
  content::WebContents* peeked = PeekContents();
  std::erase_if(shown, [peeked](const auto& page) { return peeked && page.first == peeked; });
  while (viewports_.size() < shown.size()) {
    viewports_.push_back(AddChildViewAt(std::make_unique<ViewportView>(), *GetIndexOf(viewports_.back()) + 1));
  }
  // The other pages a DevTools client is attached to (an agent's background tab) stay in the window, under BOTTOM at
  // the page's rect, out of sight and out of the pointer's reach: a page taken out of the window stops giving
  // screenshots and taking clicks and the wheel after a while (an agent's tab, about a minute after it was last shown).
  std::vector<content::WebContents*> kept;
  if (strip) {
    for (tabs::TabInterface* tab : *strip) {
      content::WebContents* contents = tab->GetContents();
      if (contents != peeked &&
          !std::ranges::contains(shown, contents, &std::pair<content::WebContents*, Pane>::first) &&
          content::DevToolsAgentHost::IsDebuggerAttached(contents)) {
        kept.push_back(contents);
      }
    }
  }
  while (kept_.size() < kept.size()) {
    kept_.push_back(AddChildViewAt(std::make_unique<ViewportView>(), 0));
  }
  // Each view lets go of what it should not show before any takes its page: a page may move between them (a peek
  // expanded into the window, a kept page shown).
  const auto want = [&shown](size_t i) { return i < shown.size() ? shown[i].first : nullptr; };
  const auto keep = [&kept](size_t i) { return i < kept.size() ? kept[i] : nullptr; };
  for (size_t i = 0; i < viewports_.size(); ++i) {
    if (viewports_[i]->web_contents() != want(i)) {
      viewports_[i]->SetWebContents(nullptr);
    }
  }
  for (size_t i = 0; i < kept_.size(); ++i) {
    if (kept_[i]->web_contents() != keep(i)) {
      kept_[i]->SetWebContents(nullptr);
    }
  }
  if (peek_ && peek_->web_contents() != peeked) {
    peek_->SetWebContents(nullptr);
  }
  for (size_t i = 0; i < kept_.size(); ++i) {
    kept_[i]->SetVisible(keep(i) != nullptr);
    if (keep(i)) {
      kept_[i]->SetBoundsRect(content_.rect);
      kept_[i]->SetWebContents(keep(i));
    }
  }
  for (size_t i = 0; i < viewports_.size(); ++i) {
    ViewportView* view = viewports_[i];
    view->SetVisible(want(i) != nullptr);
    if (want(i)) {
      view->SetBoundsRect(shown[i].second.rect);
      view->SetCornerRadii(shown[i].second.radii);
      view->SetEdges(shown[i].second);
      const bool taken = view->web_contents() != want(i);
      view->SetWebContents(want(i));
      if (taken) {
        SadTabFollows(want(i));
      }
    }
  }
  if (peeked && !peek_) {
    peek_ = AddChildView(std::make_unique<ViewportView>());
  }
  if (peek_) {
    peek_->SetVisible(peeked != nullptr);
    peek_->SetBoundsRect(card_.rect);
    peek_->SetCornerRadii(card_.radii);
    const bool taken = peek_->web_contents() != peeked;
    peek_->SetWebContents(peeked);
    if (taken) {
      SadTabFollows(peeked);
    }
    // Over TOP, which draws around it; under the glass and TOP while a transient surface is open over it.
    const bool over = !AnyOpen(kTransient);
    if (over ? GetIndexOf(peek_) != children().size() - 1 : GetIndexOf(peek_) > GetIndexOf(glass_)) {
      ReorderChildView(peek_, over ? children().size() - 1 : *GetIndexOf(glass_));
    }
  }
  // A pane that closes with the focus in it gives the focus to the page, as Chrome's DevTools close does.
  const bool pane_focused = extpanes_->HasFocus();
  // The extension's side panel the store shows, in its pane (never over a fullscreen page).
  extpanes_->Place(fullscreen ? std::string() : PanelId(), panel_);
  // The docked DevTools of the page shown (Chrome's: devtools-pane.patch), in the pane when the shell lays it out.
  const bool devtools_went =
      extpanes_->Dock(fullscreen || !active ? nullptr : DevToolsWindow::GetInTabWebContents(active, nullptr), dock_);
  views::View* page = AnyOpen(kTransient) ? nullptr : ViewOf(active);
  if (page && pane_focused && !extpanes_->HasFocus()) {
    page->RequestFocus();
  }
  // DevTools takes the native focus along as it closes, while the views' focus stays on the page: the page takes it
  // back, as under Chrome's own DevTools close.
  if (page && devtools_went && page->HasFocus()) {
    active->Focus();
  }
  surfaces_[kBottom]->SetVisible(!fullscreen);
}

void WubbleHostView::DownloadsBubble(bool complete) {
  if (complete) {
    SurfaceEvent("Downloads", "Open");
    return;
  }
  // The store decides how it is said: the button pulses, or a hidden sidebar's toast (download_notice.rs).
  const base::Value rows = downloads_ ? downloads_->List() : base::Value(base::ListValue());
  const base::DictValue* newest = rows.GetList().empty() ? nullptr : rows.GetList().front().GetIfDict();
  const std::string* name = newest ? newest->FindString("name") : nullptr;
  const std::string* status = newest ? newest->FindString("status") : nullptr;
  Report(Action("DownloadNoticed")
             .Set("window", window_)
             .Set("name", name ? *name : "")
             .Set("done", status && *status == "complete")
             .Set("now", NowMs()));
}

void WubbleHostView::OnMouseExited(const ui::MouseEvent& event) {
  // The pointer leaves the window from the sidebar's peek (no pointer-leave reaches the peek's page then): the store
  // closes the peek as for any leave. A move onto a child surface is no exit.
  if (!GetLocalBounds().Contains(event.location()) && (Phase("SidebarPeek") == "open" || Phase("SidebarPeek") == "opening")) {
    SurfaceEvent("SidebarPeek", "Close");
  }
}

void WubbleHostView::DevToolsDocked(content::WebContents* inspected) {
  extpanes_->Docked(inspected);
  Place();
}

std::string WubbleHostView::PanelId() const {
  // The store's row (session.panels, extpanel.rs), by window.
  const base::Value& state = Store::Of(profile_).state();
  const base::DictValue* session = state.is_dict() ? state.GetDict().FindDict("session") : nullptr;
  const base::DictValue* panels = session ? session->FindDict("panels") : nullptr;
  const base::DictValue* panel = panels ? panels->FindDict(base::NumberToString(window_)) : nullptr;
  const std::string* id = panel ? panel->FindString("id") : nullptr;
  return id ? *id : std::string();
}

content::WebContents* WubbleHostView::RowContents(int64_t row) const {
  const std::string id = base::NumberToString(row);
  if (browser_) {
    for (tabs::TabInterface* tab : *browser_->GetTabStripModel()) {
      if (RowOf(tab->GetContents()) == id) {
        return tab->GetContents();
      }
    }
  }
  return nullptr;
}

content::WebContents* WubbleHostView::PeekContents() const {
  // The store's peek (session.peek, session.tabs: the tab whose holder is "Peek"), on screen once it is open.
  const base::Value& state = Store::Of(profile_).state();
  const base::DictValue* session = state.is_dict() ? state.GetDict().FindDict("session") : nullptr;
  const base::DictValue* peek = session ? session->FindDict("peek") : nullptr;
  const base::DictValue* held = session ? session->FindDict("tabs") : nullptr;
  if (!browser_ || !peek || !held || peek->FindInt("window") != window_ || Phase("Peek") != "open") {
    return nullptr;
  }
  for (const auto [id, tab] : *held) {
    const std::string* holder = tab.is_dict() ? tab.GetDict().FindString("holder") : nullptr;
    int handle = 0;
    tabs::TabInterface* found =
        holder && *holder == "Peek" && base::StringToInt(id, &handle) ? tabs::TabHandle(handle).Get() : nullptr;
    if (found && found->GetBrowserWindowInterface() == browser_) {
      return found->GetContents();
    }
  }
  return nullptr;
}

ViewportView* WubbleHostView::ViewOf(const content::WebContents* contents) const {
  const auto found = std::ranges::find_if(
      viewports_, [contents](ViewportView* view) { return contents && view->web_contents() == contents; });
  return found == viewports_.end() ? nullptr : found->get();
}

void WubbleHostView::Pressed(int tab) {
  tabs::TabInterface* pressed = tabs::TabHandle(tab).Get();
  const std::optional<std::string> row = pressed ? RowOf(pressed->GetContents()) : std::nullopt;
  int64_t id = 0;
  if (!browser_ || !pressed || browser_->GetTabStripModel()->GetActiveTab() == pressed ||
      !ViewOf(pressed->GetContents()) || !row || !base::StringToInt64(*row, &id)) {
    return;
  }
  Report(Action("Activate").Set("window", window_).Set("row", static_cast<double>(id)));
}

views::View* WubbleHostView::Anchor(views::BubbleBorder::Arrow* arrow) const {
  *arrow = kAnchorArrow;
  // The extensions button is not on screen (the sidebar is hidden, or the popup comes from a shortcut or the
  // extension's own call before the button was ever pressed: the shell sent no box): the popup hangs from the page's
  // top right corner, where Chrome puts it under its toolbar.
  if (anchor_->bounds().IsEmpty()) {
    const gfx::Rect page = PageBox();
    anchor_->SetBoundsRect(gfx::Rect(page.right() - 1, page.y(), 1, 1));
    *arrow = views::BubbleBorder::TOP_RIGHT;
  }
  return anchor_;
}

views::View* WubbleHostView::SiteAnchor(views::BubbleBorder::Arrow* arrow) const {
  *arrow = kSiteArrow;
  return !site_->bounds().IsEmpty() && surfaces_[kBottom]->GetVisible() ? site_.get() : nullptr;
}

views::View* WubbleHostView::PageAnchor() const {
  // Where the page is now (the sidebar's width, a split, a docked pane move it): the corner of its box.
  const gfx::Rect page = PageBox();
  corner_->SetBoundsRect(gfx::Rect(page.right() - 1, page.y(), 1, 1));
  return corner_;
}

// static
views::WebView* WubbleHostView::PageViewOf(const content::WebContents* contents) {
  for (WubbleHostView* host : Hosts()) {
    if (ViewportView* view = host->ViewOf(contents)) {
      return view;
    }
    if (contents && host->peek_ && host->peek_->web_contents() == contents) {
      return host->peek_.get();
    }
  }
  return nullptr;
}

gfx::Rect WubbleHostView::MaximizeButton() const {
  return ConvertRectToWidget(maximize_);
}

gfx::Rect WubbleHostView::PageBox() const {
  return PageBoxFor(browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr);
}

gfx::Rect WubbleHostView::PageBoxFor(const content::WebContents* contents) const {
  ViewportView* page = contents ? ViewOf(contents) : nullptr;
  if (!page && contents && peek_ && peek_->web_contents() == contents) {
    page = peek_.get();
  }
  page = page ? page : viewports_.front().get();
  gfx::Rect box = page->ConvertRectToWidget(page->GetLocalBounds());
  box.Inset(gfx::Insets::TLBR(0, 0, 0, gfx::scrollbar_size()));
  return box;
}

void WubbleHostView::Report(base::DictValue action) {
  Store::Of(profile_).Dispatch(std::move(action));
}

void WubbleHostView::Announce(bool fresh) {
  // A little window shows no space.
  if (kind_ == Kind::kWindow) {
    Report(Action("WindowOpened").Set("window", window_));
  }
  TabStripModel* strip = browser_->GetTabStripModel();
  // Reporting a tab may change the strip (a start page gives way to a row's tab).
  const std::vector<tabs::TabInterface*> tabs(strip->begin(), strip->end());
  for (tabs::TabInterface* tab : tabs) {
    Opened(tab, fresh && tabs.size() == 1);
  }
  if (tabs::TabInterface* active = strip->GetActiveTab()) {
    Report(Action("TabActivated").Set("tab", active->GetHandle().raw_value()));
  }
}

void WubbleHostView::Opened(tabs::TabInterface* tab, bool start) {
  TabStripModel* strip = browser_->GetTabStripModel();
  const int id = tab->GetHandle().raw_value();
  Store& store = Store::Of(profile_);
  const std::optional<std::string> stamp = RowOf(tab->GetContents());
  int64_t row = 0;
  const bool moved = InTransit().erase(id) > 0;
  const bool peek = std::exchange(peeking_, false);
  const bool restored = stamp && base::StringToInt64(*stamp, &row);
  // A peek's tab is stamped as one: if the browser quits with it open, it comes back stamped and closes.
  if (peek) {
    StampRow(profile_, tab, kPeekStamp);
  }
  const char* type = moved                 ? "TabMoved"
                     : peek                ? "OpenPeek"
                     : stamp == kPeekStamp ? "PeekRestored"
                     : restored            ? "TabRestored"
                     : start               ? "StartPage"
                                           : "TabOpened";
  // Each action reads the fields it has.
  base::DictValue action = Action(type)
                               .Set("tab", id)
                               .Set("window", window_)
                               .Set("page", PageOf(tab->GetContents()))
                               .Set("container", ContainerOf(tab->GetContents()))
                               .Set("row", static_cast<double>(row))
                               .Set("active", strip->GetActiveTab() == tab)
                               .Set("now", NowMs())
                               .Set("agent", agents::Opening())
                               .Set("little", kind_ == Kind::kLittle);
  // The page that opened it (its original opener: window.opener may be cut, `noopener`), else the strip's opener,
  // which Chrome takes to be the active tab: a background tab's link (an agent's) would join the shown space.
  content::WebContents* original = tab->GetContents()->GetFirstWebContentsInLiveOriginalOpenerChain();
  tabs::TabInterface* opener = original ? tabs::TabInterface::MaybeGetFromContents(original) : nullptr;
  if (!opener) {
    opener = strip->GetOpenerOfTabAt(strip->GetIndexOfTab(tab));
  }
  if (opener) {
    action.Set("opener", opener->GetHandle().raw_value());
  }
  if (const std::optional<double> request = store.opening()) {
    action.Set("request", *request);
  }
  // Watched first: the store may close the tab while it hears of it (a start page, a request nobody waits for).
  watches_[id] = Watch(tab);
  store.Dispatch(std::move(action));
}

Result WubbleHostView::Open(const AutocompleteMatch& match, std::string_view mode) {
  const std::string_view transition = TransitionName(match.transition);
  // wubble:// (typed, or Chrome's suggestion as the scheme is typed) is how a chrome:// page shows: it opens as one, as
  // Helium's browser_navigator.cc opens it.
  GURL url = match.destination_url;
  if (url.SchemeIs(content::kHeliumUIScheme)) {
    GURL::Replacements chrome;
    chrome.SetSchemeStr(content::kChromeUIScheme);
    url = url.ReplaceComponents(chrome);
  }
  if (!Opens(url, TransitionOf(transition))) {
    return base::unexpected("nothing wubble opens");
  }
  Report(Action("Open")
             .Set("window", window_)
             .Set("url", url.spec())
             .Set("mode", mode)
             .Set("transition", transition));
  return base::Value();
}

std::optional<gfx::RectF> WubbleHostView::InWindow(const gfx::RectF& rect, const content::WebContents* page) const {
  ViewportView* view = ViewOf(page);
  return view ? std::optional(ConvertRectToTarget(view, this, rect)) : std::nullopt;
}

void WubbleHostView::OpenCommand(base::DictValue command, const content::WebContents* page) {
  const base::DictValue* from = command.FindDict("from");
  if (const std::optional<gfx::RectF> at =
          from ? InWindow(gfx::RectF(from->FindDouble("x").value_or(0), from->FindDouble("y").value_or(0), 0, 0), page)
               : std::nullopt) {
    command.Set("from", base::DictValue().Set("x", at->x()).Set("y", at->y()));
  }
  // the store places the bar's field (startbar.rs BarMode, as the openers write it): the start page's capsule or the
  // overlay
  const std::string* mode = command.FindString("mode");
  const std::string opened = mode ? *mode : "here";
  command_ = std::move(command);
  Hold();
  Report(Action("OpenCommandBar").Set("window", window_).Set("mode", opened));
  // A bar already opening takes what was typed since (the start page hands every key over until the bar has the focus).
  Emit("overlay", OverlayState());
}

void WubbleHostView::SurfaceEvent(std::string_view surface, std::string_view event) {
  Report(Action("Surface").Set("window", window_).Set("surface", surface).Set("event", event));
}

std::string WubbleHostView::Phase(std::string_view surface) const {
  const base::Value& state = Store::Of(profile_).state();
  const std::string path = base::StrCat({"session.surfaces.", base::NumberToString(window_), ".", surface});
  const std::string* phase = state.is_dict() ? state.GetDict().FindStringByDottedPath(path) : nullptr;
  return base::ToLowerASCII(phase ? *phase : "Closed");
}

void WubbleHostView::Escape() {
  // Escape cancels the sheet's question (denies an agent app), over all else.
  if (const base::DictValue* ask = Ask()) {
    Report(Action("SheetAnswered")
               .Set("ask", ask->FindDouble("ask").value_or(0))
               .Set("window", window_)
               .Set("allow", false));
    return;
  }
  // the screenshot picker over the page
  if (Phase("ShotPicker") != "closed") {
    UseTool(R"("CancelShot")");
    return;
  }
  // then the topmost surface open: a transient one (the command bar, the Spaces popup), else the peek
  const auto* open =
      std::ranges::find_if(kTransient, [this](std::string_view surface) { return Phase(surface) != "closed"; });
  if (open == std::end(kTransient) && Phase("Peek") == "closed" && Phase("Find") != "closed") {
    Report(Action("FindClose").Set("window", window_));
    return;
  }
  SurfaceEvent(open != std::end(kTransient) ? *open : std::string_view("Peek"), "Close");
}

void WubbleHostView::FocusOverlay() {
  if (surfaces_[kTop]) {
    surfaces_[kTop]->RequestFocus();
  }
}

bool WubbleHostView::AnyOpen(base::span<const std::string_view> surfaces) const {
  return std::ranges::any_of(surfaces, [this](std::string_view surface) { return Phase(surface) != "closed"; });
}

const base::DictValue* WubbleHostView::Ask() const {
  const base::Value& state = Store::Of(profile_).state();
  const base::ListValue* asks = state.is_dict() ? state.GetDict().FindListByDottedPath("session.asks") : nullptr;
  if (!asks) {
    return nullptr;
  }
  for (const base::Value& ask : *asks) {
    if (ask.is_dict() && ask.GetDict().FindInt("window") == window_) {
      return &ask.GetDict();
    }
  }
  return nullptr;
}

void WubbleHostView::Overlay(std::string_view surface, std::string_view step) {
  // Every step of TOP is a row here (surface::Step in wubble-core), for one surface or (empty) any.
  struct Step {
    std::string_view surface;
    std::string_view name;
    void (*run)(WubbleHostView& host);
  };
  // The page under TOP takes the focus back: the peek's while it is on screen, else the active tab's.
  static constexpr auto kFocusPage = [](WubbleHostView& host) {
    views::View* page = host.peek_ && host.peek_->GetVisible() ? host.peek_.get() : nullptr;
    page = page ? page : host.ViewOf(host.browser_ ? host.browser_->GetTabStripModel()->GetActiveWebContents() : nullptr);
    (page ? page : host.surfaces_[kBottom].get())->RequestFocus();
  };
  // TOP goes once no surface of it is open (the peek under a command bar that closes stays); it keeps the focus while
  // a transient surface is still open (the Spaces popup opened as the command bar left).
  static constexpr auto kHide = [](WubbleHostView& host) {
    if (host.surfaces_[kTop] && !host.AnyOpen(kSurfaceNames)) {
      host.surfaces_[kTop]->SetVisible(false);
    }
    host.Place();
    if (host.AnyOpen(kTransient)) {
      return;
    }
    // a folder the tab menu set to rename takes the keys in BOTTOM's field
    const base::DictValue* state = Store::Of(host.profile_).state().GetIfDict();
    const bool renaming =
        state && state->FindByDottedPath(base::StrCat({"session.renaming.", base::NumberToString(host.window_)}));
    renaming ? host.surfaces_[kBottom]->RequestFocus() : kFocusPage(host);
  };
  // Native blur under a transient surface's panels (TOP reported them: overlay.open {panels}) and a context menu's over
  // them, and none.
  static constexpr auto kGlass = [](WubbleHostView& host) {
    std::vector<Pane> panes = host.panels_;
    panes.insert(panes.end(), host.menu_panels_.begin(), host.menu_panels_.end());
    host.glass_->Set(panes);
  };
  static constexpr auto kClearGlass = [](WubbleHostView& host) {
    host.panels_.clear();
    kGlass(host);
  };
  static constexpr auto kClearMenuGlass = [](WubbleHostView& host) {
    host.menu_panels_.clear();
    kGlass(host);
  };
  // Show the overlay page (made on first use), its pointer decided by the host (TopTakes).
  static constexpr auto kShowTop = [](WubbleHostView& host) {
    raw_ptr<views::WebView>& top = host.surfaces_[kTop];
    if (top) {
      top->SetVisible(true);
    } else {
      top = host.AddSurface(SK_ColorTRANSPARENT, kOverlayUrl);
      // Views never hit TOP: Widget::ShouldDescendIntoChildForEventHandling asks views which view is on top at a
      // point, and TOP's view over the whole window would keep every event from BOTTOM's and the page's native views
      // (the widget took it, they got a mouse exit, and a click landed nowhere). Its native view takes what it takes
      // through PassThrough.
      top->SetCanProcessEventsWithinSubtree(false);
      top->SetOnEscCallback(base::BindRepeating(
          [](WubbleHostView* host) {
            host->Escape();
            return true;
          },
          base::Unretained(&host)));
    }
    // its native view is made as it shows, and again with a new renderer; an event TOP does not take goes to the page
    // under it
    PassThrough(*top->holder(), base::BindRepeating(&WubbleHostView::TopTakes, base::Unretained(&host)));
  };
  // A surface over the page that never took the focus by itself goes; it gives the focus back to the page when a
  // click on it took it.
  static constexpr auto kHideOver = [](WubbleHostView& host) {
    const bool focused = host.surfaces_[kTop] && host.surfaces_[kTop]->HasFocus();
    if (host.surfaces_[kTop] && !host.AnyOpen(kSurfaceNames)) {
      host.surfaces_[kTop]->SetVisible(false);
    }
    host.Place();
    if (focused && !host.AnyOpen(kTransient)) {
      kFocusPage(host);
    }
  };
  // What a surface over the page no longer covers goes back to the page.
  if (step == "ClearGlass" || step == "Hide") {
    over_panels_.erase(std::string(surface));
  }
  static constexpr Step kSteps[] = {
      // The video controls and the notices show over the page and leave the focus where it is.
      {"VideoStrip", "Show", kShowTop},
      {"VideoStrip", "Hide", kHideOver},
      {"TabCard", "Show", kShowTop},
      {"TabCard", "Hide", kHideOver},
      {"Tooltip", "Show", kShowTop},
      {"Tooltip", "Hide", kHideOver},
      {"StatusBubble", "Show", kShowTop},
      {"StatusBubble", "Hide", kHideOver},
      {"Toast", "Show", kShowTop},
      {"Toast", "Hide", kHideOver},
      // The hidden sidebar's button and peek, the same way (the peek's sidebar takes the focus only when clicked).
      {"SidebarButton", "Show", kShowTop},
      {"SidebarButton", "Hide", kHideOver},
      {"SidebarPeek", "Show", kShowTop},
      {"SidebarPeek", "Hide", kHideOver},
      // So does the Boost editor (a click into a field focuses it).
      {"Boost", "Show", kShowTop},
      {"Boost", "Hide", kHideOver},
      // So does the reader's dock.
      {"ReaderDock", "Show", kShowTop},
      {"ReaderDock", "Hide", kHideOver},
      // The find bar over the page's corner: shown with the focus, in its field; it leaves the focus with the page.
      {"Find", "Show",
       [](WubbleHostView& host) {
         kShowTop(host);
         host.surfaces_[kTop]->RequestFocus();
       }},
      {"Find", "Hide", kHideOver},
      // The autoscroll's pointer: drawn only, it takes no pointer or focus.
      {"Autoscroll", "Show", kShowTop},
      {"Autoscroll", "Hide", kHideOver},
      // So is a dragged row's ghost.
      {"TabDrag", "Show", kShowTop},
      {"TabDrag", "Hide", kHideOver},
      // Password autofill's, the same way, never focused (kNoFocus); Chrome's popup counts its choices from when TOP
      // drew it.
      {"Autofill", "Show", kShowTop},
      {"Autofill", "Glass", [](WubbleHostView& host) { AutofillPresented(host.window_); }},
      {"Autofill", "Hide", kHideOver},
      {"PasswordChip", "Show", kShowTop},
      {"PasswordChip", "Hide", kHideOver},
      {"PasswordPrompt", "Show", kShowTop},
      {"PasswordPrompt", "Hide", kHideOver},
      // The permission prompt: over the page beside the address field, never taking the keys (keyjacking).
      {"Permission", "Show", kShowTop},
      {"Permission", "Hide", kHideOver},
      // Show it and focus it.
      {{}, "Show",
       [](WubbleHostView& host) {
         kShowTop(host);
         host.surfaces_[kTop]->RequestFocus();
       }},
      // The transient layer shows one surface at a time, so its surfaces share `panels_`; a context menu over them has
      // its own (`menu_panels_`). The sheet has none: it is modal over them, and its steps would take their blur away.
      {"CommandBar", "Glass", kGlass},
      {"CommandBar", "ClearGlass", kClearGlass},
      {"Spaces", "Glass", kGlass},
      {"Spaces", "ClearGlass", kClearGlass},
      {"Extensions", "Glass", kGlass},
      {"Extensions", "ClearGlass", kClearGlass},
      {"Menu", "Glass", kGlass},
      {"Menu", "ClearGlass", kClearMenuGlass},
      {"Downloads", "Glass", kGlass},
      {"Downloads", "ClearGlass", kClearGlass},
      {"SiteMenu", "Glass", kGlass},
      {"SiteMenu", "ClearGlass", kClearGlass},
      // The peek's page in its card (Place reads the phase), focused.
      {"Peek", "Glass",
       [](WubbleHostView& host) {
         host.Place();
         kFocusPage(host);
       }},
      {"Peek", "ClearGlass", [](WubbleHostView& host) { host.Place(); }},
      // Hide the overlay page (kept warm), focus the page.
      {{}, "Hide", kHide},
  };
  const auto* row = std::ranges::find_if(
      kSteps, [&](const Step& entry) { return (entry.surface.empty() || entry.surface == surface) && entry.name == step; });
  if (row != std::end(kSteps)) {
    row->run(*this);
  }
  // Escape closes the peek wherever the focus is (as Zen's glance does), while it is open.
  const bool peek = Phase("Peek") != "closed";
  if (peek != escape_) {
    escape_ = peek;
    const ui::Accelerator escape(ui::VKEY_ESCAPE, ui::EF_NONE);
    peek ? AddAccelerator(escape) : RemoveAccelerator(escape);
  }
  ClipTop();
  Emit("overlay", OverlayState());
}

void WubbleHostView::ClipTop() {
  views::WebView* top = surfaces_[kTop];
  if (!top) {
    return;
  }
  // While only surfaces over the page are open (the video controls, the notices, the hidden sidebar's button and peek)
  // and each is at rest on screen, the compositor draws TOP over their panels alone, not as a quad over the whole
  // window every frame (the button stays while the sidebar is hidden). One coming or going, or a surface that takes all
  // of TOP, lifts the clip, so its animation shows whole.
  const bool rest = !AnyOpen(kTakeAll) && std::ranges::all_of(kOverPage, [this](std::string_view surface) {
                      const std::string phase = Phase(surface);
                      return phase == "closed" || phase == "open";
                    });
  gfx::Rect clip;
  if (rest) {
    for (const auto& [surface, panels] : over_panels_) {
      for (const Pane& panel : panels) {
        clip.Union(panel.rect);
      }
    }
    clip.Offset(-top->bounds().OffsetFromOrigin());
  }
  // an empty rect clips nothing
  top->holder()->SetNativeViewClipRect(clip);
}

void WubbleHostView::StateChanged() {
  Emit("state", StateEvent());
  Place();
  // the tab peek's picture follows the row it shows
  const std::optional<int64_t> row =
      Phase("TabCard") != "closed" ? NoticeOf(Store::Of(profile_).state(), window_, "card", "key") : std::nullopt;
  content::WebContents* card = row ? RowContents(*row) : nullptr;
  thumb_->Follow(row.value_or(-1), card ? tabs::TabInterface::MaybeGetFromContents(card) : nullptr);
  // the sheet's ask changes without a step when the next one shows; the video under the controls with each snapshot;
  // the status bubble's page with the link
  if (Phase("Sheet") != "closed" || Phase("VideoStrip") != "closed" || Phase("StatusBubble") != "closed" ||
      Phase("ReaderDock") != "closed") {
    Emit("overlay", OverlayState());
  }
}

void WubbleHostView::AvoidPointer(bool pointer_near) {
  if (std::exchange(status_mirrored_, pointer_near) != pointer_near && Phase("StatusBubble") != "closed") {
    Emit("overlay", OverlayState());
  }
}

base::Value WubbleHostView::NoticeState() const {
  const std::optional<int64_t> tab = Phase("StatusBubble") != "closed"
                                        ? NoticeOf(Store::Of(profile_).state(), window_, "status", "tab")
                                        : std::nullopt;
  tabs::TabInterface* page = tab ? tabs::TabHandle(static_cast<int32_t>(*tab)).Get() : nullptr;
  content::WebContents* contents = page ? page->GetContents() : nullptr;
  const views::View* view = contents && contents == PeekContents() ? peek_.get() : ViewOf(contents);
  base::Value box;
  if (view) {
    const gfx::Rect bounds = view->bounds();
    box = base::Value(base::DictValue()
                          .Set("x", bounds.x())
                          .Set("y", bounds.y())
                          .Set("width", bounds.width())
                          .Set("height", bounds.height()));
  }
  return base::Value(
      base::DictValue()
          .Set("status", base::DictValue().Set("box", std::move(box)).Set("mirrored", status_mirrored_))
          .Set("thumb", base::DictValue()
                            .Set("row", static_cast<double>(thumb_->row()))
                            .Set("src", thumb_->src())));
}

base::Value WubbleHostView::StateEvent() const {
  return base::Value(base::DictValue().Set("window", window_).Set("state", Store::Of(profile_).state().Clone()));
}

namespace {
// Each surface's place in TOP's stack, by name (surface.rs STACK): TOP stacks its surfaces by it.
const base::Value& Stack() {
  static const base::NoDestructor<base::Value> kStack(
      base::JSONReader::Read(std::string(core::surface_stack_json()), base::JSON_PARSE_RFC).value_or(base::Value()));
  return *kStack;
}
}  // namespace

base::Value WubbleHostView::OverlayState() const {
  // the address field's site icon, where the permission prompt hangs (none: it sits at the page's top left)
  views::BubbleBorder::Arrow arrow;
  const views::View* icon = SiteAnchor(&arrow);
  base::Value site_icon = icon ? base::Value(base::DictValue()
                                                 .Set("x", icon->x())
                                                 .Set("y", icon->y())
                                                 .Set("width", icon->width())
                                                 .Set("height", icon->height()))
                               : base::Value();
  return base::Value(base::DictValue()
                         .Set("state", Phase())
                         .Set("peek", Phase("Peek"))
                         .Set("sheet", Phase("Sheet"))
                         .Set("spaces", Phase("Spaces"))
                         .Set("extensions", Phase("Extensions"))
                         .Set("downloads", Phase("Downloads"))
                         .Set("menu", Phase("Menu"))
                         .Set("strip", Phase("VideoStrip"))
                         .Set("notices", NoticeState())
                         .Set("button", Phase("SidebarButton"))
                         .Set("sidebarPeek", Phase("SidebarPeek"))
                         .Set("site", Phase("SiteMenu"))
                         .Set("boost", Phase("Boost"))
                         .Set("find", Phase("Find"))
                         .Set("video", StripVideo())
                         .Set("tools", PageToolsState())
                         .Set("anchor", popup_anchor_.Clone())
                         // where the downloads popover hangs: the button's box as the shell last gave it, else (the
                         // sidebar hidden) the page's top right corner
                         .Set("downloadsAnchor", downloads_anchor_.empty() ? base::DictValue()
                                                                                 .Set("x", content_.rect.right() - 1)
                                                                                 .Set("y", content_.rect.y())
                                                                                 .Set("width", 1)
                                                                                 .Set("height", 1)
                                                                           : downloads_anchor_.Clone())
                         .Set("siteIcon", std::move(site_icon))
                         .Set("ask", Ask() ? base::Value(Ask()->Clone()) : base::Value())
                         .Set("command", command_.Clone())
                         .Set("content", base::DictValue()
                                             .Set("x", content_.rect.x())
                                             .Set("y", content_.rect.y())
                                             .Set("width", content_.rect.width())
                                             .Set("height", content_.rect.height()))
                         .Set("glass", GlassView::Supported())
                         .Set("z", Stack().Clone()));
}

base::Value WubbleHostView::StripVideo() const {
  const base::DictValue* state = Store::Of(profile_).state().GetIfDict();
  const base::DictValue* session = state ? state->FindDict("session") : nullptr;
  const std::optional<int> tab =
      session ? session->FindIntByDottedPath(base::StrCat({"strips.", base::NumberToString(window_), ".tab"}))
              : std::nullopt;
  // video.rs Overlay::Video, as serde writes it: {Video: {video, rate_set, ui}}
  const base::DictValue* shown =
      tab ? session->FindDictByDottedPath(base::StrCat({"videos.", base::NumberToString(*tab), ".overlay.Video"}))
          : nullptr;
  tabs::TabInterface* contents = tab ? tabs::TabHandle(*tab).Get() : nullptr;
  const views::View* view = contents ? ViewOf(contents->GetContents()) : nullptr;
  const base::DictValue* video = shown ? shown->FindDict("video") : nullptr;
  const base::DictValue* rect = video ? video->FindDict("rect") : nullptr;
  if (!view || !rect) {
    return base::Value();
  }
  const base::ListValue* marks =
      session->FindListByDottedPath(base::StrCat({"sponsor.", base::NumberToString(*tab), ".marks"}));
  // the speed menu's rows (video.rs RATES)
  static const base::NoDestructor<base::Value> kRates(
      base::JSONReader::Read(std::string(core::video_rates_json()), base::JSON_PARSE_RFC).value_or(base::Value()));
  // The video's box is in CSS px of its page; its page is in `view`, at the page's zoom.
  const double zoom = blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(contents->GetContents()));
  const auto at = [&](std::string_view key) { return rect->FindDouble(key).value_or(0) * zoom; };
  const gfx::Rect bounds = view->bounds();
  return base::Value(
      base::DictValue()
          .Set("tab", *tab)
          .Set("box", base::DictValue()
                          .Set("x", bounds.x() + at("x"))
                          .Set("y", bounds.y() + at("y"))
                          .Set("width", at("w"))
                          .Set("height", at("h"))
                          .Set("page", base::DictValue()
                                           .Set("x", bounds.x())
                                           .Set("y", bounds.y())
                                           .Set("width", bounds.width())
                                           .Set("height", bounds.height())))
          .Set("video", video->Clone())
          .Set("ui", shown->Find("ui") ? shown->Find("ui")->Clone() : base::Value())
          .Set("rates", kRates->Clone())
          // SponsorBlock's segments (boosting.rs SponsorTab::marks)
          .Set("marks", marks ? base::Value(marks->Clone()) : base::Value(base::ListValue()))
          // the save button and its menu (media/downloader.rs TabView), while the downloader is on
          .Set("save", [&] {
            const base::Value* save =
                session->FindByDottedPath(base::StrCat({"media.view.", base::NumberToString(*tab)}));
            return save ? save->Clone() : base::Value();
          }()));
}

base::Value WubbleHostView::PageToolsState() const {
  const base::DictValue* state = Store::Of(profile_).state().GetIfDict();
  const base::DictValue* prefs = state ? state->FindDictByDottedPath("saved.pagetools") : nullptr;
  content::WebContents* page = browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
  const views::View* view = ViewOf(page);
  const gfx::Rect bounds = view ? view->bounds() : gfx::Rect();
  return base::Value(base::DictValue()
                         .Set("reader", Phase("ReaderDock"))
                         .Set("prefs", prefs ? base::Value(prefs->Clone()) : base::Value())
                         .Set("shot", Phase("ShotPicker"))
                         .Set("page", base::DictValue()
                                          .Set("x", bounds.x())
                                          .Set("y", bounds.y())
                                          .Set("width", bounds.width())
                                          .Set("height", bounds.height())));
}

bool WubbleHostView::TopTakes(const gfx::Point& point) const {
  return AnyOpen(kTakeAll) || std::ranges::any_of(over_panels_, [&point](const auto& surface) {
           return std::ranges::any_of(surface.second, [&point](const Pane& panel) { return panel.rect.Contains(point); });
         });
}

std::unique_ptr<TabWatch> WubbleHostView::Watch(tabs::TabInterface* tab) {
  return std::make_unique<TabWatch>(
      tab, window_, Store::Of(profile_), base::BindRepeating(&WubbleHostView::Pressed, base::Unretained(this)),
      base::BindRepeating([](WubbleHostView* host) { host->Emit("tabs", host->Tabs()); }, base::Unretained(this)));
}

base::Value WubbleHostView::Tabs() const {
  base::ListValue tabs;
  const bookmarks::BookmarkModel* bookmarks = BookmarkModelFactory::GetForBrowserContext(profile_);
  if (browser_) {
    const TabStripModel* model = browser_->GetTabStripModel();
    for (int index = 0; index < model->count(); ++index) {
      tabs::TabInterface* tab = model->GetTabAtIndex(index);
      content::WebContents* contents = tab->GetContents();
      content::NavigationController& history = contents->GetController();
      const auto watch = watches_.find(tab->GetHandle().raw_value());
      tabs.Append(base::DictValue()
                      .Set("id", tab->GetHandle().raw_value())
                      .Set("loading", contents->IsLoading())
                      .Set("audible", contents->IsCurrentlyAudible())
                      // what the sidebar's picture-in-picture card shows: the video in it, and whether it plays
                      .Set("pip", contents->HasPictureInPictureVideo())
                      .Set("playing", watch != watches_.end() && watch->second->Playing())
                      .Set("favicon", watch == watches_.end() ? std::string() : watch->second->Favicon())
                      .Set("bookmarked", bookmarks && bookmarks->loaded() && bookmarks->IsBookmarked(contents->GetLastCommittedURL()))
                      .Set("back", history.CanGoBack())
                      .Set("forward", history.CanGoForward()));
    }
  }
  return base::Value(std::move(tabs));
}

void WubbleHostView::Emit(std::string_view topic, const base::Value& payload) {
  for (const base::WeakPtr<WubbleHandler>& handler : handlers_) {
    if (handler) {
      handler->Emit(topic, payload);
    }
  }
}

void WubbleHostView::AddedToWidget() {
  interceptor_ =
      Interceptor::Watch(*GetWidget(), base::BindRepeating(&WubbleHostView::Intercept, base::Unretained(this)));
  Fit();
  Announce(/*fresh=*/true);
}

void WubbleHostView::RemovedFromWidget() {
  interceptor_.reset();
  holding_ = false;
  taken_buttons_ = 0;
  hold_limit_.Stop();
}

void WubbleHostView::Hold() {
  const std::string phase = Phase();
  if (holding_ || phase == "opening" || phase == "open") {
    return;
  }
  holding_ = true;
  hold_limit_.Start(FROM_HERE, kHoldLimit, this, &WubbleHostView::Release);
}

void WubbleHostView::Release() {
  holding_ = false;
  hold_limit_.Stop();
  // as if typed now: a key that opens a bar anew holds the ones after it
  if (interceptor_) {
    interceptor_->Replay();
  }
}

bool WubbleHostView::HintKey(const ui::KeyEvent& event) {
  // hints.rs HintKey, as serde writes it: a row per key the labels take; letters are Char
  struct Key {
    ui::KeyboardCode code;
    std::string_view key;
  };
  static constexpr Key kKeys[] = {{ui::VKEY_ESCAPE, R"("Escape")"}, {ui::VKEY_BACK, R"("Backspace")"}};
  const base::DictValue* state = Store::Of(profile_).state().GetIfDict();
  const base::Value* mode =
      state ? state->FindByDottedPath(base::StrCat({"session.pagetools.hints.", base::NumberToString(window_), ".hints"}))
            : nullptr;
  // while the labels are out (Hints::Off is the word) and the page has the keys; a chord stays the keymap's
  const int chords = ui::EF_CONTROL_DOWN | ui::EF_ALT_DOWN | ui::EF_COMMAND_DOWN;
  if (!mode || mode->is_string() || event.type() != ui::EventType::kKeyPressed || (event.flags() & chords) ||
      Phase() != "closed") {
    return false;
  }
  const ui::KeyboardCode code = event.key_code();
  const auto* row = std::ranges::find(kKeys, code, &Key::code);
  base::Value key;
  if (row != std::end(kKeys)) {
    key = base::JSONReader::Read(row->key, base::JSON_PARSE_RFC).value_or(base::Value());
  } else if (code >= ui::VKEY_A && code <= ui::VKEY_Z) {
    key = base::Value(base::DictValue().Set("Char", std::string(1, static_cast<char>('a' + (code - ui::VKEY_A)))));
  } else {
    return false;
  }
  Report(Action("HintKey")
             .Set("window", window_)
             .Set("key", std::move(key))
             .Set("shift", event.IsShiftDown())
             .Set("now", NowMs()));
  return true;
}

void WubbleHostView::UseTool(std::string_view tool) {
  Report(Action("PageTool")
             .Set("window", window_)
             .Set("tool", base::JSONReader::Read(tool, base::JSON_PARSE_RFC).value_or(base::Value()))
             .Set("now", NowMs()));
}

Verdict WubbleHostView::Intercept(const ui::Event& event) {
  // the link hints' letters, before the page has them
  if (!holding_ && event.IsKeyEvent() && HintKey(*event.AsKeyEvent())) {
    return Verdict::kDrop;
  }
  // a press on a surface that never takes the focus (kNoFocus) is TOP's click, not a press
  if (event.type() == ui::EventType::kMousePressed) {
    gfx::Point at = display::Screen::Get()->GetCursorScreenPoint();
    views::View::ConvertPointFromScreen(this, &at);
    const bool taken = std::ranges::any_of(kNoFocus, [&](std::string_view surface) {
      const auto panels = over_panels_.find(surface);
      return panels != over_panels_.end() &&
             std::ranges::any_of(panels->second, [&at](const Pane& panel) { return panel.rect.Contains(at); });
    });
    if (taken) {
      taken_buttons_ |= event.AsMouseEvent()->changed_button_flags();
      Emit("overlay.press", base::Value(base::DictValue().Set("x", at.x()).Set("y", at.y())));
      return Verdict::kDrop;
    }
    // a press the page sees supersedes a stale taken bit (its release went off-window): without
    // this, that press's own release would be dropped as if taken
    taken_buttons_ &= ~event.AsMouseEvent()->changed_button_flags();
  }
  // a button's release goes where its press went, wherever it lands: one dropped over such a surface would leave the
  // press it ends (a sidebar row's drag, a page's selection) held
  if (event.type() == ui::EventType::kMouseReleased) {
    const int button = event.AsMouseEvent()->changed_button_flags();
    const bool taken = taken_buttons_ & button;
    taken_buttons_ &= ~button;
    return taken ? Verdict::kDrop : Verdict::kPass;
  }
  return holding_ && event.IsKeyEvent() ? Verdict::kHold : Verdict::kPass;
}

bool WubbleHostView::AcceleratorPressed(const ui::Accelerator& accelerator) {
  const auto* key = std::ranges::find_if(kToolKeys, [&accelerator](const ToolKey& entry) {
    return entry.key == accelerator.key_code() && entry.modifiers.Here() == accelerator.modifiers();
  });
  if (key != std::end(kToolKeys) && !key->dock.empty()) {
    Report(Action("DockPane").Set("window", window_).Set("event", key->dock));
    return true;
  }
  if (key != std::end(kToolKeys)) {
    if (!key->tool.empty()) {
      UseTool(key->tool);
    } else if (!key->shortcut.empty()) {
      Report(Action("Shortcut")
               .Set("window", window_)
               .Set("shortcut", base::JSONReader::Read(key->shortcut, base::JSON_PARSE_RFC).value())
               .Set("now", NowMs()));
    } else if (!key->url.empty()) {
      OpenPage(key->url);
    } else if (!key->action.empty()) {
      Report(Action(key->action).Set("window", window_).Set("now", NowMs()));
    } else {
      CycleWindow(key->window);
    }
    return true;
  }
  Escape();
  return true;
}

void WubbleHostView::OpenPage(std::string_view url) {
  Report(Action("Open").Set("window", window_).Set("url", url).Set("mode", "NewTab"));
}

void WubbleHostView::CycleWindow(int step) {
  std::vector<WubbleHostView*> windows;
  for (WubbleHostView* host : Hosts()) {
    if (host->kind_ == Kind::kWindow && host->GetWidget()) {
      windows.push_back(host);
    }
  }
  const auto here = std::ranges::find(windows, this);
  if (windows.size() > 1 && here != windows.end()) {
    const size_t at = (here - windows.begin() + step + windows.size()) % windows.size();
    windows[at]->GetWidget()->Activate();
  }
}

// F6 and Shift+F6 (Chrome cycles its hidden toolbar): the focus goes round the address (the command bar), the sidebar
// and the page. From the address either way closes the bar, which hands the focus back to the page (Overlay's kHide).
void WubbleHostView::CycleRegion(int step) {
  if (surfaces_[kTop] && surfaces_[kTop]->HasFocus()) {
    SurfaceEvent("CommandBar", "Close");
  } else if (surfaces_[kBottom]->HasFocus()) {
    if (step > 0) {
      Command(IDC_FOCUS_LOCATION);
    } else if (views::View* page = ViewOf(browser_->GetTabStripModel()->GetActiveWebContents())) {
      page->RequestFocus();
    }
  } else {
    if (step > 0) {
      surfaces_[kBottom]->RequestFocus();
    } else {
      Command(IDC_FOCUS_LOCATION);
    }
  }
}

bool WubbleHostView::Command(int id) {
  // Chrome's commands a hosted window runs its own way: the command bar in a mode (the design's command.tsx: "new"
  // opens the pick in a new row, "here" in this one; the same key again closes it), or the store's Action::Shortcut
  // (`shortcut`, as serde writes it). `fullscreen`: taken while the window is fullscreen too. In fullscreen (F11, a
  // page's) Chrome hands the page every key first and disables the location bar, so the command bar stays shut and
  // Chrome runs those commands as stock does; the tab keys still go through the store, as Chrome's run there. A command
  // not here stays Chrome's (Ctrl+N, Ctrl+Shift+N, F12, ...); take another as a row.
  struct Taken {
    int command;
    bool fullscreen;
    std::string_view bar;
    std::string_view shortcut;
    // a page tool (pagetools.rs Tool, as serde writes it)
    std::string_view tool;
    // a page of wubble's, opened in a new row
    std::string_view url;
    // the next (+1) or previous (-1) region
    int region;
    // an action of the store with only {window, now} (Action::QuitPressed)
    std::string_view action;
    // a question for the sheet
    void (*ask)(WubbleHostView& window) = nullptr;
  };
  static constexpr Taken kTaken[] = {
      {IDC_NEW_TAB, false, "new"},
      {IDC_FOCUS_LOCATION, false, "here"},
      {IDC_FOCUS_SEARCH, false, "here"},
      {IDC_CLOSE_TAB, true, {}, R"("Close")"},
      {IDC_RESTORE_TAB, true, {}, R"("Reopen")"},
      {IDC_CYCLE_TO_NEXT_TAB, true, {}, R"("Next")"},
      {IDC_CYCLE_TO_PREV_TAB, true, {}, R"("Previous")"},
      {IDC_SELECT_NEXT_TAB, true, {}, R"("Next")"},
      {IDC_SELECT_PREVIOUS_TAB, true, {}, R"("Previous")"},
      {IDC_SELECT_TAB_0, true, {}, R"({"Index":0})"},
      {IDC_SELECT_TAB_1, true, {}, R"({"Index":1})"},
      {IDC_SELECT_TAB_2, true, {}, R"({"Index":2})"},
      {IDC_SELECT_TAB_3, true, {}, R"({"Index":3})"},
      {IDC_SELECT_TAB_4, true, {}, R"({"Index":4})"},
      {IDC_SELECT_TAB_5, true, {}, R"({"Index":5})"},
      {IDC_SELECT_TAB_6, true, {}, R"({"Index":6})"},
      {IDC_SELECT_TAB_7, true, {}, R"({"Index":7})"},
      {IDC_SELECT_LAST_TAB, true, {}, R"("Last")"},
      // the design's Ctrl+S cycles the sidebar (hidden, or back extended): the key's own command (Ctrl+S, Command+S),
      // which Chrome turns into Save page, so the menus' Save page as (IDC_SAVE_PAGE: the command bar's, macOS's File
      // menu) still saves
      {IDC_CTRL_S_SHORTCUT, false, {}, R"("Sidebar")"},
      // Alt+F (and Alt+E): link hints, 0.6.6's key; a hosted window shows no app menu
      {IDC_SHOW_APP_MENU, false, {}, {}, R"("Hints")"},
      // 0.6.6's keys on Chrome's commands: Ctrl+Shift+A searches tabs (the command bar), Ctrl+Shift+PgUp/PgDn move the
      // row in the sidebar's order, Ctrl+Shift+D pins it and Ctrl+Shift+C copies its address (Chrome: bookmark all tabs,
      // copy the address or inspect), Shift+Esc is wubble's Tasks page, F6 and Shift+F6 cycle the regions (address,
      // sidebar, page)
      {IDC_TAB_SEARCH, false, "tabs"},
      {IDC_MOVE_TAB_PREVIOUS, true, {}, R"("MoveUp")"},
      {IDC_MOVE_TAB_NEXT, true, {}, R"("MoveDown")"},
      {IDC_BOOKMARK_ALL_TABS, true, {}, R"("Pin")"},
      // Ctrl+Shift+C (Command+Shift+C): the key's own command, which Chrome turns into inspect, so Inspect itself
      // (IDC_DEV_TOOLS_INSPECT: Ctrl+Shift+E, Command+Option+C, macOS's Developer menu) still inspects
      {IDC_COPY_OR_INSPECT_SHORTCUT, true, {}, R"("CopyUrl")"},
      {IDC_TASK_MANAGER_SHORTCUT, true, {}, {}, {}, kTasksUrl},
      // macOS's menu bar runs Chrome's commands through here as keys do (BrowserNativeWidgetMac::ExecuteCommand): its
      // Window > Task Manager is wubble's Tasks page as Shift+Esc is, and its app menu's Settings (sent as IDC_OPTIONS
      // by mac-main-menu.patch) wubble's Settings as Ctrl+, (Command+,) is
      {IDC_TASK_MANAGER_MAIN_MENU, true, {}, {}, {}, kTasksUrl},
      {IDC_OPTIONS, true, {}, {}, {}, kSettingsUrl},
      {IDC_FOCUS_NEXT_PANE, false, {}, {}, {}, {}, 1},
      {IDC_FOCUS_PREVIOUS_PANE, false, {}, {}, {}, {}, -1},
      // Ctrl+Q: the store warns first when Settings > Warn before quitting is on, then quits (Effect::Quit)
      {IDC_EXIT, true, {}, {}, {}, {}, 0, "QuitPressed"},
      // find in page: the find bar is TOP's (Chrome's would hang from the page's box), its keys the page tools'
      {IDC_FIND, false, {}, {}, R"("Find")"},
      {IDC_FIND_NEXT, false, {}, {}, R"("FindNext")"},
      {IDC_FIND_PREVIOUS, false, {}, {}, R"("FindPrevious")"},
      // Alt alone and F10 (Windows' menu bar keys, Chrome's on Linux too) would focus Chrome's app menu button, hidden
      // under the host, and leave the keyboard nowhere: nothing (a row with nothing to run). Alt+F4 is not a command:
      // it stays Windows' close. AltGr needs no row: on Windows a Ctrl+Alt that types a character arrives as
      // EF_ALTGR_DOWN alone (ui::KeyEvent::InitializeNative, PlatformKeyMap::DomKeyFromKeyboardCode), which none of
      // kToolKeys' Ctrl+Alt keys (Reader, the Spaces, the sidebar) match.
      {IDC_FOCUS_MENU_BAR, true},
      // Ctrl+D and the address field's star: 0.6.6's bookmark sheet, not Chrome's bubble (which hangs from the toolbar).
      {IDC_BOOKMARK_THIS_TAB, false, {}, {}, {}, {}, 0, {}, &sheets::AskBookmark},
  };
  const auto* row = std::ranges::find(kTaken, id, &Taken::command);
  const bool fullscreen = GetWidget() && GetWidget()->IsFullscreen();
  // A little window has no sidebar or command bar: Chrome runs its commands.
  if (row == std::end(kTaken) || !browser_ || kind_ == Kind::kLittle || (fullscreen && !row->fullscreen)) {
    return false;
  }
  if (!row->tool.empty()) {
    // keys typed before the find bar's field has the focus wait for it, as for the command bar's
    if (row->tool == R"("Find")" && Phase("Find") == "closed") {
      Hold();
    }
    UseTool(row->tool);
    return true;
  }
  if (row->ask) {
    row->ask(*this);
    return true;
  }
  if (!row->action.empty()) {
    Report(Action(row->action).Set("window", window_).Set("now", NowMs()));
    return true;
  }
  if (!row->shortcut.empty()) {
    Report(Action("Shortcut")
               .Set("window", window_)
               .Set("shortcut", base::JSONReader::Read(row->shortcut, base::JSON_PARSE_RFC).value())
               .Set("now", NowMs()));
    return true;
  }
  if (!row->url.empty()) {
    OpenPage(row->url);
    return true;
  }
  if (row->region) {
    CycleRegion(row->region);
    return true;
  }
  if (row->bar.empty()) {
    return true;
  }
  const std::string phase = Phase();
  const std::string* mode = command_.FindString("mode");
  if ((phase == "opening" || phase == "open") && mode && *mode == row->bar) {
    SurfaceEvent("CommandBar", "Close");
    return true;
  }
  // A bar already open takes the new mode.
  OpenCommand(base::DictValue().Set("mode", row->bar));
  return true;
}

void WubbleHostView::OnViewBoundsChanged(views::View* observed_view) {
  Fit();
}

void WubbleHostView::OnViewIsDeleting(views::View* observed_view) {
  browser_view_observation_.Reset();
}

void WubbleHostView::OnTabStripModelChanged(TabStripModel* tab_strip_model,
                                            const TabStripModelChange& change,
                                            const TabStripSelectionChange& selection) {
  switch (change.type()) {
    case TabStripModelChange::kInserted:
      for (const TabStripModelChange::ContentsWithIndex& inserted : change.GetInsert()->contents) {
        Opened(inserted.tab, /*start=*/false);
      }
      break;
    case TabStripModelChange::kRemoved:
      for (const TabStripModelChange::RemovedTab& removed : change.GetRemove()->contents) {
        const int id = removed.tab->GetHandle().raw_value();
        watches_.erase(id);
        // A tab going with its window is not closed: WindowClosed came first (WillCloseAllTabs), and its row stays.
        if (tab_strip_model->closing_all()) {
          continue;
        }
        if (removed.remove_reason != TabRemovedReason::kInsertedIntoOtherTabStrip) {
          Report(Action("TabClosed").Set("tab", id));
          continue;
        }
        // Into another strip, in this same call: once it is done, a tab no hosted window took (Opened) is gone for the
        // store.
        InTransit().insert(id);
        base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
            FROM_HERE, base::BindOnce(
                           [](int id, base::WeakPtr<Profile> profile) {
                             if (InTransit().erase(id) && profile) {
                               Store::Of(profile.get()).Dispatch(Action("TabClosed").Set("tab", id));
                             }
                           },
                           id, profile_->GetWeakPtr()));
      }
      break;
    case TabStripModelChange::kReplaced: {
      // A discard (TabStripModel::DiscardWebContents) gives the tab new contents: the row's stamp and its session data
      // go with it, or a restart would bring the tab back as a new row.
      const TabStripModelChange::Replace* replaced = change.GetReplace();
      if (const std::optional<std::string> row = RowOf(replaced->old_contents)) {
        StampRow(profile_, replaced->tab, *row);
      }
      watches_[replaced->tab->GetHandle().raw_value()] = Watch(replaced->tab);
      break;
    }
    case TabStripModelChange::kMoved:
    case TabStripModelChange::kSelectionOnly:
      break;
  }
  // Chrome's pick of the next tab after a close too: the store follows it, then activates its own heir when the tab
  // was its selection (TabClosed came first), so the two never disagree.
  const bool activated = selection.active_tab_changed() && selection.new_tab && !tab_strip_model->closing_all();
  if (activated) {
    Report(Action("TabActivated").Set("tab", selection.new_tab->GetHandle().raw_value()));
    // a menu of the tab just left goes with it (the store would keep its panel over this tab)
    CloseShownMenu(*this);
  }
  Place();
  // Chrome leaves the focus among the pages to the host (g_wubble_hosted): the page it activates takes it, as stock
  // restores it, unless the command bar has it; a press in a pane focused that pane already.
  ViewportView* page = activated ? ViewOf(selection.new_contents) : nullptr;
  if (page && GetWidget() && GetWidget()->IsActive() && Phase() == "closed") {
    page->RequestFocus();
  }
  Emit("tabs", Tabs());
}

// Title, address, loading, favicon and audible changes all arrive here.
void WubbleHostView::OnTabChangedAt(tabs::TabInterface* tab, TabChangeType change_type) {
  Report(Action("TabUpdated").Set("tab", tab->GetHandle().raw_value()).Set("page", PageOf(tab->GetContents())));
  Emit("tabs", Tabs());
}

void WubbleHostView::WillCloseAllTabs(TabStripModel* tab_strip_model) {
  Report(Action("WindowClosed").Set("window", window_));
}

void WubbleHostView::CloseAllTabsStopped(TabStripModel* tab_strip_model, CloseAllStoppedReason reason) {
  if (reason == kCloseAllCanceled) {
    Announce(/*fresh=*/false);
  }
}

BEGIN_METADATA(WubbleHostView)
END_METADATA

}  // namespace wubble
