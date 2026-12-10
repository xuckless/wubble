// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/extpanel.h"

#include <algorithm>
#include <utility>

#include "base/functional/bind.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/devtools/devtools_ui_bindings.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/side_panel/side_panel_enums.h"
#include "chrome/browser/ui/side_panel/side_panel_ui.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/web_contents.h"
#include "extensions/common/extension.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_type.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/view.h"
#include "wubble/store.h"

namespace wubble {

namespace {

// What Chrome's hidden side panel shows for a panel the host keeps: nothing. Its going (Chrome dropped its cached
// view) lets the host drop the real one; after the stack that destroys it, as the coordinator's own view would be.
class StandIn : public views::View {
  METADATA_HEADER(StandIn, views::View)

 public:
  explicit StandIn(base::OnceClosure gone) : gone_(std::move(gone)) {}
  ~StandIn() override {
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(gone_));
  }

 private:
  base::OnceClosure gone_;
};

BEGIN_METADATA(StandIn)
END_METADATA

// {Shown: {id, name}} or {Hidden: {id}}: extpanel.rs `Event`, as serde writes it.
base::DictValue Event(std::string_view kind, base::DictValue fields) {
  return base::DictValue().Set(kind, std::move(fields));
}

}  // namespace

ExtPanes::ExtPanes(views::View* parent, views::View* before, Profile* profile, int window)
    : parent_(parent), before_(before), profile_(profile), window_(window) {}

ExtPanes::~ExtPanes() = default;

std::unique_ptr<views::View> ExtPanes::Take(const extensions::Extension& extension,
                                            std::unique_ptr<views::View> view) {
  const std::string& id = extension.id();
  if (const auto old = kept_.find(id); old != kept_.end()) {
    parent_->RemoveChildViewT(old->second.view.get());
    kept_.erase(old);
  }
  views::View* kept = Keep(std::move(view));
  const int serial = ++serial_;
  kept_[id] = {.view = kept, .serial = serial};
  return std::make_unique<StandIn>(base::BindOnce(&ExtPanes::Drop, weak_factory_.GetWeakPtr(), id, serial));
}

views::View* ExtPanes::Keep(std::unique_ptr<views::View> view) {
  // As a page of the MIDDLE layer (host_view.cc ViewportView): a layer of its own, rounded to the pane's corners.
  view->SetPaintToLayer(ui::LAYER_NOT_DRAWN);
  view->layer()->SetFillsBoundsOpaquely(false);
  view->SetVisible(false);
  return parent_->AddChildViewAt(std::move(view), *parent_->GetIndexOf(before_));
}

void ExtPanes::Drop(const std::string& id, int serial) {
  const auto found = kept_.find(id);
  if (found == kept_.end() || found->second.serial != serial) {
    return;
  }
  parent_->RemoveChildViewT(found->second.view.get());
  kept_.erase(found);
}

void ExtPanes::Shown(const extensions::Extension& extension, bool shown) {
  base::DictValue fields = base::DictValue().Set("id", extension.id());
  if (shown) {
    fields.Set("name", extension.name());
  }
  Store::Of(profile_).Dispatch(
      Action("ExtPanel").Set("window", window_).Set("event", Event(shown ? "Shown" : "Hidden", std::move(fields))));
}

void ExtPanes::Place(const std::string& id, const Pane& pane) {
  for (auto& [kept_id, kept] : kept_) {
    Show(kept, kept_id == id ? pane : Pane());
  }
}

// static
void ExtPanes::Show(Kept& kept, const Pane& pane) {
  const bool shown = !pane.rect.IsEmpty();
  kept.view->SetVisible(shown);
  if (shown) {
    kept.view->SetBoundsRect(pane.rect);
    kept.view->layer()->SetMasksToBounds(true);
    kept.view->layer()->SetRoundedCornerRadius(pane.radii);
    kept.view->layer()->SetIsFastRoundedCorner(true);
    SetEdges(*kept.view, kept.mask, pane);
  }
}

bool ExtPanes::HasFocus() const {
  const views::FocusManager* focus = parent_->GetFocusManager();
  const views::View* focused = focus ? focus->GetFocusedView() : nullptr;
  if (!focused) {
    return false;
  }
  return (devtools_.view && devtools_.view->Contains(focused)) ||
         std::ranges::any_of(kept_, [focused](const auto& kept) { return kept.second.view->Contains(focused); });
}

void ExtPanes::Docked(content::WebContents* inspected) {
  const tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(inspected);
  if (!tab) {
    return;
  }
  Store::Of(profile_).Dispatch(Action("DevTools")
                                   .Set("tab", tab->GetHandle().raw_value())
                                   .Set("docked", DevToolsWindow::GetInTabWebContents(inspected, nullptr) != nullptr));
}

bool ExtPanes::Dock(content::WebContents* devtools, const Pane& pane) {
  if (!devtools_.view) {
    if (!devtools) {
      return false;
    }
    devtools_.view = Keep(std::make_unique<views::WebView>());
  }
  const bool went = !devtools && devtools_.view->GetVisible();
  // A WebContents is in one view at a time: Chrome's own DevTools window takes it once undocked.
  auto* web = static_cast<views::WebView*>(devtools_.view.get());
  if (web->web_contents() != devtools) {
    web->SetWebContents(devtools);
  }
  Show(devtools_, devtools ? pane : Pane());
  return went;
}

// static
void ExtPanes::Leave(content::WebContents* inspected, bool undock) {
  // Through the frontend's own calls (DevToolsUIBindings::Delegate): its close button's, and the dock side's.
  DevToolsUIBindings::Delegate* window = DevToolsWindow::GetInstanceForInspectedWebContents(inspected);
  if (!window) {
    return;
  }
  if (undock) {
    window->SetIsDocked(false);
  } else {
    window->CloseWindow();
  }
}

// static
void ExtPanes::Close(BrowserWindowInterface* browser) {
  if (SidePanelUI* ui = browser ? SidePanelUI::From(browser) : nullptr) {
    ui->Close(SidePanelEntryHideReason::kSidePanelClosed, /*suppress_animations=*/true);
  }
}

}  // namespace wubble
