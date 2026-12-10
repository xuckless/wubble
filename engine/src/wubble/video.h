// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A page's main video, for the video controls (wubble-core video.rs; TOP draws them over the page, overlay.tsx
// VideoStrip). Chrome says whether the page has a video player (its media observers); only then does the host look at
// the page: on a pointer move over it, and while the controls show, a script in an isolated world (Chrome's internal
// one, which the page cannot reach) reports the largest visible video, a playing one first, as 0.6.6's page kit did.
// The pointer, the snapshot and the controls go to the store, which decides what shows; its commands come back here
// (Effect::PlayerCommand, Effect::Pip). Play, pause and picture in picture go through Chrome's media session, as
// Chrome's own media controls do, so no autoplay rule or user activation stands in the way (a muted video, outside
// the session: the element, and Chrome's context menu action for picture in picture); the rest is the element's.
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/assets/kit.js: primary(), snapshot(), cmd(); and
// crates/wubble/src/host/videos.rs, which polled it), the owner's own.

#ifndef WUBBLE_VIDEO_H_
#define WUBBLE_VIDEO_H_

#include <optional>
#include <set>

#include "base/memory/raw_ptr.h"
#include "base/memory/raw_ref.h"
#include "base/memory/weak_ptr.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/web_contents_observer.h"
#include "ui/gfx/geometry/point_f.h"

namespace wubble {

class Store;

class PageVideo : public content::WebContentsObserver, public content::RenderWidgetHost::InputEventObserver {
 public:
  // The video of tab `tab` (its handle) in window `window`, into `store`.
  PageVideo(content::WebContents* contents, int tab, int window, Store& store);
  PageVideo(const PageVideo&) = delete;
  PageVideo& operator=(const PageVideo&) = delete;
  ~PageVideo() override;

  // Effect::PlayerCommand's `cmd` (video.rs PageCmd as serde writes it: "Play", {"SetRate": 1.5}) on `contents`' main
  // video.
  static void Command(content::WebContents* contents, const base::Value& cmd);
  // Effect::Pip: the page's video, whose box (video.rs Rect) the store last had as `rect`, into Chrome's picture in
  // picture.
  static void Pip(content::WebContents* contents, const base::DictValue* rect);

 private:
  // Asks the page for its main video (one question at a time; a move meanwhile asks again after).
  void Snap();
  void Snapped(base::Value result);
  // Whether the store shows the controls over this tab's video (Session::strips).
  bool Shown() const;
  void Observe(content::RenderWidgetHost* widget);

  // content::WebContentsObserver:
  void MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override;
  void MediaMetadataChanged(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override;
  void MediaDestroyed(const content::MediaPlayerId& id) override;
  void PrimaryPageChanged(content::Page& page) override;
  void RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) override;
  void RenderFrameDeleted(content::RenderFrameHost* host) override;
  // content::RenderWidgetHost::InputEventObserver (the page's main frame):
  void OnInputEvent(const content::RenderWidgetHost& widget,
                    const blink::WebInputEvent& event,
                    input::InputEventSource source) override;

  const int tab_;
  const int window_;
  raw_ref<Store> store_;
  // The page's players with a video, as Chrome reports them: none, and the host never asks the page.
  std::set<content::MediaPlayerId> players_;
  raw_ptr<content::RenderWidgetHost> widget_ = nullptr;
  // The pointer's last place in the page (DIPs) not yet compared with a snapshot.
  std::optional<gfx::PointF> pointer_;
  // Where the last move had the pointer.
  std::optional<gfx::PointF> last_;
  bool asking_ = false;
  bool again_ = false;
  // While the controls show: their time and progress follow the video.
  base::OneShotTimer poll_;
  base::WeakPtrFactory<PageVideo> weak_factory_{this};
};

}  // namespace wubble

#endif  // WUBBLE_VIDEO_H_
