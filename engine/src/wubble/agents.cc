// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The socket factory is modelled on Chromium's Android DevTools server (chrome/browser/android/devtools_server.cc,
// UnixDomainServerSocketFactory: a UnixDomainServerSocket with a peer-credential check), BSD-3-Clause, with a path in
// the user-data directory instead of the abstract namespace, so the file's mode and its directory keep other users
// out before the check runs.

#include "wubble/agents.h"

#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>

#include "base/callback_list.h"
#include "base/command_line.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/strings/strcat.h"
#include "base/strings/string_util.h"
#include "base/task/thread_pool.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/common/chrome_paths.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_observer.h"
#include "content/public/browser/devtools_socket_factory.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/content_switches.h"
#include "net/base/net_errors.h"
#include "net/base/url_util.h"
#include "net/socket/unix_domain_server_socket_posix.h"
#include "url/gurl.h"
#include "wubble/host_view.h"
#include "wubble/hooks.h"
#include "wubble/pages.h"
#include "wubble/store.h"

namespace wubble::agents {

namespace {

constexpr int kBacklog = 5;

// The agent apps Settings lists when their folder is here: id, name, their MCP file and the folder that shows they are
// installed, under the home directory (Linux). Ported from wubble 0.6.6's table (crates/wubble-core/src/agent/
// harness.rs HARNESSES, its sources in docs/research/mcp-server.md "Being findable"); wubble writes none of the files.
struct App {
  std::string_view id, name, file, folder;
};
constexpr App kApps[] = {
    {"claude-code", "Claude Code", ".claude.json", ".claude.json"},
    {"claude-desktop", "Claude (desktop app)", ".config/Claude/claude_desktop_config.json", ".config/Claude"},
    {"codex", "Codex", ".codex/config.toml", ".codex"},
    {"gemini-cli", "Gemini CLI", ".gemini/settings.json", ".gemini/settings.json"},
    {"antigravity", "Antigravity", ".gemini/config/mcp_config.json", ".gemini/config"},
    {"cursor", "Cursor", ".cursor/mcp.json", ".cursor"},
    {"opencode", "opencode", ".config/opencode/opencode.json", ".config/opencode"},
    {"zed", "Zed", ".config/zed/settings.json", ".config/zed"},
    {"windsurf", "Windsurf (Devin Local)", ".config/devin/mcp_config.json", ".config/devin"},
    {"kiro", "Kiro", ".kiro/settings/mcp.json", ".kiro"},
    {"amp", "Amp", ".config/amp/settings.json", ".config/amp"},
    {"cline", "Cline (CLI)", ".cline/data/settings/cline_mcp_settings.json", ".cline"},
    {"vscode", "VS Code", ".config/Code/User/mcp.json", ".config/Code/User"},
    {"copilot-cli", "Copilot CLI", ".copilot/mcp-config.json", ".copilot"},
    {"goose", "Goose", ".config/goose/config.yaml", ".config/goose"},
};

// The longest agent app name a sheet shows (a name is the connecting program's claim).
constexpr size_t kClientBytes = 60;

// What Settings reads from the disk, found off the UI thread: which kApps are here (by index) and the relay's command.
struct Found {
  std::vector<bool> apps;
  std::vector<std::string> command;
};

Found Find() {
  Found found;
  const base::FilePath home = base::GetHomeDir();
  for (const App& app : kApps) {
    found.apps.push_back(base::PathExists(home.Append(app.folder)));
  }
  // The relay installed beside the browser, else the npm launcher, which finds it (packages/wubble-mcp).
  base::FilePath exe;
  base::PathService::Get(base::DIR_EXE, &exe);
  const base::FilePath relay = exe.Append("wubble-mcp");
  found.command = base::PathExists(relay) ? std::vector<std::string>{relay.value()}
                                          : std::vector<std::string>{"npx", "-y", "wubble-mcp"};
  // The relay looks in ~/.config/wubble unless told.
  base::FilePath dir;
  if (base::PathService::Get(chrome::DIR_USER_DATA, &dir) && dir != home.Append(".config/wubble")) {
    found.command.insert(found.command.end(), {"--profile", dir.value()});
  }
  return found;
}

// The agent app a connection names (its query's `client`, set by the relay from its MCP client's name), made printable.
std::string ClientOf(const std::string& path) {
  std::string client;
  net::GetValueForKeyInQuery(GURL("http://localhost" + path), "client", &client);
  std::erase_if(client, [](char c) { return base::IsAsciiControl(c); });
  base::TruncateUTF8ToByteSize(base::CollapseWhitespaceASCII(client, true), kClientBytes, &client);
  return client.empty() ? "An agent app" : client;
}

// A peer of this browser's own user only (the Android server's check, by uid).
bool SameUser(const net::UnixDomainServerSocket::Credentials& peer) {
  return peer.user_id == geteuid();
}

// The server's socket: bound at `path` (a file left by a crash goes first), made 0600, and removed with the server
// unless a later server bound the path since. Every call runs on DevTools' handler thread, which may block.
class SocketFactory : public content::DevToolsSocketFactory {
 public:
  explicit SocketFactory(base::FilePath path) : path_(std::move(path)) {}
  SocketFactory(const SocketFactory&) = delete;
  SocketFactory& operator=(const SocketFactory&) = delete;
  ~SocketFactory() override {
    struct stat now;
    if (bound_ && lstat(path_.value().c_str(), &now) == 0 && now.st_dev == bound_->st_dev &&
        now.st_ino == bound_->st_ino) {
      unlink(path_.value().c_str());
    }
  }

 private:
  // content::DevToolsSocketFactory:
  std::unique_ptr<net::ServerSocket> CreateForHttpServer() override {
    unlink(path_.value().c_str());
    auto socket = std::make_unique<net::UnixDomainServerSocket>(base::BindRepeating(&SameUser),
                                                                 /*use_abstract_namespace=*/false);
    struct stat made;
    if (socket->BindAndListen(path_.value(), kBacklog) != net::OK || chmod(path_.value().c_str(), 0600) != 0 ||
        lstat(path_.value().c_str(), &made) != 0) {
      PLOG(ERROR) << "wubble: agent sessions cannot listen at " << path_;
      return nullptr;
    }
    bound_ = made;
    return socket;
  }
  // No tethering (Android's reverse port forwarding).
  std::unique_ptr<net::ServerSocket> CreateForTethering(std::string*) override { return nullptr; }

  const base::FilePath path_;
  std::optional<struct stat> bound_;
};

// Who asked to host, and whether the server runs.
struct Hosting {
  std::set<const Profile*> profiles;
  bool running = false;
  bool shut_down = false;
  // While Chrome opens a tab for Target.createTarget (g_wubble_agent_tab).
  bool opening = false;
  // Connections waiting for the user's answer (Action::AgentAsked), by ask.
  std::map<int64_t, content::DevToolsManagerDelegate::AcceptCallback> asks;
  int64_t next_ask = 0;
  // What Settings shows, once looked for; those who wait for it.
  std::optional<Found> found;
  base::RepeatingClosureList found_changed;
};

Hosting& Current() {
  static base::NoDestructor<Hosting> hosting;
  return *hosting;
}

// Why the server may not start, or null: Chrome's policy, or Chrome's own server already on the one DevTools handler
// (--remote-debugging-port, chrome://inspect's switch), which ours would replace.
const char* Refusal(const base::FilePath& path) {
  if (!g_browser_process->local_state()->GetBoolean(prefs::kDevToolsRemoteDebuggingAllowed)) {
    return "remote debugging is off by policy";
  }
  if (base::CommandLine::ForCurrentProcess()->HasSwitch(::switches::kRemoteDebuggingPort) ||
      !content::DevToolsAgentHost::GetRemoteDebuggingServerAddress().empty()) {
    return "Chrome's own remote debugging server runs";
  }
  if (path.value().size() >= sizeof(sockaddr_un::sun_path)) {
    return "the user-data directory's path is too long for a socket";
  }
  return nullptr;
}

void Apply() {
  Hosting& hosting = Current();
  const bool want = !hosting.profiles.empty() && !hosting.shut_down;
  if (want == hosting.running) {
    return;
  }
  if (!want) {
    content::DevToolsAgentHost::StopRemoteDebuggingServer();
    hosting.running = false;
    hosting.asks.clear();
    return;
  }
  base::FilePath dir;
  if (!base::PathService::Get(chrome::DIR_USER_DATA, &dir)) {
    return;
  }
  const base::FilePath path = dir.Append(kSocketName);
  if (const char* why = Refusal(path)) {
    LOG(WARNING) << "wubble: not hosting agent sessions: " << why;
    return;
  }
  content::DevToolsAgentHost::StartRemoteDebuggingServer(
      std::make_unique<SocketFactory>(path), /*active_port_output_directory=*/base::FilePath(),
      /*debug_frontend_dir=*/base::FilePath(),
      content::DevToolsAgentHost::RemoteDebuggingServerMode::kWithApprovalOnly);
  hosting.running = true;
}

// The window that asks for a connection: the last active wubble window of a profile that hosts, or null.
WubbleHostView* AskingWindow() {
  WubbleHostView* found = nullptr;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation([&found](BrowserWindowInterface* browser) {
    WubbleHostView* host = WubbleHostView::ForBrowser(browser);
    found = host && host->kind() == WubbleHostView::Kind::kWindow &&
                    Current().profiles.contains(browser->GetProfile())
                ? host
                : nullptr;
    return !found;
  });
  return found;
}

// What DevTools clients attach to. A connection to the server is a browser target of its own while it is open
// (AgentConnection: agent tabs stay awake meanwhile, the store's rule). A tab of a hosted window with any client attached
// (an agent's, the user's DevTools) stays awake (TabBusy DevTools), and its host keeps its page in the window under the
// shell while it is hidden (WubbleHostView::Place), so it draws, takes input and gives screenshots as a shown one does.
class Attached : public content::DevToolsAgentHostObserver {
 private:
  void Report(content::DevToolsAgentHost* host, bool attached) {
    if (host->GetType() == content::DevToolsAgentHost::kTypeBrowser) {
      ProfileManager* profiles = g_browser_process->profile_manager();
      // The hosting profiles' stores hear it (one that stops hosting forgets its connections: SetAgents).
      for (Profile* profile : profiles ? profiles->GetLoadedProfiles() : std::vector<Profile*>()) {
        if (Current().profiles.contains(profile)) {
          Store::Of(profile).Dispatch(
              Action("AgentConnection").Set("connection", host->GetId()).Set("open", attached));
        }
      }
      return;
    }
    content::WebContents* contents = host->GetWebContents();
    tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
    if (!tab || !WubbleHostView::ForBrowser(tab->GetBrowserWindowInterface())) {
      return;
    }
    Store::Of(Profile::FromBrowserContext(contents->GetBrowserContext()))
        .Dispatch(Action("TabBusy")
                      .Set("tab", tab->GetHandle().raw_value())
                      .Set("reason", "DevTools")
                      .Set("on", content::DevToolsAgentHost::IsDebuggerAttached(contents)));
  }
  // content::DevToolsAgentHostObserver (the first client attaches, the last detaches):
  void DevToolsAgentHostAttached(content::DevToolsAgentHost* host) override { Report(host, true); }
  void DevToolsAgentHostDetached(content::DevToolsAgentHost* host) override { Report(host, false); }
};

}  // namespace

void Start() {
  static base::NoDestructor<Attached> attached;
  content::DevToolsAgentHost::AddObserver(attached.get());
  g_wubble_agent_tab = []() -> std::optional<base::AutoReset<bool>> {
    return Current().running ? std::optional(base::AutoReset<bool>(&Current().opening, true)) : std::nullopt;
  };
  g_wubble_debugging_settings = []() -> const char* { return Current().running ? kSettingsUrl : nullptr; };
  g_wubble_accept_debugging = [](const std::string& path, content::DevToolsManagerDelegate::AcceptCallback callback) {
    WubbleHostView* window = Current().running ? AskingWindow() : nullptr;
    if (!window) {
      return callback;
    }
    const int64_t ask = ++Current().next_ask;
    Current().asks.emplace(ask, std::move(callback));
    Store::Of(window->browser()->GetProfile())
        .Dispatch(Action("AgentAsked")
                      .Set("ask", static_cast<double>(ask))
                      .Set("client", ClientOf(path))
                      .Set("window", window->window()));
    return content::DevToolsManagerDelegate::AcceptCallback();
  };
}

void Answer(int64_t ask, bool allow) {
  auto node = Current().asks.extract(ask);
  if (!node.empty()) {
    std::move(node.mapped())
        .Run(allow ? content::DevToolsManagerDelegate::AcceptConnectionResult::kAllow
                   : content::DevToolsManagerDelegate::AcceptConnectionResult::kDeny);
  }
}

base::CallbackListSubscription Look(base::RepeatingClosure changed) {
  base::CallbackListSubscription subscription = Current().found_changed.Add(std::move(changed));
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE}, base::BindOnce(&Find),
      base::BindOnce([](Found found) {
        Current().found = std::move(found);
        Current().found_changed.Notify();
      }));
  return subscription;
}

base::Value Info(bool on) {
  base::FilePath dir;
  base::PathService::Get(chrome::DIR_USER_DATA, &dir);
  const char* refused = on ? Refusal(dir.Append(kSocketName)) : nullptr;
  base::DictValue info;
  info.Set("status", !on       ? std::string("Off: nothing is hosted, no agent can reach Wubble.")
                     : refused ? base::StrCat({"Could not start: ", refused, "."})
                               : std::string("Hosting: agents on this computer can ask for a session; each needs "
                                             "your approval."));
  if (const std::optional<Found>& found = Current().found) {
    base::ListValue command;
    for (const std::string& arg : found->command) {
      command.Append(arg);
    }
    base::ListValue apps;
    size_t i = 0;
    for (const App& app : kApps) {
      apps.Append(base::DictValue()
                      .Set("id", app.id)
                      .Set("name", app.name)
                      .Set("file", base::StrCat({"~/", app.file}))
                      .Set("found", static_cast<bool>(found->apps.at(i++))));
    }
    info.Set("command", std::move(command));
    info.Set("apps", std::move(apps));
  }
  return base::Value(std::move(info));
}

void SetHosting(const Profile* profile, bool on) {
  if (on) {
    Current().profiles.insert(profile);
  } else {
    Current().profiles.erase(profile);
  }
  // In a task of its own: a store going with its profile asks from inside the profile's destruction, and stopping
  // DevTools reads profiles.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce(&Apply));
}

void Shutdown() {
  Current().shut_down = true;
  Apply();
}

bool Opening() {
  return Current().opening;
}

}  // namespace wubble::agents
