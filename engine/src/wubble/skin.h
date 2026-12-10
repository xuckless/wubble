// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The look of Chrome's own UI in wubble (its Views menus, bubbles and dialogs, and its chrome:// pages): wubble 0.6.6's
// numbers (owner, 2026-12-09), from its last native renderer's generated tokens (git show
// v0.6.6:crates/wubble-ui/ui/kit/gen/tokens.slint and css.slint, each value from the design's core/tokens.ts and
// pages/touch.css; the line is cited per value). Data only: the reskin patches (engine/patches/native-*.patch) read it
// from Chromium's files, included with `// nogncheck` as hooks.h is. The shell has the same tokens in its own CSS.

#ifndef WUBBLE_SKIN_H_
#define WUBBLE_SKIN_H_

#include "third_party/skia/include/core/SkColor.h"
#include "ui/gfx/font.h"
#include "ui/gfx/geometry/vector2d.h"

namespace wubble::skin {

// An alpha in 0..1 as a byte, as CSS rounds it.
constexpr U8CPU Alpha(float a) {
  return static_cast<U8CPU>(a * 255 + 0.5f);
}

// Palette (tokens.slint Palette, core/tokens.ts:8-13).
inline constexpr SkColor kAbyss = SkColorSetRGB(0x08, 0x09, 0x0D);
inline constexpr SkColor kDeep = SkColorSetRGB(0x11, 0x13, 0x1A);
inline constexpr SkColor kShell = SkColorSetRGB(0x1A, 0x1D, 0x26);
inline constexpr SkColor kRim = SkColorSetRGB(0x2A, 0x2F, 0x3B);
inline constexpr SkColor kInk = SkColorSetRGB(0xF2, 0xF4, 0xFA);
inline constexpr SkColor kMist = SkColorSetRGB(0xA3, 0xA9, 0xB8);
inline constexpr SkColor kHaze = SkColorSetRGB(0x7E, 0x84, 0x96);
inline constexpr SkColor kSky = SkColorSetRGB(0x7C, 0xC8, 0xFF);
inline constexpr SkColor kCoral = SkColorSetRGB(0xFF, 0x8F, 0x7F);

// The one accent of Chrome's native UI (owner, 2026-12-09: not per Space): the first Space's, sky.
inline constexpr SkColor kAccent = kSky;

// White washes over the panel (css.slint): the menu's highlight (tp-menu-hl, touch.css:154), a ghost button's hover
// (touch.css:126), the icon lead well (st-lead, settings.css:93) and the glass rim light (wubble.css:27-31).
inline constexpr SkColor kHighlight = SkColorSetA(SK_ColorWHITE, Alpha(0.09f));
inline constexpr SkColor kHover = SkColorSetA(SK_ColorWHITE, Alpha(0.07f));
inline constexpr SkColor kWell = SkColorSetA(SK_ColorWHITE, Alpha(0.06f));
inline constexpr SkColor kRimLight = SkColorSetA(SK_ColorWHITE, Alpha(0.06f));

// Radii (tokens.slint Radius, core/tokens.ts:26), the menu panel's (tp-menu, touch.css:141), a menu row's (wb-tp-mrow,
// touch.css:146) and a button's (wb-tp-btn, touch.css:122).
inline constexpr int kRadiusXs = 6;
inline constexpr int kRadiusSm = 10;
inline constexpr int kRadiusMd = 14;
inline constexpr int kRadiusLg = 20;
inline constexpr int kRadiusXl = 28;
inline constexpr int kRadiusPanel = 16;
inline constexpr int kRadiusRow = 10;
inline constexpr int kRadiusButton = 12;

// Spacing: a prompt's body padding (Space.s4, a-prompt.slint), a button's side padding (wb-tp-btn-body, touch.css:123),
// the gap between buttons (tp-btns, touch.css:121) and between stacked lines (Space.s2).
inline constexpr int kPadPanel = 16;
inline constexpr int kPadButton = 16;
inline constexpr int kGap = 8;

// The menu (touch.css:141-154): the panel's padding, a row's height, its side padding and its icon-to-text gap.
inline constexpr int kMenuPad = 6;
inline constexpr int kMenuRow = 36;
inline constexpr int kMenuRowPad = 10;
inline constexpr int kMenuRowGap = 10;

// Shadow: native panels stand in for the thick glass tier (menus and popovers are thick glass in 0.6.6, a-popover.slint)
// opaque in kShell, as they are separate windows that cannot blur what is behind them; its drop shadow
// `0 20px 50px rgba(0,0,0,.35)` (tokens.slint Glass.thick, core/tokens.ts:53).
inline constexpr gfx::Vector2d kShadowOffset(0, 20);
inline constexpr int kShadowBlur = 50;
inline constexpr SkColor kShadow = SkColorSetA(SK_ColorBLACK, Alpha(0.35f));

// Families (decisions "Fonts", 2026-12-09): the rounded voice for what you press, the neutral one for what you read.
// Their names inside the shell's font files (shell/src/fonts), which the build installs for fontconfig.
inline constexpr char kFontUi[] = "Geist Plus";
inline constexpr char kFontRounded[] = "Geist Plus Rounded";

// Type roles (tokens.slint Type, core/tokens.ts:68; buttons wb-tp-btn-body, touch.css:123; menu rows wb-tp-mrow,
// touch.css:146, 13.5 px rounded down to Chrome's whole pixels).
struct TypeRole {
  const char* family;
  int size;
  gfx::Font::Weight weight;
};
inline constexpr TypeRole kHeading{kFontUi, 15, gfx::Font::Weight::SEMIBOLD};
inline constexpr TypeRole kBody{kFontUi, 14, gfx::Font::Weight::NORMAL};
inline constexpr TypeRole kButton{kFontRounded, 14, gfx::Font::Weight::SEMIBOLD};
inline constexpr TypeRole kMenu{kFontRounded, 13, gfx::Font::Weight::NORMAL};

}  // namespace wubble::skin

#endif  // WUBBLE_SKIN_H_
