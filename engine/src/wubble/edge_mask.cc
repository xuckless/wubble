// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/edge_mask.h"

#include "third_party/skia/include/core/SkPathBuilder.h"

namespace wubble {

// A page's outline in its own coordinates (`size`): its rounded rect, its left and right edges displaced by their
// tables between the corners (a table's samples are 0 by the corners, bow.ts edgeTable).
SkPath Outline(const gfx::Size& size, const gfx::RoundedCornersF& r, const Edge& left, const Edge& right) {
  const float w = size.width(), h = size.height();
  SkPathBuilder path;
  // `edge`'s samples strictly between the corners at `x`, down or up
  const auto bowed = [&path](const Edge& edge, float x, float top, float bot, bool down) {
    const size_t n = edge.offset.size();
    for (size_t k = 0; k < n; ++k) {
      const size_t i = down ? k : n - 1 - k;
      const float y = static_cast<float>(i) * edge.step;
      if (y > top && y < bot) {
        path.lineTo(x + edge.offset[i], y);
      }
    }
  };
  path.moveTo(r.upper_left(), 0).lineTo(w - r.upper_right(), 0).quadTo(w, 0, w, r.upper_right());
  bowed(right, w, r.upper_right(), h - r.lower_right(), true);
  path.lineTo(w, h - r.lower_right()).quadTo(w, h, w - r.lower_right(), h).lineTo(r.lower_left(), h);
  path.quadTo(0, h, 0, h - r.lower_left());
  bowed(left, 0, r.upper_left(), h - r.lower_left(), false);
  path.lineTo(0, r.upper_left()).quadTo(0, 0, r.upper_left(), 0).close();
  return path.detach();
}

EdgeMask::~EdgeMask() {
  layer_.set_delegate(nullptr);
}

void EdgeMask::OnPaintLayer(const ui::PaintContext& context) {
  cc::PaintFlags flags;
  flags.setAntiAlias(true);
  flags.setStyle(cc::PaintFlags::kFill_Style);
  ui::PaintRecorder recorder(context, layer_.size());
  recorder.canvas()->DrawPath(path_, flags);
}

}  // namespace wubble
