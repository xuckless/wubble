// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_glass.cc (ShellGlassView::Supported,
// ShellGlassView::Apply), Copyright 2026 Mantra Patel, Apache-2.0.

#include "wubble/glass.h"

#include <algorithm>
#include <string>

#include "content/public/browser/gpu_data_manager.h"
#include "gpu/config/gpu_info.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_solid_color.h"

namespace wubble {

namespace {

constexpr size_t kMaxPanes = 8;

}  // namespace

GlassView::GlassView() {
  SetPaintToLayer(ui::LAYER_NOT_DRAWN);
  layer()->SetFillsBoundsOpaquely(false);
  layer()->SetName("WubbleGlass");
  SetCanProcessEventsWithinSubtree(false);
}

GlassView::~GlassView() = default;

// static
bool GlassView::Supported() {
  if (!content::GpuDataManager::Initialized()) {
    return false;
  }
  content::GpuDataManager* gpu = content::GpuDataManager::GetInstance();
  if (!gpu->HardwareAccelerationEnabled()) {
    return false;
  }
  const std::string renderer = gpu->GetGPUInfo().gl_renderer;
  return renderer.find("SwiftShader") == std::string::npos && renderer.find("llvmpipe") == std::string::npos;
}

void GlassView::Set(base::span<const Pane> panes) {
  const size_t count = Supported() ? std::min(panes.size(), kMaxPanes) : 0;
  layers_.resize(count);
  for (size_t i = 0; i < count; ++i) {
    std::unique_ptr<ui::Layer>& slot = layers_[i];
    if (!slot) {
      slot = ui::Layer::Create(ui::LAYER_SOLID_COLOR);
      slot->SetName("WubbleGlassPane");
      slot->AsSolidColor()->SetColor(SkColors::kTransparent);
      slot->SetIsFastRoundedCorner(true);
      layer()->Add(slot.get());
    }
    slot->SetBounds(panes[i].rect);
    slot->SetRoundedCornerRadius(panes[i].radii);
    slot->SetBackgroundBlur(panes[i].blur);
  }
}

BEGIN_METADATA(GlassView)
END_METADATA

}  // namespace wubble
