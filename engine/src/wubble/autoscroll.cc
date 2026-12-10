// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/autoscroll.h"

#include <algorithm>
#include <string_view>
#include <utility>

#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "ui/aura/client/cursor_client.h"
#include "ui/aura/window.h"
#include "ui/base/cursor/cursor.h"
#include "ui/base/cursor/mojom/cursor_type.mojom-shared.h"
#include "ui/display/screen.h"
#include "ui/gfx/geometry/point.h"
#include "ui/views/view.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/notices.h"
#include "wubble/store.h"

namespace wubble {

namespace {

using Cursor = ui::mojom::CursorType;

// What a page's cursor says about autoscroll (autoscroll.rs Pan; Chromium's autoscroll_controller.cc
// MiddleClickAutoscrollCursor): the middle panning cursors while the page holds still (`direction` empty), a compass
// one, named for the way the page scrolls, while it moves. Any other cursor is no autoscroll.
struct Pan {
  Cursor cursor;
  std::string_view direction;
};
constexpr Pan kPans[] = {
    {Cursor::kMiddlePanning, ""},          {Cursor::kMiddlePanningVertical, ""},
    {Cursor::kMiddlePanningHorizontal, ""}, {Cursor::kNorthPanning, "N"},
    {Cursor::kNorthEastPanning, "NE"},     {Cursor::kEastPanning, "E"},
    {Cursor::kSouthEastPanning, "SE"},     {Cursor::kSouthPanning, "S"},
    {Cursor::kSouthWestPanning, "SW"},     {Cursor::kWestPanning, "W"},
    {Cursor::kNorthWestPanning, "NW"},
};

// Whether the store has an autoscroll running in `host`'s window (Session::autoscroll).
bool Running(const WubbleHostView& host) {
  const base::Value& state = Store::Of(host.browser()->GetProfile()).state();
  return state.is_dict() && state.GetDict().FindByDottedPath(base::StrCat({"session.autoscroll.",
                                                                           base::NumberToString(host.window())}));
}

// `input` (autoscroll.rs Input, as serde writes it) reached `host`'s window's autoscroll, with the pointer where it is
// now in the window (TOP's page, DIPs) and the page's zoom.
void Send(WubbleHostView& host, content::WebContents* contents, base::Value input) {
  gfx::Point at = display::Screen::Get()->GetCursorScreenPoint();
  views::View::ConvertPointFromScreen(&host, &at);
  const double zoom = blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(contents));
  Store::Of(host.browser()->GetProfile())
      .Dispatch(Action("AutoscrollInput")
                    .Set("window", host.window())
                    .Set("input", std::move(input))
                    .Set("at", base::DictValue().Set("x", at.x()).Set("y", at.y()))
                    .Set("zoom", zoom));
}

// The host drawing `contents`' window for a page whose autoscroll wubble draws (a normal window, never a little one).
WubbleHostView* DrawnHost(content::WebContents* contents) {
  WubbleHostView* host = HostOf(contents).second;
  return host && host->kind() == WubbleHostView::Kind::kWindow ? host : nullptr;
}

}  // namespace

void StartAutoscroll() {
  // true: wubble draws this cursor (a panning one), and the system pointer is hidden.
  g_wubble_cursor = [](content::WebContents* contents, const ui::Cursor& cursor) {
    WubbleHostView* host = DrawnHost(contents);
    const auto* pan = std::ranges::find(kPans, cursor.type(), &Pan::cursor);
    const bool panning = pan != std::end(kPans);
    if (host && (panning || Running(*host))) {
      base::Value says = !panning                  ? base::Value("None")
                         : pan->direction.empty() ? base::Value("Still")
                                                  : base::Value(base::DictValue().Set("Moving", pan->direction));
      Send(*host, contents, base::Value(base::DictValue().Set("Cursor", std::move(says))));
    }
    return host && panning;
  };
}

void AutoscrollMoved(content::WebContents* contents) {
  if (WubbleHostView* host = DrawnHost(contents); host && Running(*host)) {
    Send(*host, contents, base::Value("Moved"));
  }
}

void AutoscrollEnds(content::WebContents* contents) {
  if (WubbleHostView* host = DrawnHost(contents); host && Running(*host)) {
    Send(*host, contents, base::Value("Pressed"));
    // Blink asks for the page's cursor again only as the pointer next moves: show the pointer now (0.6.6 forced its
    // default cursor), and the page's own replaces it with that move.
    if (aura::Window* root = contents->GetNativeView()->GetRootWindow()) {
      if (aura::client::CursorClient* client = aura::client::GetCursorClient(root)) {
        client->SetCursor(ui::Cursor(Cursor::kPointer));
      }
    }
  }
}

}  // namespace wubble
