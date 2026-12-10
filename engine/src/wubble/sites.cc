// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

#include "wubble/sites.h"

#include <string>

#include "base/strings/strcat.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_pattern.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "net/base/registry_controlled_domains/registry_controlled_domain.h"
#include "url/gurl.h"
#include "wubble/store.h"

namespace wubble {

base::DictValue SitesOf(const base::Value& state) {
  base::DictValue sites;
  const auto add = [&sites](const std::string* url) {
    const GURL gurl(url ? *url : std::string());
    if (!gurl.SchemeIsHTTPOrHTTPS() || !gurl.has_host() || sites.Find(*url)) {
      return;
    }
    // As 0.6.6's tidy::site_of (psl), from Chromium's list: private registries count (github.io sites stay apart).
    std::string site = net::registry_controlled_domains::GetDomainAndRegistry(
        gurl, net::registry_controlled_domains::INCLUDE_PRIVATE_REGISTRIES);
    sites.Set(*url, site.empty() ? std::string(gurl.host()) : std::move(site));
  };
  const base::DictValue* dict = state.GetIfDict();
  const base::DictValue* rows = dict ? dict->FindDictByDottedPath("saved.rows") : nullptr;
  const base::DictValue* tabs = dict ? dict->FindDictByDottedPath("session.tabs") : nullptr;
  for (const base::DictValue* pages : {rows, tabs}) {
    if (!pages) {
      continue;
    }
    for (const auto [id, value] : *pages) {
      const base::DictValue* page = value.GetIfDict();
      // a row is a page; a tab has one
      const base::DictValue* inner = page && page->FindDict("page") ? page->FindDict("page") : page;
      add(inner ? inner->FindString("url") : nullptr);
    }
  }
  return sites;
}

void MuteSite(Profile* profile, std::string_view site, bool muted) {
  // The pattern covers the site's subdomains, as the store's list does (sitesound.rs host_in); any scheme and port.
  ContentSettingsPattern pattern = ContentSettingsPattern::FromString(base::StrCat({"[*.]", site}));
  // an IP address has no subdomains: `[*.]` makes its pattern invalid
  if (!pattern.IsValid()) {
    pattern = ContentSettingsPattern::FromString(site);
  }
  if (!pattern.IsValid()) {
    return;
  }
  HostContentSettingsMapFactory::GetForProfile(profile)->SetContentSettingCustomScope(
      pattern, ContentSettingsPattern::Wildcard(), ContentSettingsType::SOUND,
      muted ? CONTENT_SETTING_BLOCK : CONTENT_SETTING_DEFAULT);
}

MutedSites::MutedSites(Profile* profile, Store* store)
    : store_(store), map_(HostContentSettingsMapFactory::GetForProfile(profile)) {
  observation_.Observe(map_.get());
  Report();
}

MutedSites::~MutedSites() = default;

void MutedSites::Report() {
  base::ListValue sites;
  for (const ContentSettingPatternSource& rule : map_->GetSettingsForOneType(ContentSettingsType::SOUND)) {
    // the exceptions only: a host each (a `[*.]` rule's covers its subdomains, as the store reads every entry); the
    // default ("sites may play sound") is not a site
    const std::string& host = rule.primary_pattern.GetHost();
    if (rule.GetContentSetting() == CONTENT_SETTING_BLOCK && !host.empty() && !sites.contains(host)) {
      sites.Append(host);
    }
  }
  store_->Dispatch(Action("SitesMuted").Set("sites", std::move(sites)));
}

void MutedSites::OnContentSettingChanged(const ContentSettingsPattern&,
                                         const ContentSettingsPattern&,
                                         ContentSettingsTypeSet content_type_set) {
  if (content_type_set.Contains(ContentSettingsType::SOUND)) {
    Report();
  }
}

}  // namespace wubble
