// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// How Chrome's own UI moves in wubble: wubble 0.6.6's motion presets (owner, 2026-12-09), from its generated tokens
// (git show v0.6.6:crates/wubble-ui/ui/kit/gen/tokens.slint Motion, css.slint; crates/wubble-core/src/motion.rs),
// each from the design's core/tokens.ts, core/physics.ts or pages/touch.css. Beziers become gfx::Tween types
// (engine/patches/native-motion.patch), springs sampled linear() curves; every duration goes through Scaled(), the one
// place reduced motion applies. Included from Chromium's files with `// nogncheck`, as hooks.h is.

#ifndef WUBBLE_MOTION_H_
#define WUBBLE_MOTION_H_

#include <atomic>
#include <cmath>
#include <memory>
#include <vector>

#include "base/numerics/safe_conversions.h"
#include "base/time/time.h"
#include "ui/gfx/animation/animation.h"
#include "ui/gfx/animation/keyframe/timing_function.h"
#include "ui/gfx/animation/tween.h"

namespace wubble::motion {

// The easing curves as cubic-bezier control points, in the order of gfx::Tween's WUBBLE_* types (the patch adds them
// after the stock ones, so any Chrome animation can take them). Add a curve as a Tween type and a row here.
struct Bezier {
  double x1, y1, x2, y2;
};
inline constexpr Bezier kCurves[] = {
    {0.22, 1, 0.36, 1},   // WUBBLE_EASE_OUT: Motion.ease-out (core/tokens.ts:73)
    {0.65, 0, 0.35, 1},   // WUBBLE_EASE_IN_OUT: Motion.ease-in-out (core/tokens.ts:73)
    {0.3, 1.55, 0.5, 1},  // WUBBLE_EASE_SPRING: Motion.ease-spring (core/tokens.ts:73)
    {0.55, 0, 1, 0.45},   // WUBBLE_EASE_IN: Motion.ease-in (core/physics.ts:119)
    {0.42, 0, 1, 1},      // WUBBLE_CSS_EASE_IN: CSS `ease-in`, the tooltip's exit (touch.css:105)
};

// How a surface arrives and leaves: durations, curves, and the scale and drop (px) it arrives from and leaves to.
struct Entrance {
  int in_ms;
  int out_ms;
  gfx::Tween::Type in;
  gfx::Tween::Type out;
  float from_scale;
  int from_y;
};
// Menus and popovers (Motion.dropdown, core/tokens.ts:76; ADropTween, a-motion.slint).
inline constexpr Entrance kDropdown{220, 176, gfx::Tween::WUBBLE_EASE_OUT, gfx::Tween::WUBBLE_EASE_IN_OUT, 0.95f, 0};
// Tooltips (tp-tip / tp-tip-show opacity, touch.css:104-106; ATipMotion, a-motion.slint).
inline constexpr Entrance kTip{160, 130, gfx::Tween::WUBBLE_EASE_OUT, gfx::Tween::WUBBLE_CSS_EASE_IN, 0.95f, 4};

// Settings' Calmer motion (appearance.calm), set by the store as the state changes (Store::Run): Chrome's own UI
// settles at once too, as the shell does.
inline std::atomic<bool> g_calm{false};

// A duration in ms as Chrome's UI runs it: nothing while motion is reduced (the OS setting, read by gfx::Animation, or
// Settings' Calmer motion; the design lands every curve at its end), so every native wubble animation reduces in this
// one place.
inline base::TimeDelta Scaled(int ms) {
  return base::Milliseconds(g_calm.load(std::memory_order_relaxed) || gfx::Animation::PrefersReducedMotion() ? 0 : ms);
}

// Spring presets [k, c] (motion.rs K, core/physics.ts:40-47).
struct Spring {
  double k, c;
};
inline constexpr Spring kFollow{300, 15};
inline constexpr Spring kStretch{700, 24};
inline constexpr Spring kWindow{380, 30};
inline constexpr Spring kSeamHeld{150, 20};
inline constexpr Spring kSeamRelease{260, 24};
inline constexpr Spring kSeamBend{520, 9};
inline constexpr Spring kContents{210, 21};
inline constexpr Spring kPop{520, 16};

// A spring's move from 0 to 1 on a fixed timeline: 0.6.6's integrator (motion.rs step: semi-implicit Euler, here at
// 60 Hz frames) run until it rests (REST 0.02 px, for a 100 px move), sampled once a frame into a linear() curve.
struct SpringCurve {
  std::unique_ptr<gfx::LinearTimingFunction> curve;
  base::TimeDelta duration;
};
inline SpringCurve Sample(Spring spring) {
  constexpr double kFrame = 1.0 / 60;
  constexpr double kRest = 0.02 / 100;
  constexpr int kMaxFrames = 600;  // a spring that never rests stops after 10 s
  double x = 0;
  double v = 0;
  std::vector<double> xs = {0};
  while (static_cast<int>(xs.size()) <= kMaxFrames) {
    v += (-spring.k * (x - 1) - spring.c * v) * kFrame;
    x += v * kFrame;
    const bool rest = std::abs(v) < kRest && std::abs(x - 1) < kRest;
    xs.push_back(rest ? 1 : x);
    if (rest) {
      break;
    }
  }
  const double frames = static_cast<double>(xs.size() - 1);
  std::vector<gfx::LinearEasingPoint> points;
  for (size_t i = 0; i < xs.size(); ++i) {
    points.emplace_back(i / frames, xs[i]);
  }
  return {gfx::LinearTimingFunction::Create(std::move(points)), Scaled(base::ClampRound(frames * kFrame * 1000))};
}

}  // namespace wubble::motion

#endif  // WUBBLE_MOTION_H_
