// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_host.cc (HostRegistry,
// StartLinuxHost, the g_ardia_linux_borderless_frame hook), Copyright 2026 Mantra Patel, Apache-2.0.

#include "wubble/wubble.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/location.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/task/single_thread_task_runner.h"
#include "build/build_config.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/prefs/session_startup_pref.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/profiles/profile_manager_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_collection_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "chrome/browser/ui/startup/startup_tab.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "chrome/browser/ui/views/frame/browser_widget.h"
#include "chrome/common/chrome_switches.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/page_navigator.h"
#include "third_party/blink/public/mojom/frame/triggering_event_info.mojom-shared.h"
#include "ui/base/window_open_disposition.h"
#include "ui/views/widget/widget.h"
#include "wubble/agents.h"
#include "wubble/autofill.h"
#include "wubble/autoscroll.h"
#include "wubble/notices.h"
#include "wubble/busy.h"
#include "wubble/media.h"
#include "wubble/browse.h"
#include "wubble/menus.h"
#include "extensions/common/extension.h"
#include "ui/views/view.h"
#include "wubble/extpanel.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/page_tools.h"
#include "wubble/pages.h"
#include "wubble/prompts.h"
#include "wubble/sheets.h"
#include "wubble/store.h"
#include "wubble/webui.h"

#if BUILDFLAG(IS_LINUX)
#include "base/nix/xdg_util.h"
#endif

namespace wubble {

namespace {

// Runs the same binary as stock Helium: no hooks, no host (the benchmark's A/B).
constexpr char kStockSwitch[] = "wubble-stock";
// --wubble-shell-dir=PATH: chrome://wubble serves the shell from PATH (shell/dist, the shell package's build) instead
// of the copy embedded in the binary, so a shell change needs only its build and a reload.
constexpr char kShellDirSwitch[] = "wubble-shell-dir";

// tokens.ts radius.window.
constexpr float kWindowRadius = 21;

// A hosted profile's defaults, as the defaults of Chrome's own prefs, so a choice the user (or a policy) made still
// wins. Each is a row.
struct Default {
  const char* pref;
  base::Value (*value)();
};
constexpr Default kDefaults[] = {
    // It continues where it left off (Chrome's session restore, which brings its tabs back with their rows).
    {prefs::kRestoreOnStartup, [] { return base::Value(SessionStartupPref::kPrefValueLast); }},
    // Its new tab page is wubble's start page: Chrome's own override of the new tab page (the NewTabPageLocation
    // policy's pref, which HandleNewTabPageLocationOverride reads), so chrome://newtab opens it and the store's new
    // rows stay chrome://newtab. Chrome ignores it off the record: a private window's is g_wubble_private_new_tab.
    {prefs::kNewTabPageLocationOverride, [] { return base::Value(kStartUrl); }},
};

void SetDefaults(Profile* profile) {
  if (profile->IsOffTheRecord()) {
    return;
  }
  for (const Default& row : kDefaults) {
    profile->GetPrefs()->SetDefaultPrefValue(row.pref, row.value());
  }
}

// Attaches a WubbleHostView to every hosted browser's BrowserView, and sets every profile's defaults before its first
// window.
class HostRegistry : public BrowserCollectionObserver, public ProfileManagerObserver {
 public:
  HostRegistry() {
    ProfileManager* profiles = g_browser_process->profile_manager();
    for (Profile* profile : profiles->GetLoadedProfiles()) {
      SetDefaults(profile);
    }
    profile_observation_.Observe(profiles);
    observation_.Observe(GlobalBrowserCollection::GetInstance());
    GlobalBrowserCollection::GetInstance()->ForEach([](BrowserWindowInterface* browser) {
      Attach(browser->GetWeakPtr());
      return true;
    });
  }

 private:
  // ProfileManagerObserver:
  void OnProfileAdded(Profile* profile) override { SetDefaults(profile); }
  // DevTools stops while the profiles still live.
  void OnProfileManagerDestroying() override {
    agents::Shutdown();
    profile_observation_.Reset();
  }

  static void Attach(base::WeakPtr<BrowserWindowInterface> browser) {
    if (browser) {
      WubbleHostView::Attach(browser.get());
    }
  }

  // BrowserCollectionObserver:
  void OnBrowserCreated(BrowserWindowInterface* browser) override {
    // The browser is announced before its BrowserView is in a widget: attach on the next task, as Ardia does.
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&HostRegistry::Attach, browser->GetWeakPtr()));
  }
  // New windows show the space of the window last focused.
  void OnBrowserActivated(BrowserWindowInterface* browser) override {
    if (WubbleHostView::Hosted(browser)) {
      Store::Of(browser->GetProfile())
          .Dispatch(Action("WindowFocused").Set("window", browser->GetSessionID().id()));
    }
  }
  void OnBrowserClosed(BrowserWindowInterface* browser) override {
    if (WubbleHostView* host = WubbleHostView::ForBrowser(browser)) {
      host->DetachBrowser();
    }
  }

  base::ScopedObservation<GlobalBrowserCollection, BrowserCollectionObserver> observation_{this};
  base::ScopedObservation<ProfileManager, ProfileManagerObserver> profile_observation_{this};
};

}  // namespace

void Start() {
  static bool started = false;
  const base::CommandLine& command_line = *base::CommandLine::ForCurrentProcess();
  if (std::exchange(started, true) || command_line.HasSwitch(kStockSwitch)) {
    return;
  }
  // Borderless from the first frame: the hook is set before any window exists, and decides by window type, so the
  // window manager never sees Chrome's frame insets.
  g_wubble_frame = [](const BrowserView* view) -> std::optional<float> {
    if (!view || !view->browser() || !WubbleHostView::Hosted(view->browser())) {
      return std::nullopt;
    }
    const bool tiled = view->browser_widget() && view->browser_widget()->tiled();
    return views::Widget::IsWindowCompositingSupported() && !tiled ? kWindowRadius : 0;
  };
  g_wubble_hosted = &WubbleHostView::Hosted;
  // Private windows (an incognito profile's, hosted: Hosted): wubble's start page, and " (Private)" in the title as
  // 0.6.6's. Its pages on the profile's own data are the WebUI's (RegisterWebUI: g_wubble_normal_page).
  g_wubble_private_new_tab = [](Profile* profile) { return profile->IsIncognitoProfile() ? kStartUrl : nullptr; };
  g_wubble_title_mark = [](const BrowserWindowInterface* browser) -> const char16_t* {
    return WubbleHostView::Hosted(browser) && browser->GetProfile()->IsIncognitoProfile() ? u" (Private)" : nullptr;
  };
  g_wubble_command = [](BrowserWindowInterface* browser, int id) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    return host && host->Command(id);
  };
  g_wubble_page_box = [](const BrowserView* view) -> std::optional<gfx::Rect> {
    WubbleHostView* host = view ? WubbleHostView::ForBrowser(view->browser()) : nullptr;
    return host ? std::optional(host->PageBox()) : std::nullopt;
  };
  g_wubble_popup_anchor = [](BrowserWindowInterface* browser, views::BubbleBorder::Arrow* arrow) -> views::View* {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    return host ? host->Anchor(arrow) : nullptr;
  };
  // An extension's side panel is a pane of a normal window's split; a little window has none (Chrome's stays hidden).
  g_wubble_panel_view = [](BrowserWindowInterface* browser, const extensions::Extension& extension,
                           std::unique_ptr<views::View> view) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    return host && host->kind() == WubbleHostView::Kind::kWindow
               ? host->ExtensionPanes().Take(extension, std::move(view))
               : std::move(view);
  };
  g_wubble_panel_shown = [](BrowserWindowInterface* browser, const extensions::Extension& extension, bool shown) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    if (host && host->kind() == WubbleHostView::Kind::kWindow) {
      host->ExtensionPanes().Shown(extension, shown);
    }
  };
  // Docked DevTools shares that pane (devtools-pane.patch docks only in the windows wubble draws).
  g_wubble_devtools = [](content::WebContents* inspected) {
    const tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(inspected);
    WubbleHostView* host = tab ? WubbleHostView::ForBrowser(tab->GetBrowserWindowInterface()) : nullptr;
    if (host && host->kind() == WubbleHostView::Kind::kWindow) {
      host->DevToolsDocked(inspected);
    }
  };
  g_wubble_site_anchor = [](const BrowserWindowInterface* browser, views::BubbleBorder::Arrow* arrow) -> views::View* {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    return host ? host->SiteAnchor(arrow) : nullptr;
  };
  g_wubble_page_anchor = [](const BrowserWindowInterface* browser) -> views::View* {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    return host ? host->PageAnchor() : nullptr;
  };
  g_wubble_page_view = &WubbleHostView::PageViewOf;
  g_wubble_tab_row = &RowOf;
  g_wubble_tab_restored = [](content::WebContents* contents, const std::map<std::string, std::string>& extra_data) {
    if (const auto row = extra_data.find(kWubbleRowKey); row != extra_data.end()) {
      SetRowOf(contents, row->second);
    }
  };
  // A Shift+click on a link in a hosted window's page opens it as a peek (Zen's glance default,
  // zen.glance.activation-modifiers "shift"; Chrome's would be a new window): the click Chrome reports as a trusted
  // request for a new window, from the page itself, with the user's gesture. Chrome opens the tab as a link's
  // background tab (its initiator, referrer, POST body and opener kept), and the host reports it as the peek.
  g_wubble_open_url = [](BrowserWindowInterface* browser, content::WebContents* source,
                         const content::OpenURLParams& params) -> std::optional<base::AutoReset<bool>> {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(source);
    // Settings > Shift+click peeks (prefs.rs peek): off, Chrome opens its new window
    const bool peek = host && host->kind() == WubbleHostView::Kind::kWindow && tab &&
                      browse::Flag(Profile::FromBrowserContext(source->GetBrowserContext()), "peek", true) &&
                      tab->GetBrowserWindowInterface() == browser &&
                      params.disposition == WindowOpenDisposition::kNewWindow && params.is_renderer_initiated &&
                      params.user_gesture &&
                      params.triggering_event_info == blink::mojom::TriggeringEventInfo::kFromTrustedEvent;
    return peek ? std::optional(host->Peeking()) : std::nullopt;
  };
  // A link from another app opens in a little window of the window last active (its space's container), as Arc's
  // Little Arc, taking the launch's activation token. Chrome's own launch takes the rest: a URL the store does not
  // open from outside (file:), a container asked for (--container, --temporary-container), a custom-scheme launch
  // Chrome marks untrusted, and --open-in-background (a little window is there to be looked at).
  g_wubble_external_urls = [](Profile* profile, const base::CommandLine& command_line,
                              const std::vector<StartupTab>& tabs) {
    WubbleHostView* host = WubbleHostView::LastWindow(profile);
    const bool ours = host && !command_line.HasSwitch(switches::kOpenInBackground) &&
                      std::ranges::all_of(tabs, [](const StartupTab& tab) {
                        return Opens(tab.url, ui::PAGE_TRANSITION_LINK) && !tab.storage_partition_config &&
                               !tab.is_untrusted_launch;
                      });
    if (!ours) {
      return false;
    }
#if BUILDFLAG(IS_LINUX)
    // As stock: the token the launch handed over, unless its command line gives one.
    std::optional<std::string> token = base::nix::TakeXdgActivationToken();
    if (std::optional<std::string> given = base::nix::GetXdgActivationTokenFromCommandLine(command_line)) {
      token = std::move(given);
    }
    WubbleHostView::SetLaunchToken(token.value_or(""));
#endif
    for (const StartupTab& tab : tabs) {
      Store::Of(profile).Dispatch(
          Action("OpenLittleWindow").Set("window", host->window()).Set("url", tab.url.spec()));
    }
    return true;
  };
  agents::Start();
  sheets::Start();
  StartNotices();
  StartAutoscroll();
  StartMenus();
  StartAutofill();
  StartPrompts();
  busy::Start();
  // the click guard and the pages' themes (page_hooks.h)
  PageTools::Hook();
  MediaHost::Install();
  RegisterWebUI(command_line.GetSwitchValuePath(kShellDirSwitch));
  static base::NoDestructor<HostRegistry> registry;
}

}  // namespace wubble
