// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/sponsor.h"

#include <memory>
#include <optional>
#include <utility>

#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/time/time.h"
#include "chrome/browser/profiles/profile.h"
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

namespace wubble::sponsor {

namespace {

// SponsorBlock's answer for a hash prefix: a few segments of a few videos.
constexpr size_t kMaxBody = 1 << 20;
constexpr base::TimeDelta kTimeout = base::Seconds(30);

constexpr net::NetworkTrafficAnnotationTag kAnnotation = net::DefineNetworkTrafficAnnotation("wubble_sponsorblock", R"(
    semantics {
      sender: "wubble SponsorBlock"
      description:
        "Asks SponsorBlock (sponsor.ajay.app, or the server the user set) for the sponsor and other segments of the "
        "YouTube video a tab shows, so the video skips or marks them."
      trigger: "A tab shows a YouTube video while the setting is on."
      data:
        "The first four hex digits of the SHA-256 of the video id, and the categories asked for. No cookies, no "
        "credentials."
      destination: OTHER
      destination_other: "The SponsorBlock server."
    }
    policy {
      cookies_allowed: NO
      setting: "Settings > Privacy > Skip sponsor segments on YouTube (off by default)."
      policy_exception_justification: "Not implemented."
    })");

}  // namespace

void Lookup(Profile* profile, int tab, std::string video, const GURL& url) {
  // The store builds the URL from the user's endpoint: only https leaves the browser.
  if (!url.is_valid() || !url.SchemeIs(url::kHttpsScheme)) {
    Store::Of(profile).Dispatch(
        Action("SponsorFound").Set("tab", tab).Set("video", std::move(video)).Set("body", base::Value()));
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
          [](std::unique_ptr<network::SimpleURLLoader>, base::WeakPtr<Profile> profile, int tab, std::string video,
             std::optional<std::string> body) {
            if (profile) {
              Store::Of(profile.get())
                  .Dispatch(Action("SponsorFound")
                                .Set("tab", tab)
                                .Set("video", std::move(video))
                                .Set("body", body ? base::Value(std::move(*body)) : base::Value()));
            }
          },
          std::move(loader), profile->GetWeakPtr(), tab, std::move(video)),
      kMaxBody);
}

}  // namespace wubble::sponsor
