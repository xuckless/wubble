// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/updates.h"

#include <sys/stat.h>

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "base/base_paths.h"
#include "base/command_line.h"
#include "base/files/file.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/location.h"
#include "base/path_service.h"
#include "base/strings/string_number_conversions.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "build/build_config.h"
#include "chrome/browser/lifetime/application_lifetime.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_switches.h"
#include "content/public/browser/storage_partition.h"
#include "net/base/load_flags.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/shared_url_loader_factory.h"
#include "services/network/public/cpp/simple_url_loader.h"
#include "services/network/public/mojom/fetch_api.mojom-shared.h"
#include "url/gurl.h"
#include "url/url_constants.h"
#include "wubble/store.h"

#if BUILDFLAG(IS_WIN)
#include "chrome/browser/upgrade_detector/get_installed_version.h"
#include "components/version_info/version_info.h"
#endif

namespace wubble::updates {

namespace {

// update.rs MAX_MANIFEST: a channel manifest is a few hundred bytes.
constexpr size_t kMaxManifest = 64 * 1024;
constexpr base::TimeDelta kTimeout = base::Seconds(30);
// InstalledVersionPoller::kDefaultPollingInterval.
constexpr base::TimeDelta kPollEvery = base::Hours(2);

constexpr net::NetworkTrafficAnnotationTag kAnnotation = net::DefineNetworkTrafficAnnotation("wubble_updates", R"(
    semantics {
      sender: "wubble updates"
      description:
        "Asks GitHub Releases for Wubble's update manifest (a small JSON file naming the newest release), to say in "
        "Settings and in a notice that a newer Wubble is out."
      trigger: "Wubble opens (at most once every 6 hours), or Settings > Updates > Check now, while the setting is on."
      data: "None: a plain GET of a fixed URL. No cookies, no credentials, no identifiers."
      destination: OTHER
      destination_other: "GitHub (github.com and its release download host)."
    }
    policy {
      cookies_allowed: NO
      setting: "Settings > Updates > Check for updates when Wubble opens (off by default)."
      policy_exception_justification: "Not implemented."
    })");

#if BUILDFLAG(IS_WIN)
// Whether the installed wubble is another than the running one: Windows keeps the running chrome.exe and the installer
// writes the new version beside it (new_chrome.exe, renamed on restart), so the installed version (the registry's
// `pv`, as Chrome's own poller reads it) differs from the running one. GetInstalledVersion reads on a thread pool task
// and replies here.
void CheckReplaced(base::OnceCallback<void(bool)> reply) {
  GetInstalledVersion(base::BindOnce(
      [](base::OnceCallback<void(bool)> reply, InstalledAndCriticalVersion versions) {
        std::move(reply).Run(versions.installed_version.IsValid() &&
                             versions.installed_version != version_info::GetVersion());
      },
      std::move(reply)));
}
#else
// The kernel's name for a running program whose path another file took since (what /proc/self/exe reads then).
constexpr std::string_view kDeleted = " (deleted)";

// Whether the file at wubble's path is another than the one running: a package manager put a new wubble there.
// /proc/self/exe is the running file whatever became of its name. Blocking: a thread pool task.
bool Replaced() {
  base::FilePath exe;
  if (!base::PathService::Get(base::FILE_EXE, &exe)) {
    return false;
  }
  std::string path = exe.value();
  if (path.ends_with(kDeleted)) {
    path.erase(path.size() - kDeleted.size());
  }
  base::stat_wrapper_t running, on_disk;
  return base::File::Stat(base::FilePath("/proc/self/exe"), &running) == 0 &&
         base::File::Stat(base::FilePath(path), &on_disk) == 0 &&
         (running.st_ino != on_disk.st_ino || running.st_dev != on_disk.st_dev);
}

// Whether a package manager put a new wubble at the running one's path: `Replaced`, off the UI thread.
void CheckReplaced(base::OnceCallback<void(bool)> reply) {
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE,
      {base::MayBlock(), base::TaskPriority::BEST_EFFORT, base::TaskShutdownBehavior::CONTINUE_ON_SHUTDOWN},
      base::BindOnce(&Replaced), std::move(reply));
}
#endif

// Chrome's own switch for its poll (installed_version_poller.cc GetPollingInterval), so a test can shorten it.
base::TimeDelta PollEvery() {
  int seconds = 0;
  const std::string text =
      base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(switches::kCheckForUpdateIntervalSec);
  return base::StringToInt(text, &seconds) && seconds > 0 ? base::Seconds(seconds) : kPollEvery;
}

}  // namespace

void Fetch(Profile* profile, const GURL& url) {
  // The store's URL is a constant: only https leaves the browser.
  if (!url.is_valid() || !url.SchemeIs(url::kHttpsScheme)) {
    Store::Of(profile).Dispatch(Action("UpdateManifest").Set("body", base::Value()).Set("now", NowMs()));
    return;
  }
  auto request = std::make_unique<network::ResourceRequest>();
  request->url = url;
  request->method = "GET";
  request->credentials_mode = network::mojom::CredentialsMode::kOmit;
  request->load_flags = net::LOAD_DISABLE_CACHE;
  std::unique_ptr<network::SimpleURLLoader> loader = network::SimpleURLLoader::Create(std::move(request), kAnnotation);
  loader->SetTimeoutDuration(kTimeout);
  network::SimpleURLLoader* raw = loader.get();
  raw->DownloadToString(
      profile->GetDefaultStoragePartition()->GetURLLoaderFactoryForBrowserProcess().get(),
      base::BindOnce(
          [](std::unique_ptr<network::SimpleURLLoader>, base::WeakPtr<Profile> profile,
             std::optional<std::string> body) {
            if (profile) {
              Store::Of(profile.get())
                  .Dispatch(Action("UpdateManifest")
                                .Set("body", body ? base::Value(std::move(*body)) : base::Value())
                                .Set("now", NowMs()));
            }
          },
          std::move(loader), profile->GetWeakPtr()),
      kMaxManifest);
}

void Relaunch() {
  chrome::AttemptRelaunch();
}

Watch::Watch(Store& store) : store_(store) {
  // queued until the store's file is read, after its first Tick
  store_->Dispatch(Action("UpdateOpened").Set("wall", WallMs()));
  timer_.Start(FROM_HERE, PollEvery(), base::BindRepeating(&Watch::Poll, base::Unretained(this)));
}

Watch::~Watch() = default;

void Watch::Poll() {
  CheckReplaced(base::BindOnce(&Watch::Polled, weak_factory_.GetWeakPtr()));
}

void Watch::Polled(bool replaced) {
  if (!replaced) {
    return;
  }
  // once: the store's Ready is where its updater stays
  timer_.Stop();
  store_->Dispatch(Action("UpdateInstalled").Set("now", NowMs()));
}

}  // namespace wubble::updates
