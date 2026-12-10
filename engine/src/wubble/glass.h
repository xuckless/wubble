// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Native background blur under the TOP layer's panels: one ui::Layer per panel. The overlay WebView is a separate
// surface, so its CSS backdrop-filter cannot see the page under it; these layers can.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_glass.{h,cc} (ShellGlassView),
// Copyright 2026 Mantra Patel, Apache-2.0. Changed: no generations, presentation events or region ids; the GPU check
// is read on each call instead of observed.

#ifndef WUBBLE_GLASS_H_
#define WUBBLE_GLASS_H_

#include <memory>
#include <vector>

#include "base/containers/span.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rounded_corners_f.h"
#include "ui/views/view.h"

namespace ui {
class Layer;
}

namespace wubble {

// A rect in host coordinates with its corner radii: the page's content rect, or an overlay panel.
struct Pane {
  gfx::Rect rect;
  gfx::RoundedCornersF radii;
  float blur = 0;
};

class GlassView : public views::View {
  METADATA_HEADER(GlassView, views::View)

 public:
  GlassView();
  GlassView(const GlassView&) = delete;
  GlassView& operator=(const GlassView&) = delete;
  ~GlassView() override;

  // GPU compositing on real hardware: software GL (SwiftShader, llvmpipe) is too slow to blur every frame.
  static bool Supported();

  // Blurs under each pane (at most kMaxPanes); no panes clears. Without Supported() it draws nothing.
  void Set(base::span<const Pane> panes);

 private:
  std::vector<std::unique_ptr<ui::Layer>> layers_;
};

}  // namespace wubble

#endif  // WUBBLE_GLASS_H_
