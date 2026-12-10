// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/notices.h"

#include <algorithm>
#include <string>
#include <utility>

#include "base/base64.h"
#include "base/functional/bind.h"
#include "base/strings/escape.h"
#include "base/strings/strcat.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/thumbnails/thumbnail_tab_helper.h"
#include "components/tabs/public/tab_interface.h"
#include "components/url_formatter/url_formatter.h"
#include "content/public/browser/web_contents.h"
#include "ui/events/event.h"
#include "url/gurl.h"
#include "url/third_party/mozilla/url_parse.h"
#include "wubble/autoscroll.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/store.h"

namespace wubble {

std::pair<tabs::TabInterface*, WubbleHostView*> HostOf(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return {tab, browser ? WubbleHostView::ForBrowser(browser) : nullptr};
}

WubbleHostView* DrawnHost(content::WebContents* contents) {
  WubbleHostView* host = HostOf(contents).second;
  return host && host->kind() == WubbleHostView::Kind::kWindow ? host : nullptr;
}

namespace {

// Where the shell's status bubble sits (browser/notices.css .wb-status): this far inside the page's bottom-left corner,
// this high, at most a third of the page wide (and its padding). The pointer this near it moves it to the right corner:
// Chromium's StatusBubbleViews kMousePadding (status_bubble_views.cc, BSD-3-Clause; the number only).
constexpr float kBubbleInset = 6;
constexpr float kBubbleHeight = 24;
constexpr float kBubblePadding = 20;
constexpr float kMousePadding = 20;

// The link as Chrome's status bubble words it (url_formatter::ElideUrl's FormatUrl: defaults omitted, an IDN host in
// Unicode only where it is safe to), cut after its host and port (after the scheme without a host: mailto:).
std::pair<std::string, std::string> Words(const GURL& url) {
  url::Parsed parsed;
  const std::u16string text = url_formatter::FormatUrl(url, url_formatter::kFormatUrlOmitDefaults,
                                                       base::UnescapeRule::SPACES, &parsed, nullptr, nullptr);
  const url::Component& last = parsed.port.is_nonempty() ? parsed.port : parsed.host;
  const size_t cut =
      std::min(text.size(), static_cast<size_t>(last.is_nonempty() ? last.end()
                                                : parsed.scheme.is_valid() ? parsed.scheme.end() + 1
                                                                           : 0));
  return {base::UTF16ToUTF8(text.substr(0, cut)), base::UTF16ToUTF8(text.substr(cut))};
}

// The link `tab`'s page hovers now (empty: none), into the store of `host`'s profile.
void Hovered(WubbleHostView& host, tabs::TabInterface& tab, const GURL& url) {
  auto [front, rest] = Words(url);
  Store::Of(host.browser()->GetProfile())
      .Dispatch(Action("LinkHovered")
                    .Set("tab", tab.GetHandle().raw_value())
                    .Set("host", std::move(front))
                    .Set("rest", std::move(rest))
                    .Set("now", NowMs()));
}

}  // namespace

void StartNotices() {
  g_wubble_target_url = [](content::WebContents* source, const GURL& url) {
    auto [tab, host] = HostOf(source);
    if (host) {
      Hovered(*host, *tab, url);
    }
    return !!host;
  };
  // As Chrome's ContentsMouseEvent: a move steers the bubble clear of the pointer, leaving the page ends the link.
  g_wubble_page_mouse = [](content::WebContents* source, const ui::Event& event) {
    auto [tab, host] = HostOf(source);
    if (!host) {
      return false;
    }
    if (event.type() == ui::EventType::kMouseExited) {
      host->AvoidPointer(false);
      Hovered(*host, *tab, GURL());
    } else if (event.type() == ui::EventType::kMouseMoved && event.IsLocatedEvent()) {
      // the page's own coordinates: its view fills the window Chrome gives the event to
      const gfx::PointF at = event.AsLocatedEvent()->location_f();
      const gfx::Size page = source->GetSize();
      AutoscrollMoved(source);
      host->AvoidPointer(at.y() > page.height() - kBubbleInset - kBubbleHeight - kMousePadding &&
                         at.x() < kBubbleInset + page.width() / 3.f + kBubblePadding + kMousePadding);
    }
    return true;
  };
}

PeekThumb::PeekThumb(base::RepeatingClosure changed) : changed_(std::move(changed)) {}

PeekThumb::~PeekThumb() = default;

void PeekThumb::Follow(int64_t row, tabs::TabInterface* tab) {
  const int32_t id = tab ? tab->GetHandle().raw_value() : 0;
  if (row == row_ && id == tab_) {
    return;
  }
  row_ = row;
  tab_ = id;
  subscription_.reset();
  image_.reset();
  const bool had = !src_.empty();
  src_.clear();
  ThumbnailTabHelper* helper = tab ? ThumbnailTabHelper::From(tab) : nullptr;
  image_ = helper ? helper->thumbnail() : nullptr;
  if (!image_) {
    if (had) {
      changed_.Run();
    }
    return;
  }
  // While it lives, Chrome keeps the picture of a page still loading fresh (ThumbnailImageBeingObservedChanged).
  subscription_ = image_->Subscribe();
  subscription_->SetCompressedImageCallback(base::BindRepeating(
      [](PeekThumb* thumb, ThumbnailImage::CompressedThumbnailData data) {
        thumb->src_ = data ? base::StrCat({"data:image/jpeg;base64,", base::Base64Encode(data->data)}) : std::string();
        thumb->changed_.Run();
      },
      // the subscription is this object's: no callback outlives it
      base::Unretained(this)));
  image_->RequestCompressedThumbnailData();
  if (had && src_.empty()) {
    changed_.Run();
  }
}

}  // namespace wubble
