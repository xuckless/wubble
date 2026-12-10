//! Settings that only change what the store already does: Shift+click peeks, full URLs in the address field, tabs the
//! sleep policy leaves awake, how long history is kept, the video controls' switch and the pages' accessibility media
//! features. One saved struct, written whole by `Action::SetBrowse` (as `SetPageTools` writes its own); each field is
//! read where the thing it changes is decided (`State::sleepers`, `Action::Open`'s video snapshot, the host's hooks).
//!
//! From wubble 0.6.6 `crates/wubble-core/src/settings.rs` (PEEK, FULL_URLS, KEEP_PINNED, NEVER_SLEEP, KEEP_HISTORY,
//! VIDEO_CONTROLS, REDUCE_MOTION, CONTRAST): our own code.

use serde::{Deserialize, Serialize};

use crate::pagetheme::{Contrast, Motion};
use crate::url::host_in;

/// The most days history may be kept for (the choices Settings offers are far below it; a stored value above is cut).
pub const MAX_HISTORY_DAYS: u32 = 3650;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowsePrefs {
    /// A Shift+click on a link peeks at it (off: Chrome's new window).
    pub peek: bool,
    /// The address field shows the whole URL, scheme and path included.
    pub full_urls: bool,
    /// Pinned tabs and essentials are never frozen or unloaded.
    pub keep_pinned_loaded: bool,
    /// Sites (and what is below them) whose tabs are never frozen or unloaded.
    pub never_sleep: Vec<String>,
    /// History older than this many days is deleted (`None`: kept, Chrome's own expiry).
    pub history_days: Option<u32>,
    /// The video controls over a page's video (off: no strip anywhere).
    pub video_controls: bool,
    /// `prefers-reduced-motion` and `prefers-contrast` for pages.
    pub motion: Motion,
    pub contrast: Contrast,
}

impl Default for BrowsePrefs {
    fn default() -> Self {
        Self {
            peek: true,
            full_urls: false,
            keep_pinned_loaded: false,
            never_sleep: Vec::new(),
            history_days: None,
            video_controls: true,
            motion: Motion::Auto,
            contrast: Contrast::Auto,
        }
    }
}

impl BrowsePrefs {
    /// These as stored: the sites as hosts without duplicates, the days within [`MAX_HISTORY_DAYS`] (none for zero).
    pub fn checked(mut self) -> Self {
        let mut seen = Vec::new();
        for site in self.never_sleep {
            seen.extend(crate::url::host_key(&site).filter(|h| !seen.contains(h)));
        }
        self.never_sleep = seen;
        self.history_days = self
            .history_days
            .filter(|d| *d > 0)
            .map(|d| d.min(MAX_HISTORY_DAYS));
        self
    }

    /// Whether the sleep policy must leave the tab showing `url` alone: a site listed, or a pinned row.
    pub fn keeps_awake(&self, url: &str, pinned: bool) -> bool {
        (pinned && self.keep_pinned_loaded) || host_in(&self.never_sleep, url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action, Effect};
    use crate::reduce;
    use crate::state::State;

    #[test]
    fn checked_keeps_hosts_once_and_bounds_the_days() {
        let p = BrowsePrefs {
            never_sleep: vec![
                "https://Mail.test/inbox".into(),
                "mail.test".into(),
                " ".into(),
            ],
            history_days: Some(100_000),
            ..BrowsePrefs::default()
        }
        .checked();
        assert_eq!(p.never_sleep, ["mail.test"]);
        assert_eq!(p.history_days, Some(MAX_HISTORY_DAYS));
        let zero = BrowsePrefs {
            history_days: Some(0),
            ..BrowsePrefs::default()
        };
        assert_eq!(zero.checked().history_days, None);
    }

    #[test]
    fn what_stays_awake() {
        let p = BrowsePrefs {
            keep_pinned_loaded: true,
            never_sleep: vec!["mail.test".into()],
            ..BrowsePrefs::default()
        };
        assert!(p.keeps_awake("https://a.test/", true));
        assert!(!p.keeps_awake("https://a.test/", false));
        assert!(p.keeps_awake("https://x.mail.test/", false));
        assert!(!BrowsePrefs::default().keeps_awake("https://a.test/", true));
    }

    #[test]
    fn words_are_the_stored_ones() {
        let json = r#"{"motion":"allow","contrast":"forced"}"#;
        let p: BrowsePrefs = serde_json::from_str(json).unwrap();
        assert_eq!(
            (p.motion, p.contrast),
            (Motion::NoPreference, Contrast::Forced)
        );
        assert!(p.peek && p.video_controls);
    }

    #[test]
    fn a_change_is_stored_checked_and_acts() {
        let mut s = State::default();
        let set = |s: &mut State, browse| reduce(s, Action::SetBrowse { browse });
        let browse = BrowsePrefs {
            history_days: Some(30),
            motion: Motion::Reduce,
            never_sleep: vec!["Mail.test".into()],
            ..BrowsePrefs::default()
        };
        let fx = set(&mut s, browse.clone());
        assert_eq!(s.saved.browse.never_sleep, ["mail.test"]);
        assert_eq!(
            fx,
            [
                Effect::ExpireHistory { days: 30 },
                Effect::PageTheme { tabs: vec![] },
                Effect::Persist
            ]
        );
        // the same again changes nothing; history kept for good asks no deletion
        assert_eq!(set(&mut s, browse.clone()), []);
        let kept = BrowsePrefs {
            history_days: None,
            ..browse
        };
        assert_eq!(set(&mut s, kept), [Effect::Persist]);
    }

    #[test]
    fn a_hidden_site_shows_again() {
        let mut s = State::default();
        s.saved.video.hidden.insert("a.test".into());
        reduce(
            &mut s,
            Action::ShowVideoSite {
                site: "a.test".into(),
            },
        );
        assert!(s.saved.video.hidden.is_empty());
    }
}
