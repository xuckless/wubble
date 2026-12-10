//! Site sound rules: the muted-sites list (a host covers its subdomains), the tab menu's
//! "Mute Site" switch, and a tab's mute with its reason as one lifecycle ([`transition`]).
//!
//! Chromium's policy, ported as rules, not code (BSD-3-Clause): `chrome/browser/ui/tabs/
//! tab_strip_model.cc` `ExecuteContextMenuCommand(CommandToggleSiteMuted)` writes the
//! `ContentSettingsType::SOUND` exception for the tab's site, and
//! `chrome/browser/content_settings/sound_content_setting_observer.cc`
//! `MuteOrUnmuteIfNecessary` applies it on each committed main-frame navigation and on each
//! change of the setting: a blocked site mutes the tab (reason "content setting"); an allowed
//! one unmutes it only when the content setting was what muted it, never a user's own mute.
//!
//! Dropped from 0.6.6: the diff of two lists and the origin URLs of an exception, which wrote
//! CEF's content settings; Chromium keeps the SOUND exceptions now, so the host only reports
//! the list and the page's site.

use serde::{Deserialize, Serialize};

use crate::url::{host_in, host_key, is_web};

/// Why a tab's page is muted, or that it is not. The store keeps one per tab (`Tab::mute`); the
/// view's mute follows from it (each [`transition`] says when to change it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mute {
    #[default]
    Unmuted,
    /// The user muted the tab (its menu row, the badge, the key): a site rule leaves it alone.
    ByUser,
    /// Its site is on the muted list.
    BySite,
}

impl Mute {
    pub fn muted(self) -> bool {
        self != Mute::Unmuted
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuteEvent {
    /// The user flipped the tab's mute.
    Toggled,
    /// The tab committed a page, or the list changed: whether the page's site is muted now.
    Site(bool),
}

/// The next mute and, when the view's mute must change, its new value.
pub fn transition(state: Mute, event: MuteEvent) -> (Mute, Option<bool>) {
    match (state, event) {
        (Mute::Unmuted, MuteEvent::Toggled) => (Mute::ByUser, Some(true)),
        (Mute::ByUser | Mute::BySite, MuteEvent::Toggled) => (Mute::Unmuted, Some(false)),
        (Mute::Unmuted, MuteEvent::Site(true)) => (Mute::BySite, Some(true)),
        (Mute::BySite, MuteEvent::Site(false)) => (Mute::Unmuted, Some(false)),
        (s @ (Mute::Unmuted | Mute::BySite), MuteEvent::Site(_)) => (s, None),
        (Mute::ByUser, MuteEvent::Site(_)) => (Mute::ByUser, None),
    }
}

/// Whether `url`'s site is muted by `sites`.
pub fn is_muted<S: AsRef<str>>(sites: &[S], url: &str) -> bool {
    is_web(url) && host_in(sites, url)
}

/// What the menu's switch does to the list for a page at `url`: take off the entry that covers
/// it (its own host, or a parent's: `example.com` for `docs.example.com`), or add its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toggle {
    Remove(String),
    Add(String),
}

/// `None` for a page that is not on the web (no http or https host): the only pages a site
/// rule names.
pub fn toggle<S: AsRef<str>>(sites: &[S], url: &str) -> Option<Toggle> {
    let host = host_key(url).filter(|_| is_web(url))?;
    Some(match sites.iter().find(|s| host_in(&[s.as_ref()], &host)) {
        Some(entry) => Toggle::Remove(entry.as_ref().to_owned()),
        None => Toggle::Add(host),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Mute; 3] = [Mute::Unmuted, Mute::ByUser, Mute::BySite];
    use Mute::{BySite as S, ByUser as U, Unmuted as N};
    use MuteEvent::{Site, Toggled};

    #[test]
    fn every_state_and_event() {
        for (state, event, next, set) in [
            (N, Toggled, U, Some(true)),
            (U, Toggled, N, Some(false)),
            // unmuting a muted site's tab holds until its next page of the site
            (S, Toggled, N, Some(false)),
            (N, Site(true), S, Some(true)),
            (N, Site(false), N, None),
            (S, Site(true), S, None),
            (S, Site(false), N, Some(false)),
            // the user's own mute stays whatever the site says
            (U, Site(true), U, None),
            (U, Site(false), U, None),
        ] {
            assert_eq!(transition(state, event), (next, set), "{state:?} {event:?}");
        }
        assert_eq!(ALL.map(Mute::muted), [false, true, true]);
    }

    #[test]
    fn a_host_covers_its_subdomains() {
        let sites = vec!["example.com".to_string()];
        assert!(is_muted(&sites, "https://docs.example.com/a"));
        assert!(is_muted(&sites, "http://example.com/"));
        assert!(!is_muted(&sites, "https://example.org/"));
        assert!(!is_muted::<String>(&[], "https://example.com/"));
    }

    #[test]
    fn the_switch_takes_off_the_covering_entry_or_adds_the_host() {
        let sites = vec!["example.com".to_string()];
        for (url, want) in [
            (
                "https://docs.example.com/x",
                Some(Toggle::Remove("example.com".into())),
            ),
            (
                "https://Music.Test/x",
                Some(Toggle::Add("music.test".into())),
            ),
            ("about:blank", None),
            ("chrome://settings", None),
        ] {
            assert_eq!(toggle(&sites, url), want, "{url}");
        }
    }
}
