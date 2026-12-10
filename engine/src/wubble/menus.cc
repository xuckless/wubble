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

#include "base/containers/flat_set.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "components/renderer_context_menu/render_view_context_menu_base.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/base/clipboard/clipboard_format_type.h"
#include "ui/base/data_transfer_policy/data_transfer_endpoint.h"
#include "ui/base/models/image_model.h"
#include "ui/base/models/menu_model.h"
#include "ui/base/mojom/menu_source_type.mojom.h"
#include "ui/base/webui/web_ui_util.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/text_utils.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/strings/grit/ui_strings.h"
#include "ui/touch_selection/touch_editing_controller.h"
#include "ui/views/context_menu_controller.h"
#include "ui/views/controls/textfield/textfield.h"
#include "ui/views/view.h"
#include "ui/views/view_observer.h"
#include "ui/views/view_tracker.h"
#include "ui/views/widget/widget.h"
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

// wubble's own menus of its UI, as 0.6.6 had them (crates/wubble/src/menu.rs sidebar_entries and reload_entries; no
// icons): each row a command of Chrome's, run as its key runs it (Chrome's hook hands New Tab to the command bar,
// WubbleHostView::Command), or one of the store's shortcuts (wubble-core action.rs Shortcut, as serde writes it); the
// key shown is Chrome's for the command. A menu is its rows here, in order.
struct OwnRow {
  std::string_view menu;
  std::string_view label;
  int command = 0;
  std::string_view shortcut = {};
  // Only while DevTools inspects the window's page (Chrome's own reload menu shows only then; 0.6.6 always, this row
  // only then).
  bool devtools = false;
};
constexpr OwnRow kOwnRows[] = {
    // a right-click on the sidebar's empty glass: what the sidebar offers, in the window's Space
    {"sidebar", "New Tab", IDC_NEW_TAB},
    {"sidebar", "New Space", 0, "NewSpace"},
    {"sidebar", "New Folder", 0, "NewFolder"},
    // a right-click on the reload button
    {"reload", "Normal Reload", IDC_RELOAD},
    {"reload", "Hard Reload", IDC_RELOAD_BYPASSING_CACHE},
    {"reload", "Empty Cache and Hard Reload", IDC_RELOAD_CLEARING_CACHE, {}, true},
};

// One of wubble's own menus while it shows: its rows of kOwnRows, by their place there plus one (a menu's command 0 is
// "none"), run in its window.
class OwnMenu : public ui::SimpleMenuModel::Delegate {
 public:
  OwnMenu(WubbleHostView& host, std::string_view name) : host_(&host) {
    content::WebContents* page = host.browser()->GetTabStripModel()->GetActiveWebContents();
    const bool devtools = page && DevToolsWindow::GetInstanceForInspectedWebContents(page);
    for (size_t i = 0; i < std::size(kOwnRows); ++i) {
      if (kOwnRows[i].menu == name && (!kOwnRows[i].devtools || devtools)) {
        model_.AddItem(static_cast<int>(i) + 1, base::UTF8ToUTF16(kOwnRows[i].label));
      }
    }
  }
  OwnMenu(const OwnMenu&) = delete;
  OwnMenu& operator=(const OwnMenu&) = delete;
  ~OwnMenu() override = default;

  ui::SimpleMenuModel& model() { return model_; }

  // ui::SimpleMenuModel::Delegate:
  bool GetAcceleratorForCommandId(int command_id, ui::Accelerator* accelerator) const override {
    const BrowserView* view = BrowserView::GetBrowserViewForBrowser(host_->browser());
    const int command = Row(command_id).command;
    return view && command && view->GetAccelerator(command, accelerator);
  }
  void ExecuteCommand(int command_id, int event_flags) override {
    const OwnRow& row = Row(command_id);
    if (row.command) {
      chrome::ExecuteCommand(host_->browser(), row.command);
    } else {
      Store::Of(host_->browser()->GetProfile())
          .Dispatch(Action("Shortcut").Set("window", host_->window()).Set("shortcut", row.shortcut).Set("now", NowMs()));
    }
  }

 private:
  static const OwnRow& Row(int command_id) { return kOwnRows[command_id - 1]; }

  // The menu goes with its window (ShowMenu), before the host.
  raw_ptr<WubbleHostView> host_;
  ui::SimpleMenuModel model_{this};
};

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

// The host of the window `view` is in (a find bar's own widget is a child of its window's), or null: a window wubble
// does not draw.
WubbleHostView* HostOfView(const views::View& view) {
  const views::Widget* widget = view.GetWidget() ? view.GetWidget()->GetTopLevelWidget() : nullptr;
  BrowserView* browser = widget ? BrowserView::GetBrowserViewForNativeWindow(widget->GetNativeWindow()) : nullptr;
  return browser ? WubbleHostView::ForBrowser(browser->browser()) : nullptr;
}

// The find bar field's menu in a window wubble draws: 0.6.6's field menu, the field's own commands with the labels
// Chrome's field menu gives them (Textfield::UpdateContextMenuContents), each run by the field as its own menu runs
// it, the field focused again first. Paste is offered while the clipboard holds text, as the field's own menu reads it
// before it shows.
class FieldMenu : public ui::SimpleMenuModel::Delegate {
 public:
  FieldMenu(views::Textfield* field, bool paste) : field_(field), paste_(paste) {
    using Command = ui::TouchEditable::MenuCommands;
    for (const auto [command, label] : {std::pair(Command::kCut, IDS_APP_CUT), std::pair(Command::kCopy, IDS_APP_COPY),
                                        std::pair(Command::kPaste, IDS_APP_PASTE),
                                        std::pair(Command::kSelectAll, IDS_APP_SELECT_ALL)}) {
      model_.AddItemWithStringId(std::to_underlying(command), label);
    }
  }
  FieldMenu(const FieldMenu&) = delete;
  FieldMenu& operator=(const FieldMenu&) = delete;
  ~FieldMenu() override = default;

  ui::SimpleMenuModel& model() { return model_; }

  // ui::SimpleMenuModel::Delegate:
  bool IsCommandIdEnabled(int command_id) const override {
    const views::Textfield* field = views::AsViewClass<views::Textfield>(field_.view());
    return field && field->IsCommandIdEnabled(command_id, paste_);
  }
  bool GetAcceleratorForCommandId(int command_id, ui::Accelerator* accelerator) const override {
    return views::Textfield::GetStandardAcceleratorForCommandId(command_id, accelerator);
  }
  void ExecuteCommand(int command_id, int event_flags) override {
    if (views::Textfield* field = views::AsViewClass<views::Textfield>(field_.view())) {
      field->RequestFocus();
      field->ExecuteCommand(command_id, event_flags);
    }
  }

 private:
  views::ViewTracker field_;
  const bool paste_;
  ui::SimpleMenuModel model_{this};
};

// One window's menu while the store shows it (Target::Chrome): its source, and each item the store has as
// Run::Chrome(n), by n: its model (the menu's or a submenu's) and its index there. It goes with its page, if it is a
// page's, and with its window.
class ChromeMenu : public content::WebContentsObserver, public views::ViewObserver {
 public:
  ChromeMenu(WubbleHostView& host, content::WebContents* page, MenuSource source)
      : content::WebContentsObserver(page), source_(std::move(source)), window_(host.window()) {
    host_.Observe(&host);
  }
  ChromeMenu(const ChromeMenu&) = delete;
  ChromeMenu& operator=(const ChromeMenu&) = delete;
  ~ChromeMenu() override = default;

  // The store's entries for the menu (wubble-core tabmenu.rs Entry), its items kept by number. Chrome hears that the
  // menu shows.
  base::ListValue Entries() {
    base::ListValue entries;
    if (ui::MenuModel* root = source_.model.get()) {
      root->MenuWillShow();
      Walk(*root, std::nullopt, entries);
    }
    return entries;
  }

  // Runs item `item` as Chrome's menu runs a pick (none: nothing), then tells the owner the menu closed.
  void Close(std::optional<size_t> item) {
    ui::MenuModel* model = item && *item < items_.size() ? items_[*item].model.get() : nullptr;
    const size_t index = model ? items_[*item].index : 0;
    // only what Chrome's menu would run: an item still there, shown and enabled; with the focus back where the menu
    // was opened, as under Chrome's menu (TOP took it): an edit (Cut, Paste) goes to the field the menu was opened on
    if (model && index < model->GetItemCount() && model->IsVisibleAt(index) && model->IsEnabledAt(index)) {
      if (source_.focus) {
        std::move(source_.focus).Run();
      }
      model->ActivatedAt(index);
    }
    if (source_.closed) {
      std::move(source_.closed).Run();
    }
  }

  // content::WebContentsObserver, views::ViewObserver (the host): the page or the window goes, and the menu with it
  // (unanswered: there is nothing to tell).
  void WebContentsDestroyed() override { Forget(); }
  void OnViewIsDeleting(views::View* observed_view) override { Forget(); }

  // Each window's menu, by the store's window id, with its number (the store's Target::Chrome).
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

  void Forget() {
    const auto shown = Menus().find(window_);
    if (shown != Menus().end() && shown->second.menu.get() == this) {
      Menus().erase(shown);
    }
  }

  // Appends `model`'s shown items to `entries` as the store's entries, each submenu's after its row (`parent`: the
  // row's entry). A divider goes only between two shown items: Chrome's model may hide what stood between two.
  void Walk(ui::MenuModel& model, std::optional<size_t> parent, base::ListValue& entries) {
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
      if (!source_.only.empty() && !std::ranges::contains(source_.only, model.GetCommandIdAt(i))) {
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
      const bool keyed = source_.keys && model.GetAcceleratorAt(i, &accelerator);
      const size_t row = entries.size();
      entries.Append(entry(base::UTF16ToUTF8(gfx::RemoveAccelerator(model.GetLabelAt(i))), IconOf(model, i),
                           std::move(run))
                         .Set("disabled", !model.IsEnabledAt(i) || type == ui::MenuModel::TYPE_TITLE)
                         .Set("key", keyed ? base::UTF16ToUTF8(accelerator.GetShortcutText()) : std::string()));
      if (ui::MenuModel* submenu = sub ? model.GetSubmenuModelAt(i) : nullptr) {
        submenu->MenuWillShow();
        Walk(*submenu, row, entries);
      }
    }
  }

  MenuSource source_;
  const int window_;
  std::vector<Item> items_;
  base::ScopedObservation<views::View, views::ViewObserver> host_{this};
};

// The find bar field's right-click (its context-menu controller, g_wubble_find_field): in a window wubble draws, the
// field menu once the clipboard has been read, as the field's own menu waits for it; elsewhere the field's own menu.
class FieldMenus : public views::ContextMenuController {
 private:
  void ShowContextMenuForViewImpl(views::View* source,
                                  const gfx::Point& point,
                                  ui::mojom::MenuSourceType source_type) override {
    views::Textfield* field = views::AsViewClass<views::Textfield>(source);
    if (!field) {
      return;
    }
    if (!HostOfView(*field)) {
      field->ShowContextMenuForViewImpl(source, point, source_type);
      return;
    }
    ui::Clipboard::GetForCurrentThread()->GetAllAvailableFormats(
        ui::ClipboardBuffer::kCopyPaste, ui::DataTransferEndpoint(ui::EndpointType::kDefault),
        base::BindOnce(&FieldMenus::Show, std::make_unique<views::ViewTracker>(field), point));
  }

  // Shows the field menu of the field `tracked` out of `at` (on the screen), if the field and its window are still
  // there.
  static void Show(std::unique_ptr<views::ViewTracker> tracked,
                   gfx::Point at,
                   base::flat_set<ui::ClipboardFormatType> formats) {
    views::Textfield* field = views::AsViewClass<views::Textfield>(tracked->view());
    WubbleHostView* host = field ? HostOfView(*field) : nullptr;
    if (!host) {
      return;
    }
    auto menu = std::make_unique<FieldMenu>(field, formats.contains(ui::ClipboardFormatType::PlainTextType()));
    ui::SimpleMenuModel& model = menu->model();
    views::View::ConvertPointFromScreen(host, &at);
    ShowMenu(*host, at,
             {.model = model.AsWeakPtr(),
              .keys = true,
              .closed = base::BindOnce([](std::unique_ptr<FieldMenu>) {}, std::move(menu))});
  }
};

}  // namespace

void ShowMenu(WubbleHostView& host, gfx::Point at, MenuSource source, content::WebContents* page) {
  BrowserWindowInterface* browser = host.browser();
  if (!browser || !source.model) {
    return;
  }
  auto shown = std::make_unique<ChromeMenu>(host, page, std::move(source));
  base::ListValue entries = shown->Entries();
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

void StartMenus() {
  // A right-click's menu in BOTTOM or TOP (wubble's UI), or in a tab of a window wubble draws (a page, or one of
  // wubble's pages): wubble shows it, at the click. Anywhere else (a window it does not draw, an extension's popup) it
  // is Chrome's.
  g_wubble_context_menu = [](content::WebContents* contents, std::unique_ptr<RenderViewContextMenuBase> menu)
      -> std::unique_ptr<RenderViewContextMenuBase> {
    WubbleHostView* shell = WubbleHostView::ForContents(contents);
    WubbleHostView* host = shell ? shell : HostOf(contents).second;
    if (!host) {
      return menu;
    }
    const bool own = shell || IsWubblePage(contents->GetPrimaryMainFrame()->GetLastCommittedURL());
    const content::ContextMenuParams& params = menu->params();
    // wubble's own UI: a field's menu, and nothing elsewhere
    if (own && !params.is_editable) {
      return nullptr;
    }
    gfx::Point at = gfx::Point(params.x, params.y) + contents->GetContainerBounds().OffsetFromOrigin();
    views::View::ConvertPointFromScreen(host, &at);
    // the menu's own model: Chrome's delegate calls need it mutable, as Chrome's menu runner has it
    ui::SimpleMenuModel& root = const_cast<ui::SimpleMenuModel&>(menu->menu_model());
    ShowMenu(*host, at,
             {.model = root.AsWeakPtr(),
              .only = own ? base::span<const int>(kFieldCommands) : base::span<const int>(),
              .keys = own,
              .focus = base::BindOnce(
                  [](base::WeakPtr<content::WebContents> page) {
                    if (page) {
                      page->Focus();
                    }
                  },
                  contents->GetWeakPtr()),
              // directly: the model's own MenuWillClose answers in a task, which the menu going would cancel
              .closed = base::BindOnce(
                  [](std::unique_ptr<RenderViewContextMenuBase> menu, ui::SimpleMenuModel* root) {
                    menu->MenuClosed(root);
                  },
                  std::move(menu), &root)},
             contents);
    return nullptr;
  };
  g_wubble_find_field = [](views::Textfield* field) {
    static base::NoDestructor<FieldMenus> menus;
    field->set_context_menu_controller(menus.get());
  };
}

bool ShowOwnMenu(WubbleHostView& host, std::string_view name, gfx::Point at) {
  if (!host.browser() || !std::ranges::contains(kOwnRows, name, &OwnRow::menu)) {
    return false;
  }
  auto menu = std::make_unique<OwnMenu>(host, name);
  ui::SimpleMenuModel& model = menu->model();
  ShowMenu(host, at,
           {.model = model.AsWeakPtr(), .keys = true, .closed = base::BindOnce([](std::unique_ptr<OwnMenu>) {}, std::move(menu))});
  return true;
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
