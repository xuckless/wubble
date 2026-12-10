// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/video.h"

#include <algorithm>
#include <string>
#include <string_view>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/web_contents.h"
#include "services/media_session/public/mojom/media_session.mojom.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/common/input/web_mouse_event.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "third_party/blink/public/mojom/frame/media_player_action.mojom.h"
#include "ui/gfx/geometry/point.h"
#include "url/origin.h"
#include "wubble/page_script.h"
#include "wubble/store.h"

namespace wubble {

namespace {

// How often the time and progress follow the video while the controls show.
constexpr base::TimeDelta kPoll = base::Milliseconds(250);

// The page kit of 0.6.6 (kit.js), its video part: kept on the isolated world's window, so a document builds it once.
// `snapshot()` is the main video (video.rs VideoState::from_json reads it) or null; `cmd(name, arg)` runs a control
// on it.
constexpr char kKit[] = R"JS(
globalThis.__wubbleVideo ??= (() => {
  function visible(v) {
    const r = v.getBoundingClientRect();
    return r.width > 1 && r.height > 1 && r.bottom > 0 && r.right > 0 &&
      r.top < innerHeight && r.left < innerWidth ? r.width * r.height : 0;
  }
  // web-component players: a querySelectorAll does not reach into open shadow roots
  function shadowVideos(root, out) {
    for (const el of root.querySelectorAll("*")) {
      const sr = el.shadowRoot;
      if (!sr) continue;
      out.push(...sr.querySelectorAll("video"));
      shadowVideos(sr, out);
    }
    return out;
  }
  function pick(list) {
    let best = null, bestScore = 0;
    for (const v of list) {
      const area = visible(v);
      if (!area) continue;
      const score = area * (v.paused ? 1 : 4);
      if (score > bestScore) { best = v; bestScore = score; }
    }
    return best;
  }
  // the walk costs a pass over the DOM: at most once a second
  let shadowList = [], shadowAt = -1e9;
  function primary() {
    let best = pick(document.querySelectorAll("video"));
    if (!best) {
      const now = performance.now();
      if (now - shadowAt > 1000) { shadowList = shadowVideos(document, []); shadowAt = now; }
      best = pick(shadowList);
    }
    return best;
  }
  return {
    snapshot() {
      const v = primary();
      if (!v) return null;
      const r = v.getBoundingClientRect();
      return {
        x: r.left, y: r.top, w: r.width, h: r.height,
        t: v.currentTime, dur: Number.isFinite(v.duration) ? v.duration : null,
        paused: v.paused, rate: v.playbackRate, loop: v.loop, muted: v.muted,
        doc: performance.timeOrigin,
      };
    },
    cmd(name, arg) {
      const v = primary();
      if (!v) return false;
      switch (name) {
        // the default too: loading a source resets the speed to it
        case "rate": v.defaultPlaybackRate = arg; v.playbackRate = arg; break;
        case "loop": v.loop = !!arg; break;
        case "muted": v.muted = !!arg; break;
        case "seek": v.currentTime = arg; break;
        case "play": v.play(); break;
        case "pause": v.pause(); break;
        default: return false;
      }
      return true;
    },
  };
})();
)JS";

void RunKit(content::WebContents* contents,
            std::string_view call,
            content::RenderFrameHost::JavaScriptResultCallback done) {
  RunIsolated(contents, base::StrCat({kKit, call}), std::move(done));
}

// A control on the element: kit.cmd(name, arg).
void Element(content::WebContents* contents, std::string_view name, const base::Value& arg) {
  RunKit(contents, base::StrCat({"__wubbleVideo.cmd(\"", name, "\", ", base::WriteJson(arg).value_or("null"), ")"}),
         base::NullCallback());
}

// Whether Chrome's media session plays and pauses the page's media: a muted video is not in it (it never takes audio
// focus), and is the element's.
content::MediaSession* SessionOf(content::WebContents* contents) {
  content::MediaSession* session = content::MediaSession::GetIfExists(contents);
  return session && session->GetMediaSessionInfoSync()->is_controllable ? session : nullptr;
}

// Every page command (video.rs PageCmd) is a row here.
struct Command {
  std::string_view name;
  void (*run)(content::WebContents* contents, const base::Value& arg);
};
constexpr Command kCommands[] = {
    // Chrome's media session plays and pauses as its media controls do, so no autoplay rule stands in the way; what is
    // not in it (a muted video, one that never played) is the element's, which may play anyway.
    {"Play",
     [](content::WebContents* contents, const base::Value& arg) {
       if (content::MediaSession* session = SessionOf(contents)) {
         session->Resume(content::MediaSession::SuspendType::kUI);
       } else {
         Element(contents, "play", arg);
       }
     }},
    {"Pause",
     [](content::WebContents* contents, const base::Value& arg) {
       if (content::MediaSession* session = SessionOf(contents)) {
         session->Suspend(content::MediaSession::SuspendType::kUI);
       } else {
         Element(contents, "pause", arg);
       }
     }},
    {"SetRate", [](content::WebContents* contents, const base::Value& arg) { Element(contents, "rate", arg); }},
    {"SetLoop", [](content::WebContents* contents, const base::Value& arg) { Element(contents, "loop", arg); }},
    {"SetMuted", [](content::WebContents* contents, const base::Value& arg) { Element(contents, "muted", arg); }},
    {"Seek", [](content::WebContents* contents, const base::Value& arg) { Element(contents, "seek", arg); }},
};

}  // namespace

PageVideo::PageVideo(content::WebContents* contents, int tab, int window, Store& store)
    : content::WebContentsObserver(contents), tab_(tab), window_(window), store_(store) {
  Observe(contents->GetPrimaryMainFrame()->GetRenderWidgetHost());
}

PageVideo::~PageVideo() {
  Observe(nullptr);
}

// static
void PageVideo::Command(content::WebContents* contents, const base::Value& cmd) {
  // A unit variant is its name; one with a value is {name: value}.
  const base::Value none;
  std::string_view name;
  const base::Value* arg = &none;
  if (cmd.is_string()) {
    name = cmd.GetString();
  } else if (cmd.is_dict() && cmd.GetDict().size() == 1) {
    name = cmd.GetDict().begin()->first;
    arg = &cmd.GetDict().begin()->second;
  }
  const auto* row = std::ranges::find(kCommands, name, &Command::name);
  if (row != std::end(kCommands)) {
    row->run(contents, *arg);
  }
}

// static
void PageVideo::Pip(content::WebContents* contents, const base::DictValue* rect) {
  if (content::MediaSession* session = SessionOf(contents)) {
    session->EnterPictureInPicture();
    return;
  }
  // Outside the session: Chrome's context menu item "Picture in picture" on the video at its centre (the box is in CSS
  // px of the page, the point in its DIPs), which needs no user activation either.
  if (!rect) {
    return;
  }
  const double zoom = blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(contents));
  const auto at = [&](std::string_view key) { return rect->FindDouble(key).value_or(0); };
  const gfx::Point centre(static_cast<int>((at("x") + at("w") / 2) * zoom),
                          static_cast<int>((at("y") + at("h") / 2) * zoom));
  contents->GetPrimaryMainFrame()->ExecuteMediaPlayerActionAtLocation(
      centre, blink::mojom::MediaPlayerAction(blink::mojom::MediaPlayerActionType::kPictureInPicture, true));
}

void PageVideo::Snap() {
  if (asking_) {
    again_ = true;
    return;
  }
  asking_ = true;
  poll_.Stop();
  RunKit(web_contents(), "__wubbleVideo.snapshot()",
         base::BindOnce(&PageVideo::Snapped, weak_factory_.GetWeakPtr()));
}

void PageVideo::Snapped(base::Value result) {
  asking_ = false;
  const double now = NowMs();
  content::WebContents* contents = web_contents();
  if (!contents || players_.empty()) {
    return;
  }
  const url::Origin origin = contents->GetPrimaryMainFrame()->GetLastCommittedOrigin();
  const base::DictValue* video = result.GetIfDict();
  store_->Dispatch(Action("VideoSnapshot")
                       .Set("tab", tab_)
                       .Set("site", origin.host())
                       .Set("video", video ? base::Value(video->Clone()) : base::Value())
                       .Set("now", now));
  // The pointer over the video's box (CSS px of the viewport; the pointer's DIPs are CSS px times the page's zoom).
  if (pointer_) {
    const double zoom = blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(contents));
    const auto number = [&](std::string_view key) { return video ? video->FindDouble(key).value_or(0) : 0; };
    const double x = pointer_->x() / zoom;
    const double y = pointer_->y() / zoom;
    const bool over = video && x >= number("x") && x < number("x") + number("w") && y >= number("y") &&
                      y < number("y") + number("h");
    store_->Dispatch(Action("VideoPointer")
                         .Set("window", window_)
                         .Set("tab", tab_)
                         .Set("over", over ? "Video" : "Away")
                         .Set("now", now));
    pointer_.reset();
  }
  if (std::exchange(again_, false)) {
    Snap();
  } else if (Shown()) {
    poll_.Start(FROM_HERE, kPoll, base::BindOnce(&PageVideo::Snap, base::Unretained(this)));
  }
}

bool PageVideo::Shown() const {
  const base::DictValue* state = store_->state().GetIfDict();
  const base::DictValue* strips = state ? state->FindDictByDottedPath("session.strips") : nullptr;
  const base::DictValue* strip = strips ? strips->FindDict(base::NumberToString(window_)) : nullptr;
  return strip && strip->FindInt("tab") == tab_;
}

void PageVideo::Observe(content::RenderWidgetHost* widget) {
  if (widget_) {
    widget_->RemoveInputEventObserver(this);
  }
  widget_ = widget;
  if (widget_) {
    widget_->AddInputEventObserver(this);
  }
}

void PageVideo::MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) {
  MediaMetadataChanged(info, id);
}

void PageVideo::MediaMetadataChanged(const MediaPlayerInfo& info, const content::MediaPlayerId& id) {
  if (info.has_video) {
    players_.insert(id);
    // The store learns the video's duration (and document) now, not at the first pointer move: SponsorBlock's plan
    // needs it (//wubble/sponsor.h).
    Snap();
  } else {
    MediaDestroyed(id);
  }
}

void PageVideo::MediaDestroyed(const content::MediaPlayerId& id) {
  // The last one gone: the store hears there is no video.
  if (players_.erase(id) && players_.empty()) {
    poll_.Stop();
    store_->Dispatch(Action("VideoSnapshot")
                         .Set("tab", tab_)
                         .Set("site", std::string())
                         .Set("video", base::Value())
                         .Set("now", NowMs()));
  }
}

void PageVideo::PrimaryPageChanged(content::Page&) {
  poll_.Stop();
  pointer_.reset();
  store_->Dispatch(Action("VideoNavigated").Set("tab", tab_));
}

void PageVideo::RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) {
  if (new_host && new_host->IsInPrimaryMainFrame()) {
    Observe(new_host->GetRenderWidgetHost());
  }
}

void PageVideo::RenderFrameDeleted(content::RenderFrameHost* host) {
  if (widget_ && host->GetRenderWidgetHost() == widget_) {
    Observe(nullptr);
  }
}

void PageVideo::OnInputEvent(const content::RenderWidgetHost&,
                             const blink::WebInputEvent& event,
                             input::InputEventSource) {
  if (players_.empty()) {
    return;
  }
  switch (event.GetType()) {
    // A move, or a wheel that scrolls the video under the pointer: where it is now. A move to where the pointer
    // already was is aura's own (it sends the pointer again as the windows above the page change, TOP among them), not
    // the user's, and would bring the controls back for good.
    case blink::WebInputEvent::Type::kMouseMove:
    case blink::WebInputEvent::Type::kMouseWheel: {
      const gfx::PointF at = static_cast<const blink::WebMouseEvent&>(event).PositionInWidget();
      if (event.GetType() == blink::WebInputEvent::Type::kMouseMove && at == std::exchange(last_, at)) {
        break;
      }
      pointer_ = at;
      // While the controls show, the poll's next snapshot takes the pointer: each move asking the page on its own
      // re-published the store (VideoSnapshot, VideoPointer) at the pointer's rate.
      if (!poll_.IsRunning()) {
        Snap();
      }
      break;
    }
    // The pointer stays where it was (`last_`): a leave and a move back to the same place (a window over the page
    // coming and going) would show the controls again each time they went.
    case blink::WebInputEvent::Type::kMouseLeave:
      pointer_.reset();
      store_->Dispatch(Action("VideoPointer")
                           .Set("window", window_)
                           .Set("tab", tab_)
                           .Set("over", "Away")
                           .Set("now", NowMs()));
      break;
    default:
      break;
  }
}

}  // namespace wubble
