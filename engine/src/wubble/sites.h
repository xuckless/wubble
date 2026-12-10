// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Sites as Chromium reads them, for the store's tab tools: the registrable domain tidy groups rows by
// (net::registry_controlled_domains, Chromium's public suffix list), and the muted sites, which are Chrome's SOUND
// content setting: Chrome owns the list (its own sound observer mutes the sites' pages; chrome://settings/content/sound
// edits it), the store hears it (Action::SitesMuted) and asks for changes (Effect::SiteSound).

#ifndef WUBBLE_SITES_H_
#define WUBBLE_SITES_H_

#include <string_view>

#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/scoped_observation.h"
#include "base/values.h"
#include "components/content_settings/core/browser/content_settings_observer.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"

class Profile;

namespace wubble {

// {url: site} for every address in the store's state `state` (its rows and its tabs' pages): the registrable domain
// (a.b.example.co.uk -> example.co.uk), else the host (localhost, an IP address); web pages only. For
// Action::TidyTabs.
base::DictValue SitesOf(const base::Value& state);

// Chrome's SOUND exception for `site` and its subdomains: blocked (`muted`) or back to the default (Effect::SiteSound).
void MuteSite(Profile* profile, std::string_view site, bool muted);

class Store;

// Reports Chrome's muted sites to the profile's store (Action::SitesMuted {sites}): the hosts of its SOUND exceptions
// that block, made now and again on every change of them. Owned by the store.
class MutedSites : public content_settings::Observer {
 public:
  MutedSites(Profile* profile, Store* store);
  MutedSites(const MutedSites&) = delete;
  MutedSites& operator=(const MutedSites&) = delete;
  ~MutedSites() override;

 private:
  void Report();
  // content_settings::Observer:
  void OnContentSettingChanged(const ContentSettingsPattern& primary_pattern,
                               const ContentSettingsPattern& secondary_pattern,
                               ContentSettingsTypeSet content_type_set) override;

  raw_ptr<Store> store_;
  scoped_refptr<HostContentSettingsMap> map_;
  base::ScopedObservation<HostContentSettingsMap, content_settings::Observer> observation_{this};
};

}  // namespace wubble

#endif  // WUBBLE_SITES_H_
