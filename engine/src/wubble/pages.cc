// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/pages.h"

#include <algorithm>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/types/expected.h"
#include "base/types/expected_macros.h"
#include "base/values.h"
#include "brave/browser/containers/containers_service_factory.h"
#include "brave/components/containers/core/browser/containers_service.h"
#include "brave/components/containers/core/mojom/containers.mojom.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/history/top_sites_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/history/core/browser/top_sites.h"
#include "components/tabs/public/tab_interface.h"
#include "components/version_info/version_info.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "content/public/browser/web_ui_message_handler.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "ui/gfx/geometry/rect_f.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "wubble/agents.h"
#include "wubble/extensions.h"
#include "wubble/host_view.h"
#include "wubble/import.h"
#include "wubble/media_folder.h"
#include "wubble/page.h"
#include "wubble/store.h"

namespace wubble {

PageHandler::PageHandler(const Page& page) : page_(page) {}

PageHandler::~PageHandler() = default;

Profile* PageHandler::profile() {
  return Profile::FromWebUI(web_ui());
}

content::WebContents* PageHandler::contents() {
  return web_ui()->GetWebContents();
}

WubbleHostView* PageHandler::host() {
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(contents());
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return browser ? WubbleHostView::ForBrowser(browser) : nullptr;
}

const base::DictValue* PageHandler::store() {
  return Store::Of(profile()).state().GetIfDict();
}

void PageHandler::Emit(std::string_view topic, base::Value payload) {
  if (IsJavascriptAllowed()) {
    CallJavascriptFunction("__wubbleEvent", base::Value(topic), payload);
  }
}

void PageHandler::RegisterMessages() {
  web_ui()->RegisterMessageCallback("wubbleRequest",
                                    base::BindRepeating(&PageHandler::Request, base::Unretained(this)));
  changes_ = Store::Of(profile()).Subscribe(base::BindRepeating(&PageHandler::Changed, base::Unretained(this)));
  if (page_.watch) {
    watched_ = page_.watch(*this, base::BindRepeating(&PageHandler::Changed, base::Unretained(this)));
  }
  if (page_.part) {
    part_ = page_.part(*this, base::BindRepeating(&PageHandler::Changed, base::Unretained(this)));
  }
}

void PageHandler::Request(const base::ListValue& args) {
  content::RenderFrameHost* frame = contents()->GetPrimaryMainFrame();
  if (args.size() != 3 || !args[1].is_string() || web_ui()->GetRenderFrameHost() != frame ||
      frame->GetLastCommittedOrigin() != url::Origin::Create(GURL(base::StrCat({"chrome://", page_.host})))) {
    return;
  }
  AllowJavascript();
  const std::string& op = args[1].GetString();
  const base::DictValue none;
  const base::DictValue* params = args[2].GetIfDict();
  Result result = base::unexpected("unknown op " + op);
  if (op == "page.state") {
    sent_ = State();
    result = sent_.Clone();
  } else if (const auto row = std::ranges::find(page_.ops, op, &Op::name); row != page_.ops.end()) {
    result = row->run(*this, params ? *params : none);
  }
  CallJavascriptFunction("__wubbleReply", args[0], base::Value(result.has_value()),
                         result.has_value() ? std::move(result).value() : base::Value(std::move(result).error()));
}

void PageHandler::Changed() {
  if (!IsJavascriptAllowed()) {
    return;
  }
  base::Value state = State();
  if (state != sent_) {
    sent_ = state.Clone();
    Emit("state", std::move(state));
  }
}

base::Value PageHandler::State() {
  base::Value state = page_.state(*this);
  WubbleHostView* host = this->host();
  const base::DictValue* windows = store() ? store()->FindDictByDottedPath("session.windows") : nullptr;
  const std::optional<int> shown = host && windows ? windows->FindInt(base::NumberToString(host->window())) : std::nullopt;
  if (!state.is_dict() || !shown) {
    return state;
  }
  for (const base::Value& space : StoreList(*this, "saved.spaces")) {
    const base::DictValue* dict = space.GetIfDict();
    if (dict && dict->FindInt("id") == shown) {
      const std::string* name = dict->FindString("name");
      const base::DictValue* theme = dict->FindDict("theme");
      state.GetDict().Set("space", base::DictValue()
                                       .Set("name", name ? *name : std::string())
                                       .Set("theme", theme ? theme->Clone() : base::DictValue()));
    }
  }
  return state;
}

const base::ListValue& StoreList(PageHandler& page, std::string_view path) {
  static const base::NoDestructor<base::ListValue> kNone;
  const base::ListValue* list = page.store() ? page.store()->FindListByDottedPath(path) : nullptr;
  return list ? *list : *kNone;
}

Result DispatchHere(PageHandler& page, base::DictValue action) {
  WubbleHostView* host = page.host();
  if (!host) {
    return base::unexpected("not in a window of ours");
  }
  Store::Of(page.profile()).Dispatch(std::move(action).Set("window", host->window()));
  return base::Value();
}

std::optional<base::Value> RowArg(const base::DictValue& args) {
  const base::Value* row = args.Find("row");
  return row && row->is_int() && row->GetInt() >= 0 ? std::optional(row->Clone()) : std::nullopt;
}

namespace {

// ----- the start page

// Chrome's most visited sites the start page shows, as the design's shortcut row (its seven sites).
constexpr size_t kSites = 7;

// {appearance, bar}: how the shell moves (breathe, calm) and where the command bar's field is; the Space, whose dyes the
// liquid takes, is every page's (PageHandler::State).
base::Value StartState(PageHandler& page) {
  base::DictValue out;
  const base::DictValue* store = page.store();
  if (!store) {
    return base::Value(std::move(out));
  }
  if (const base::DictValue* appearance = store->FindDictByDottedPath("saved.appearance")) {
    out.Set("appearance", appearance->Clone());
  }
  WubbleHostView* host = page.host();
  // `bar`: the window's command bar has its field in this page's capsule (startbar.rs Placement::InPage)
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(page.contents());
  const base::DictValue* bars = store->FindDictByDottedPath("session.bars");
  const base::DictValue* at = host && bars ? bars->FindDict(base::NumberToString(host->window())) : nullptr;
  const std::optional<int> in_page = at ? at->FindInt("InPage") : std::nullopt;
  out.Set("bar", tab && in_page == tab->GetHandle().raw_value());
  return base::Value(std::move(out));
}

constexpr Op kStartOps[] = {
    // Chrome's most visited sites come as a `sites` event: [{url, title}].
    {"start.sites",
     [](PageHandler& page, const base::DictValue&) -> Result {
       scoped_refptr<history::TopSites> sites = TopSitesFactory::GetForProfile(page.profile());
       // None off the record (TopSites is the profile's own): a private window's start page shows no sites.
       if (!sites) {
         page.Emit("sites", base::Value(base::ListValue()));
         return base::Value();
       }
       sites->GetMostVisitedURLs(base::BindOnce(
           [](base::WeakPtr<PageHandler> page, const history::MostVisitedURLList& urls) {
             base::ListValue list;
             for (const history::MostVisitedURL& url : base::span(urls).first(std::min(urls.size(), kSites))) {
               list.Append(base::DictValue().Set("url", url.url.spec()).Set("title", url.title));
             }
             if (page) {
               page->Emit("sites", base::Value(std::move(list)));
             }
           },
           page.weak()));
       return base::Value();
     }},
    // {q, from: {x, y}}: the search field hands over to the command bar (the design's start page: a click opens it out
    // of the field, typing opens it with what was typed), in this tab (Here). Only while the page is its window's
    // active tab.
    {"start.command",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       WubbleHostView* host = page.host();
       if (!host || host->kind() != WubbleHostView::Kind::kWindow ||
           host->browser()->GetTabStripModel()->GetActiveWebContents() != page.contents()) {
         return base::unexpected("not the window's page");
       }
       const std::string* q = args.FindString("q");
       const base::DictValue* from = args.FindDict("from");
       host->OpenCommand(base::DictValue()
                             .Set("mode", "here")
                             .Set("q", q ? q->substr(0, 256) : std::string())
                             .Set("from", from ? from->Clone() : base::DictValue()),
                         page.contents());
       return base::Value();
     }},
    // {x, y, w, h}: the search field's box in the page (CSS px), as it lays out (loaded, resized, shown again): the store keeps
    // it in the window's px (startbar.rs StartCapsule), where the command bar's field sits while it opens over this page.
    {"start.capsule",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       WubbleHostView* host = page.host();
       tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(page.contents());
       // the page's CSS px are the view's DIPs times its zoom (Ctrl+plus on the page), as Chrome's own zoom converts
       const double zoom = blink::ZoomLevelToZoomFactor(content::HostZoomMap::GetZoomLevel(page.contents()));
       const auto number = [&args, zoom](std::string_view key) {
         return static_cast<float>(args.FindDouble(key).value_or(0) * zoom);
       };
       const std::optional<gfx::RectF> box =
           host && tab ? host->InWindow(gfx::RectF(number("x"), number("y"), number("w"), number("h")), page.contents())
                       : std::nullopt;
       if (!box) {
         return base::unexpected("not shown in a window of ours");
       }
       Store::Of(page.profile())
           .Dispatch(Action("StartCapsule")
                         .Set("tab", tab->GetHandle().raw_value())
                         .Set("capsule", base::DictValue()
                                             .Set("x", box->x())
                                             .Set("y", box->y())
                                             .Set("w", box->width())
                                             .Set("h", box->height())));
       return base::Value();
     }},
};

// ----- the settings page

// The settings the store owns, as Settings shows them: a row here and in settings.tsx WRITE (the routes: its list, which
// Settings changes rule by rule with SetRoutes).
constexpr std::string_view kSettings[] = {"sidebar", "sleep", "appearance", "agents", "archive", "boosting", "sponsor", "pagetools", "media",
                                          "browse", "video", "routes", "update", "warn_quit"};

// The start page's slice (appearance) with {sidebar, sleep}, the same from a new store
// (`defaults`, what Reset goes back to), Chrome's version (About) and the profile import's status (Import,
// //wubble/import.h).
base::Value SettingsState(PageHandler& page) {
  static const base::NoDestructor<base::Value> kDefaults(
      base::JSONReader::Read(std::string(core::defaults_json()), base::JSON_PARSE_RFC).value_or(base::Value()));
  base::DictValue out = std::move(StartState(page).GetDict());
  out.Set("version", version_info::GetVersionNumber());
  base::DictValue defaults;
  const base::DictValue* saved = page.store() ? page.store()->FindDict("saved") : nullptr;
  for (std::string_view key : kSettings) {
    if (const base::Value* value = saved ? saved->Find(key) : nullptr) {
      out.Set(key, value->Clone());
    }
    if (const base::Value* value = kDefaults->is_dict() ? kDefaults->GetDict().Find(key) : nullptr) {
      defaults.Set(key, value->Clone());
    }
  }
  out.Set("defaults", std::move(defaults));
  // Every Space as Settings shows it: Settings > Spaces edits its name, icon and accent (and keeps an agent's), a route
  // opens in it, and it keeps its tabs in its container. Only these fields, so a tab's coming and going does not change
  // the page's slice.
  base::ListValue spaces;
  for (const base::Value& space : StoreList(page, "saved.spaces")) {
    const base::DictValue* dict = space.GetIfDict();
    if (!dict) {
      continue;
    }
    base::DictValue row;
    for (std::string_view key : {"id", "name", "icon", "agent", "container"}) {
      if (const base::Value* value = dict->Find(key)) {
        row.Set(key, value->Clone());
      }
    }
    if (const std::string* accent = dict->FindStringByDottedPath("theme.accent")) {
      row.Set("accent", *accent);
    }
    // the colour editor's (theme.rs): intensity, grain, the palette's harmony and the field's handles
    if (const base::DictValue* theme = dict->FindDict("theme")) {
      row.Set("theme", theme->Clone());
    }
    spaces.Append(std::move(row));
  }
  out.Set("spaces", std::move(spaces));
  out.Set("sponsorAttribution", std::string(core::sponsor_attribution()));
  // media.quality's choices (media/select.rs QUALITY_WORDS)
  static const base::NoDestructor<base::Value> kQualities(
      base::JSONReader::Read(std::string(core::media_qualities_json()), base::JSON_PARSE_RFC).value_or(base::Value()));
  out.Set("qualities", kQualities->Clone());
  out.Set("import", ProfileImport::Of(page.profile()).Status());
  out.Set("extensions", InstalledExtensions::Of(page.profile()).Status());
  // Picture in picture on switching away from a playing video: Chrome's own setting (its default), which Chrome's
  // auto-PiP tab helper reads.
  out.Set("autoPip", HostContentSettingsMapFactory::GetForProfile(page.profile())
                             ->GetDefaultContentSetting(ContentSettingsType::AUTO_PICTURE_IN_PICTURE) ==
                         CONTENT_SETTING_ALLOW);
  // Agents (MCP): the status of the store's switch, the relay's command and the agent apps here (agents::Info).
  const std::optional<bool> host = saved ? saved->FindBoolByDottedPath("agents.host") : std::nullopt;
  out.Set("mcp", agents::Info(host.value_or(false), saved ? saved->FindDict("mcp_apps") : nullptr));
  // The containers a Space may keep its tabs in (Brave's, as Helium ships them): none while Helium's flag
  // "helium-containers" is off (the service is made only with it), so Settings offers the flag instead.
  if (containers::ContainersService* service = ContainersServiceFactory::GetForProfile(page.profile())) {
    base::ListValue list;
    for (const containers::mojom::ContainerPtr& container : service->GetContainers()) {
      list.Append(base::DictValue().Set("id", container->id).Set("name", container->name));
    }
    out.Set("containers", std::move(list));
  }
  // Updates: Wubble's version and the updater in this run (update.rs Status), beside the switch (`update`).
  out.Set("wubbleVersion", std::string(core::wubble_version()));
  const base::Value* status = page.store() ? page.store()->FindByDottedPath("session.update") : nullptr;
  out.Set("updateStatus", status ? status->Clone() : base::Value());
  return base::Value(std::move(out));
}

constexpr Op kSettingsOps[] = {
    // {action}: a change of a setting, into the store; profile-wide, so no window. A setting the page gains is a row
    // of the list.
    {"settings.dispatch",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       static constexpr std::string_view kSettingsActions[] = {"SetAgents",   "SetAppearance", "SetPageTools", "SetSidebarMode",
                                                               "SetSleep",    "SetArchive",    "SetBoosting",  "SetSponsor",
                                                                "SetMedia",    "DeleteSpace",   "RenameSpace",  "SetSpaceIcon",
                                                                "SetSpaceTheme", "SetBrowse",   "ShowVideoSite", "SetRoutes",
                                                                "SetSpaceContainer",
                                                                // the Space colour editor (theme.rs Edit)
                                                                "EditSpaceTheme",
                                                                // Settings > Updates (update.rs)
                                                                "SetUpdates",  "CheckUpdates",  "GetUpdate",    "RestartToUpdate",
                                                                "SetWarnQuit",
                                                                "AgentAppAdd", "AgentAppRemove",
                                                                // Settings > Spaces' list editor: "+" (no window enters it)
                                                                "AddSpace"};
       ASSIGN_OR_RETURN(base::DictValue action, ActionOf(args, kSettingsActions));
       Store::Of(page.profile()).Dispatch(std::move(action));
       return base::Value();
     }},
    // Import: the page asks; the host finds, reads and writes (the status comes with the page's state). The store gets
    // Arc's sidebar from the host (Action::Import), never from the page. Searches the machine for sources again.
    {"import.detect",
     [](PageHandler& page, const base::DictValue&) -> Result {
       ProfileImport::Of(page.profile()).Detect();
       return base::Value();
     }},
    // {picker: "file" | "folder"}: Chrome's file chooser; what the pick holds joins the sources.
    {"import.choose",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* picker = args.FindString("picker");
       RETURN_IF_ERROR(ProfileImport::Of(page.profile()).Choose(picker ? *picker : "", page.contents()));
       return base::Value();
     }},
    // {source, items}: imports the items ("spaces", "bookmarks", "history", "passwords") the user chose of a listed
    // source (its id in the status' sources).
    {"import.run",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* source = args.FindString("source");
       const base::ListValue* items = args.FindList("items");
       if (!source || !items) {
         return base::unexpected("no source or items");
       }
       RETURN_IF_ERROR(ProfileImport::Of(page.profile()).Run(*source, *items, page.contents()));
       return base::Value();
     }},
    // Extensions: {id, on} for the switches; {id} for remove (Chrome's confirmation) and options; {picker: "file" |
    // "folder"} for an install. Chrome applies each at once; the list comes with the page's state.
    {"extensions.enable",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* id = args.FindString("id");
       RETURN_IF_ERROR(InstalledExtensions::Of(page.profile()).Enable(id ? *id : "", args.FindBool("on").value_or(false)));
       return base::Value();
     }},
    {"extensions.private",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* id = args.FindString("id");
       RETURN_IF_ERROR(InstalledExtensions::Of(page.profile()).Private(id ? *id : "", args.FindBool("on").value_or(false)));
       return base::Value();
     }},
    {"extensions.remove",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* id = args.FindString("id");
       RETURN_IF_ERROR(InstalledExtensions::Of(page.profile()).Remove(id ? *id : "", page.contents()));
       return base::Value();
     }},
    {"extensions.options",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* id = args.FindString("id");
       WubbleHostView* host = page.host();
       RETURN_IF_ERROR(InstalledExtensions::Of(page.profile()).Options(id ? *id : "", host ? host->browser() : nullptr));
       return base::Value();
     }},
    {"extensions.install",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       const std::string* picker = args.FindString("picker");
       RETURN_IF_ERROR(InstalledExtensions::Of(page.profile()).Install(picker ? *picker : "", page.contents()));
       return base::Value();
     }},
    // Settings > Downloads: Chrome's folder chooser for where saved media goes (media_folder.h); the pick is SetMedia.
    {"media.folder",
     [](PageHandler& page, const base::DictValue&) -> Result {
       MediaFolder::Of(page.profile()).Choose(page.contents());
       return base::Value();
     }},
    // {on}: picture in picture on switching away from a playing video, for every site (Chrome's default of its
    // setting; a site's own choice in Chrome's settings still wins). Off blocks it.
    {"pip.auto",
     [](PageHandler& page, const base::DictValue& args) -> Result {
       HostContentSettingsMapFactory::GetForProfile(page.profile())
           ->SetDefaultContentSetting(ContentSettingsType::AUTO_PICTURE_IN_PICTURE,
                                      args.FindBool("on").value_or(false) ? CONTENT_SETTING_ALLOW
                                                                          : CONTENT_SETTING_BLOCK);
       return base::Value();
     }},
};

constexpr Page kStartPage = {kStartHost, &StartState, kStartOps};
constexpr Page kSettingsPage = {kSettingsHost, &SettingsState, kSettingsOps,
                                [](PageHandler& page, base::RepeatingClosure changed) {
                                  std::vector<base::CallbackListSubscription> watched;
                                  watched.push_back(ProfileImport::Of(page.profile()).Subscribe(changed));
                                  watched.push_back(InstalledExtensions::Of(page.profile()).Subscribe(changed));
                                  watched.push_back(agents::Look(std::move(changed)));
                                  return watched;
                                }};

// Every page of ours in a tab is a row here.
constexpr const Page* kPages[] = {
    &kStartPage,     &kSettingsPage,  &kHistoryPage, &kArchivePage, &kBookmarksPage,
    &kDownloadsPage, &kPasswordsPage, &kTasksPage,   &kAgentsPage,
};

}  // namespace

std::unique_ptr<content::WebUIMessageHandler> PageHandlerFor(std::string_view host) {
  const Page* const* page = std::ranges::find(kPages, host, [](const Page* row) { return row->host; });
  return page == std::end(kPages) ? nullptr : std::make_unique<PageHandler>(**page);
}

}  // namespace wubble
