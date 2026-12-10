// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/notices.h"

#include <algorithm>
#include <iterator>
#include <map>
#include <string>
#include <string_view>
#include <utility>

#include "base/base64.h"
#include "base/functional/bind.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/escape.h"
#include "base/strings/strcat.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_bubble_type.h"
#include "chrome/browser/ui/thumbnails/thumbnail_tab_helper.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/zoom_controller.h"
#include "components/url_formatter/url_formatter.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "ui/display/screen.h"
#include "ui/events/event.h"
#include "ui/gfx/text_elider.h"
#include "ui/views/view.h"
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

// `text` in `host`'s window's toast (Action::ShowToast): the one toast of wubble.
void Say(WubbleHostView& host, std::string text) {
  Store::Of(host.browser()->GetProfile())
      .Dispatch(Action("ShowToast").Set("window", host.window()).Set("text", std::move(text)).Set("now", NowMs()));
}

// What Chrome's exclusive-access bubble says, by its type (0.6.6's screen.rs: "Press Esc to exit full screen"; the
// others are Chrome's own words, IDS_FULLSCREEN_*); a type not here (NONE) says nothing.
struct Exclusive {
  ExclusiveAccessBubbleType type;
  std::string_view text;
};
constexpr Exclusive kExclusive[] = {
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_FULLSCREEN_EXIT_INSTRUCTION, "Press Esc to exit full screen"},
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_EXTENSION_FULLSCREEN_EXIT_INSTRUCTION, "Press Esc to exit full screen"},
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_BROWSER_FULLSCREEN_EXIT_INSTRUCTION, "Press F11 to exit full screen"},
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_KEYBOARD_LOCK_EXIT_INSTRUCTION, "Hold Esc to exit full screen"},
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_FULLSCREEN_POINTERLOCK_EXIT_INSTRUCTION, "Press Esc to exit full screen and show your cursor"},
    {EXCLUSIVE_ACCESS_BUBBLE_TYPE_POINTERLOCK_EXIT_INSTRUCTION, "Press Esc to show your cursor"},
};

// A page's tooltip is cut to Chromium's own length (views/corewm/tooltip_state_manager.cc kMaxTooltipLength, BSD-3-Clause;
// Windows' number, the shorter: the store holds and sends it). The tooltip wraps and ends in an ellipsis long before.
constexpr size_t kMaxTooltipLength = 1024;

// The words of each window's page tooltip the store has last heard (empty: none): a move over the same words, once its
// tooltip shows, tells it nothing (it stays where it showed), and a press or key in a page with none has no tip to take.
std::map<int, std::u16string>& PageTips() {
  static base::NoDestructor<std::map<int, std::u16string>> said;
  return *said;
}

}  // namespace

void PageInput(content::WebContents* contents) {
  if (WubbleHostView* host = DrawnHost(contents); host && !PageTips()[host->window()].empty()) {
    Store::Of(host->browser()->GetProfile()).Dispatch(Action("DismissHover").Set("window", host->window()));
  }
}

void StartNotices() {
  // The zoom a key set, as 0.6.6's toast said it: "110%".
  g_wubble_zoomed = [](BrowserWindowInterface* browser, content::WebContents* contents) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    zoom::ZoomController* zoom = zoom::ZoomController::FromWebContents(contents);
    if (host && zoom) {
      Say(*host, base::StrCat({base::NumberToString(zoom->GetZoomPercent()), "%"}));
    }
  };
  // Chrome asks for its bubble again as the page's state moves (a type, then the same, then none): the toast says it
  // once per type, and the window's last type is forgotten when the bubble would go.
  g_wubble_exclusive_access = [](const BrowserWindowInterface* browser, ExclusiveAccessBubbleType type) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    if (!host) {
      return false;
    }
    static base::NoDestructor<std::map<int, ExclusiveAccessBubbleType>> said;
    const auto row = std::ranges::find(kExclusive, type, &Exclusive::type);
    if (row == std::end(kExclusive)) {
      said->erase(host->window());
    } else if (auto [at, added] = said->try_emplace(host->window(), type); added || at->second != type) {
      at->second = type;
      Say(*host, std::string(row->text));
    }
    return true;
  };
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
  // A page's tooltip is wubble's (the store's Tooltip, a page row), at the pointer inside the page; wubble's own UI has
  // none of Chromium's (its hints are the store's). A little window's page keeps Chromium's: it has no TOP.
  g_wubble_tooltip = [](content::WebContents* contents, const std::u16string& text) {
    if (WubbleHostView::ForContents(contents)) {
      return true;
    }
    // an inner page (a PDF's viewer) has its tab's
    content::WebContents* page_contents = contents->GetOutermostWebContents();
    auto [tab, host] = HostOf(page_contents);
    if (!host || host->kind() != WubbleHostView::Kind::kWindow) {
      return false;
    }
    std::u16string& said = PageTips()[host->window()];
    if (text == said && (text.empty() || host->Phase("Tooltip") != "closed")) {
      return true;
    }
    said = text;
    gfx::Point at = display::Screen::Get()->GetCursorScreenPoint();
    views::View::ConvertPointFromScreen(host, &at);
    gfx::Rect page = page_contents->GetContainerBounds();
    gfx::Point origin = page.origin();
    views::View::ConvertPointFromScreen(host, &origin);
    page.set_origin(origin);
    Store::Of(host->browser()->GetProfile())
        .Dispatch(Action("PageTip")
                      .Set("tab", tab->GetHandle().raw_value())
                      .Set("text", base::UTF16ToUTF8(gfx::TruncateString(text, kMaxTooltipLength, gfx::WORD_BREAK)))
                      .Set("x", at.x())
                      .Set("y", at.y())
                      .Set("page", base::DictValue()
                                       .Set("x", page.x())
                                       .Set("y", page.y())
                                       .Set("w", page.width())
                                       .Set("h", page.height()))
                      .Set("now", NowMs()));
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

PreviewWant::PreviewWant(content::WebContents* contents) : content::WebContentsObserver(contents) {
  Update();
}

PreviewWant::~PreviewWant() = default;

void PreviewWant::Update() {
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(web_contents());
  ThumbnailTabHelper* helper = tab ? ThumbnailTabHelper::From(tab) : nullptr;
  scoped_refptr<ThumbnailImage> image = helper ? helper->thumbnail() : nullptr;
  // ready: a page that never loaded (restored lazily, discarded) is not loaded for a picture
  const bool wanted = image && !image->has_data() &&
                      image->GetCaptureReadiness() != ThumbnailImage::CaptureReadiness::kNotReady &&
                      !tab->IsActivated() && web_contents()->GetVisibility() != content::Visibility::VISIBLE;
  if (!wanted) {
    subscription_.reset();
    return;
  }
  if (subscription_) {
    return;
  }
  subscription_ = image->Subscribe();
  subscription_->SetCompressedImageCallback(base::BindRepeating(
      [](base::WeakPtr<PreviewWant> want, ThumbnailImage::CompressedThumbnailData data) {
        // the first picture is enough; a subscription may not end inside its own callback (ThumbnailImage)
        if (want && want->subscription_ && data) {
          base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(want->subscription_));
        }
      },
      weak_.GetWeakPtr()));
}

void PreviewWant::OnVisibilityChanged(content::Visibility) {
  Update();
}

void PreviewWant::DocumentOnLoadCompletedInPrimaryMainFrame() {
  Update();
}

}  // namespace wubble
