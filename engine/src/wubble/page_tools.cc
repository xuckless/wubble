// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/page_tools.h"

#include <algorithm>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/i18n/file_util_icu.h"
#include "base/json/json_reader.h"
#include "base/logging.h"
#include "base/json/json_writer.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/numerics/safe_conversions.h"
#include "base/strings/string_view_util.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversions.h"
#include "base/supports_user_data.h"
#include "base/task/bind_post_task.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "chrome/browser/download/download_prefs.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/page_navigator.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/site_instance.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/referrer.h"
#include "net/base/registry_controlled_domains/registry_controlled_domain.h"
#include "services/network/public/mojom/referrer_policy.mojom-shared.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/common/input/web_mouse_event.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "third_party/blink/public/common/web_preferences/web_preferences.h"
#include "third_party/blink/public/mojom/css/preferred_contrast.mojom-shared.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/base/clipboard/clipboard_buffer.h"
#include "ui/base/clipboard/scoped_clipboard_writer.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "url/gurl.h"
#include "wubble/browse.h"
#include "wubble/host_view.h"
#include "wubble/page_hooks.h"
#include "wubble/page_script.h"
#include "wubble/store.h"

namespace wubble {

namespace {

// The page's zoom factor: its view's DIPs are CSS px times this (CopyFromSurface then takes the device scale).
double ZoomOf(content::WebContents* contents) {
  return blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(contents));
}

// The scripts (page_script.h), by path under scripts/.
constexpr std::string_view kReaderable = "reader/Readability-readerable.js";
constexpr std::string_view kReadability = "reader/Readability.js";
constexpr std::string_view kReader = "reader.js";
// the per-site rules: the matcher, and the rule files (a directory: every embedded source under it)
constexpr std::string_view kRules = "reader-rules.js";
constexpr std::string_view kRuleFiles = "reader/rules/";
constexpr std::string_view kProbeSources[] = {kReaderable, kRules, kRuleFiles, kReader};
constexpr std::string_view kOpenSources[] = {kReaderable, kReadability, kRules, kRuleFiles, kReader};
constexpr std::string_view kReaderSources[] = {kReader};
constexpr std::string_view kHintSources[] = {"hints.js"};
constexpr std::string_view kClickSources[] = {"click.js"};

// The id of the next script or capture the store waits for: each answer names the one it answers.
int NextId() {
  static int id = 0;
  return ++id;
}

// {name: value}: a variant with a value, as serde writes it.
base::Value Variant(std::string_view name, base::Value value) {
  return base::Value(base::DictValue().Set(name, std::move(value)));
}

base::Value Pair(double id, base::Value value) {
  return base::Value(base::ListValue().Append(id).Append(std::move(value)));
}

// A page tool action of tab `tab` ({tab, event, now}).
base::DictValue ToolAction(std::string_view type, int tab, base::Value event) {
  return Action(type).Set("tab", tab).Set("event", std::move(event)).Set("now", NowMs());
}

Profile* ProfileOf(content::WebContents* contents) {
  return Profile::FromBrowserContext(contents->GetBrowserContext());
}

// Into the store of `profile`, while it lives (an answer may come after it went).
void Report(base::WeakPtr<Profile> profile, base::DictValue action) {
  if (profile) {
    Store::Of(profile.get()).Dispatch(std::move(action));
  }
}

// Action::PageColour of tab `tab`: `colour` as #RRGGBB (its alpha dropped), or none.
void ReportColour(base::WeakPtr<Profile> profile, int tab, std::optional<SkColor> colour) {
  base::DictValue action = Action("PageColour").Set("tab", tab);
  if (colour) {
    action.Set("colour", base::StringPrintf("#%02X%02X%02X", SkColorGetR(*colour), SkColorGetG(*colour),
                                            SkColorGetB(*colour)));
  }
  Report(profile, std::move(action));
}

// The colour most of `row`'s pixels have (its first row), or none for an empty bitmap.
std::optional<SkColor> Commonest(const SkBitmap& row) {
  std::map<SkColor, int> counts;
  for (int x = 0; x < row.width() && row.height() > 0; ++x) {
    ++counts[SkColorSetA(row.getColor(x, 0), SK_AlphaOPAQUE)];
  }
  const auto most = std::ranges::max_element(counts, {}, &std::map<SkColor, int>::value_type::second);
  return most == counts.end() ? std::nullopt : std::optional(most->first);
}

// The tab `contents` is while it is in a window wubble hosts: the click guard judges only those.
std::optional<int> HostedTab(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return browser && WubbleHostView::ForBrowser(browser) ? std::optional(tab->GetHandle().raw_value()) : std::nullopt;
}

// A unit variant is its name; one with a value is {name: value} (as PageVideo::Command reads them).
std::pair<std::string_view, const base::Value*> VariantOf(const base::Value& value) {
  if (value.is_string()) {
    return {value.GetString(), nullptr};
  }
  if (value.is_dict() && value.GetDict().size() == 1) {
    return {value.GetDict().begin()->first, &value.GetDict().begin()->second};
  }
  return {{}, nullptr};
}

// Every page script call (pagetools.rs ReaderCall, HintCall) is a row here: its effect and variant, the sources that
// declare its function, its arguments, and what the store hears as it goes out and with its answer.
struct ScriptRow {
  std::string_view effect;
  std::string_view call;
  base::span<const std::string_view> sources;
  std::string_view function;
  // The function's arguments from the variant's value (null: a unit variant).
  base::ListValue (*args)(const base::Value* value);
  // The action for script `id` of `tab` as it goes out, and with its answer; null: none.
  base::DictValue (*sent)(int tab, int id);
  base::DictValue (*answered)(int tab, int id, base::Value result);
};

base::ListValue NoArgs(const base::Value*) {
  return base::ListValue();
}

base::ListValue OneArg(const base::Value* value) {
  return base::ListValue().Append(value ? value->Clone() : base::Value());
}

constexpr ScriptRow kScriptCalls[] = {
    {"ReaderScript", "Probe", kProbeSources, "wubbleReader.probe", NoArgs,
     [](int tab, int id) { return ToolAction("Reader", tab, Variant("ProbeSent", base::Value(id))); },
     [](int tab, int id, base::Value result) {
       const bool readerable = result.is_bool() && result.GetBool();
       return ToolAction("Reader", tab, Variant("Probed", Pair(id, base::Value(readerable))));
     }},
    // the answer is {title, length, x, y}, or null: no article
    {"ReaderScript", "Extract", kOpenSources, "wubbleReader.open", OneArg,
     [](int tab, int id) { return ToolAction("Reader", tab, Variant("ExtractSent", base::Value(id))); },
     [](int tab, int id, base::Value result) {
       const base::DictValue* opened = result.GetIfDict();
       const auto at = [opened](std::string_view key) {
         return base::ClampRound<int>(opened->FindDouble(key).value_or(0));
       };
       base::Value back = opened ? base::Value(base::DictValue().Set("x", at("x")).Set("y", at("y"))) : base::Value();
       return ToolAction("Reader", tab, Variant("Extracted", Pair(id, std::move(back))));
     }},
    // whatever its answer, the reload follows (Reader::Leaving waits for it)
    {"ReaderScript", "Leave", kReaderSources, "wubbleReader.leave", NoArgs,
     [](int tab, int id) { return ToolAction("Reader", tab, Variant("LeaveSent", base::Value(id))); },
     [](int tab, int id, base::Value) { return ToolAction("Reader", tab, Variant("Left", base::Value(id))); }},
    {"ReaderScript", "Restore", kReaderSources, "wubbleReader.restore",
     [](const base::Value* at) {
       const base::DictValue* dict = at ? at->GetIfDict() : nullptr;
       return base::ListValue()
           .Append(dict ? dict->FindInt("x").value_or(0) : 0)
           .Append(dict ? dict->FindInt("y").value_or(0) : 0);
     },
     nullptr, nullptr},
    {"ReaderScript", "Set", kReaderSources, "wubbleReader.set", OneArg, nullptr, nullptr},
    {"HintScript", "Collect", kHintSources, "wubbleHints.collect", NoArgs,
     [](int tab, int id) { return ToolAction("Hints", tab, Variant("Sent", base::Value(id))); },
     [](int tab, int id, base::Value result) {
       return Action("HintTargets").Set("tab", tab).Set("id", id).Set("targets", std::move(result)).Set("now", NowMs());
     }},
    // {labels, typed, look: [label, ink, font]}: hints.js draw(items, typed, {label, ink, font})
    {"HintScript", "Draw", kHintSources, "wubbleHints.draw",
     [](const base::Value* draw) {
       const base::DictValue* dict = draw ? draw->GetIfDict() : nullptr;
       const base::ListValue* look = dict ? dict->FindList("look") : nullptr;
       const auto part = [look](size_t index) {
         return look && index < look->size() && (*look)[index].is_string() ? (*look)[index].GetString() : std::string();
       };
       const base::ListValue* labels = dict ? dict->FindList("labels") : nullptr;
       const std::string* typed = dict ? dict->FindString("typed") : nullptr;
       return base::ListValue()
           .Append(labels ? labels->Clone() : base::ListValue())
           .Append(typed ? *typed : std::string())
           .Append(base::DictValue().Set("label", part(0)).Set("ink", part(1)).Set("font", part(2)));
     },
     nullptr, nullptr},
    {"HintScript", "Clear", kHintSources, "wubbleHints.clear", NoArgs, nullptr, nullptr},
};

// What a press in a page went down on (click.js measure: click_guard.rs Click, or null), and when.
const char kPressedKey[] = "wubble-pressed";
struct Pressed : base::SupportsUserData::Data {
  Pressed(base::Value click, base::TimeTicks at) : click(std::move(click)), at(at) {}
  base::Value click;
  base::TimeTicks at;
};

// The registrable site of `url` (Chrome's public suffix list); a host without one (an IP address, localhost) is its
// own site; none for a page without a host (about:blank, data:).
std::string SiteOf(const GURL& url) {
  const std::string site = net::registry_controlled_domains::GetDomainAndRegistry(
      url, net::registry_controlled_domains::INCLUDE_PRIVATE_REGISTRIES);
  return site.empty() && url.SchemeIsHTTPOrHTTPS() ? std::string(url.host()) : site;
}

// click_guard.rs's question about what the last press in `contents` led to: from the page at `from` to `to`
// (bridge.rs Guard).
std::string GuardOf(content::WebContents* contents, const GURL& from, const GURL& to) {
  const auto* pressed = static_cast<Pressed*>(contents->GetUserData(kPressedKey));
  base::DictValue sites;
  const auto add = [&sites](const std::string& spec) {
    const std::string site = SiteOf(GURL(spec));
    sites.Set(spec, site.empty() ? base::Value() : base::Value(site));
  };
  add(from.spec());
  add(to.spec());
  const base::DictValue* click = pressed ? pressed->click.GetIfDict() : nullptr;
  if (const std::string* href = click ? click->FindString("href") : nullptr) {
    add(*href);
  }
  const double age = pressed ? static_cast<double>((base::TimeTicks::Now() - pressed->at).InMilliseconds()) : 0;
  return base::WriteJson(base::DictValue()
                             .Set("click", click ? base::Value(click->Clone()) : base::Value())
                             .Set("age", age)
                             .Set("from", from.spec())
                             .Set("to", to.spec())
                             .Set("sites", std::move(sites)))
      .value_or("{}");
}

// The click guard says what it held (pagetools.rs Notice), in a toast of the tab's window.
void Notify(content::WebContents* contents, int tab, std::string_view notice, const GURL& page) {
  Store::Of(ProfileOf(contents))
      .Dispatch(Action("PageNotice").Set("tab", tab).Set("notice", Variant(notice, base::Value(SiteOf(page)))).Set("now", NowMs()));
}

// Each window's screenshot, captured and not saved yet (shot.rs Shot::Saving waits for it).
std::map<int, SkBitmap>& Shots() {
  static base::NoDestructor<std::map<int, SkBitmap>> shots;
  return *shots;
}

// A captured image for `window`, or none: the store hears Captured.
void Captured(base::WeakPtr<Profile> profile, int window, int tab, int id, SkBitmap bitmap) {
  const bool ok = !bitmap.drawsNothing();
  if (ok) {
    Shots()[window] = std::move(bitmap);
  }
  Report(profile, ToolAction("Shot", tab, Variant("Captured", Pair(id, base::Value(ok)))).Set("window", window));
}

// The whole page, as DevTools paints it beyond the viewport, on the relay's sequence
// (crates/wubble-mcp exec.rs): Page.enable, Page.getLayoutMetrics for the content size, then
// Page.captureScreenshot with that clip and captureBeyondViewport. A bare capture on a tab
// client that never enabled Page got no reply at all — and with none came no Finish, so the
// store sat in Capturing forever ("already being taken"). Errors are logged, and a delayed
// Finish bounds the whole walk at 10 s either way.
class FullPage : public content::DevToolsAgentHostClient {
 public:
  static void Take(content::WebContents* contents, base::OnceCallback<void(SkBitmap)> done) {
    scoped_refptr<content::DevToolsAgentHost> host = content::DevToolsAgentHost::GetOrCreateForTab(contents);
    auto* page = new FullPage(host, std::move(done));
    if (!host->AttachClient(page)) {
      page->Finish(std::string());
      return;
    }
    host->DispatchProtocolMessage(page, base::as_byte_span(std::string_view(kEnable)));
    base::SequencedTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE,
        base::BindOnce([](base::WeakPtr<FullPage> page) {
          if (page) {
            page->Finish(std::string());
          }
        },
                       page->weak_factory_.GetWeakPtr()),
        base::Seconds(10));
  }

 private:
  static constexpr std::string_view kEnable = R"({"id":1,"method":"Page.enable"})";
  static constexpr std::string_view kMetrics = R"({"id":2,"method":"Page.getLayoutMetrics"})";
  // Chromium's texture ceiling for one capture (the relay's TALLEST).
  static constexpr double kTallest = 16384;

  FullPage(scoped_refptr<content::DevToolsAgentHost> host, base::OnceCallback<void(SkBitmap)> done)
      : host_(std::move(host)), done_(std::move(done)) {}
  ~FullPage() override = default;

  void Send(std::string message) {
    host_->DispatchProtocolMessage(this, base::as_byte_span(std::string_view(message)));
  }

  // The PNG (base64) is decoded off the UI thread; the client detaches and goes in a task of its own, never inside the
  // agent host's call.
  void Finish(std::string png) {
    if (std::exchange(finished_, true)) {
      return;
    }
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, {base::TaskPriority::USER_VISIBLE},
        base::BindOnce(
            [](std::string png) {
              const std::optional<std::vector<uint8_t>> bytes = base::Base64Decode(png);
              return bytes ? gfx::PNGCodec::Decode(*bytes) : SkBitmap();
            },
            std::move(png)),
        std::move(done_));
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce(
                                                                            [](FullPage* page) {
                                                                              page->host_->DetachClient(page);
                                                                              delete page;
                                                                            },
                                                                            base::Unretained(this)));
  }

  // content::DevToolsAgentHostClient:
  void DispatchProtocolMessage(content::DevToolsAgentHost*, base::span<const uint8_t> message) override {
    const std::optional<base::Value> reply = base::JSONReader::Read(base::as_string_view(message), base::JSON_PARSE_RFC);
    const base::DictValue* dict = reply ? reply->GetIfDict() : nullptr;
    const std::optional<int> id = dict ? dict->FindInt("id") : std::nullopt;
    if (!id || finished_) {
      return;
    }
    if (const base::DictValue* error = dict->FindDict("error")) {
      const std::string* what = error->FindStringByDottedPath("message");
      LOG(WARNING) << "wubble: full-page screenshot failed: " << (what ? *what : "(no message)");
      return Finish(std::string());
    }
    switch (*id) {
      case 1:
        return Send(std::string(kMetrics));
      case 2: {
        const base::DictValue* size = dict->FindDictByDottedPath("result.cssContentSize");
        const double width = size ? size->FindDouble("width").value_or(0) : 0;
        const double height = size ? size->FindDouble("height").value_or(0) : 0;
        return Send(base::StringPrintf(
            R"({"id":3,"method":"Page.captureScreenshot","params":{"format":"png","clip":{"x":0,"y":0,"width":%f,"height":%f,"scale":1},"captureBeyondViewport":true}})",
            width, std::min(height, kTallest)));
      }
      case 3: {
        const std::string* data = dict->FindStringByDottedPath("result.data");
        return Finish(data ? *data : std::string());
      }
      default:
        return;
    }
  }
  void AgentHostClosed(content::DevToolsAgentHost*) override { Finish(std::string()); }

  scoped_refptr<content::DevToolsAgentHost> host_;
  base::OnceCallback<void(SkBitmap)> done_;
  bool finished_ = false;
  base::WeakPtrFactory<FullPage> weak_factory_{this};
};

// The local time, for the file's name (shot.rs Stamp).
std::string StampNow() {
  base::Time::Exploded now;
  base::Time::Now().LocalExplode(&now);
  return base::WriteJson(base::DictValue()
                             .Set("year", now.year)
                             .Set("month", now.month)
                             .Set("day", now.day_of_month)
                             .Set("hour", now.hour)
                             .Set("minute", now.minute)
                             .Set("second", now.second))
      .value_or("{}");
}

// Writes `bitmap` as a PNG named `name` (made safe and unique) into `dir`: whether it was written.
bool WritePng(const SkBitmap& bitmap, base::FilePath dir, std::string name) {
  const std::optional<std::vector<uint8_t>> png = gfx::PNGCodec::EncodeBGRASkBitmap(bitmap, /*discard_transparency=*/false);
  base::FilePath::StringType file = base::FilePath::FromUTF8Unsafe(name).value();
  base::i18n::ReplaceIllegalCharactersInPath(&file, '_');
  const base::FilePath path = base::GetUniquePath(dir.Append(file));
  return png && !path.empty() && base::CreateDirectory(dir) && base::WriteFile(path, *png);
}

}  // namespace

PageTools::PageTools(content::WebContents* contents, int tab, Store& store)
    : content::WebContentsObserver(contents), tab_(tab), store_(store), input_(contents, *this) {}

PageTools::~PageTools() = default;

// static
void PageTools::Script(std::string_view effect, content::WebContents* contents, int tab, const base::Value& call) {
  const auto [name, value] = VariantOf(call);
  const auto* row = std::ranges::find_if(
      kScriptCalls, [&](const ScriptRow& entry) { return entry.effect == effect && entry.call == name; });
  if (row == std::end(kScriptCalls)) {
    return;
  }
  const int id = NextId();
  const base::WeakPtr<Profile> profile = ProfileOf(contents)->GetWeakPtr();
  if (row->sent) {
    Report(profile, row->sent(tab, id));
  }
  content::RenderFrameHost::JavaScriptResultCallback done =
      row->answered ? base::BindOnce(
                          [](base::WeakPtr<Profile> profile, const ScriptRow* row, int tab, int id, base::Value result) {
                            Report(profile, row->answered(tab, id, std::move(result)));
                          },
                          profile, row, tab, id)
                    : base::NullCallback();
  RunPageScript(contents, row->sources, row->function, row->args(value), std::move(done));
}

// static
void PageTools::Click(content::WebContents* contents, double x, double y) {
  content::RenderWidgetHost* widget = contents->GetPrimaryMainFrame()->GetRenderWidgetHost();
  // CSS px of the page; its view's DIPs are CSS px times the page's zoom (as video.cc's Pip)
  const double zoom = ZoomOf(contents);
  const gfx::PointF at(x * zoom, y * zoom);
  struct Press {
    blink::WebInputEvent::Type type;
    int modifiers;
  };
  static constexpr Press kPresses[] = {
      {blink::WebInputEvent::Type::kMouseDown, blink::WebInputEvent::kLeftButtonDown},
      {blink::WebInputEvent::Type::kMouseUp, blink::WebInputEvent::kNoModifiers},
  };
  for (const Press& press : kPresses) {
    widget->ForwardMouseEvent(blink::WebMouseEvent(press.type, at, at, blink::WebPointerProperties::Button::kLeft,
                                                   /*click_count=*/1, press.modifiers, base::TimeTicks::Now()));
  }
}

// static
void PageTools::OpenLink(content::WebContents* contents, const std::string& url) {
  const GURL link(url);
  if (!Opens(link, ui::PAGE_TRANSITION_LINK)) {
    return;
  }
  content::RenderFrameHost* frame = contents->GetPrimaryMainFrame();
  content::OpenURLParams params(link, content::Referrer(frame->GetLastCommittedURL(), network::mojom::ReferrerPolicy::kDefault),
                                WindowOpenDisposition::kNewForegroundTab, ui::PAGE_TRANSITION_LINK,
                                /*is_renderer_initiated=*/true);
  params.initiator_origin = frame->GetLastCommittedOrigin();
  params.source_site_instance = frame->GetSiteInstance();
  params.source_render_process_id = frame->GetProcess()->GetDeprecatedID();
  params.source_render_frame_id = frame->GetRoutingID();
  // the key the user typed is the gesture
  params.user_gesture = true;
  contents->OpenURL(params, /*navigation_handle_callback=*/{});
}

// static
void PageTools::Capture(content::WebContents* contents, int window, int tab, const base::Value& capture) {
  const auto [name, value] = VariantOf(capture);
  const int id = NextId();
  const base::WeakPtr<Profile> profile = ProfileOf(contents)->GetWeakPtr();
  Report(profile, ToolAction("Shot", tab, Variant("CaptureSent", base::Value(id))).Set("window", window));
  auto done = base::BindOnce(&Captured, profile, window, tab, id);
  if (name == "FullPage") {
    FullPage::Take(contents, std::move(done));
    return;
  }
  // What the view shows (an empty rect), or the region of it: DIPs (shot.rs RectF), or for a Frame CSS px of the page,
  // scaled into DIPs by its zoom
  const bool frame = name == "Frame";
  const base::DictValue* rect = (name == "Region" || frame) && value ? value->GetIfDict() : nullptr;
  const double scale = frame ? ZoomOf(contents) : 1.0;
  const auto at = [rect, scale](std::string_view key) {
    return static_cast<float>(rect->FindDouble(key).value_or(0) * scale);
  };
  gfx::Rect region = rect ? gfx::ToEnclosingRect(gfx::RectF(at("x"), at("y"), at("w"), at("h"))) : gfx::Rect();
  content::RenderWidgetHostView* view = contents->GetRenderWidgetHostView();
  // a video's box (the strip's frame) can reach past the view: only what is in it is copied
  if (view && rect) {
    region.Intersect(gfx::Rect(view->GetViewBounds().size()));
  }
  if (!view || !view->IsSurfaceAvailableForCopy() || (rect && region.IsEmpty())) {
    std::move(done).Run(SkBitmap());
    return;
  }
  view->CopyFromSurface(region, /*output_size=*/gfx::Size(), base::TimeDelta(),
                        base::BindPostTask(base::SequencedTaskRunner::GetCurrentDefault(),
                                           base::BindOnce(
                                               [](base::OnceCallback<void(SkBitmap)> done,
                                                  const content::CopyFromSurfaceResult& result) {
                                                 std::move(done).Run(result.has_value() ? result->bitmap : SkBitmap());
                                               },
                                               std::move(done))));
}

// static
void PageTools::Save(Profile* owner, const std::u16string& title, int window, int tab, std::string_view output) {
  // shot.rs ShotOutput: where each goes
  const bool to_file = output != "clipboard";
  const bool to_clipboard = output != "file";
  auto held = Shots().extract(window);
  const base::WeakPtr<Profile> profile = owner->GetWeakPtr();
  const auto saved = [profile, window, tab](std::optional<bool> file, std::optional<bool> clipboard) {
    const auto word = [](std::optional<bool> done) { return done ? base::Value(*done) : base::Value(); };
    Report(profile, ToolAction("Shot", tab,
                               Variant("Saved", base::Value(base::DictValue().Set("file", word(file)).Set("clipboard",
                                                                                                         word(clipboard)))))
                        .Set("window", window));
  };
  if (held.empty()) {
    saved(to_file ? std::optional(false) : std::nullopt, to_clipboard ? std::optional(false) : std::nullopt);
    return;
  }
  const SkBitmap bitmap = std::move(held.mapped());
  std::optional<bool> clipboard;
  if (to_clipboard) {
    ui::ScopedClipboardWriter(ui::ClipboardBuffer::kCopyPaste).WriteImage(bitmap);
    clipboard = true;
  }
  if (!to_file) {
    saved(std::nullopt, clipboard);
    return;
  }
  const std::string name(core::shot_file_name(Bytes(base::UTF16ToUTF8(title)), Bytes(StampNow())));
  const base::FilePath dir = DownloadPrefs::FromBrowserContext(owner)->DownloadPath();
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&WritePng, bitmap, dir, name.empty() ? std::string("Screenshot.png") : name),
      base::BindOnce([](decltype(saved) saved, std::optional<bool> clipboard, bool file) { saved(file, clipboard); },
                     saved, clipboard));
}

// static
void PageTools::Retheme(content::WebContents* contents) {
  contents->OnWebPreferencesChanged();
}

// static
void PageTools::SampleColour(content::WebContents* contents, int tab) {
  const base::WeakPtr<Profile> profile = ProfileOf(contents)->GetWeakPtr();
  if (contents->GetPrimaryMainFrame()->IsErrorDocument()) {
    ReportColour(profile, tab, std::nullopt);
    return;
  }
  if (const std::optional<SkColor> theme = contents->GetThemeColor()) {
    ReportColour(profile, tab, theme);
    return;
  }
  content::RenderWidgetHostView* view = contents->GetRenderWidgetHostView();
  const gfx::Size size = view ? view->GetViewBounds().size() : gfx::Size();
  if (!view || !view->IsSurfaceAvailableForCopy() || size.IsEmpty()) {
    ReportColour(profile, tab, std::nullopt);
    return;
  }
  view->CopyFromSurface(gfx::Rect(0, 0, size.width(), 1), /*output_size=*/gfx::Size(), base::TimeDelta(),
                        base::BindPostTask(base::SequencedTaskRunner::GetCurrentDefault(),
                                           base::BindOnce(
                                               [](base::WeakPtr<Profile> profile, int tab,
                                                  const content::CopyFromSurfaceResult& result) {
                                                 ReportColour(profile, tab,
                                                              result.has_value() ? Commonest(result->bitmap)
                                                                                 : std::nullopt);
                                               },
                                               profile, tab)));
}

// static
void PageTools::Hook() {
  g_wubble_hold_popup = [](content::WebContents* opener, const GURL& from, const GURL& to) {
    const std::optional<int> tab = HostedTab(opener);
    if (!tab) {
      return false;
    }
    const std::string held(core::guard_opened(Bytes(GuardOf(opener, from, to))));
    if (held.empty()) {
      return false;
    }
    // an invisible overlay goes, so the next click reaches what the user aimed at
    if (held == "Unseen") {
      static const base::NoDestructor<base::Value> kRule(
          base::JSONReader::Read(std::string(core::guard_rule_json()), base::JSON_PARSE_RFC).value_or(base::Value()));
      RunPageScript(opener, kClickSources, "wubbleClick.unclick", base::ListValue().Append(kRule->Clone()),
                    base::NullCallback());
    }
    Notify(opener, *tab, "PopupHeld", from);
    return true;
  };
  g_wubble_download = [](content::WebContents* contents, const GURL& url, std::optional<bool> allowed,
                         bool before) {
    const std::optional<int> tab = HostedTab(contents);
    if (!tab) {
      return WubbleDownload::kStock;
    }
    struct Start {
      std::string_view word;
      WubbleDownload start;
    };
    // click_guard.rs Start, as serde writes it
    static constexpr Start kStarts[] = {
        {"Go", WubbleDownload::kGo}, {"Ask", WubbleDownload::kAsk}, {"Refuse", WubbleDownload::kRefuse}};
    const GURL& page = contents->GetLastCommittedURL();
    const std::string_view decision = allowed ? (*allowed ? "Allow" : "Block") : "";
    const std::string start(core::guard_download(Bytes(GuardOf(contents, page, url)), Bytes(decision), before));
    const auto* row = std::ranges::find(kStarts, start, &Start::word);
    if (row == std::end(kStarts)) {
      return WubbleDownload::kStock;
    }
    if (row->start == WubbleDownload::kRefuse) {
      Notify(contents, *tab, "DownloadRefused", page);
    }
    return row->start;
  };
  g_wubble_page_dark = [](content::WebContents* contents) -> std::optional<bool> {
    // web pages only: never the shell's or Chrome's own pages
    const GURL& url = contents->GetLastCommittedURL();
    Store* store = url.SchemeIsHTTPOrHTTPS() ? Store::Find(ProfileOf(contents)) : nullptr;
    if (!store) {
      return std::nullopt;
    }
    // pagetheme.rs PageTheme, as serde writes it
    const std::string theme = store->PageTheme(url.spec());
    return theme == "dark" ? std::optional(true) : theme == "light" ? std::optional(false) : std::nullopt;
  };
  g_wubble_page_scheme = [](content::WebContents* contents) -> std::optional<bool> {
    // web pages only, as the page theme: never the shell's or Chrome's own pages
    const GURL& url = contents->GetLastCommittedURL();
    Store* store = url.SchemeIsHTTPOrHTTPS() ? Store::Find(ProfileOf(contents)) : nullptr;
    if (!store) {
      return std::nullopt;
    }
    // state.rs Scheme, as serde writes it
    const std::string scheme = store->PageScheme();
    return scheme == "Dark" ? std::optional(true) : scheme == "Light" ? std::optional(false) : std::nullopt;
  };
  // prefs.rs motion ("auto", "reduce", "allow") and contrast ("auto", "more", "forced"), for web pages only
  g_wubble_page_media = [](content::WebContents* contents, blink::web_pref::WebPreferences* prefs) {
    Profile* profile = ProfileOf(contents);
    if (!contents->GetLastCommittedURL().SchemeIsHTTPOrHTTPS()) {
      return false;
    }
    const auto before = std::tuple(prefs->prefers_reduced_motion, prefs->preferred_contrast, prefs->in_forced_colors);
    const std::string motion = browse::Word(profile, "motion"), contrast = browse::Word(profile, "contrast");
    if (motion != "auto" && !motion.empty()) {
      prefs->prefers_reduced_motion = motion == "reduce";
    }
    if (contrast == "more" || contrast == "forced") {
      prefs->preferred_contrast = blink::mojom::PreferredContrast::kMore;
      prefs->in_forced_colors = prefs->in_forced_colors || contrast == "forced";
    }
    return before != std::tuple(prefs->prefers_reduced_motion, prefs->preferred_contrast, prefs->in_forced_colors);
  };
}

bool PageTools::Hinting() const {
  const base::DictValue* state = store_->state().GetIfDict();
  const base::DictValue* hints = state ? state->FindDictByDottedPath("session.pagetools.hints") : nullptr;
  return hints && std::ranges::any_of(*hints, [this](const auto& entry) {
           const base::DictValue* hinting = entry.second.GetIfDict();
           const base::Value* mode = hinting ? hinting->Find("hints") : nullptr;
           // pagetools.rs Hinting {tab, hints}; Hints::Off is the word, a mode with data a dict
           return hinting && hinting->FindInt("tab") == tab_ && mode && !mode->is_string();
         });
}

void PageTools::PrimaryPageChanged(content::Page&) {
  web_contents()->RemoveUserData(kPressedKey);
  store_->Dispatch(Action("PageStarted").Set("tab", tab_));
}

void PageTools::DocumentOnLoadCompletedInPrimaryMainFrame() {
  store_->Dispatch(Action("PageLoaded").Set("tab", tab_));
}

void PageTools::OnInputEvent(const content::RenderWidgetHost&,
                             const blink::WebInputEvent& event,
                             input::InputEventSource) {
  switch (event.GetType()) {
    // What the press went down on, for the click guard: measured in the page as the host saw it, kept with the time of
    // the press. A window or download the page opens before the answer is back is judged without it (it opens).
    case blink::WebInputEvent::Type::kMouseDown: {
      content::WebContents* contents = web_contents();
      const double zoom = ZoomOf(contents);
      const gfx::PointF at = static_cast<const blink::WebMouseEvent&>(event).PositionInWidget();
      RunPageScript(contents, kClickSources, "wubbleClick.measure",
                    base::ListValue().Append(at.x() / zoom).Append(at.y() / zoom),
                    base::BindOnce(
                        [](base::WeakPtr<content::WebContents> contents, base::TimeTicks pressed, base::Value click) {
                          if (contents) {
                            contents->SetUserData(kPressedKey, std::make_unique<Pressed>(std::move(click), pressed));
                          }
                        },
                        contents->GetWeakPtr(), base::TimeTicks::Now()));
      break;
    }
    // A scroll takes the labels away: they no longer sit on their targets (hints.rs Cancel).
    case blink::WebInputEvent::Type::kMouseWheel:
    case blink::WebInputEvent::Type::kGestureScrollBegin:
      if (Hinting()) {
        store_->Dispatch(ToolAction("Hints", tab_, base::Value("Cancel")));
      }
      break;
    default:
      break;
  }
}

}  // namespace wubble
