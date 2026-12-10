// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/menus.h"

#include <algorithm>
#include <cstddef>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/containers/contains.h"
#include "base/containers/span.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/renderer_context_menu/render_view_context_menu_base.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/base/models/image_model.h"
#include "ui/base/models/menu_model.h"
#include "ui/base/webui/web_ui_util.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/text_utils.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/view.h"
#include "url/gurl.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/notices.h"
#include "wubble/store.h"
#include "wubble/webui.h"

namespace wubble {

namespace {

// The glyph each of Chrome's commands shows (shell/src/browser/icons.tsx GLYPHS, lucide's), as the tab menu has one for
// each of its rows (wubble-core tabmenu.rs ROWS). A row whose command is not here shows Chrome's icon when that is a
// picture (an extension's), else none: Chrome's own vector icons are not lucide's. A command is a row here.
struct Glyph {
  int command;
  std::string_view icon;
};
constexpr Glyph kGlyphs[] = {
    {IDC_BACK, "back"},
    {IDC_FORWARD, "forward"},
    {IDC_RELOAD, "reload"},
    {IDC_SAVE_PAGE, "save"},
    {IDC_PRINT, "print"},
    {IDC_VIEW_SOURCE, "code"},
    {IDC_ROUTE_MEDIA, "cast"},
    {IDC_CONTENT_CONTEXT_INSPECTELEMENT, "inspect"},
    {IDC_CONTENT_CONTEXT_OPENLINKNEWTAB, "open"},
    {IDC_CONTENT_CONTEXT_OPENLINKNEWWINDOW, "window"},
    {IDC_CONTENT_CONTEXT_OPENLINKOFFTHERECORD, "private"},
    {IDC_CONTENT_CONTEXT_SAVELINKAS, "download"},
    {IDC_CONTENT_CONTEXT_COPYLINKLOCATION, "link"},
    {IDC_CONTENT_CONTEXT_COPYLINKTEXT, "duplicate"},
    {IDC_CONTENT_CONTEXT_COPYLINKTOTEXT, "link"},
    {IDC_CONTENT_CONTEXT_OPENIMAGENEWTAB, "image"},
    {IDC_CONTENT_CONTEXT_SAVEIMAGEAS, "download"},
    {IDC_CONTENT_CONTEXT_COPYIMAGE, "duplicate"},
    {IDC_CONTENT_CONTEXT_COPYIMAGELOCATION, "link"},
    {IDC_CONTENT_CONTEXT_SEARCHWEBFORIMAGE, "search"},
    {IDC_CONTENT_CONTEXT_OPENAVNEWTAB, "open"},
    {IDC_CONTENT_CONTEXT_SAVEAVAS, "download"},
    {IDC_CONTENT_CONTEXT_COPYAVLOCATION, "link"},
    {IDC_CONTENT_CONTEXT_LOOP, "loop"},
    {IDC_CONTENT_CONTEXT_PICTUREINPICTURE, "pip"},
    {IDC_CONTENT_CONTEXT_UNDO, "undo"},
    {IDC_CONTENT_CONTEXT_REDO, "redo"},
    {IDC_CONTENT_CONTEXT_CUT, "cut"},
    {IDC_CONTENT_CONTEXT_COPY, "duplicate"},
    {IDC_CONTENT_CONTEXT_PASTE, "paste"},
    {IDC_CONTENT_CONTEXT_PASTE_AND_MATCH_STYLE, "paste"},
    {IDC_CONTENT_CONTEXT_SELECTALL, "select"},
    {IDC_CONTENT_CONTEXT_EMOJI, "emoji"},
    {IDC_CONTENT_CONTEXT_SEARCHWEBFOR, "search"},
    {IDC_CONTENT_CONTEXT_GOTOURL, "open"},
    {IDC_CONTENT_CONTEXT_TRANSLATE, "translate"},
    {IDC_CONTENT_CONTEXT_GENERATE_QR_CODE, "qr"},
    {IDC_CONTENT_CONTEXT_RELOADFRAME, "reload"},
    {IDC_CONTENT_CONTEXT_VIEWFRAMESOURCE, "code"},
};

// What wubble's own UI offers in an editable field (0.6.6's field menu, crates/wubble/src/menu.rs FIELD_ROWS): these of
// Chrome's rows, in Chrome's order, with their keys. Never Inspect, nor anything outside a field (0.6.6's own UI, Slint,
// had no page menu at all).
constexpr int kFieldCommands[] = {IDC_CONTENT_CONTEXT_CUT, IDC_CONTENT_CONTEXT_COPY, IDC_CONTENT_CONTEXT_PASTE,
                                  IDC_CONTENT_CONTEXT_SELECTALL};

// Item `index` of `model`'s icon for the store: a check on a checked one, the command's glyph, the picture Chrome has
// for it (an extension's, as a data: URL), or none.
std::string IconOf(ui::MenuModel& model, size_t index) {
  const ui::MenuModel::ItemType type = model.GetTypeAt(index);
  if ((type == ui::MenuModel::TYPE_CHECK || type == ui::MenuModel::TYPE_RADIO) && model.IsItemCheckedAt(index)) {
    return "check";
  }
  const auto* glyph = std::ranges::find(kGlyphs, model.GetCommandIdAt(index), &Glyph::command);
  if (glyph != std::end(kGlyphs)) {
    return std::string(glyph->icon);
  }
  const ui::ImageModel icon = model.GetIconAt(index);
  const scoped_refptr<base::RefCountedMemory> png = icon.IsImage() ? icon.GetImage().As1xPNGBytes() : nullptr;
  return png && png->size() ? webui::GetPngDataUrl(base::span(*png)) : std::string();
}

// One window's Chrome menu while the store shows it: Chrome's menu, and each item the store has as Run::Chrome(n), by
// n: its model (the menu's or a submenu's) and its index there. It goes with its page.
class ChromeMenu : public content::WebContentsObserver {
 public:
  ChromeMenu(content::WebContents* contents, std::unique_ptr<RenderViewContextMenuBase> menu, int window)
      : content::WebContentsObserver(contents), menu_(std::move(menu)), window_(window) {}
  ChromeMenu(const ChromeMenu&) = delete;
  ChromeMenu& operator=(const ChromeMenu&) = delete;
  ~ChromeMenu() override = default;

  // The store's entries for the menu (wubble-core tabmenu.rs Entry; `own`: wubble's UI, kFieldCommands only, with
  // their keys), its items kept by number. Chrome hears that the menu shows.
  base::ListValue Entries(bool own) {
    base::ListValue entries;
    Root().MenuWillShow();
    Walk(Root(), std::nullopt, own, entries);
    return entries;
  }

  // Runs item `item` as Chrome's menu runs a pick (none: nothing), then tells Chrome the menu closed.
  void Close(std::optional<size_t> item) {
    ui::MenuModel* model = item && *item < items_.size() ? items_[*item].model.get() : nullptr;
    const size_t index = model ? items_[*item].index : 0;
    // only what Chrome's menu would run: an item still there, shown and enabled; in its page focused again, as under
    // Chrome's menu (TOP took the focus): an edit (Cut, Paste) goes to the field the menu was opened on
    if (model && index < model->GetItemCount() && model->IsVisibleAt(index) && model->IsEnabledAt(index)) {
      web_contents()->Focus();
      model->ActivatedAt(index);
    }
    // directly: the model's own MenuWillClose answers in a task, which this menu going would cancel
    menu_->MenuClosed(&Root());
  }

  // content::WebContentsObserver: the page goes, and its menu with it (unanswered: there is no page to tell).
  void WebContentsDestroyed() override {
    const auto shown = Menus().find(window_);
    if (shown != Menus().end() && shown->second.menu.get() == this) {
      Menus().erase(shown);
    }
  }

  // Each window's Chrome menu, by the store's window id, with its number (the store's Target::Chrome).
  struct Shown {
    int id;
    std::unique_ptr<ChromeMenu> menu;
  };
  static std::map<int, Shown>& Menus() {
    static base::NoDestructor<std::map<int, Shown>> menus;
    return *menus;
  }

 private:
  struct Item {
    base::WeakPtr<ui::MenuModel> model;
    size_t index;
  };

  // The menu's own model: Chrome's delegate calls need it mutable, as Chrome's menu runner has it.
  ui::SimpleMenuModel& Root() { return const_cast<ui::SimpleMenuModel&>(menu_->menu_model()); }

  // Appends `model`'s shown items to `entries` as the store's entries, each submenu's after its row (`parent`: the
  // row's entry). A divider goes only between two shown items: Chrome's model may hide what stood between two.
  void Walk(ui::MenuModel& model, std::optional<size_t> parent, bool own, base::ListValue& entries) {
    const base::Value under = parent ? base::Value(static_cast<int>(*parent)) : base::Value();
    const auto entry = [&under](std::string label, std::string icon, base::Value run) {
      return base::DictValue()
          .Set("label", std::move(label))
          .Set("icon", std::move(icon))
          .Set("danger", false)
          .Set("run", std::move(run))
          .Set("parent", under.Clone());
    };
    bool shown = false, divide = false;
    for (size_t i = 0; i < model.GetItemCount(); ++i) {
      const ui::MenuModel::ItemType type = model.GetTypeAt(i);
      if (!model.IsVisibleAt(i) || type == ui::MenuModel::TYPE_BUTTON_ITEM) {
        continue;
      }
      if (type == ui::MenuModel::TYPE_SEPARATOR) {
        divide = shown;
        continue;
      }
      if (own && !base::Contains(kFieldCommands, model.GetCommandIdAt(i))) {
        continue;
      }
      if (std::exchange(divide, false)) {
        entries.Append(entry(std::string(), std::string(), base::Value("Separator")));
      }
      shown = true;
      const bool sub = type == ui::MenuModel::TYPE_SUBMENU || type == ui::MenuModel::TYPE_ACTIONABLE_SUBMENU;
      base::Value run = sub ? base::Value("Sub")
                            : base::Value(base::DictValue().Set("Chrome", static_cast<int>(items_.size())));
      if (!sub) {
        items_.push_back({model.AsWeakPtr(), i});
      }
      ui::Accelerator accelerator;
      const bool keyed = own && model.GetAcceleratorAt(i, &accelerator);
      const size_t row = entries.size();
      entries.Append(entry(base::UTF16ToUTF8(gfx::RemoveAccelerator(model.GetLabelAt(i))), IconOf(model, i),
                           std::move(run))
                         .Set("disabled", !model.IsEnabledAt(i) || type == ui::MenuModel::TYPE_TITLE)
                         .Set("key", keyed ? base::UTF16ToUTF8(accelerator.GetShortcutText()) : std::string()));
      if (ui::MenuModel* submenu = sub ? model.GetSubmenuModelAt(i) : nullptr) {
        submenu->MenuWillShow();
        Walk(*submenu, row, own, entries);
      }
    }
  }

  std::unique_ptr<RenderViewContextMenuBase> menu_;
  const int window_;
  std::vector<Item> items_;
};

// Shows `menu`, a right-click's in `contents` (`own`: wubble's UI), as `host`'s menu: the store opens it
// (Action::ChromeMenu) at the click, in the window (TOP's page). The window's menu before it is closed unanswered.
void Show(WubbleHostView& host,
          content::WebContents* contents,
          std::unique_ptr<RenderViewContextMenuBase> menu,
          bool own) {
  const content::ContextMenuParams& params = menu->params();
  BrowserWindowInterface* browser = host.browser();
  // wubble's own UI: a field's menu, and nothing elsewhere
  if (!browser || (own && !params.is_editable)) {
    return;
  }
  gfx::Point at = gfx::Point(params.x, params.y) + contents->GetContainerBounds().OffsetFromOrigin();
  views::View::ConvertPointFromScreen(&host, &at);
  auto shown = std::make_unique<ChromeMenu>(contents, std::move(menu), host.window());
  base::ListValue entries = shown->Entries(own);
  auto& menus = ChromeMenu::Menus();
  if (auto before = menus.find(host.window()); before != menus.end()) {
    menus.extract(before).mapped().menu->Close(std::nullopt);
  }
  static int next = 0;
  const int id = ++next;
  menus.insert_or_assign(host.window(), ChromeMenu::Shown{id, std::move(shown)});
  Store::Of(browser->GetProfile())
      .Dispatch(Action("ChromeMenu")
                    .Set("window", host.window())
                    .Set("menu", id)
                    .Set("at", base::DictValue().Set("x", at.x()).Set("y", at.y()))
                    .Set("entries", std::move(entries)));
}

}  // namespace

void StartMenus() {
  // A right-click's menu in BOTTOM or TOP (wubble's UI), or in a tab of a window wubble draws (a page, or one of
  // wubble's pages): wubble shows it. Anywhere else (a window it does not draw, an extension's popup) it is Chrome's.
  g_wubble_context_menu = [](content::WebContents* contents, std::unique_ptr<RenderViewContextMenuBase> menu)
      -> std::unique_ptr<RenderViewContextMenuBase> {
    WubbleHostView* shell = WubbleHostView::ForContents(contents);
    WubbleHostView* host = shell ? shell : HostOf(contents).second;
    if (!host) {
      return menu;
    }
    const bool own = shell || IsWubblePage(contents->GetPrimaryMainFrame()->GetLastCommittedURL());
    Show(*host, contents, std::move(menu), own);
    return nullptr;
  };
}

void ChromeMenuDone(const base::DictValue& effect) {
  auto& menus = ChromeMenu::Menus();
  const std::optional<int> window = effect.FindInt("window");
  const auto shown = window ? menus.find(*window) : menus.end();
  if (shown == menus.end() || effect.FindInt("menu") != shown->second.id) {
    return;
  }
  // out of the table first: a pick may open the window's next menu
  auto done = menus.extract(shown);
  const std::optional<int> item = effect.FindInt("item");
  done.mapped().menu->Close(item && *item >= 0 ? std::optional<size_t>(*item) : std::nullopt);
}

}  // namespace wubble
