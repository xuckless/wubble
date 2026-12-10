// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/boost.h"

#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_writer.h"
#include "base/strings/strcat.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/embedder_user_script_loader.h"
#include "extensions/browser/extension_system.h"
#include "extensions/browser/extension_web_contents_observer.h"
#include "extensions/browser/user_script_loader.h"
#include "extensions/browser/user_script_manager.h"
#include "extensions/common/mojom/code_injection.mojom.h"
#include "extensions/common/mojom/execution_world.mojom-shared.h"
#include "extensions/common/mojom/frame.mojom.h"
#include "extensions/common/mojom/host_id.mojom.h"
#include "extensions/common/mojom/match_origin_as_fallback.mojom-shared.h"
#include "extensions/common/mojom/run_location.mojom-shared.h"
#include "extensions/common/url_pattern.h"
#include "extensions/common/user_script.h"
#include "third_party/blink/public/mojom/script/script_evaluation_params.mojom-shared.h"
#include "url/gurl.h"
#include "wubble/script_host.h"
#include "wubble/store.h"

namespace wubble::boost {

namespace {

using extensions::mojom::ExecutionWorld;

// The page kit, the part of 0.6.6's kit.js the Boosts and the jumps need (the video controls' part is
// //wubble/video.cc's). One object per world under Symbol.for("wubble.kit"), defined once, so running it again changes
// nothing; the two page scripts (boost.rs page_scripts) and every call of the host start with it.
//
// - css(text, name): an adopted style sheet per name ("boost" when none: the Boosts'; "tint": the Space's selection
//   tint, theme.rs selection_css), so no style-src policy blocks them; ready: DOMContentLoaded; matches: whether this
//   document is one of a Boost's pattern (boost.rs Pattern::js, the same rules as Pattern::matches: the top document
//   only, http(s), the host exact or a domain and its subdomains, a glob over path and query).
// - zap(on): the element picker. On, a promise of the picked element's selector, or null when it ends otherwise
//   (Escape, zap(false), another zap). The selector is a port of Chromium DevTools' DOMPath.ts cssPath
//   (front_end/panels/elements/DOMPath.ts, Copyright 2018 The Chromium Authors, BSD-3-Clause), shortened.
// - jumps(table): a video playing inside one of the table's [id, from, to) ranges goes to its end; next(): a promise
//   of the ids of the jumps taken since it was last asked (another next() answers the one before with none).
//
// Nothing here acts on its own for the host: the host asks, and the store checks every value it is given.
constexpr char kKit[] = R"JS((function () {
  "use strict";
  const KEY = Symbol.for("wubble.kit");
  if (window[KEY]) return;
  const k = {};
  Object.defineProperty(window, KEY, { value: k });

  const sheets = {};
  k.css = function (text, name) {
    try {
      const key = name || "boost";
      let sheet = sheets[key];
      if (!sheet) {
        sheet = sheets[key] = new CSSStyleSheet();
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
      }
      sheet.replaceSync(String(text || ""));
    } catch (e) {
      console.error("wubble boost css:", e);
    }
  };
  k.ready = function (f) {
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", f, { once: true });
    } else {
      f();
    }
  };
  function glob(p, text) {
    const re = p.split("*").map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join(".*");
    return new RegExp("^" + re + "$", "s").test(text);
  }
  k.matches = function (p) {
    if (window !== window.top || !p) return false;
    const scheme = location.protocol.slice(0, -1);
    if (scheme !== "http" && scheme !== "https") return false;
    if (p.s !== "web" && p.s !== scheme) return false;
    const h = location.hostname;
    if (p.h === "exact" && h !== p.n) return false;
    if (p.h === "domain" && h !== p.n && !h.endsWith("." + p.n)) return false;
    const href = location.href.split("#")[0];
    const q = href.indexOf("?");
    return glob(String(p.p), location.pathname + (q < 0 ? "" : href.slice(q)));
  };

  let zap = null, outline = null;
  function step(node) {
    const id = node.id;
    if (id && document.querySelectorAll("#" + CSS.escape(id)).length === 1) {
      return { text: "#" + CSS.escape(id), unique: true };
    }
    const tag = node.localName;
    const parent = node.parentElement;
    if (!parent) return { text: tag, unique: false };
    const siblings = [...parent.children];
    const same = siblings.filter((s) => s.localName === tag);
    if (same.length === 1) return { text: tag, unique: false };
    const classes = [...node.classList].filter((c) =>
      same.every((s) => s === node || !s.classList.contains(c)));
    if (classes.length) {
      return { text: tag + "." + classes.map((c) => CSS.escape(c)).join("."), unique: false };
    }
    return { text: tag + ":nth-child(" + (siblings.indexOf(node) + 1) + ")", unique: false };
  }
  function cssPath(node) {
    const steps = [];
    for (let n = node; n && n.nodeType === 1 && n !== document.documentElement; n = n.parentElement) {
      const s = step(n);
      steps.unshift(s.text);
      if (s.unique) break;
    }
    return steps.join(" > ");
  }
  function stopZap(selector) {
    if (!zap) return;
    const z = zap;
    zap = null;
    removeEventListener("pointermove", z.move, true);
    removeEventListener("click", z.click, true);
    removeEventListener("keydown", z.key, true);
    if (z.hit) z.hit.removeAttribute("data-wubble-zap");
    outline.replaceSync("");
    z.done(selector);
  }
  k.zap = function (on) {
    stopZap(null);
    if (!on) return null;
    if (!outline) {
      outline = new CSSStyleSheet();
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, outline];
    }
    outline.replaceSync("[data-wubble-zap]{outline:2px solid #7cc4ff!important;" +
      "outline-offset:-1px!important;background:rgba(124,196,255,.18)!important}");
    return new Promise((done) => {
      const z = { done, hit: null };
      z.move = (e) => {
        const t = e.target;
        if (!(t instanceof Element) || t === z.hit) return;
        if (z.hit) z.hit.removeAttribute("data-wubble-zap");
        z.hit = t;
        t.setAttribute("data-wubble-zap", "");
      };
      z.click = (e) => {
        e.preventDefault();
        e.stopPropagation();
        if (e.target instanceof Element) stopZap(cssPath(e.target));
      };
      z.key = (e) => {
        if (e.key === "Escape") { e.preventDefault(); stopZap(null); }
      };
      addEventListener("pointermove", z.move, true);
      addEventListener("click", z.click, true);
      addEventListener("keydown", z.key, true);
      zap = z;
    });
  };

  let jumps = [], fired = [], wake = null;
  function check(v) {
    const t = v.currentTime;
    for (const j of jumps) {
      if (t >= j.from && t < j.to - 0.05) {
        v.currentTime = j.to;
        if (!fired.includes(j.id)) fired.push(j.id);
        if (wake) { wake(fired.splice(0)); wake = null; }
        return;
      }
    }
  }
  for (const type of ["timeupdate", "playing", "seeked", "loadedmetadata"]) {
    document.addEventListener(type, (e) => {
      if (jumps.length && e.target instanceof HTMLVideoElement) check(e.target);
    }, true);
  }
  k.jumps = function (table) {
    jumps = (Array.isArray(table) ? table : [])
      .filter((j) => Array.isArray(j) && Number.isFinite(j[1]) && Number.isFinite(j[2]) && j[2] > j[1])
      .map((j) => ({ id: j[0], from: j[1], to: j[2] }));
    for (const v of document.querySelectorAll("video")) if (jumps.length && !v.paused) check(v);
  };
  k.next = function () {
    if (wake) { wake([]); wake = null; }
    if (fired.length) return Promise.resolve(fired.splice(0));
    return new Promise((r) => { wake = r; });
  };
})();
)JS";

// The URLs the page scripts and the host's calls show as in DevTools; each script text its own (the renderer keeps a
// script's text by its URL).
constexpr char kCssUrl[] = "chrome://wubble/boost-css.js";
constexpr char kJsUrl[] = "chrome://wubble/boost-js.js";
constexpr char kCallUrl[] = "chrome://wubble/kit.js";

extensions::mojom::HostIDPtr Host() {
  auto host = extensions::mojom::HostID::New();
  host->type = extensions::mojom::HostID::HostType::kWebUi;
  host->id = kWubbleScriptHost;
  return host;
}

// The answer of a call: its value (a promise's once it settles), or none when the page gave none or went.
using Answer = base::OnceCallback<void(std::optional<base::Value>)>;

// Runs the kit, then `call`, in `frame`'s document in `world`, the way chrome.scripting.executeScript runs an
// extension's code (the frame's extensions LocalFrame, ExecuteCode), as wubble's own host.
void Call(content::RenderFrameHost* frame, ExecutionWorld world, std::string_view call, Answer answer) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
  auto* observer = extensions::ExtensionWebContentsObserver::GetForWebContents(contents);
  extensions::mojom::LocalFrame* local = observer ? observer->GetLocalFrame(frame) : nullptr;
  if (!local) {
    std::move(answer).Run(std::nullopt);
    return;
  }
  auto js = extensions::mojom::JSInjection::New();
  js->sources.push_back(extensions::mojom::JSSource::New(base::StrCat({kKit, call}), GURL(kCallUrl)));
  js->world = world;
  js->wants_result = blink::mojom::WantResultOption::kWantResult;
  js->user_gesture = blink::mojom::UserActivationOption::kDoNotActivate;
  js->wait_for_promise = blink::mojom::PromiseResultOption::kAwait;
  auto params = extensions::mojom::ExecuteCodeParams::New();
  params->host_id = Host();
  params->injection = extensions::mojom::CodeInjection::NewJs(std::move(js));
  params->match_origin_as_fallback_behavior = extensions::mojom::MatchOriginAsFallbackBehavior::kNever;
  params->run_at = extensions::mojom::RunLocation::kDocumentStart;
  params->is_web_view = false;
  local->ExecuteCode(std::move(params),
                     base::BindOnce(
                         [](Answer answer, const std::string& error, const GURL&, std::optional<base::Value> result) {
                           std::move(answer).Run(error.empty() ? std::move(result) : std::nullopt);
                         },
                         std::move(answer)));
}

// A call in the isolated world of `contents`' page whose answer goes nowhere.
void Tell(content::WebContents* contents, std::string_view call) {
  Call(contents->GetPrimaryMainFrame(), ExecutionWorld::kIsolated, call, base::DoNothing());
}

std::string Json(const base::Value& value) {
  return base::WriteJson(value).value_or("null");
}

// One of the two page scripts: the kit and `text`, at the start of every document, in every frame.
std::unique_ptr<extensions::UserScript> Script(std::string id,
                                               const char* url,
                                               std::string text,
                                               ExecutionWorld world) {
  auto script = std::make_unique<extensions::UserScript>();
  script->set_id(std::move(id));
  script->set_host_id(*Host());
  script->set_run_location(extensions::mojom::RunLocation::kDocumentStart);
  script->set_match_all_frames(true);
  // Boosts apply in private windows too: the table is one (as 0.6.6's).
  script->set_incognito_enabled(true);
  script->set_execution_world(world);
  script->add_url_pattern(
      URLPattern(extensions::UserScript::ValidUserScriptSchemes(), URLPattern::kAllUrlsPattern));
  auto content = extensions::UserScript::Content::CreateInlineCode(GURL(url));
  content->set_content(base::StrCat({kKit, text}));
  script->js_scripts().push_back(std::move(content));
  return script;
}

// The jumps taken: each to the store, then the next ones (until the page answers none: another wait took over, or the
// document went).
void Taken(base::WeakPtr<Profile> profile, content::GlobalRenderFrameHostId frame, int tab,
           std::optional<base::Value> ids) {
  content::RenderFrameHost* host = content::RenderFrameHost::FromID(frame);
  const base::ListValue* list = ids ? ids->GetIfList() : nullptr;
  if (!profile || !host || !list || list->empty()) {
    return;
  }
  for (const base::Value& id : *list) {
    if (id.is_int()) {
      Store::Of(profile.get())
          .Dispatch(Action("SponsorSkipped").Set("tab", tab).Set("jump", id.GetInt()).Set("now", NowMs()));
    }
  }
  Call(host, ExecutionWorld::kIsolated, "window[Symbol.for('wubble.kit')].next()",
       base::BindOnce(&Taken, profile, frame, tab));
}

}  // namespace

void SetPageScripts(Profile* profile, std::string css, std::string js) {
  extensions::ExtensionSystem* system = extensions::ExtensionSystem::Get(profile);
  extensions::UserScriptManager* manager = system ? system->user_script_manager() : nullptr;
  if (!manager) {
    return;
  }
  // Through the base class: the embedder loader's two-argument AddScripts is the base's, whose load finds no render
  // info for the scripts (its contents are inline: nothing is fetched).
  extensions::UserScriptLoader* loader = manager->GetUserScriptLoaderForEmbedder(*Host());
  extensions::UserScriptList scripts;
  // Ids in the order they run (the loader orders by id); a new pair replaces the old.
  scripts.push_back(Script("wubble.1.css", kCssUrl, std::move(css), ExecutionWorld::kIsolated));
  scripts.push_back(Script("wubble.2.js", kJsUrl, std::move(js), ExecutionWorld::kMain));
  loader->AddScripts(std::move(scripts), /*render_process_id=*/0, /*render_frame_id=*/0, base::DoNothing());
}

void ShowCss(content::WebContents* contents, std::string_view css, std::string_view sheet) {
  Tell(contents, base::StrCat({"window[Symbol.for('wubble.kit')].css(", Json(base::Value(css)), ",",
                               Json(base::Value(sheet)), ")"}));
}

void Zap(Profile* profile, content::WebContents* contents, int tab, bool on) {
  if (!on) {
    Tell(contents, "window[Symbol.for('wubble.kit')].zap(false)");
    return;
  }
  Call(contents->GetPrimaryMainFrame(), ExecutionWorld::kIsolated, "window[Symbol.for('wubble.kit')].zap(true)",
       base::BindOnce(
           [](base::WeakPtr<Profile> profile, int tab, std::optional<base::Value> picked) {
             if (!profile) {
               return;
             }
             const std::string* selector = picked ? picked->GetIfString() : nullptr;
             Store::Of(profile.get())
                 .Dispatch(Action("BoostZapped")
                               .Set("tab", tab)
                               .Set("selector", selector ? base::Value(*selector) : base::Value()));
           },
           profile->GetWeakPtr(), tab));
}

void Jumps(Profile* profile, content::WebContents* contents, int tab, const base::ListValue& table) {
  if (table.empty()) {
    Tell(contents, "window[Symbol.for('wubble.kit')].jumps([])");
    return;
  }
  content::RenderFrameHost* frame = contents->GetPrimaryMainFrame();
  Call(frame, ExecutionWorld::kIsolated,
       base::StrCat({"window[Symbol.for('wubble.kit')].jumps(", Json(base::Value(table.Clone())),
                     "), window[Symbol.for('wubble.kit')].next()"}),
       base::BindOnce(&Taken, profile->GetWeakPtr(), frame->GetGlobalId(), tab));
}

}  // namespace wubble::boost
