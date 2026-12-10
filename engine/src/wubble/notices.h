// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The host's part of the shell's notices (wubble-core notices.rs; TOP draws them, browser/notices.tsx). The store
// decides when each shows; here are what only Chrome knows: the link a page hovers (Chrome's UpdateTargetURL, through
// engine/patches/status-bubble.patch) and where the pointer is over that page, so the status bubble keeps out of its
// way, the `title` a page shows as its tooltip (Chrome's UpdateTooltipUnderCursor, through
// engine/patches/page-tooltips.patch) with where the pointer is, and the picture of the row the tab peek shows (Chrome's tab hover card thumbnail, ThumbnailTabHelper). Toasts
// come from the store (Action::ShowToast, notices::toast).

#ifndef WUBBLE_NOTICES_H_
#define WUBBLE_NOTICES_H_

#include <cstdint>
#include <memory>
#include <string>
#include <utility>

#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "chrome/browser/ui/thumbnails/thumbnail_image.h"
#include "content/public/browser/web_contents_observer.h"

namespace content {
class WebContents;
}

namespace tabs {
class TabInterface;
}

namespace wubble {

class WubbleHostView;

// The page's tab and the host whose window shows it, when a hosted window has it.
std::pair<tabs::TabInterface*, WubbleHostView*> HostOf(content::WebContents* contents);
// The host drawing `contents`' window, for what wubble draws over a page (a normal window, never a little one).
WubbleHostView* DrawnHost(content::WebContents* contents);

// Installs the status bubble's and the page tooltip's hooks; from wubble::Start.
void StartNotices();
// A press, a key or a scroll in `contents`' page: the tooltip of a `title` under the pointer goes (the store's
// DismissHover, which keeps it away until the words change, as Chromium's TooltipController does).
void PageInput(content::WebContents* contents);

// The picture of the row the tab peek shows: Chrome's thumbnail of the row's tab (the one its hover cards show, taken
// as the tab goes to the background), as a JPEG data: URL. One per window.
class PeekThumb {
 public:
  explicit PeekThumb(base::RepeatingClosure changed);
  PeekThumb(const PeekThumb&) = delete;
  PeekThumb& operator=(const PeekThumb&) = delete;
  ~PeekThumb();

  // The card shows row `row` (-1: none), live in `tab` (null: no tab, no picture). Follows its thumbnail while it does;
  // `changed` runs when the picture changes.
  void Follow(int64_t row, tabs::TabInterface* tab);
  int64_t row() const { return row_; }
  // The picture's data: URL, or empty.
  const std::string& src() const { return src_; }

 private:
  base::RepeatingClosure changed_;
  int64_t row_ = -1;
  int32_t tab_ = 0;
  std::string src_;
  // held while subscribed, as Chrome's hover card does (TabHoverCardThumbnailObserver): the subscription goes first
  scoped_refptr<ThumbnailImage> image_;
  std::unique_ptr<ThumbnailImage::Subscription> subscription_;
};

// Asks Chrome for the picture of a page that has not been in front. Chrome takes a tab's picture as the tab leaves the
// front (TabStripModel::ActivateTabAt, ThumbnailTabHelper::CaptureThumbnailOnTabBackgrounded); a page that loaded
// behind (opened in the background, a pane taken out of the split) has none until something watches its picture, which
// Chrome's background capturer then takes (ThumbnailCaptureDriver), as for its own hover card. This watches it while
// the page is ready, hidden and without one, and lets go once it has one: before the store's sleep freezes the page
// (a frozen page draws nothing to take). Chrome keeps the picture (ThumbnailImage), through a discard too. One per tab,
// in its watch.
class PreviewWant : public content::WebContentsObserver {
 public:
  explicit PreviewWant(content::WebContents* contents);
  PreviewWant(const PreviewWant&) = delete;
  PreviewWant& operator=(const PreviewWant&) = delete;
  ~PreviewWant() override;

 private:
  // Watches the picture, or lets it go, as the page now is.
  void Update();

  // content::WebContentsObserver:
  void OnVisibilityChanged(content::Visibility visibility) override;
  void DocumentOnLoadCompletedInPrimaryMainFrame() override;

  std::unique_ptr<ThumbnailImage::Subscription> subscription_;
  // a subscription let go lives on until its task deletes it
  base::WeakPtrFactory<PreviewWant> weak_{this};
};

}  // namespace wubble

#endif  // WUBBLE_NOTICES_H_
