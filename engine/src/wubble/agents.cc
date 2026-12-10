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

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/callback_list.h"
#include "base/command_line.h"
#include "base/json/json_reader.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/utf_string_conversions.h"
#include "base/types/expected.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/task/thread_pool.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/password_manager/factories/profile_password_store_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/common/chrome_paths.h"
#include "chrome/common/pref_names.h"
#include "components/autofill/core/common/form_field_data.h"
#include "components/autofill/core/common/unique_ids.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/password_manager/content/browser/content_password_manager_driver.h"
#include "components/password_manager/core/browser/password_form.h"
#include "components/password_manager/core/browser/password_form_cache.h"
#include "components/password_manager/core/browser/password_form_digest.h"
#include "components/password_manager/core/browser/password_manager_interface.h"
#include "components/password_manager/core/browser/password_manager_util.h"
#include "components/password_manager/core/browser/password_store/password_store_backend_error.h"
#include "components/password_manager/core/browser/password_store/password_store_consumer.h"
#include "components/password_manager/core/browser/password_store/password_store_interface.h"
#include "components/password_manager/core/browser/password_store/stored_credential.h"
#include "components/prefs/pref_service.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client_channel.h"
#include "content/public/browser/devtools_agent_host_observer.h"
#include "content/public/browser/devtools_socket_factory.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/common/content_switches.h"
#include "net/base/net_errors.h"
#include "net/base/url_util.h"
#include "net/socket/unix_domain_server_socket_posix.h"
#include "third_party/inspector_protocol/crdtp/dispatch.h"
#include "third_party/inspector_protocol/crdtp/json.h"
#include "third_party/inspector_protocol/crdtp/span.h"
#include "url/gurl.h"
#include "url/url_constants.h"
#include "wubble/busy.h"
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

// wubble's DevTools domain (engine/patches/agent-secrets.patch) and its commands: the relay's fill_secret and
// request_more.
constexpr std::string_view kDomain = "Wubble.";
constexpr std::string_view kFillSecret = "Wubble.fillSecret";
constexpr std::string_view kRequestMore = "Wubble.requestMore";

// The longest agent app name a sheet shows (a name is the connecting program's claim), and the most sites one
// request_more asks for, each at most a host name long.
constexpr size_t kClientBytes = 60;
constexpr size_t kMoreSites = 20;
constexpr size_t kSiteBytes = 253;

// Why a command was refused where a connection asked for a fill (Tainted). The relay knows the refusal by its start
// (crates/wubble-mcp exec.rs TAINTED).
constexpr char kTainted[] =
    "a saved login was filled on this site during this connection: here only commands that cannot read what a "
    "page's fields hold run (input, navigation, screenshots, the accessibility tree) until the tab leaves the site";

bool NotScript(const crdtp::Dispatchable& command);

// What a connection's sessions may still send to a tab on a host where it asked for a fill, and on targets with no
// tab (its browser target, workers): the commands that cannot read back what the page's fields hold (allowed in
// full where `ok` is null, else when it says so). An entry ending in '.' is a domain. Not DOM.* and DOMSnapshot.*
// (attributes, frameworks mirror values there), Runtime evaluation, Network.* and Fetch.* (a form's post), Debugger.*,
// Page.addScriptToEvaluateOnNewDocument, Target.sendMessageToTarget and Target.exposeDevToolsProtocol (sessions this
// check would not see). Password fields paint masked in screenshots and are masked in the accessibility tree; what a
// page shows in the clear (a username) shows there as on the screen.
struct Blind {
  std::string_view method;
  bool (*ok)(const crdtp::Dispatchable&) = nullptr;
};
constexpr Blind kBlind[] = {
    {"Input."},
    {"Emulation."},
    {"Accessibility."},
    {"Wubble."},
    {"Page.enable"},
    {"Page.disable"},
    {"Page.navigate", &NotScript},
    {"Page.reload"},
    {"Page.stopLoading"},
    {"Page.captureScreenshot"},
    {"Page.getLayoutMetrics"},
    {"Page.getFrameTree"},
    {"Page.getNavigationHistory"},
    {"Page.navigateToHistoryEntry"},
    {"Page.bringToFront"},
    {"Page.close"},
    {"Page.handleJavaScriptDialog"},
    {"Page.setLifecycleEventsEnabled"},
    {"DOM.scrollIntoViewIfNeeded"},
    {"DOM.getContentQuads"},
    {"DOM.getBoxModel"},
    {"DOM.getNodeForLocation"},
    {"DOM.resolveNode"},
    {"DOM.focus"},
    {"DOM.setFileInputFiles"},
    {"Runtime.enable"},
    {"Runtime.disable"},
    {"Runtime.releaseObject"},
    {"Runtime.releaseObjectGroup"},
    {"Runtime.runIfWaitingForDebugger"},
    {"Target.activateTarget"},
    {"Target.attachToTarget"},
    {"Target.autoAttachRelated"},
    {"Target.closeTarget"},
    {"Target.createTarget"},
    {"Target.detachFromTarget"},
    {"Target.getTargetInfo"},
    {"Target.getTargets"},
    {"Target.setAutoAttach"},
    {"Target.setDiscoverTargets"},
};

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

// A client's text as a sheet shows it: printable, at most `bytes` long.
std::string Printable(std::string text, size_t bytes) {
  std::erase_if(text, [](char c) { return base::IsAsciiControl(c); });
  base::TruncateUTF8ToByteSize(base::CollapseWhitespaceASCII(text, true), bytes, &text);
  return text;
}

// The agent app's name as a sheet shows it: the relay's claim (from its MCP client's name).
std::string NameOf(std::string client) {
  client = Printable(std::move(client), kClientBytes);
  return client.empty() ? "An agent app" : client;
}

// The agent app a connection names: its query's `client`.
std::string ClientOf(const std::string& path) {
  std::string client;
  net::GetValueForKeyInQuery(GURL("http://localhost" + path), "client", &client);
  return NameOf(std::move(client));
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

// The saved logins of a fill's site from the profile's password store: one request per fill (Fetched).
class Logins : public password_manager::PasswordStoreConsumer {
 public:
  explicit Logins(int64_t fill) : fill_(fill) {}
  base::WeakPtr<password_manager::PasswordStoreConsumer> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }

 private:
  // password_manager::PasswordStoreConsumer:
  void OnGetPasswordStoreResultsOrErrorFrom(
      password_manager::PasswordStoreInterface*,
      base::expected<std::vector<password_manager::StoredCredential>, password_manager::PasswordStoreBackendError>
          results) override;

  const int64_t fill_;
  base::WeakPtrFactory<Logins> weak_factory_{this};
};

// A fill's own part of a Request (Wubble.fillSecret).
struct Fill {
  // The field: its backendNodeId, which is Blink's DOM node id, and that is what autofill's FieldRendererId is
  // (form_util::GetFieldRendererId).
  int field = 0;
  // The login's password (else its username).
  bool password = false;
  // The site as Chrome's password store keys it (the main frame's signon realm when the agent asked).
  std::string realm;
  std::unique_ptr<Logins> fetch;
  // The site's saved logins, while the user picks one.
  std::vector<password_manager::StoredCredential> logins;
};

// A wubble command (Wubble.fillSecret, Wubble.requestMore) from its arrival to its answer on its session. Each step
// finds it again by its id, an ask's id too. One whose session or connection goes (Detached) is gone unanswered; a
// fill whose tab closes or leaves its page is answered then. Either way its sheet stops asking (AgentAskGone).
struct Request : public content::WebContentsObserver {
  int64_t id = 0;
  // The session that sent it (the answer goes there) and its connection (the root session: what a connection was
  // granted, and where it is Tainted, is keyed by it).
  raw_ptr<content::DevToolsAgentHostClientChannel> channel;
  raw_ptr<content::DevToolsAgentHostClientChannel> root;
  int call = 0;
  // The agent app's name (its claim, NameOf).
  std::string client;
  // A sheet asks the user about it (AgentAsked), not answered yet.
  bool asked = false;
  // Wubble.fillSecret, whose tab this observes.
  std::optional<Fill> fill;

  using content::WebContentsObserver::Observe;
  // content::WebContentsObserver:
  void WebContentsDestroyed() override;
  void PrimaryPageChanged(content::Page&) override;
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
  // wubble's commands on their way, by id: their ids are asks' too.
  std::map<int64_t, std::unique_ptr<Request>> requests;
  int64_t next_ask = 0;
  // What each connection (its root session) may fill without asking again: the signon realms the user allowed there
  // and the username of the login picked for each. Gone with the connection (Detached).
  std::map<const content::DevToolsAgentHostClientChannel*, std::map<std::string, std::u16string>> granted;
  // Where each connection asked for a fill (Wubble.fillSecret, allowed or not): the hosts. Its sessions on a tab
  // showing one of them, and on targets with no tab, send kBlind commands only, until the connection ends; a tab
  // that leaves for another host is free again. Ported from wubble 0.6.6 agent::Tainted (its origins as hosts, its
  // tabs left out: a tab is free once off the site).
  std::map<const content::DevToolsAgentHostClientChannel*, std::set<std::string, std::less<>>> tainted;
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

// Every hosting profile's store hears `action` (a store that does not know what it names lets it be).
void ToHosts(const base::DictValue& action) {
  ProfileManager* profiles = g_browser_process->profile_manager();
  for (Profile* profile : profiles ? profiles->GetLoadedProfiles() : std::vector<Profile*>()) {
    if (Current().profiles.contains(profile)) {
      Store::Of(profile).Dispatch(action.Clone());
    }
  }
}

// ----- wubble's commands, on a connection's browser target. fill_secret (Wubble.fillSecret): the tab's site's saved
// logins come from Chrome's password store and the browser fills the field through Chrome's own password autofill
// (ContentPasswordManagerDriver::FillField, as Chrome's actor login does); the value never goes to the client. The
// user allows each site once per connection in the agent sheet (Asking::Fill), picking the login. request_more
// (Wubble.requestMore): the user allows sites for the relay's session (Asking::MoreSites).

// Request `id` is done: it is gone, and so is its sheet's ask. Null if it was gone already.
std::unique_ptr<Request> Erase(int64_t id) {
  auto node = Current().requests.extract(id);
  if (node.empty()) {
    return nullptr;
  }
  if (node.mapped()->asked) {
    ToHosts(Action("AgentAskGone").Set("ask", static_cast<double>(id)));
  }
  return std::move(node.mapped());
}

// The answer to request `id` on its session (`error`, or done), and the request is gone.
void Reply(int64_t id, std::optional<std::string> error) {
  const std::unique_ptr<Request> request = Erase(id);
  if (!request) {
    return;
  }
  request->channel->DispatchProtocolMessageToClient(
      (error ? crdtp::CreateErrorResponse(request->call, crdtp::DispatchResponse::ServerError(*error))
             : crdtp::CreateResponse(request->call, nullptr))
          ->Serialize());
}

// Replies in a task of its own: from the tab's notifications, which the request (their observer) must outlive.
void Later(int64_t id, const char* error) {
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Reply, id, std::optional<std::string>(error)));
}

void Request::WebContentsDestroyed() {
  Later(id, "that tab closed: nothing was filled");
}

void Request::PrimaryPageChanged(content::Page&) {
  Later(id, "the tab left the page before the fill: nothing was filled");
}

// Whether `contents` is a tab of a hosted window.
bool Hosted(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  return tab && WubbleHostView::ForBrowser(tab->GetBrowserWindowInterface());
}

// The signon realm of the page's main frame (empty: not http(s), nothing is saved for it).
std::string RealmOf(content::WebContents* contents) {
  const GURL& url = contents->GetPrimaryMainFrame()->GetLastCommittedURL();
  return url.SchemeIsHTTPOrHTTPS() ? password_manager_util::GetSignonRealm(url) : std::string();
}

// Whether `field` is the login's part (its password, else its username) of a form Chrome's password manager parsed
// in the page's main frame (`driver`'s): the observed PasswordForm's password_element_renderer_id or
// username_element_renderer_id (PasswordFormCache::GetPasswordForm, found through the frame's form managers). Not a
// new password field (a sign-up), not a field Chrome did not take for a login's.
bool Parsed(password_manager::ContentPasswordManagerDriver* driver, int field, bool password) {
  password_manager::PasswordManagerInterface* manager = driver ? driver->GetPasswordManager() : nullptr;
  password_manager::PasswordFormCache* cache = manager ? manager->GetPasswordFormCache() : nullptr;
  const autofill::FieldRendererId id(field);
  const password_manager::PasswordForm* form = cache ? cache->GetPasswordForm(driver, id) : nullptr;
  return form && (password ? form->password_element_renderer_id : form->username_element_renderer_id) == id;
}

std::string NotParsed(bool password) {
  return base::StrCat({"that field is not the ", password ? "password" : "username",
                       " field of a sign-in form Wubble's password manager found in the page"});
}

password_manager::ContentPasswordManagerDriver* DriverOf(content::WebContents* contents) {
  return password_manager::ContentPasswordManagerDriver::GetForRenderFrameHost(contents->GetPrimaryMainFrame());
}

// Fills login `index` of fill `id` into its field, on the page and site the user allowed only.
void FillNow(int64_t id, size_t index) {
  Request& request = *Current().requests.at(id);
  Fill& fill = *request.fill;
  content::WebContents* contents = request.web_contents();
  if (!Hosted(contents) || RealmOf(contents) != fill.realm) {
    return Reply(id, base::StrCat({"the tab left ", fill.realm, " before the fill: nothing was filled"}));
  }
  password_manager::ContentPasswordManagerDriver* driver = DriverOf(contents);
  if (!Parsed(driver, fill.field, fill.password)) {
    return Reply(id, NotParsed(fill.password));
  }
  const password_manager::StoredCredential& login = fill.logins.at(index);
  const std::u16string value = fill.password ? login.password_value.value() : login.username_value;
  fill.logins.clear();
  driver->FillField(autofill::FieldRendererId(fill.field), value,
                    autofill::FieldPropertiesFlags::kAutofilledOnUserTrigger,
                    base::BindOnce(
                        [](int64_t id, bool filled) {
                          Reply(id, filled ? std::nullopt
                                           : std::optional<std::string>(
                                                 "that field is not an editable input of the page's main frame"));
                        },
                        id));
}

// The site's saved logins came: filled at once with the login the user picked on this connection, else the user is
// asked in the tab's window (Asking::Fill), and Answer goes on.
void Fetched(int64_t id,
             base::expected<std::vector<password_manager::StoredCredential>,
                            password_manager::PasswordStoreBackendError> results) {
  auto it = Current().requests.find(id);
  if (it == Current().requests.end()) {
    return;
  }
  Request& request = *it->second;
  Fill& fill = *request.fill;
  fill.fetch.reset();
  if (!results.has_value()) {
    return Reply(id, "Chrome's password store could not be read");
  }
  // The site's own logins, as Chrome fills a page by itself: not another site's (public suffix, affiliation), a
  // never-save entry or a federated sign-in.
  std::erase_if(*results, [&fill](const password_manager::StoredCredential& login) {
    return login.signon_realm != fill.realm || login.blocked_by_user || login.federation_origin.IsValid() ||
           login.password_value.empty();
  });
  if (results->empty()) {
    return Reply(id, base::StrCat({"no password is saved for ", fill.realm, " in Wubble's password manager"}));
  }
  fill.logins = std::move(*results);
  const auto granted = Current().granted.find(request.root);
  if (granted != Current().granted.end()) {
    const auto picked = granted->second.find(fill.realm);
    const auto login = picked == granted->second.end()
                           ? fill.logins.end()
                           : std::ranges::find(fill.logins, picked->second,
                                               &password_manager::StoredCredential::username_value);
    if (login != fill.logins.end()) {
      return FillNow(id, static_cast<size_t>(login - fill.logins.begin()));
    }
  }
  content::WebContents* contents = request.web_contents();
  if (!Hosted(contents)) {
    return Reply(id, "that tab is gone");
  }
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  WubbleHostView* window =
      WubbleHostView::ForBrowser(tabs::TabInterface::GetFromContents(contents)->GetBrowserWindowInterface());
  if (window->kind() != WubbleHostView::Kind::kWindow) {
    window = WubbleHostView::LastWindow(profile);
  }
  if (!window) {
    return Reply(id, "no Wubble window can ask the user");
  }
  base::ListValue usernames;
  for (const password_manager::StoredCredential& login : fill.logins) {
    usernames.Append(base::UTF16ToUTF8(login.username_value));
  }
  request.asked = true;
  Store::Of(profile).Dispatch(
      Action("AgentAsked")
          .Set("ask", static_cast<double>(id))
          .Set("client", request.client)
          .Set("window", window->window())
          .Set("asking", base::DictValue().Set(
                             "Fill", base::DictValue().Set("site", fill.realm).Set("logins", std::move(usernames)))));
}

void Logins::OnGetPasswordStoreResultsOrErrorFrom(
    password_manager::PasswordStoreInterface*,
    base::expected<std::vector<password_manager::StoredCredential>, password_manager::PasswordStoreBackendError>
        results) {
  // In a task of its own: the fill, which owns this consumer, may go with the step.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE,
                                                           base::BindOnce(&Fetched, fill_, std::move(results)));
}

// Wubble.fillSecret {targetId, backendNodeId, secret: "username" | "password"}: the field must be that part of a
// login form Chrome's password manager parsed in the tab's main frame (Parsed). From here on, whatever comes of it,
// the connection is Tainted on the page's host.
void FillSecret(Request& request, const base::DictValue& params) {
  const std::string* target = params.FindString("targetId");
  const std::optional<int> field = params.FindInt("backendNodeId");
  const std::string* secret = params.FindString("secret");
  if (!target || !field || !secret || (*secret != "username" && *secret != "password")) {
    return Reply(request.id, "targetId, backendNodeId and secret (\"username\" or \"password\") are needed");
  }
  scoped_refptr<content::DevToolsAgentHost> host = content::DevToolsAgentHost::GetForId(*target);
  content::WebContents* contents = host ? host->GetWebContents() : nullptr;
  if (!Hosted(contents)) {
    return Reply(request.id, "that tab is not one of Wubble's");
  }
  request.Observe(contents);
  Fill& fill = request.fill.emplace();
  fill.field = *field;
  fill.password = *secret == "password";
  fill.realm = RealmOf(contents);
  if (fill.realm.empty()) {
    return Reply(request.id, "the page is not an http(s) page: nothing is saved for it");
  }
  const GURL& url = contents->GetPrimaryMainFrame()->GetLastCommittedURL();
  Current().tainted[request.root].emplace(url.host());
  if (!Parsed(DriverOf(contents), fill.field, fill.password)) {
    return Reply(request.id, NotParsed(fill.password));
  }
  scoped_refptr<password_manager::PasswordStoreInterface> store = ProfilePasswordStoreFactory::GetForProfile(
      Profile::FromBrowserContext(contents->GetBrowserContext()), ServiceAccessType::EXPLICIT_ACCESS);
  if (!store) {
    return Reply(request.id, "this profile has no password store");
  }
  fill.fetch = std::make_unique<Logins>(request.id);
  store->GetLogins(password_manager::PasswordFormDigest(password_manager::PasswordForm::Scheme::kHtml, fill.realm, url),
                   fill.fetch->GetWeakPtr());
}

// Wubble.requestMore {sites}: the user is asked (Asking::MoreSites) in the last active hosting window; the relay adds
// the sites to its session once allowed.
void RequestMore(Request& request, const base::DictValue& params) {
  const base::ListValue none;
  const base::ListValue* sites = params.FindList("sites");
  base::ListValue shown;
  for (const base::Value& site : sites ? *sites : none) {
    std::string printable = site.is_string() ? Printable(site.GetString(), kSiteBytes) : std::string();
    if (!printable.empty()) {
      shown.Append(std::move(printable));
    }
  }
  if (shown.empty() || shown.size() > kMoreSites) {
    return Reply(request.id, base::StrCat({"sites: 1 to ", base::NumberToString(kMoreSites), " sites are needed"}));
  }
  WubbleHostView* window = AskingWindow();
  if (!window) {
    return Reply(request.id, "no Wubble window can ask the user");
  }
  request.asked = true;
  Store::Of(window->browser()->GetProfile())
      .Dispatch(Action("AgentAsked")
                    .Set("ask", static_cast<double>(request.id))
                    .Set("client", request.client)
                    .Set("window", window->window())
                    .Set("asking", base::DictValue().Set("MoreSites", base::DictValue().Set("sites", std::move(shown)))));
}

std::string_view ViewOf(crdtp::span<uint8_t> bytes) {
  return std::string_view(reinterpret_cast<const char*>(bytes.data()), bytes.size());
}

// Page.navigate where scripts may read nothing back: not to a javascript: URL, which runs in the page.
bool NotScript(const crdtp::Dispatchable& command) {
  std::string json;
  crdtp::json::ConvertCBORToJSON(command.Params(), &json);
  const std::optional<base::DictValue> params = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
  const std::string* url = params ? params->FindString("url") : nullptr;
  return url && !GURL(*url).SchemeIs(url::kJavaScriptScheme);
}

// Whether a command on `channel` may run where its connection is Tainted: no allocation until a tainted connection
// sends one (a map lookup by pointer, the target's host as a view).
bool Allowed(content::DevToolsAgentHostClientChannel* channel, const crdtp::Dispatchable& command,
             std::string_view method) {
  const auto& tainted = Current().tainted;
  const auto hosts = tainted.empty() ? tainted.end() : tainted.find(channel->GetRootChannel());
  if (hosts == tainted.end()) {
    return true;
  }
  content::WebContents* contents = channel->GetAgentHost()->GetWebContents();
  if (contents && !hosts->second.contains(contents->GetPrimaryMainFrame()->GetLastCommittedURL().host())) {
    return true;
  }
  return std::ranges::any_of(kBlind, [&](const Blind& blind) {
    const bool named = blind.method.ends_with('.') ? method.starts_with(blind.method) : method == blind.method;
    return named && (!blind.ok || blind.ok(command));
  });
}

// A command on a DevTools channel (g_wubble_devtools_command), while hosting: wubble's own on a connection's browser
// target are taken; any other goes on to Chrome unless its connection is Tainted where it runs (refused, kTainted).
bool Command(content::DevToolsAgentHostClientChannel* channel, base::span<const uint8_t> message) {
  if (!Current().running) {
    return false;
  }
  crdtp::Dispatchable command(crdtp::SpanFrom(message), std::string_view(), {});
  const std::string_view method = ViewOf(command.Method());
  if (!command.ok()) {
    return false;
  }
  const auto refuse = [&](crdtp::DispatchResponse why) {
    channel->DispatchProtocolMessageToClient(crdtp::CreateErrorResponse(command.CallId(), std::move(why))->Serialize());
    return true;
  };
  if (!method.starts_with(kDomain)) {
    return !Allowed(channel, command, method) && refuse(crdtp::DispatchResponse::ServerError(kTainted));
  }
  void (*const run)(Request&, const base::DictValue&) =
      method == kFillSecret ? &FillSecret : method == kRequestMore ? &RequestMore : nullptr;
  if (!run) {
    return refuse(crdtp::DispatchResponse::MethodNotFound(base::StrCat({"'", method, "' wasn't found"})));
  }
  if (channel->GetAgentHost()->GetType() != content::DevToolsAgentHost::kTypeBrowser) {
    return refuse(crdtp::DispatchResponse::ServerError("Wubble's commands run on the connection's browser target"));
  }
  std::string json;
  crdtp::json::ConvertCBORToJSON(command.Params(), &json);
  const std::optional<base::DictValue> params = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
  const std::string* client = params ? params->FindString("client") : nullptr;
  auto made = std::make_unique<Request>();
  Request& request = *made;
  request.id = ++Current().next_ask;
  request.channel = channel;
  request.root = channel->GetRootChannel();
  request.call = command.CallId();
  request.client = NameOf(client ? *client : std::string());
  Current().requests.emplace(request.id, std::move(made));
  const base::DictValue none;
  run(request, params ? *params : none);
  return true;
}

// A DevTools session goes (g_wubble_devtools_detached): its requests end unanswered (their sheets stop asking), and
// when it is a connection's root, the connection's requests, grants and taint go too.
void Detached(content::DevToolsAgentHostClientChannel* channel) {
  Hosting& hosting = Current();
  std::vector<int64_t> gone;
  for (const auto& [id, request] : hosting.requests) {
    if (request->channel == channel || request->root == channel) {
      gone.push_back(id);
    }
  }
  for (int64_t id : gone) {
    Erase(id);
  }
  hosting.granted.erase(channel);
  hosting.tainted.erase(channel);
}

// What DevTools clients attach to. A connection to the server is a browser target of its own while it is open
// (AgentConnection: agent tabs stay awake meanwhile, the store's rule). A tab of a hosted window with any client attached
// (an agent's, the user's DevTools) stays awake (TabBusy DevTools), and its host keeps its page in the window under the
// shell while it is hidden (WubbleHostView::Place), so it draws, takes input and gives screenshots as a shown one does.
class Attached : public content::DevToolsAgentHostObserver {
 private:
  void Report(content::DevToolsAgentHost* host, bool attached) {
    if (host->GetType() == content::DevToolsAgentHost::kTypeBrowser) {
      // The hosting profiles' stores hear it (one that stops hosting forgets its connections: SetAgents).
      ToHosts(Action("AgentConnection").Set("connection", host->GetId()).Set("open", attached));
      return;
    }
    content::WebContents* contents = host->GetWebContents();
    if (contents) {
      busy::Report(contents, "DevTools", content::DevToolsAgentHost::IsDebuggerAttached(contents));
    }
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
  g_wubble_devtools_command = &Command;
  g_wubble_devtools_detached = &Detached;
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

void Answer(int64_t ask, bool allow, std::optional<size_t> login) {
  if (auto node = Current().asks.extract(ask); !node.empty()) {
    std::move(node.mapped())
        .Run(allow ? content::DevToolsManagerDelegate::AcceptConnectionResult::kAllow
                   : content::DevToolsManagerDelegate::AcceptConnectionResult::kDeny);
    return;
  }
  const auto it = Current().requests.find(ask);
  if (it == Current().requests.end()) {
    return;
  }
  Request& request = *it->second;
  request.asked = false;
  if (!request.fill) {
    return Reply(ask, allow ? std::nullopt : std::optional<std::string>("the user did not allow those sites"));
  }
  const Fill& fill = *request.fill;
  if (!allow || !login || *login >= fill.logins.size()) {
    return Reply(ask, base::StrCat({"the user did not allow filling a saved login on ", fill.realm}));
  }
  Current().granted[request.root][fill.realm] = fill.logins[*login].username_value;
  FillNow(ask, *login);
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

void Stop() {
  Hosting& hosting = Current();
  if (!hosting.running) {
    return;
  }
  // Stopping DevTools' server drops every connection; Apply starts it again in a task of its own (it reads profiles).
  hosting.running = false;
  hosting.asks.clear();
  content::DevToolsAgentHost::StopRemoteDebuggingServer();
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce(&Apply));
}

bool Opening() {
  return Current().opening;
}

}  // namespace wubble::agents
