// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/prompts.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <variant>
#include <vector>

#include "base/containers/contains.h"
#include "base/memory/raw_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "base/values.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/chrome_pages.h"
#include "chrome/browser/ui/content_settings/content_setting_image_model.h"
#include "components/blocked_content/popup_blocker_tab_helper.h"
#include "components/content_settings/browser/page_specific_content_settings.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/permissions/permission_prompt.h"
#include "components/permissions/permission_request.h"
#include "components/permissions/permission_uma_constants.h"
#include "components/permissions/permission_util.h"
#include "components/permissions/request_type.h"
#include "components/tabs/public/tab_interface.h"
#include "components/url_formatter/elide_url.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/window_open_disposition.h"
#include "ui/gfx/geometry/rect.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/notices.h"
#include "wubble/prompt_hooks.h"
#include "wubble/store.h"

namespace wubble {

namespace {

using Delegate = permissions::PermissionPrompt::Delegate;
using ImageType = ContentSettingImageModel::ImageType;

// Chrome's prompt delegate's calls (prompts.rs PermissionCall), by name: what Chrome's own prompt bubble calls for its
// buttons (Allow, Allow this time, Block, closed) and its quiet chip's (asked out loud). Chrome drops the prompt as it
// decides, so nothing of it is touched after a call.
struct CallRow {
  std::string_view name;
  void (*run)(Delegate& delegate);
};
constexpr CallRow kCalls[] = {
    {"Accept", [](Delegate& delegate) { delegate.Accept(/*prompt_options=*/std::monostate()); }},
    {"AcceptThisTime", [](Delegate& delegate) { delegate.AcceptThisTime(/*prompt_options=*/std::monostate()); }},
    {"Deny", [](Delegate& delegate) { delegate.Deny(/*prompt_options=*/std::monostate()); }},
    {"Dismiss", [](Delegate& delegate) { delegate.Dismiss(/*prompt_options=*/std::monostate()); }},
    {"SwitchToLoudPrompt", [](Delegate& delegate) { delegate.SwitchToLoudPrompt(); }},
};

// The location bar's icons the shell draws, with the store's word for each (prompts.rs Indicator kind; the shell's
// badges and site menu rows are keyed by it). Left out: notifications (a web app window's icon; a quiet request is the
// prompt's own badge) and sound (a muted site: the sidebar row shows it). The media icon is named for what the page
// asked for (Camera, else Microphone).
struct Kind {
  ImageType type;
  std::string_view name;
};
constexpr Kind kKinds[] = {
    {ImageType::kCookies, "Cookies"},         {ImageType::kImages, "Images"},
    {ImageType::kJavaScript, "JavaScript"},   {ImageType::kPopups, "Popups"},
    {ImageType::kGeolocation, "Location"},    {ImageType::kMixedScript, "MixedScript"},
    {ImageType::kProtocolHandlers, "Handlers"}, {ImageType::kMediaStream, "Microphone"},
    {ImageType::kAds, "Ads"},                 {ImageType::kAutomaticDownloads, "Downloads"},
    {ImageType::kMidiSysex, "Midi"},          {ImageType::kFramebust, "Framebust"},
    {ImageType::kSensors, "Sensors"},         {ImageType::kClipboardReadWrite, "Clipboard"},
    {ImageType::kStorageAccess, "StorageAccess"},
};

// The page's settings `type` allowed from now on, as Chrome's content setting bubbles' "Always allow" sets it
// (ContentSettingSingleRadioGroup::SetNarrowestContentSetting).
void Allow(content::WebContents& contents, ContentSettingsType type) {
  const GURL& url = contents.GetLastCommittedURL();
  HostContentSettingsMapFactory::GetForProfile(contents.GetBrowserContext())
      ->SetNarrowestContentSetting(url, url, type, PermissionSetting(CONTENT_SETTING_ALLOW));
}

// The site menu's acts (prompts.rs SiteAct), by name: what Chrome's pop-up and downloads bubbles do, and its site
// settings page.
struct Act {
  std::string_view name;
  void (*run)(content::WebContents& contents, BrowserWindowInterface* browser);
};
constexpr Act kActs[] = {
    // each as the page asked for it (Chrome's bubble's list, clicked: kCurrentTab keeps the renderer's disposition)
    {"OpenPopups",
     [](content::WebContents& contents, BrowserWindowInterface*) {
       auto* popups = blocked_content::PopupBlockerTabHelper::FromWebContents(&contents);
       if (!popups) {
         return;
       }
       for (const auto& [id, url] : popups->GetBlockedPopupRequests()) {
         popups->ShowBlockedPopup(id, WindowOpenDisposition::kCurrentTab);
       }
     }},
    {"AllowPopups",
     [](content::WebContents& contents, BrowserWindowInterface*) { Allow(contents, ContentSettingsType::POPUPS); }},
    {"AllowDownloads",
     [](content::WebContents& contents, BrowserWindowInterface*) {
       Allow(contents, ContentSettingsType::AUTOMATIC_DOWNLOADS);
     }},
    {"SiteSettings",
     [](content::WebContents& contents, BrowserWindowInterface* browser) {
       chrome::ShowSiteSettings(browser, contents.GetLastCommittedURL());
     }},
};

// Requests whose prompt stays Chrome's view in every window, hung from the address field's site icon
// (hosted-anchors.patch): Helium's Widevine prompt runs the install inside it (its Allow first runs the request's
// OnAccepted, then shows the download's progress, a failure's Retry, Relaunch, and the "Block on other sites" box;
// helium_widevine_permission_bubble_view.cc), which the store's prompt has no row for yet
// (todo/ui-port-inventory.md D26). A request type that keeps Chrome's view is a row here.
constexpr permissions::RequestType kChromesPrompt[] = {
    permissions::RequestType::kWidevineInstall,
    permissions::RequestType::kWidevinePlayback,
};

class Prompt;

// `contents`' tab, while a normal window wubble draws has it (a little window's page keeps Chrome's prompt).
tabs::TabInterface* InWindow(content::WebContents* contents) {
  const auto [tab, host] = HostOf(contents);
  return host && host->kind() == WubbleHostView::Kind::kWindow ? tab : nullptr;
}

// Every prompt by its id while Chrome holds it: an answer reaches only a prompt that is still there.
std::map<int, Prompt*>& Live() {
  static base::NoDestructor<std::map<int, Prompt*>> live;
  return *live;
}

// The prompt Chrome's PermissionRequestManager holds for a tab of a window wubble draws: the store shows it (it has no
// view of its own) and answers it through Chrome's delegate. Chrome drops it when the requests are decided, the page
// leaves or the tab is hidden (it makes another as the tab shows again).
class Prompt : public permissions::PermissionPrompt {
 public:
  Prompt(content::WebContents* contents, Delegate* delegate, int tab)
      : contents_(contents),
        delegate_(delegate),
        profile_(Profile::FromBrowserContext(contents->GetBrowserContext())),
        tab_(tab),
        quiet_(delegate->ShouldCurrentRequestUseQuietUI()) {
    static int last = 0;
    id_ = ++last;
    Live()[id_] = this;
    // Chrome's line for each request ("Use your camera", under "<site> wants to"); "remember" is offered where Chrome
    // can allow every one just this time (its prompt bubble's "Allow this time", IsOneTimePermission)
    base::ListValue lines;
    bool once = true;
    for (const std::unique_ptr<permissions::PermissionRequest>& request : delegate->Requests()) {
      lines.Append(base::UTF16ToUTF8(request->GetMessageTextFragment()));
      const std::optional<ContentSettingsType> type =
          permissions::RequestTypeToContentSettingsType(request->request_type());
      once = once && type && permissions::PermissionUtil::DoesSupportTemporaryGrants(*type);
    }
    // the site as Chrome names it for security, without https://
    const url::Origin origin = url::Origin::Create(delegate->GetRequestingOrigin());
    const std::string site = origin.opaque() ? std::string()
                                             : base::UTF16ToUTF8(url_formatter::FormatOriginForSecurityDisplay(
                                                   origin, url_formatter::SchemeDisplay::OMIT_CRYPTOGRAPHIC));
    Store::Of(profile_).Dispatch(Action("PermissionAsked")
                                     .Set("tab", tab_)
                                     .Set("asked", base::DictValue()
                                                       .Set("prompt", id_)
                                                       .Set("site", site)
                                                       .Set("lines", std::move(lines))
                                                       .Set("once", once)
                                                       .Set("voice", quiet_ ? "Quiet" : "Loud")));
  }
  Prompt(const Prompt&) = delete;
  Prompt& operator=(const Prompt&) = delete;
  ~Prompt() override {
    Live().erase(id_);
    if (Store* store = Store::Find(profile_)) {
      store->Dispatch(Action("PermissionGone").Set("tab", tab_).Set("prompt", id_));
    }
  }

  int tab() const { return tab_; }

  // Chrome's `call` (kCalls); `this` may be gone after it.
  void Call(std::string_view call) {
    const auto* row = std::ranges::find(kCalls, call, &CallRow::name);
    if (row != std::end(kCalls)) {
      row->run(*delegate_);
    }
  }

  // permissions::PermissionPrompt:
  // The tab moved: kept while a window wubble draws has it, else Chrome makes its own prompt.
  bool UpdateAnchor() override { return InWindow(contents_) != nullptr; }
  TabSwitchingBehavior GetTabSwitchingBehavior() override { return kDestroyPromptButKeepRequestPending; }
  permissions::PermissionPromptDisposition GetPromptDisposition() const override {
    return quiet_ ? permissions::PermissionPromptDisposition::LOCATION_BAR_RIGHT_STATIC_ICON
                  : permissions::PermissionPromptDisposition::ANCHORED_BUBBLE;
  }
  bool IsAskPrompt() const override { return true; }
  std::optional<gfx::Rect> GetViewBoundsInScreen() const override { return std::nullopt; }
  std::vector<permissions::ElementAnchoredBubbleVariant> GetPromptVariants() const override { return {}; }
  std::optional<permissions::feature_params::PermissionElementPromptPosition> GetPromptPosition() const override {
    return std::nullopt;
  }

 private:
  const raw_ptr<content::WebContents> contents_;
  const raw_ptr<Delegate> delegate_;
  const raw_ptr<Profile> profile_;
  const int tab_;
  const bool quiet_;
  int id_ = 0;
};

}  // namespace

void StartPrompts() {
  // A tab of a normal window wubble draws gets wubble's prompt; the permission element's prompt (by its element in the
  // page) and kChromesPrompt's requests stay Chrome's.
  g_wubble_permission_prompt = [](content::WebContents* contents,
                                  Delegate* delegate) -> std::unique_ptr<permissions::PermissionPrompt> {
    tabs::TabInterface* tab = InWindow(contents);
    if (!tab || permissions::PermissionUtil::ShouldCurrentRequestUsePermissionElementSecondaryUI(delegate, contents) ||
        base::Contains(kChromesPrompt, delegate->Requests().front()->request_type())) {
      return nullptr;
    }
    return std::make_unique<Prompt>(contents, delegate, tab->GetHandle().raw_value());
  };
  g_wubble_location_bar_ui = &ReportIndicators;
}

void ReportIndicators(content::WebContents* contents) {
  const auto [tab, host] = HostOf(contents);
  if (!tab || !host) {
    return;
  }
  base::ListValue indicators;
  for (const std::unique_ptr<ContentSettingImageModel>& model :
       ContentSettingImageModel::GenerateContentSettingImageModels()) {
    const auto* kind = std::ranges::find(kKinds, model->image_type(), &Kind::type);
    if (kind == std::end(kKinds)) {
      continue;
    }
    model->Update(contents);
    if (!model->is_visible()) {
      continue;
    }
    std::string_view name = kind->name;
    int count = 0;
    if (kind->type == ImageType::kMediaStream) {
      auto* settings = content_settings::PageSpecificContentSettings::GetForFrame(contents->GetPrimaryMainFrame());
      if (settings && settings->GetMicrophoneCameraState().Has(
                          content_settings::PageSpecificContentSettings::kCameraAccessed)) {
        name = "Camera";
      }
    } else if (kind->type == ImageType::kPopups) {
      auto* popups = blocked_content::PopupBlockerTabHelper::FromWebContents(contents);
      count = popups ? static_cast<int>(popups->GetBlockedPopupsCount()) : 0;
    }
    indicators.Append(base::DictValue()
                          .Set("kind", name)
                          .Set("tip", base::UTF16ToUTF8(model->get_tooltip()))
                          .Set("blocked", model->is_blocked())
                          .Set("count", count));
  }
  Store::Of(host->browser()->GetProfile())
      .Dispatch(Action("Indicators").Set("tab", tab->GetHandle().raw_value()).Set("indicators", std::move(indicators)));
}

void CallPermission(tabs::TabInterface* tab, int prompt, std::string_view call) {
  const auto found = Live().find(prompt);
  if (found != Live().end() && found->second->tab() == tab->GetHandle().raw_value()) {
    found->second->Call(call);
  }
}

void RunSiteAct(tabs::TabInterface* tab, std::string_view act) {
  const auto* row = std::ranges::find(kActs, act, &Act::name);
  if (row != std::end(kActs)) {
    row->run(*tab->GetContents(), tab->GetBrowserWindowInterface());
  }
}

}  // namespace wubble
