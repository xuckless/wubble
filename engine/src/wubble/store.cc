// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/store.h"

#include <algorithm>
#include <memory>
#include <string_view>
#include <utility>

#include "base/auto_reset.h"
#include "base/feature_list.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/logging.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "brave/browser/containers/container_specifier_utils.h"
#include "brave/components/containers/content/browser/storage_partition_utils.h"
#include "brave/components/containers/core/browser/container_specifier.h"
#include "brave/components/containers/core/common/features.h"
#include "chrome/browser/lifetime/application_lifetime.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/media/webrtc/media_capture_devices_dispatcher.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/resource_coordinator/lifecycle_unit_state.mojom.h"
#include "chrome/browser/resource_coordinator/tab_lifecycle_unit_external.h"
#include "chrome/browser/sessions/session_service.h"
#include "chrome/browser/sessions/session_service_factory.h"
#include "chrome/browser/tab_contents/tab_util.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/incognito_allowed_url.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "components/sessions/content/session_tab_helper.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/reload_type.h"
#include "content/public/browser/storage_partition_config.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/referrer.h"
#include "ui/base/base_window.h"
#include "ui/base/clipboard/clipboard_buffer.h"
#include "ui/base/clipboard/scoped_clipboard_writer.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "url/gurl.h"
#include "wubble/agent_apps.h"
#include "wubble/agents.h"
#include "wubble/autofill.h"
#include "wubble/boost.h"
#include "wubble/browse.h"
#include "wubble/find.h"
#include "wubble/extpanel.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/import.h"
#include "wubble/motion.h"
#include "wubble/offers.h"
#include "wubble/prompts.h"
#include "wubble/sheets.h"
#include "wubble/sites.h"
#include "wubble/sponsor.h"
#include "wubble/updates.h"
#include "wubble/page_tools.h"
#include "wubble/media.h"
#include "wubble/menus.h"
#include "wubble/video.h"

namespace wubble {

namespace {

const char kStoreKey[] = "wubble-store";
constexpr base::FilePath::CharType kFile[] = FILE_PATH_LITERAL("Wubble State");
// How long a Persist waits for more changes before the file is written (and at the latest when the profile goes).
constexpr base::TimeDelta kCommitInterval = base::Seconds(2);

// `tab` while it is in one of `profile`'s hosted windows: the store acts only on its own tabs, never on one of another
// profile, of incognito or of a window wubble does not draw (tab handles are process-wide).
tabs::TabInterface* Ours(Profile* profile, tabs::TabInterface* tab) {
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return browser && browser->GetProfile() == profile && WubbleHostView::ForBrowser(browser) ? tab : nullptr;
}

// The tab an effect names, while it lives in one of the store's windows (Ours).
tabs::TabInterface* TabOf(Profile* profile, const base::DictValue& effect) {
  const std::optional<int> id = effect.FindInt("tab");
  return Ours(profile, id ? tabs::TabHandle(*id).Get() : nullptr);
}

// The strip a tab is in, if any.
TabStripModel* StripOf(tabs::TabInterface* tab) {
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return browser ? browser->GetTabStripModel() : nullptr;
}

// The hosted window of `profile` an effect names.
WubbleHostView* HostOf(Profile* profile, const base::DictValue& effect) {
  const std::optional<int> id = effect.FindInt("window");
  WubbleHostView* host = id ? WubbleHostView::ForWindow(*id) : nullptr;
  return host && host->browser()->GetProfile() == profile ? host : nullptr;
}

// The store's transitions (action.rs Transition) as Chrome's: what the command bar opens counts as from the address
// bar (typed counts, shortcuts); a page Chrome opens by itself (a lazy row) does not; a drop on the shell is a link,
// as Chrome's tab strip opens drops, marked FROM_API (from outside the page) so kOpenable tells it from a page's link
// and a command bar's link stays Typed. The first row is the default.
struct TransitionRow {
  std::string_view name;
  ui::PageTransition core;
  uint32_t qualifiers;
};
constexpr TransitionRow kTransitions[] = {
    {"Typed", ui::PAGE_TRANSITION_TYPED, ui::PAGE_TRANSITION_FROM_ADDRESS_BAR},
    {"Generated", ui::PAGE_TRANSITION_GENERATED, ui::PAGE_TRANSITION_FROM_ADDRESS_BAR},
    {"Auto", ui::PAGE_TRANSITION_AUTO_TOPLEVEL, 0},
    {"Dropped", ui::PAGE_TRANSITION_LINK, ui::PAGE_TRANSITION_FROM_API},
};

// Whether `transition` is a drop on the shell (kTransitions' Dropped).
bool IsDrop(ui::PageTransition transition) {
  return ui::PageTransitionCoreTypeIs(transition, ui::PAGE_TRANSITION_LINK) &&
         (transition & ui::PAGE_TRANSITION_FROM_API);
}

// The schemes the store opens (Effect::OpenTab) or navigates to (Effect::Navigate), each with where it may come from:
// the command bar's Typed (an address Chrome's classifier read from what the user typed or picked) and Generated (a
// search), or Auto (a row's own page, what its tab showed: the store reopens its rows, Ctrl+Shift+T and pins). The
// executor is the edge every store URL passes, whatever put it into the store, so the rule is here, once; the host
// asks it too for a link another app hands over (as a Link, wubble.cc). Anything not here is never opened:
// javascript: (it would run in the page it targets), data:, blob:, view-source:, devtools: and the rest. A scheme the
// store may open is a new row.
// A drop on the shell (Dropped) is its own column: anything a page can drag, so never a browser page (chrome:,
// chrome-extension:), and a local file only from another app (Chrome's tab strip: a drop from a page navigates with the
// page as its initiator, which may not open file:, BrowserRootView::NavigateToDroppedUrls).
enum class Drop { kNever, kFromApp, kAny };
struct SchemeRow {
  std::string_view scheme;
  // The transitions (core types, as bits: Core) it may come by; 0: any but a drop.
  uint32_t only;
  Drop drop;
};
constexpr uint32_t Core(int transition) {
  return 1u << (transition & ~ui::PAGE_TRANSITION_QUALIFIER_MASK);
}
constexpr SchemeRow kOpenable[] = {
    {"https", 0, Drop::kAny}, {"http", 0, Drop::kAny}, {"chrome", 0, Drop::kNever},
    {"chrome-extension", 0, Drop::kNever}, {"about", 0, Drop::kNever},
    // A local file: typed (Chrome's classifier reads a typed path as file:), or a row of the store's own reopened (its
    // tab showed the file; imports take only http(s)), or dropped from another app. Never from a page, another app's
    // link or the shell's other opens.
    {"file", Core(ui::PAGE_TRANSITION_TYPED) | Core(ui::PAGE_TRANSITION_AUTO_TOPLEVEL), Drop::kFromApp},
};

const SchemeRow* OpenableRow(const GURL& url) {
  const auto* row =
      std::ranges::find_if(kOpenable, [&url](const SchemeRow& entry) { return url.SchemeIs(entry.scheme); });
  return url.is_valid() && row != std::end(kOpenable) ? row : nullptr;
}

// A tab's row (RowOf), on its WebContents.
struct Stamp : base::SupportsUserData::Data {
  explicit Stamp(std::string row) : row(std::move(row)) {}
  std::string row;
};

}  // namespace

std::optional<std::string> RowOf(content::WebContents* contents) {
  const auto* stamp = static_cast<Stamp*>(contents->GetUserData(kWubbleRowKey));
  return stamp ? std::optional(stamp->row) : std::nullopt;
}

void SetRowOf(content::WebContents* contents, std::string row) {
  contents->SetUserData(kWubbleRowKey, std::make_unique<Stamp>(std::move(row)));
}

std::string_view TransitionName(ui::PageTransition transition) {
  const auto* found = std::ranges::find_if(kTransitions, [transition](const TransitionRow& entry) {
    return ui::PageTransitionCoreTypeIs(transition, entry.core) &&
           ((transition ^ entry.qualifiers) & ui::PAGE_TRANSITION_FROM_API) == 0;
  });
  return (found == std::end(kTransitions) ? kTransitions[0] : *found).name;
}

ui::PageTransition TransitionOf(std::string_view name) {
  const auto* found = std::ranges::find(kTransitions, name, &TransitionRow::name);
  const TransitionRow& row = found == std::end(kTransitions) ? kTransitions[0] : *found;
  return ui::PageTransitionFromInt(row.core | row.qualifiers);
}

void StampRow(Profile* profile, tabs::TabInterface* tab, const std::string& row) {
  SetRowOf(tab->GetContents(), row);
  SessionService* session = SessionServiceFactory::GetForProfile(profile);
  if (BrowserWindowInterface* browser = tab->GetBrowserWindowInterface(); session && browser) {
    session->AddTabExtraData(browser->GetSessionID(), sessions::SessionTabHelper::IdForTab(tab->GetContents()),
                             kWubbleRowKey, row);
  }
}

base::expected<base::DictValue, std::string> ActionOf(const base::DictValue& args,
                                                      base::span<const std::string_view> page) {
  const base::DictValue* action = args.FindDict("action");
  const std::string* type = action ? action->FindString("type") : nullptr;
  if (!type) {
    return base::unexpected("no action");
  }
  if (std::ranges::find(page, *type) == page.end()) {
    LOG(WARNING) << "wubble: the page may not send " << type->substr(0, 32);
    return base::unexpected("not an action of this page");
  }
  return action->Clone();
}

bool Opens(const GURL& url, ui::PageTransition transition) {
  const SchemeRow* row = OpenableRow(url);
  if (!row || IsDrop(transition)) {
    // a drop from a page that may not open the scheme never became Dropped (Droppable)
    return row && row->drop != Drop::kNever;
  }
  return !row->only || (row->only & Core(transition));
}

bool Droppable(const GURL& url, bool from_page) {
  const SchemeRow* row = OpenableRow(url);
  return row && (row->drop == Drop::kAny || (row->drop == Drop::kFromApp && !from_page));
}

namespace {

// The URL an effect opens, with its transition, when the store opens it (Opens).
std::optional<std::pair<GURL, ui::PageTransition>> UrlOf(const base::DictValue& effect) {
  const std::string* url = effect.FindString("url");
  const std::string* name = effect.FindString("transition");
  const GURL gurl(url ? *url : std::string());
  const ui::PageTransition transition = TransitionOf(name ? *name : "");
  if (!Opens(gurl, transition)) {
    LOG(WARNING) << "wubble: the store does not open " << gurl.scheme() << ": URLs from " << (name ? *name : "?");
    return std::nullopt;
  }
  return std::pair(gurl, transition);
}

// The partition of the store's container `id` (a Space's: Brave's containers, behind Helium's flag
// "helium-containers"): none for the default partition (the empty id), nor while the flag is off or the container is
// gone, when the tab stays in the default one.
std::optional<content::StoragePartitionConfig> PartitionOf(Profile* profile, const std::string& id) {
  if (id.empty()) {
    return std::nullopt;
  }
  std::optional<content::StoragePartitionConfig> partition =
      containers::GetStoragePartitionConfigForContainerSpecifier(profile, containers::ContainerId(id));
  LOG_IF(WARNING, !partition) << "wubble: no container " << id.substr(0, 64) << " (Helium's containers flag is off, or "
                              << "it is gone): the default partition";
  return partition;
}

}  // namespace

std::string ContainerOf(content::WebContents* contents) {
  return base::FeatureList::IsEnabled(containers::features::kContainers)
             ? containers::GetContainerIdForWebContents(contents)
             : std::string();
}

double NowMs() {
  return (base::TimeTicks::Now() - base::TimeTicks()).InMilliseconds();
}

double WallMs() {
  return base::Time::Now().InMillisecondsSinceUnixEpoch();
}

const Store::EffectRow Store::kEffects[] = {
    // {request, window, url, container, host, active, transition}: Chrome answers with the tab it inserts (TabOpened
    // {request}), else the store hears OpenFailed, so the row can open again. A row's tab opens in the window's strip;
    // a little window's in a new little window, shown with it. (A peek's is a link's tab Chrome opened: OpenPeek.)
    {"OpenTab",
     [](Store& store, const base::DictValue& effect) {
       struct HostRow {
         std::string_view name;
         BrowserWindowInterface* (*browser)(WubbleHostView& host);
         bool show;
       };
       static constexpr HostRow kHosts[] = {
           {"Window", [](WubbleHostView& host) { return host.browser(); }, false},
           {"LittleWindow", &WubbleHostView::OpenLittle, true},
       };
       WubbleHostView* host = HostOf(store.profile_, effect);
       const auto url = UrlOf(effect);
       const std::string* where = effect.FindString("host");
       const auto* row = where ? std::ranges::find(kHosts, *where, &HostRow::name) : std::end(kHosts);
       const std::string* container = effect.FindString("container");
       const std::optional<double> request = effect.FindDouble("request");
       content::WebContents* opened = nullptr;
       if (host && host->kind() == WubbleHostView::Kind::kWindow && url && row != std::end(kHosts)) {
         NavigateParams params(row->browser(*host), url->first, url->second);
         params.storage_partition_config = PartitionOf(store.profile_, container ? *container : std::string());
         params.disposition = effect.FindBool("active").value_or(true) ? WindowOpenDisposition::kNewForegroundTab
                                                                        : WindowOpenDisposition::kNewBackgroundTab;
         if (row->show) {
           params.window_action = NavigateParams::WindowAction::kShowWindow;
         }
         base::AutoReset<std::optional<double>> opening(&store.opening_, request);
         Navigate(&params);
         opened = params.navigated_or_inserted_contents;
       }
       // Answered only by a tab in one of the store's windows (TabOpened); Chrome may also put it elsewhere: in another
       // profile's window (a page a private window does not show, which Chrome opens in a normal one) its row goes.
       tabs::TabInterface* tab = opened ? tabs::TabInterface::MaybeGetFromContents(opened) : nullptr;
       if (request && !Ours(store.profile_, tab)) {
         BrowserWindowInterface* went = tab ? tab->GetBrowserWindowInterface() : nullptr;
         const bool elsewhere = went && went->GetProfile() != store.profile_;
         store.Dispatch(Action(elsewhere ? "OpenedElsewhere" : "OpenFailed").Set("request", *request));
       }
     }},
    {"ActivateTab",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (TabStripModel* strip = StripOf(tab)) {
         strip->ActivateTabAt(strip->GetIndexOfTab(tab));
       }
     }},
    // {tab, row}: into the tab's session data, so Chrome's session restore brings the tab back as this row.
    {"StampRow",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<double> row = effect.FindDouble("row");
       if (tab && row) {
         StampRow(store.profile_, tab, base::NumberToString(static_cast<int64_t>(*row)));
       }
     }},
    // {tab, cmd}: a control of the video controls on the tab's main video (//wubble/video.h).
    {"PlayerCommand",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const base::Value* cmd = effect.Find("cmd");
       if (tab && cmd) {
         PageVideo::Command(tab->GetContents(), *cmd);
       }
     }},
    // {scripts: [css, js]}: every new document starts with them (//wubble/boost.h).
    {"PageScripts",
     [](Store& store, const base::DictValue& effect) {
       const base::ListValue* scripts = effect.FindList("scripts");
       const std::string* css = scripts && scripts->size() == 2 ? (*scripts)[0].GetIfString() : nullptr;
       const std::string* js = scripts && scripts->size() == 2 ? (*scripts)[1].GetIfString() : nullptr;
       if (css && js) {
         boost::SetPageScripts(store.profile_, *css, *js);
       }
     }},
    // {tab, css}: the Boost editor's preview, or the stored Boosts' CSS again.
    {"BoostCss",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::string* css = effect.FindString("css");
       if (tab && css) {
         boost::ShowCss(tab->GetContents(), *css);
       }
     }},
    // {tab, css}: the tab's document's selection tint (theme.rs follow), in the page kit's "tint" sheet.
    {"SelectionTint",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::string* css = effect.FindString("css");
       if (tab && css) {
         boost::ShowCss(tab->GetContents(), *css, "tint");
       }
     }},
    // {tab, on}: the element picker; it answers with BoostZapped.
    {"Zap",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (tab) {
         boost::Zap(store.profile_, tab->GetContents(), *effect.FindInt("tab"), effect.FindBool("on").value_or(false));
       }
     }},
    // {tab, offset}: the page goes back or forward in its history (a history menu's pick), when Chrome has the entry.
    {"GoToOffset",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<int> offset = effect.FindInt("offset");
       if (tab && offset && tab->GetContents()->GetController().GetEntryAtOffset(*offset)) {
         tab->GetContents()->GetController().GoToOffset(*offset);
       }
     }},
    // {tab, text, forward}: find in page: search the page for the text (//wubble/find.h); it answers with FindResult.
    {"FindStart",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::string* text = effect.FindString("text");
       if (tab && text) {
         find::Start(store.profile_, *effect.FindInt("tab"), tab->GetContents(), *text,
                     effect.FindBool("forward").value_or(true));
       }
     }},
    // {tab, clear}: the search of the page ends.
    {"FindStop",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         find::Stop(tab->GetContents(), effect.FindBool("clear").value_or(false));
       }
     }},
    // {window}: the find bar asked for again: its field takes the keys.
    {"FindFocus",
     [](Store& store, const base::DictValue& effect) {
       if (WubbleHostView* host = HostOf(store.profile_, effect)) {
         host->FocusOverlay();
       }
     }},
    // {tab}: load the page again (a Boost changed, the tab menu's Reload).
    {"Reload",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         tab->GetContents()->GetController().Reload(content::ReloadType::NORMAL, /*check_for_repost=*/true);
       }
     }},
    // {tab, video, url}: SponsorBlock, while its setting is on; it answers with SponsorFound (//wubble/sponsor.h).
    {"SponsorLookup",
     [](Store& store, const base::DictValue& effect) {
       const std::string* video = effect.FindString("video");
       const std::string* url = effect.FindString("url");
       if (TabOf(store.profile_, effect) && video && url) {
         sponsor::Lookup(store.profile_, *effect.FindInt("tab"), *video, GURL(*url));
       } else if (video) {
         // the tab is gone or in transit: answer empty (as Lookup does on refusal), or the
         // store's entry sits in Asked forever — it only emits this effect on insert
         if (const std::optional<int> tab = effect.FindInt("tab")) {
           store.Dispatch(Action("SponsorFound").Set("tab", *tab).Set("video", *video).Set("body", base::Value()));
         }
       }
     }},
    // {tab, jumps: [[id, from, to], ...]}: the ranges the page's videos skip; each jump taken is SponsorSkipped.
    {"Jumps",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const base::ListValue* jumps = effect.FindList("jumps");
       if (tab && jumps) {
         boost::Jumps(store.profile_, tab->GetContents(), *effect.FindInt("tab"), *jumps);
       }
     }},
    {"Pip",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<int> id = effect.FindInt("tab");
       // the video's box as the store last published it (video.rs Overlay::Video)
       const base::DictValue* rect =
           id && store.state().is_dict()
               ? store.state().GetDict().FindDictByDottedPath(
                     base::StrCat({"session.videos.", base::NumberToString(*id), ".overlay.Video.video.rect"}))
               : nullptr;
       if (tab) {
         PageVideo::Pip(tab->GetContents(), rect);
       }
     }},
    {"CloseTab",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (TabStripModel* strip = StripOf(tab)) {
         strip->CloseWebContentsAt(strip->GetIndexOfTab(tab), TabCloseTypes::CLOSE_CREATE_HISTORICAL_TAB);
       }
     }},
    // {window}: Chrome's own Ctrl+W, on its active tab (the store had no row to close).
    {"CloseActiveTab",
     [](Store& store, const base::DictValue& effect) {
       WubbleHostView* host = HostOf(store.profile_, effect);
       TabStripModel* strip = host ? host->browser()->GetTabStripModel() : nullptr;
       if (strip && strip->active_index() != TabStripModel::kNoTab) {
         strip->CloseWebContentsAt(strip->active_index(),
                                   TabCloseTypes::CLOSE_USER_GESTURE | TabCloseTypes::CLOSE_CREATE_HISTORICAL_TAB);
       }
     }},
    {"Navigate",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const auto url = UrlOf(effect);
       if (!tab || !url) {
         return;
       }
       // A page a private window never shows (wubble's Settings and list pages: g_wubble_normal_page; Chrome's own
       // Settings and History) goes through Chrome's navigator, which opens it in a normal window, as a new tab's
       // does (OpenTab); the private tab keeps its page.
       if (store.profile_->IsOffTheRecord() && !IsURLAllowedInIncognito(url->first)) {
         NavigateParams elsewhere(tab->GetBrowserWindowInterface(), url->first, url->second);
         elsewhere.disposition = WindowOpenDisposition::kNewForegroundTab;
         Navigate(&elsewhere);
         return;
       }
       content::NavigationController::LoadURLParams params(url->first);
       params.transition_type = url->second;
       tab->GetContents()->GetController().LoadURLWithParams(params);
     }},
    // {tab, window}: an expanded peek's or a little window's tab joins the window's strip (a peek's is in it already);
    // a tab from a little window brings the window to the front.
    {"MoveTab",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       WubbleHostView* host = HostOf(store.profile_, effect);
       TabStripModel* from = StripOf(tab);
       if (!from || !host || host->kind() != WubbleHostView::Kind::kWindow ||
           from == host->browser()->GetTabStripModel()) {
         return;
       }
       TabStripModel* to = host->browser()->GetTabStripModel();
       to->InsertDetachedTabAt(to->count(), from->DetachTabAtForInsertion(from->GetIndexOfTab(tab)),
                               AddTabTypes::ADD_ACTIVE);
       host->browser()->GetWindow()->Activate();
     }},
    // {window, tabs}: the strip starts with these tabs, in this order (the sidebar's); other tabs follow. Chrome's
    // session keeps the active tab's index only when the active tab changes, so it is told again after the moves: a
    // restart then restores the tab the window showed (and with it the space).
    {"OrderTabs",
     [](Store& store, const base::DictValue& effect) {
       WubbleHostView* host = HostOf(store.profile_, effect);
       const base::ListValue* tabs = effect.FindList("tabs");
       if (!host || !tabs) {
         return;
       }
       TabStripModel* strip = host->browser()->GetTabStripModel();
       int to = 0;
       for (const base::Value& id : *tabs) {
         const int index = id.is_int() ? strip->GetIndexOfTab(tabs::TabHandle(id.GetInt()).Get()) : TabStripModel::kNoTab;
         if (index == TabStripModel::kNoTab) {
           // In another window: only with more windows than spaces, not moved yet.
           continue;
         }
         if (index != to) {
           strip->MoveWebContentsAt(index, to, /*select_after_move=*/false);
         }
         ++to;
       }
       if (SessionService* session = SessionServiceFactory::GetForProfileIfExisting(store.profile_);
           session && strip->active_index() != TabStripModel::kNoTab) {
         session->SetSelectedTabInWindow(host->browser()->GetSessionID(), strip->active_index());
       }
     }},
    // {tab, container}: the tab's page loads again in the container's partition. A page cannot change partition, so new
    // contents take the tab's place as Chrome's discard does (tab_lifecycle_unit.cc DiscardTab: the tab, its handle and
    // the row's stamp stay, the host watches the new contents); the page's back and forward history stays behind.
    {"SetPartition",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       TabStripModel* strip = StripOf(tab);
       const std::string* id = effect.FindString("container");
       if (!strip || !id || ContainerOf(tab->GetContents()) == *id) {
         return;
       }
       std::optional<content::StoragePartitionConfig> partition = PartitionOf(store.profile_, *id);
       if (!id->empty() && !partition) {
         return;
       }
       content::WebContents* old = tab->GetContents();
       const GURL url = old->GetVisibleURL();
       content::WebContents::CreateParams params(store.profile_,
                                                 tab_util::GetSiteInstanceForNewTab(store.profile_, url, partition));
       params.initially_hidden = old->GetVisibility() == content::Visibility::HIDDEN;
       std::unique_ptr<content::WebContents> fresh = content::WebContents::Create(params);
       fresh->GetController().LoadURL(url, content::Referrer(), ui::PAGE_TRANSITION_AUTO_TOPLEVEL, std::string());
       strip->DiscardWebContents(old, std::move(fresh));
     }},
    {"Freeze",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       // A visible page is never frozen (WebContents::SetPageFrozen); showing one thaws it.
       if (tab && tab->GetContents()->GetVisibility() != content::Visibility::VISIBLE) {
         tab->GetContents()->SetPageFrozen(true);
       }
     }},
    {"Unfreeze",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         tab->GetContents()->SetPageFrozen(false);
       }
     }},
    // As Helium's Hibernate does (hibernate-tab-context-menu.patch), through the tab's lifecycle unit.
    {"Discard",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       auto* unit = tab ? resource_coordinator::TabLifecycleUnitExternal::FromWebContents(tab->GetContents()) : nullptr;
       if (unit) {
         unit->DiscardTab(::mojom::LifecycleUnitDiscardReason::EXTERNAL);
       }
     }},
    // {window, surface, step}: TOP's steps (Show, Glass, ClearGlass, Hide).
    {"Overlay",
     [](Store& store, const base::DictValue& effect) {
       WubbleHostView* host = HostOf(store.profile_, effect);
       const std::string* surface = effect.FindString("surface");
       const std::string* step = effect.FindString("step");
       if (host && surface && step) {
         host->Overlay(*surface, *step);
       }
     }},
    // {window, id}: the pane's close button: Chrome closes its side panel (it reports the entry hidden: Action::ExtPanel).
    {"CloseExtPanel",
     [](Store& store, const base::DictValue& effect) {
       if (WubbleHostView* host = HostOf(store.profile_, effect)) {
         ExtPanes::Close(host->browser());
       }
     }},
    // {tab, leave}: the DevTools pane's close or undock button: Chrome closes the tab's docked DevTools or moves it to
    // its own window (and reports the docking gone: Action::DevTools).
    {"LeaveDevTools",
     [](Store& store, const base::DictValue& effect) {
       const std::string* leave = effect.FindString("leave");
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect); tab && leave) {
         ExtPanes::Leave(tab->GetContents(), *leave == "Undock");
       }
     }},
    // {on}: agent sessions, while the setting is on (//wubble/agents.h).
    {"Hosting",
     [](Store& store, const base::DictValue& effect) {
       agents::SetHosting(store.profile_, effect.FindBool("on").value_or(false));
     }},
    // {}: the kill switch, every agent app's connection ends (//wubble/agents.h).
    {"StopAgents", [](Store&, const base::DictValue&) { agents::Stop(); }},
    // {moment, only, added, left_out}: wubble's entry in the agent apps' MCP files (//wubble/agent_apps.h).
    {"McpApps", [](Store& store, const base::DictValue& effect) { agent_apps::Apply(store.profile_, effect); }},
    // {ask, allow, login}: the user's answer to an agent app's connection or fill (login: the saved login it may use).
    {"AnswerAgent",
     [](Store&, const base::DictValue& effect) {
       const std::optional<int> login = effect.FindInt("login");
       agents::Answer(static_cast<int64_t>(effect.FindDouble("ask").value_or(0)),
                      effect.FindBool("allow").value_or(false),
                      login && *login >= 0 ? std::optional<size_t>(*login) : std::nullopt);
     }},
    // {ask, allow}: the user's answer to a page's question in the sheet (//wubble/sheets.h).
    {"AnswerSheet",
     [](Store&, const base::DictValue& effect) {
       sheets::Answer(static_cast<int64_t>(effect.FindDouble("ask").value_or(0)), effect.FindBool("allow").value_or(false));
     }},
    // {tab, muted}: the page's sound (sitesound.rs: the store keeps why).
    {"SetMuted",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         tab->GetContents()->SetAudioMuted(effect.FindBool("muted").value_or(false));
       }
     }},
    // {site, muted}: Chrome's SOUND exception for the site follows the store's muted list (//wubble/sites.h).
    {"SiteSound",
     [](Store& store, const base::DictValue& effect) {
       const std::string* site = effect.FindString("site");
       if (site) {
         MuteSite(store.profile_, *site, effect.FindBool("muted").value_or(false));
       }
     }},
    // {}: the quit key, past the warning (quit.rs): Chrome's Exit.
    {"Quit", [](Store&, const base::DictValue&) { chrome::AttemptUserExit(); }},
    // {window}: the downloads button pulses once (download_notice.rs): the shell's `downloads.pulse`.
    {"DownloadsPulse",
     [](Store& store, const base::DictValue& effect) {
       if (WubbleHostView* host = HostOf(store.profile_, effect)) {
         host->Emit("downloads.pulse", base::Value());
       }
     }},
    // {origin, id, pick}: the user's answer to a question of Chrome's in the toast (//wubble/offers.h): the crash
    // bubble's restore, an infobar's button, else its dismissal.
    {"AnswerOffer",
     [](Store&, const base::DictValue& effect) {
       const std::string* origin = effect.FindString("origin");
       const std::string* pick = effect.FindString("pick");
       if (origin && pick) {
         offers::Answer(*origin, effect.FindInt("id").value_or(0), *pick);
       }
     }},
    // {text}: the tab menu's Copy Link.
    {"Clipboard",
     [](Store&, const base::DictValue& effect) {
       const std::string* text = effect.FindString("text");
       if (text) {
         ui::ScopedClipboardWriter(ui::ClipboardBuffer::kCopyPaste).WriteText(base::UTF8ToUTF16(*text));
       }
     }},
    // The page tools (//wubble/page_tools.h): {tab, call} scripts in the tab's page, {tab, ...} on it, {window, tab, ...}
    // the window's screenshot of it, {tabs} their themes.
    {"ReaderScript",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (const base::Value* call = effect.Find("call"); tab && call) {
         PageTools::Script("ReaderScript", tab->GetContents(), tab->GetHandle().raw_value(), *call);
       }
     }},
    {"HintScript",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (const base::Value* call = effect.Find("call"); tab && call) {
         PageTools::Script("HintScript", tab->GetContents(), tab->GetHandle().raw_value(), *call);
       }
     }},
    {"HintClick",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         PageTools::Click(tab->GetContents(), effect.FindDouble("x").value_or(0), effect.FindDouble("y").value_or(0));
       }
     }},
    {"OpenLink",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       if (const std::string* url = effect.FindString("url"); tab && url) {
         PageTools::OpenLink(tab->GetContents(), *url);
       }
     }},
    // A tab gone meanwhile: the store hears the capture failed, so the window's screenshot is free again.
    {"Capture",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<int> window = effect.FindInt("window");
       const base::Value* capture = effect.Find("capture");
       if (tab && window && capture) {
         PageTools::Capture(tab->GetContents(), *window, tab->GetHandle().raw_value(), *capture);
       } else if (window && effect.FindInt("tab")) {
         store.Dispatch(Action("Shot")
                            .Set("window", *window)
                            .Set("tab", *effect.FindInt("tab"))
                            .Set("event", "SendFailed")
                            .Set("now", NowMs()));
       }
     }},
    // The image is the window's: saved even when its page went meanwhile (named without a title then).
    {"SaveShot",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<int> window = effect.FindInt("window");
       const std::optional<int> id = effect.FindInt("tab");
       const std::string* output = effect.FindString("output");
       if (window && id && output) {
         PageTools::Save(store.profile_, tab ? tab->GetContents()->GetTitle() : std::u16string(), *window, *id, *output);
       }
     }},
    // {tab}: the colour of the tab's page, answered with Action::PageColour (theme.rs page_loaded).
    {"SamplePageColour",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         PageTools::SampleColour(tab->GetContents(), tab->GetHandle().raw_value());
       }
     }},
    {"PageTheme",
     [](Store& store, const base::DictValue& effect) {
       const base::ListValue* tabs = effect.FindList("tabs");
       if (!tabs) {
         return;
       }
       for (const base::Value& id : *tabs) {
         tabs::TabInterface* tab = id.is_int() ? Ours(store.profile_, tabs::TabHandle(id.GetInt()).Get()) : nullptr;
         if (tab) {
           PageTools::Retheme(tab->GetContents());
         }
       }
     }},
    // {tab, prompt, call}: Chrome's call on the tab's permission prompt, while Chrome has it (//wubble/prompts.h).
    {"Permission",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::optional<int> prompt = effect.FindInt("prompt");
       const std::string* call = effect.FindString("call");
       if (tab && prompt && call) {
         CallPermission(tab, *prompt, *call);
       }
     }},
    // {tab, act}: the site menu's act on the tab's page (//wubble/prompts.h).
    {"SiteAct",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       const std::string* act = effect.FindString("act");
       if (tab && act) {
         RunSiteAct(tab, *act);
       }
     }},
    {"Persist",
     [](Store& store, const base::DictValue&) {
       if (store.writer_) {
         store.writer_->ScheduleWrite(&store);
       }
     }},
    // {media}: the media downloader's fetches, files and joins (//wubble/media.h).
    {"Media",
     [](Store& store, const base::DictValue& effect) {
       if (const base::DictValue* media = effect.FindDict("media")) {
         MediaHost::Of(store.profile_).Run(*media);
       }
     }},
    // {days}: history older than that goes (prefs.rs history_days).
    {"ExpireHistory",
     [](Store& store, const base::DictValue& effect) {
       if (const std::optional<int> days = effect.FindInt("days")) {
         browse::ExpireHistory(store.profile_, *days);
       }
     }},
    // {window, menu, item}: Chrome's menu answered (//wubble/menus.h).
    {"ChromeMenuDone", [](Store&, const base::DictValue& effect) { ChromeMenuDone(effect); }},
    // {source, report}: the import waiting for its Action::Import hears what the store added.
    {"Imported", [](Store& store, const base::DictValue& effect) { ProfileImport::Of(store.profile_).Imported(effect); }},
    // {url}: the update manifest, while Settings' switch is on; it answers with UpdateManifest (//wubble/updates.h).
    {"FetchUpdates",
     [](Store& store, const base::DictValue& effect) {
       if (const std::string* url = effect.FindString("url")) {
         updates::Fetch(store.profile_, GURL(*url));
       }
     }},
    // Restart into the program on disk (Settings' or the toast's Restart, once it was replaced).
    {"Relaunch", [](Store&, const base::DictValue&) { updates::Relaunch(); }},
    // {tab}: a row dragged out of the window, or the tab menu's Move to New Window: Chrome moves the row's tab into a
    // new window (its tab strip's own Move Tab to New Window), which shows the Space the store put the row in
    // (WindowOpened, then TabMoved). {tab: null}, a row without a tab: a new window, whose start page gives way to the
    // row (StartPage).
    {"NewWindow",
     [](Store& store, const base::DictValue& effect) {
       tabs::TabInterface* tab = TabOf(store.profile_, effect);
       TabStripModel* strip = StripOf(tab);
       if (!strip) {
         chrome::NewEmptyWindow(store.profile_, /*should_trigger_session_restore=*/false);
         return;
       }
       chrome::MoveTabsToNewWindow(tab->GetBrowserWindowInterface(), {strip->GetIndexOfTab(tab)});
     }},
    // Password autofill (autofill.rs, //wubble/autofill.h): {window, popup, command} to Chrome's popup; {window, prompt,
    // answer} to its offer to save; {tab}: its dropdown on the page's login form (the key chip).
    {"Autofill", [](Store& store, const base::DictValue& effect) { RunAutofill(store.profile_, effect); }},
    {"PasswordAnswer", [](Store&, const base::DictValue& effect) { AnswerPassword(effect); }},
    {"ShowLogins",
     [](Store& store, const base::DictValue& effect) {
       if (tabs::TabInterface* tab = TabOf(store.profile_, effect)) {
         ShowLogins(tab->GetContents());
       }
     }},
};

// static
Store* Store::Find(Profile* profile) {
  return static_cast<Store*>(profile->GetUserData(kStoreKey));
}

// static
Store& Store::Of(Profile* profile) {
  if (auto* store = static_cast<Store*>(profile->GetUserData(kStoreKey))) {
    return *store;
  }
  auto owned = std::make_unique<Store>(profile);
  Store& store = *owned;
  profile->SetUserData(kStoreKey, std::move(owned));
  return store;
}

Store::Store(Profile* profile)
    : profile_(profile),
      file_runner_(base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskShutdownBehavior::BLOCK_SHUTDOWN})),
      core_(core::new_store()),
      indicator_(MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator()) {
  indicator_->AddObserver(this);
  // queued until the file is read, as every action
  muted_sites_ = std::make_unique<MutedSites>(profile, this);
  // A private window's store: no file, read or written; it starts once its profile's store has its settings.
  if (profile->IsOffTheRecord()) {
    parent_ = &Of(profile->GetOriginalProfile());
    following_ = parent_->Subscribe(base::BindRepeating(&Store::Follow, base::Unretained(this)));
    Follow();
    return;
  }
  writer_.emplace(profile->GetPath().Append(kFile), file_runner_, kCommitInterval);
  // A session's end (logout, shutdown, a SIGTERM: chrome::SessionEnding) ends the process with the profile still
  // alive, so ~Store never runs: the file is written there and then, as Chrome commits its prefs (blocking is allowed
  // in SessionEnding). Any other quit destroys the profile, and ~Store writes.
  ending_ = chrome::AddClosingAllBrowsersCallback(base::BindRepeating(
      [](Store* store, bool closing) {
        if (closing && store->phase_ != Phase::kLoading &&
            browser_shutdown::GetShutdownType() == browser_shutdown::ShutdownType::kEndSession) {
          base::ImportantFileWriter::WriteFileAtomically(store->writer_->path(),
                                                         std::string(store->core_->saved_json()));
        }
      },
      base::Unretained(this)));
  // The writer's sequence: reads, the .bad move and writes run in order.
  file_runner_->PostTaskAndReplyWithResult(
      FROM_HERE,
      base::BindOnce(
          [](const base::FilePath& path) -> std::optional<std::string> {
            std::string saved;
            return base::ReadFileToString(path, &saved) ? std::optional(std::move(saved)) : std::nullopt;
          },
          writer_->path()),
      base::BindOnce(&Store::Loaded, weak_factory_.GetWeakPtr()));
}

Store::~Store() {
  indicator_->RemoveObserver(this);
  agents::SetHosting(profile_, false);
  // The last write takes what is not worth a write of its own (a tab's title); never before the file is read.
  if (writer_ && phase_ != Phase::kLoading) {
    writer_->WriteNow(std::string(core_->saved_json()));
  }
}

void Store::Dispatch(base::DictValue action) {
  Enqueue(base::WriteJson(action).value_or("{}"));
}

void Store::Enqueue(std::string action) {
  queue_.push_back(std::move(action));
  // Never inline: Chrome reports into here from inside its tab strip's notifications, which hold the strip's
  // ReentrancyCheck, and effects (OrderTabs, ActivateTab, CloseTab) change the strip. One task runs the queue.
  if (phase_ == Phase::kIdle) {
    phase_ = Phase::kPosted;
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Store::Run, weak_factory_.GetWeakPtr()));
  }
}

void Store::Loaded(std::optional<std::string> saved) {
  // A file that does not load is kept aside, and the store starts afresh (it writes the file anew on a change).
  if (saved && !core_->load(Bytes(*saved))) {
    LOG(WARNING) << "wubble: " << writer_->path() << " does not load; kept as .bad";
    file_runner_->PostTask(FROM_HERE, base::BindOnce(base::IgnoreResult(&base::Move), writer_->path(),
                                                     writer_->path().AddExtensionASCII("bad")));
  }
  // The store hears the time before anything else: the archive stamps and schedules from it.
  queue_.push_front(base::WriteJson(Action("Tick").Set("now", NowMs()).Set("wall", WallMs())).value_or("{}"));
  Run();
}

void Store::Follow() {
  // Its profile's store still reads its file: its defaults are not the settings.
  if (parent_->state().is_none()) {
    return;
  }
  std::string saved(parent_->core_->saved_json());
  if (saved == followed_) {
    return;
  }
  const bool first = followed_.empty();
  // the core's own document, as it wrote it (queue_)
  Enqueue(R"({"type":"Private","parent":)" + saved + "}");
  followed_ = std::move(saved);
  // The first is what the store waited for: it runs, in a task of its own (this may be inside the profile's store's
  // Run).
  if (first) {
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Store::Loaded, weak_factory_.GetWeakPtr(), std::optional<std::string>()));
  }
}

void Store::Run() {
  phase_ = Phase::kRunning;
  bool changed = false;
  const auto publish = [this, &changed] {
    std::string state(core_->state_json());
    if (state != published_) {
      published_ = std::move(state);
      state_ = base::JSONReader::Read(published_, base::JSON_PARSE_RFC).value_or(base::Value());
      changed = true;
    }
  };
  while (!queue_.empty()) {
    const std::string action = std::move(queue_.front());
    queue_.pop_front();
    const std::optional<base::Value> effects =
        base::JSONReader::Read(std::string(core_->reduce(Bytes(action))), base::JSON_PARSE_RFC);
    if (!effects || !effects->is_list()) {
      LOG(ERROR) << "wubble: the store does not know " << action;
      continue;
    }
    // The state before the effects: their host reads it (the overlay's phase).
    if (!effects->GetList().empty()) {
      publish();
    }
    for (const base::Value& effect : effects->GetList()) {
      const std::string* type = effect.is_dict() ? effect.GetDict().FindString("type") : nullptr;
      const auto* row = type ? std::ranges::find(kEffects, *type, &EffectRow::type) : std::end(kEffects);
      if (row == std::end(kEffects)) {
        LOG(ERROR) << "wubble: no executor for an effect " << effect.DebugString();
        continue;
      }
      row->run(*this, effect.GetDict());
    }
  }
  publish();
  phase_ = Phase::kIdle;
  if (changed) {
    motion::g_calm = state_.is_dict() && state_.GetDict().FindBoolByDottedPath("saved.appearance.calm").value_or(false);
    for (WubbleHostView* host : WubbleHostView::ForProfile(profile_)) {
      host->StateChanged();
    }
    listeners_.Notify();
  }
  Schedule();
}

void Store::Schedule() {
  const int64_t deadline = core_->next_deadline();
  if (deadline == deadline_) {
    return;
  }
  deadline_ = deadline;
  if (deadline < 0) {
    tick_.Stop();
    return;
  }
  const auto tick = [](Store* store) {
    // Fired: whatever the tick changes, the next one is scheduled afresh.
    store->deadline_ = -1;
    store->Dispatch(Action("Tick").Set("now", NowMs()).Set("wall", WallMs()));
  };
  tick_.Start(FROM_HERE, base::Milliseconds(std::max(0.0, deadline - NowMs())),
              base::BindOnce(tick, base::Unretained(this)));
}

std::optional<std::string> Store::SerializeData() {
  return std::string(core_->saved_json());
}

void Store::OnIsCapturingVideoChanged(content::WebContents* contents, bool) {
  Capture(contents);
}
void Store::OnIsCapturingAudioChanged(content::WebContents* contents, bool) {
  Capture(contents);
}
void Store::OnIsBeingMirroredChanged(content::WebContents* contents, bool) {
  Capture(contents);
}
void Store::OnIsCapturingWindowChanged(content::WebContents* contents, bool) {
  Capture(contents);
}
void Store::OnIsCapturingDisplayChanged(content::WebContents* contents, bool) {
  Capture(contents);
}

void Store::Capture(content::WebContents* contents) {
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(contents);
  if (!tab || Profile::FromBrowserContext(contents->GetBrowserContext()) != profile_) {
    return;
  }
  const bool on = indicator_->IsCapturingUserMedia(contents) || indicator_->IsBeingMirrored(contents) ||
                  indicator_->IsCapturingWindow(contents) || indicator_->IsCapturingDisplay(contents);
  Dispatch(Action("TabBusy").Set("tab", tab->GetHandle().raw_value()).Set("reason", "Capture").Set("on", on));
}

}  // namespace wubble
