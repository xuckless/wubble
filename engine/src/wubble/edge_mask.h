// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The mask of a page or pane whose edge a seam's string bends (host_view.cc's pages, extpanel.cc's side panel). Moved
// out of host_view.cc so both draw their edges one way.

#ifndef WUBBLE_EDGE_MASK_H_
#define WUBBLE_EDGE_MASK_H_

#include <memory>
#include <utility>

#include "cc/paint/paint_flags.h"
#include "third_party/skia/include/core/SkPath.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_delegate.h"
#include "ui/compositor/layer_textured.h"
#include "ui/compositor/paint_recorder.h"
#include "ui/gfx/canvas.h"
#include "ui/views/view.h"
#include "wubble/glass.h"

namespace wubble {

// A page's outline in its own coordinates (`size`): its rounded rect, its left and right edges displaced by their
// tables between the corners (a table's samples are 0 by the corners, bow.ts edgeTable).
SkPath Outline(const gfx::Size& size, const gfx::RoundedCornersF& r, const Edge& left, const Edge& right);

// The mask of a page whose edge a seam's string bends: its Outline, repainted as the string moves. As Chromium's
// views::ViewMaskLayer (ui/views/view.cc, BSD-3-Clause), which View::SetClipPath makes; ViewportView owns its own
// because a View's clip path cannot go back to no mask at all.
class EdgeMask : public ui::LayerDelegate {
 public:
  EdgeMask() {
    layer_.set_delegate(this);
    layer_.SetFillsBoundsOpaquely(false);
    layer_.SetName("WubbleEdgeMask");
  }
  ~EdgeMask() override { layer_.set_delegate(nullptr); }

  ui::LayerTextured* layer() { return &layer_; }
  void Set(SkPath path, const gfx::Size& size) {
    path_ = std::move(path);
    layer_.SetBounds(gfx::Rect(size));
    layer_.SchedulePaint(gfx::Rect(size));
  }

 private:
  // ui::LayerDelegate:
  void OnPaintLayer(const ui::PaintContext& context) override {
    cc::PaintFlags flags;
    flags.setAntiAlias(true);
    flags.setStyle(cc::PaintFlags::kFill_Style);
    ui::PaintRecorder recorder(context, layer_.size());
    recorder.canvas()->DrawPath(path_, flags);
  }
  void OnDeviceScaleFactorChanged(float old_device_scale_factor, float new_device_scale_factor) override {}

  SkPath path_;
  ui::LayerTextured layer_;
};

// The page's edges bow along a seam's string while it is held or settles (a mask on `view`'s layer, which holds the
// page's: NativeViewHostAura::AttachNativeView); straight, no mask, so a page at rest costs nothing more. `mask` is
// the view's, made on the first bow.
inline void SetEdges(views::View& view, std::unique_ptr<EdgeMask>& mask, const Pane& pane) {
  if (pane.left.offset.empty() && pane.right.offset.empty()) {
    if (mask) {
      view.layer()->SetMaskLayer(nullptr);
      mask.reset();
    }
    return;
  }
  if (!mask) {
    mask = std::make_unique<EdgeMask>();
    view.layer()->SetMaskLayer(mask->layer());
  }
  mask->Set(Outline(view.size(), pane.radii, pane.left, pane.right), view.size());
}

}  // namespace wubble

#endif  // WUBBLE_EDGE_MASK_H_
