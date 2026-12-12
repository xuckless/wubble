// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from Ardia v0.2.50, engine/ardiacore-linux/src/ardia/linux/ac_linux_host.cc (HostMessageHandler,
// ShellDataSource's content security policy, ShellController, ShellConfig), Copyright 2026 Mantra Patel, Apache-2.0.

#include "wubble/webui.h"

#include <algorithm>
#include <array>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/memory/ref_counted_memory.h"
#include "base/strings/strcat.h"
#include "base/task/thread_pool.h"
#include "base/types/expected.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/webui/favicon_source.h"
#include "components/favicon_base/favicon_url_parser.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/url_data_source.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "content/public/browser/web_ui_controller.h"
#include "content/public/browser/web_ui_data_source.h"
#include "content/public/browser/webui_config.h"
#include "content/public/browser/webui_config_map.h"
#include "content/public/common/url_constants.h"
#include "services/network/public/mojom/content_security_policy.mojom.h"
#include "url/gurl.h"
#include "wubble/hooks.h"
#include "wubble/host_view.h"
#include "wubble/pages.h"
#include "wubble/shell_assets.h"

namespace wubble {

namespace {

using Directive = network::mojom::CSPDirectiveName;

// Ardia's shell policy: nothing from outside the page's own origin, no network, no frames. Images may also come from
// Chrome's favicon source (the command bar's suggestions, the start page's sites), which serves the profile's own
// favicons and never asks a server.
constexpr std::pair<Directive, const char*> kPolicy[] = {
    {Directive::DefaultSrc, "default-src 'none';"},
    {Directive::ScriptSrc, "script-src 'self';"},
    {Directive::StyleSrc, "style-src 'self' 'unsafe-inline';"},
    {Directive::ImgSrc, "img-src 'self' data: blob: chrome://favicon2;"},
    {Directive::FontSrc, "font-src 'self' data:;"},
    {Directive::MediaSrc, "media-src 'self';"},
    {Directive::ConnectSrc, "connect-src 'none';"},
    {Directive::FrameSrc, "frame-src 'none';"},
    {Directive::ChildSrc, "child-src 'none';"},
    {Directive::ObjectSrc, "object-src 'none';"},
    {Directive::BaseURI, "base-uri 'none';"},
    {Directive::FormAction, "form-action 'none';"},
};

using GotDataCallback = content::WebUIDataSource::GotDataCallback;

// Every chrome:// host of wubble's is a row: the shell's pages (BOTTOM, TOP, a little window's BOTTOM), which get the
// shell's bridge (WubbleHandler, which serves only the host's own BOTTOM and TOP), and wubble's pages in tabs, each on
// an origin of its own with a narrow handler (//wubble/pages.h), served only their entry page and the build's assets.
struct Host {
  std::string_view host;
  // What chrome://host/ is.
  std::string_view entry;
  bool shell;
  // Chrome's pages (host and path) this one stands in for in hosted profiles: a browser's navigation there (typed,
  // Ctrl+H, the menus, singleton tabs) loads this page instead, its query kept (TakeOver). Chrome's other paths of the
  // same host, its pages in private windows, and links from pages (renderer navigations, which the browser URL handler
  // never sees) stay Chrome's.
  std::array<std::string_view, 2> takes = {};
  // Served in private windows (an incognito profile's): the shell and the start page. The others read the profile's
  // own data, so Chrome opens them in a normal window (g_wubble_normal_page), as its own Settings and History.
  bool in_private = false;
  // The fragment a taken page lands on (Settings opens the section it names): empty, none.
  std::string_view ref = {};
  // A takes entry is a prefix (every sub-path forwards): history's synced-tabs page and kin.
  bool prefix_takes = false;
};
constexpr Host kHosts[] = {
    {kHost, "index.html", true, {}, true},
    // Helium's new tab page, typed, is the start page (inventory P8; a guest window keeps Helium's).
    {kStartHost, "start.html", false, {"new-tab-page/"}, true},
    // Chrome's About (inventory P14): wubble's Settings at its About section.
    {kSettingsHost, "settings.html", false, {"settings/help", "help/"}, false, "about"},
    // wubble 0.6.6's list pages, one entry for all (shell/src/list.tsx picks the page by host).
    {kHistoryHost, "list.html", false, {"history/"}, false, {}, true},
    {kBookmarksHost, "list.html", false, {"bookmarks/"}},
    {kDownloadsHost, "list.html", false, {"downloads/"}},
    {kPasswordsHost, "list.html", false, {"password-manager/", "password-manager/passwords"}},
    {kArchiveHost, "list.html", false},
    {kTasksHost, "list.html", false},
    {kAgentsHost, "list.html", false},
};

// g_wubble_take_over, a browser URL handler (content::BrowserURLHandler): Chrome's page a row of kHosts `takes` becomes
// that row's page, as Chrome's NTP location policy rewrites chrome://newtab (chrome_content_browser_client.cc
// HandleNewTabPageLocationOverride).
bool TakeOver(GURL* url, content::BrowserContext* context) {
  if (!url->SchemeIs(content::kChromeUIScheme) || context->IsOffTheRecord()) {
    return false;
  }
  const std::string page = base::StrCat({url->host(), url->path()});
  const auto* row = std::ranges::find_if(kHosts, [&page](const Host& host) {
    return std::ranges::any_of(host.takes, [&page, &host](std::string_view take) {
      // an empty slot is no entry: it must not prefix-match every page (starts_with("") is true)
      return !take.empty() && (take == page || (host.prefix_takes && page.starts_with(take)));
    });
  });
  if (row == std::end(kHosts)) {
    return false;
  }
  GURL::Replacements ours;
  ours.SetHostStr(row->host);
  ours.SetPathStr("/");
  const std::string ref(row->ref);
  if (!ref.empty()) {
    ours.SetRefStr(ref);
  } else {
    ours.ClearRef();
  }
  *url = url->ReplaceComponents(ours);
  return true;
}

// The shell file a request path names at `host`: its root is the host's entry; a query or fragment names nothing.
// None (a 404) for a file the host does not serve.
std::optional<std::string_view> FileOf(const Host& host, std::string_view path) {
  path = path.substr(0, path.find_first_of("?#"));
  path = path.empty() ? host.entry : path;
  return host.shell || path == host.entry || path.starts_with("assets/") ? std::optional(path) : std::nullopt;
}

// The embedded file for a request path at `host`.
const Asset* FindAsset(const Host& host, std::string_view path) {
  const std::optional<std::string_view> file = FileOf(host, path);
  const auto* found = file ? std::ranges::find(kAssets, *file, &Asset::path) : std::end(kAssets);
  return found == std::end(kAssets) ? nullptr : found;
}

// The file for a request path at `host` under `dir`, read off the UI thread; none (a 404) outside `dir`, for a file
// the host does not serve, or when unreadable.
void ReadShellFile(const Host& host, const base::FilePath& dir, const std::string& path, GotDataCallback callback) {
  const std::optional<std::string_view> name = FileOf(host, path);
  const base::FilePath file = base::FilePath::FromUTF8Unsafe(name.value_or(""));
  if (!name || file.IsAbsolute() || file.ReferencesParent()) {
    std::move(callback).Run(nullptr);
    return;
  }
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_BLOCKING},
      base::BindOnce(
          [](const base::FilePath& file) -> scoped_refptr<base::RefCountedMemory> {
            std::optional<std::vector<uint8_t>> bytes = base::ReadFileToBytes(file);
            return bytes ? base::MakeRefCounted<base::RefCountedBytes>(std::move(*bytes)) : nullptr;
          },
          dir.Append(file)),
      std::move(callback));
}

class WubbleUI : public content::WebUIController {
 public:
  // `dir`: serve the shell's build from these files on disk (--wubble-shell-dir) instead of the embedded copy.
  WubbleUI(content::WebUI* web_ui, const Host& host, const base::FilePath& dir) : content::WebUIController(web_ui) {
    content::WebUIDataSource* source = content::WebUIDataSource::CreateAndAdd(
        web_ui->GetWebContents()->GetBrowserContext(), std::string(host.host));
    if (dir.empty()) {
      source->SetRequestFilter(
          base::BindRepeating([](const Host& host, const std::string& path) { return !!FindAsset(host, path); }, host),
          base::BindRepeating(
              [](const Host& host, const std::string& path, GotDataCallback callback) {
                std::move(callback).Run(
                    base::MakeRefCounted<base::RefCountedStaticMemory>(FindAsset(host, path)->bytes));
              },
              host));
    } else {
      source->SetRequestFilter(base::BindRepeating([](const std::string&) { return true; }),
                               base::BindRepeating(&ReadShellFile, host, dir));
    }
    // The same policy everywhere.
    for (const auto& [directive, value] : kPolicy) {
      source->OverrideContentSecurityPolicy(directive, value);
    }
    Profile* profile = Profile::FromWebUI(web_ui);
    content::URLDataSource::Add(profile,
                                std::make_unique<FaviconSource>(profile, chrome::FaviconUrlFormat::kFavicon2));
    if (host.shell) {
      web_ui->AddMessageHandler(std::make_unique<WubbleHandler>());
    } else {
      web_ui->AddMessageHandler(PageHandlerFor(host.host));
    }
  }
};

class WubbleUIConfig : public content::WebUIConfig {
 public:
  WubbleUIConfig(const Host& host, base::FilePath dir)
      : WebUIConfig(content::kChromeUIScheme, host.host), host_(host), dir_(std::move(dir)) {}

  bool IsWebUIEnabled(content::BrowserContext* context) override {
    return !context->IsOffTheRecord() ||
           (host_.in_private && Profile::FromBrowserContext(context)->IsIncognitoProfile());
  }
  std::unique_ptr<content::WebUIController> CreateWebUIController(content::WebUI* web_ui, const GURL& url) override {
    return std::make_unique<WubbleUI>(web_ui, host_, dir_);
  }

 private:
  const Host& host_;
  const base::FilePath dir_;
};

}  // namespace

WubbleHandler::WubbleHandler() = default;

WubbleHandler::~WubbleHandler() = default;

void WubbleHandler::Emit(std::string_view topic, const base::Value& payload) {
  if (IsJavascriptAllowed()) {
    CallJavascriptFunction("__wubbleEvent", base::Value(topic), payload);
  }
}

void WubbleHandler::RegisterMessages() {
  web_ui()->RegisterMessageCallback("wubbleRequest",
                                    base::BindRepeating(&WubbleHandler::Request, base::Unretained(this)));
}

void WubbleHandler::Request(const base::ListValue& args) {
  content::WebContents* contents = web_ui()->GetWebContents();
  WubbleHostView* host = WubbleHostView::ForContents(contents);
  if (!host || !host->Trusted(web_ui()) || args.size() != 3 || !args[1].is_string()) {
    return;
  }
  AllowJavascript();
  host->Listen(contents, weak_factory_.GetWeakPtr());
  const base::DictValue none;
  const base::DictValue* params = args[2].GetIfDict();
  base::expected<base::Value, std::string> result = host->Call(args[1].GetString(), params ? *params : none);
  // The op may have closed the page's window (window.command close): nobody waits for the reply then.
  if (!IsJavascriptAllowed()) {
    return;
  }
  CallJavascriptFunction("__wubbleReply", args[0], base::Value(result.has_value()),
                         result.has_value() ? std::move(result).value() : base::Value(std::move(result).error()));
}

bool IsWubblePage(const GURL& url) {
  return url.SchemeIs(content::kChromeUIScheme) && std::ranges::find(kHosts, url.host(), &Host::host) != std::end(kHosts);
}

void RegisterWebUI(const base::FilePath& shell_dir) {
  for (const Host& host : kHosts) {
    content::WebUIConfigMap::GetInstance().AddWebUIConfig(std::make_unique<WubbleUIConfig>(host, shell_dir));
  }
  g_wubble_take_over = &TakeOver;
  g_wubble_normal_page = [](std::string_view host) {
    const auto* row = std::ranges::find(kHosts, host, &Host::host);
    return row != std::end(kHosts) && !row->in_private;
  };
}

}  // namespace wubble
