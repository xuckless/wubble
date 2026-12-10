//! Auto-archive: which tabs have not been visited for long enough to move to the Archive.
//!
//! A pure rule over what the host reports per tab, with the wall clock passed in. The host
//! runs it on its tick, stores the archived pages and closes the tabs.
//! The idea (stale tabs leave the list but are not lost) is Arc's; nothing is taken from it.
//!
//! Dropped from 0.6.6: the model walk (which tab is on screen, pinned, in a split, in a window of
//! its own, private): the host states each as a [`Tab`] field now.

use serde::{Deserialize, Serialize};

use crate::state::TabId;

const HOUR_MS: i64 = 3_600_000;

/// How long a tab may stay unvisited before it is archived. The stored word is the
/// setting's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ArchiveAfter {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "12h")]
    Hours12,
    #[default]
    #[serde(rename = "24h")]
    Hours24,
    #[serde(rename = "7d")]
    Days7,
    #[serde(rename = "30d")]
    Days30,
}

impl ArchiveAfter {
    /// The age, in milliseconds, from which a tab is due; `None` when archiving is off.
    pub fn millis(self) -> Option<i64> {
        match self {
            Self::Off => None,
            Self::Hours12 => Some(12 * HOUR_MS),
            Self::Hours24 => Some(24 * HOUR_MS),
            Self::Days7 => Some(7 * 24 * HOUR_MS),
            Self::Days30 => Some(30 * 24 * HOUR_MS),
        }
    }
}

/// One tab as the archive rule sees it. `keep` are the reasons the tab is never archived.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
    /// When the user last had it on screen (unix ms); 0 when unknown.
    pub last_active_ms: i64,
    pub keep: Keep,
}

/// Why a tab is never due (each is the host's fact about the tab).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Keep {
    /// On screen in any window.
    pub shown: bool,
    pub pinned: bool,
    /// Loading or downloading.
    pub busy: bool,
    /// Playing sound.
    pub audible: bool,
    /// A pane of a split.
    pub split: bool,
    /// In a little or popup window of its own.
    pub windowed: bool,
    /// A private window's tab: nothing of it is stored.
    pub private: bool,
}

impl Keep {
    fn any(self) -> bool {
        let Keep {
            shown,
            pinned,
            busy,
            audible,
            split,
            windowed,
            private,
        } = self;
        shown || pinned || busy || audible || split || windowed || private
    }
}

/// Schemes of pages the browser itself shows: not archived (the page comes back as itself).
const INTERNAL_SCHEMES: &[&str] = &[
    "chrome",
    "chrome-untrusted",
    "chrome-search",
    "chrome-extension",
    "devtools",
    "about",
    "wubble",
    "view-source",
];

/// The tabs to archive at `now_ms` (unix milliseconds), in the order given.
///
/// A tab is due once `now_ms - last_active_ms >= after`. Never due: a tab with a [`Keep`]
/// reason; an internal page; one without a URL; a tab whose stamp is unknown (0) or in the
/// future (the clock went back).
pub fn due(tabs: &[Tab], after: ArchiveAfter, now_ms: i64) -> Vec<TabId> {
    let Some(limit) = after.millis() else {
        return vec![];
    };
    tabs.iter()
        .filter(|t| {
            let scheme = t.url.split_once(':').map_or("", |(s, _)| s);
            t.last_active_ms > 0
                && now_ms - t.last_active_ms >= limit
                && !t.url.is_empty()
                && !INTERNAL_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str())
                && !t.keep.any()
        })
        .map(|t| t.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;
    const LATE: i64 = 1_000 + 24 * H;

    fn tab(id: u64) -> Tab {
        Tab {
            id: TabId(id),
            url: "https://a.test/".into(),
            last_active_ms: 1_000,
            keep: Keep::default(),
        }
    }

    #[test]
    fn the_threshold_is_inclusive_for_every_choice() {
        for (after, limit) in [
            (ArchiveAfter::Hours12, 12 * H),
            (ArchiveAfter::Hours24, 24 * H),
            (ArchiveAfter::Days7, 7 * 24 * H),
            (ArchiveAfter::Days30, 30 * 24 * H),
        ] {
            assert_eq!(
                due(&[tab(1)], after, 999 + limit),
                vec![],
                "{after:?} early"
            );
            assert_eq!(
                due(&[tab(1)], after, 1_000 + limit),
                vec![TabId(1)],
                "{after:?}"
            );
        }
    }

    #[test]
    fn never_due_cases() {
        let mut cases: Vec<(&str, Tab, ArchiveAfter, i64)> = vec![
            ("off", tab(1), ArchiveAfter::Off, i64::MAX),
            ("clock gone back", tab(1), ArchiveAfter::Hours24, 500),
            (
                "unknown stamp",
                Tab {
                    last_active_ms: 0,
                    ..tab(1)
                },
                ArchiveAfter::Hours24,
                i64::MAX,
            ),
            (
                "no url",
                Tab {
                    url: String::new(),
                    ..tab(1)
                },
                ArchiveAfter::Hours24,
                LATE,
            ),
        ];
        for url in [
            "chrome://settings",
            "WUBBLE://start",
            "about:blank",
            "devtools://x",
        ] {
            cases.push((
                "internal",
                Tab {
                    url: url.into(),
                    ..tab(1)
                },
                ArchiveAfter::Hours24,
                LATE,
            ));
        }
        for keep in [
            Keep {
                shown: true,
                ..Keep::default()
            },
            Keep {
                pinned: true,
                ..Keep::default()
            },
            Keep {
                busy: true,
                ..Keep::default()
            },
            Keep {
                audible: true,
                ..Keep::default()
            },
            Keep {
                split: true,
                ..Keep::default()
            },
            Keep {
                windowed: true,
                ..Keep::default()
            },
            Keep {
                private: true,
                ..Keep::default()
            },
        ] {
            cases.push(("kept", Tab { keep, ..tab(1) }, ArchiveAfter::Hours24, LATE));
        }
        for (name, t, after, now) in cases {
            assert_eq!(
                due(std::slice::from_ref(&t), after, now),
                vec![],
                "{name} {t:?}"
            );
        }
    }

    #[test]
    fn due_tabs_come_in_the_given_order_among_the_others() {
        let busy = Tab {
            keep: Keep {
                busy: true,
                ..Keep::default()
            },
            ..tab(2)
        };
        assert_eq!(
            due(&[tab(3), busy, tab(1)], ArchiveAfter::Hours24, LATE),
            vec![TabId(3), TabId(1)]
        );
    }

    #[test]
    fn the_stored_words_round_trip() {
        for (word, after) in [
            ("off", ArchiveAfter::Off),
            ("12h", ArchiveAfter::Hours12),
            ("24h", ArchiveAfter::Hours24),
            ("7d", ArchiveAfter::Days7),
            ("30d", ArchiveAfter::Days30),
        ] {
            let json = format!("\"{word}\"");
            assert_eq!(serde_json::from_str::<ArchiveAfter>(&json).unwrap(), after);
            assert_eq!(serde_json::to_string(&after).unwrap(), json);
        }
        assert!(serde_json::from_str::<ArchiveAfter>("\"1h\"").is_err());
        assert_eq!(ArchiveAfter::default(), ArchiveAfter::Hours24);
    }
}
