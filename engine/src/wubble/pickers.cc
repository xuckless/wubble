// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/pickers.h"

#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "third_party/blink/public/mojom/choosers/popup_menu.mojom.h"
#include "ui/base/models/menu_separator_types.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/view.h"
#include "wubble/host_view.h"
#include "wubble/menus.h"
#include "wubble/notices.h"
#include "wubble/picker_hooks.h"

namespace wubble {

namespace {

using Item = blink::mojom::MenuItem;

// One page's open `<select>` list as a menu model for the store's menu: each of Blink's items a row, in Blink's order
// (an option a check item, checked when the field holds it, its command its place in Blink's list plus one, as Blink
// counts the pick back; a group's label a greyed title; a divider a divider). It answers Blink exactly once: the pick
// (DidAcceptIndices), else a cancel as it goes. A list Blink takes back (the field went, the page navigated, its
// options changed and Blink sent them again) closes the menu.
class SelectList : public ui::SimpleMenuModel::Delegate {
 public:
  SelectList(WubbleHostView& host,
             mojo::PendingRemote<blink::mojom::PopupMenuClient> client,
             std::vector<blink::mojom::MenuItemPtr> items)
      : host_(&host), client_(std::move(client)), items_(std::move(items)) {
    for (int command = 1; const blink::mojom::MenuItemPtr& item : items_) {
      // the menu reads `&` as a mnemonic's mark (menus.cc RemoveAccelerator): an option's own stays text
      std::u16string label;
      base::ReplaceChars(base::UTF8ToUTF16(item->label.value_or(std::string())), u"&", u"&&", &label);
      switch (item->type) {
        case Item::Type::kOption:
        case Item::Type::kCheckableOption:
          model_.AddCheckItem(command, label);
          break;
        case Item::Type::kGroup:
        case Item::Type::kSubMenu:
          model_.AddTitle(label);
          break;
        case Item::Type::kSeparator:
          model_.AddSeparator(ui::NORMAL_SEPARATOR);
          break;
      }
      ++command;
    }
    client_.set_disconnect_handler(
        base::BindOnce([](SelectList* list) { CloseMenu(*list->host_, list->model_); }, base::Unretained(this)));
  }
  SelectList(const SelectList&) = delete;
  SelectList& operator=(const SelectList&) = delete;
  ~SelectList() override {
    if (client_.is_bound()) {
      client_->DidCancel();
    }
  }

  ui::SimpleMenuModel& model() { return model_; }

  // ui::SimpleMenuModel::Delegate:
  bool IsCommandIdChecked(int command_id) const override { return Of(command_id).checked; }
  bool IsCommandIdEnabled(int command_id) const override { return Of(command_id).enabled; }
  void ExecuteCommand(int command_id, int event_flags) override {
    client_->DidAcceptIndices({command_id - 1});
    client_.reset();
  }

 private:
  const Item& Of(int command_id) const { return *items_.at(static_cast<size_t>(command_id - 1)); }

  // The list goes with its menu, which goes with its window (menus.cc ChromeMenu), before the host.
  raw_ptr<WubbleHostView> host_;
  // Bound until the list is answered.
  mojo::Remote<blink::mojom::PopupMenuClient> client_;
  std::vector<blink::mojom::MenuItemPtr> items_;
  ui::SimpleMenuModel model_{this};
};

}  // namespace

void StartPickers() {
  // The pages of a window wubble draws (its tabs) hand their lists to the browser (select-popups.patch).
  g_wubble_select_lists = [](content::WebContents* contents) { return HostOf(contents).second != nullptr; };
  g_wubble_select_list = [](content::RenderFrameHost* frame, mojo::PendingRemote<blink::mojom::PopupMenuClient> client,
                            const gfx::Rect& bounds, std::vector<blink::mojom::MenuItemPtr> items) {
    content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
    WubbleHostView* host = contents ? HostOf(contents).second : nullptr;
    if (!host || !host->browser()) {
      // the tab left wubble's windows since its preferences said otherwise: Blink's own list from the next one
      mojo::Remote<blink::mojom::PopupMenuClient>(std::move(client))->DidCancel();
      if (contents) {
        contents->OnWebPreferencesChanged();
      }
      return;
    }
    // the field's box in the host, as a context menu's point (menus.cc): `bounds` is in the page's view
    gfx::Point origin = bounds.origin() + contents->GetContainerBounds().OffsetFromOrigin();
    views::View::ConvertPointFromScreen(host, &origin);
    const gfx::Rect field(origin, bounds.size());
    auto list = std::make_unique<SelectList>(*host, std::move(client), std::move(items));
    ui::SimpleMenuModel& model = list->model();
    ShowMenu(*host, field.bottom_left(),
             {.model = model.AsWeakPtr(),
              // the pick reaches the field with the page focused again, as under Chrome's own list (TOP took it)
              .focus = base::BindOnce(
                  [](base::WeakPtr<content::WebContents> page) {
                    if (page) {
                      page->Focus();
                    }
                  },
                  contents->GetWeakPtr()),
              .closed = base::BindOnce([](std::unique_ptr<SelectList>) {}, std::move(list)),
              .field = field},
             contents);
  };
}

}  // namespace wubble
