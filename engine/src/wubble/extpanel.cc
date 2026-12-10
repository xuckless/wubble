// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/extpanel.h"

#include <utility>

#include "base/functional/bind.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/side_panel/side_panel_enums.h"
#include "chrome/browser/ui/side_panel/side_panel_ui.h"
#include "extensions/common/extension.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_type.h"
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
  // As a page of the MIDDLE layer (host_view.cc ViewportView): a layer of its own, rounded to the pane's corners.
  view->SetPaintToLayer(ui::LAYER_NOT_DRAWN);
  view->layer()->SetFillsBoundsOpaquely(false);
  view->SetVisible(false);
  views::View* kept = parent_->AddChildViewAt(std::move(view), *parent_->GetIndexOf(before_));
  const int serial = ++serial_;
  kept_[id] = {.view = kept, .serial = serial};
  return std::make_unique<StandIn>(base::BindOnce(&ExtPanes::Drop, weak_factory_.GetWeakPtr(), id, serial));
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
    const bool shown = kept_id == id && !pane.rect.IsEmpty();
    kept.view->SetVisible(shown);
    if (shown) {
      kept.view->SetBoundsRect(pane.rect);
      kept.view->layer()->SetMasksToBounds(true);
      kept.view->layer()->SetRoundedCornerRadius(pane.radii);
      kept.view->layer()->SetIsFastRoundedCorner(true);
      SetEdges(*kept.view, kept.mask, pane);
    }
  }
}

// static
void ExtPanes::Close(BrowserWindowInterface* browser) {
  if (SidePanelUI* ui = browser ? SidePanelUI::From(browser) : nullptr) {
    ui->Close(SidePanelEntryHideReason::kSidePanelClosed, /*suppress_animations=*/true);
  }
}

}  // namespace wubble
