//! Auto-archive: which tabs have not been visited for long enough to move to the Archive.
//!
//! A pure rule over the store's unpinned rows, with the wall clock passed in. The store runs it on
//! its tick (`Action::Tick`): a due row closes into `Saved::archived`, from where it reopens.
//! The idea (stale tabs leave the list but are not lost) is Arc's; nothing is taken from it.
//!
//! Dropped from 0.6.6: the model walk (which tab is on screen, pinned, in a split, in a window of
//! its own, private): the host states each as a [`Tab`] field now.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::sleep::Busy;
use crate::state::{Holder, ItemId, SpaceId, State};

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

/// The most rows `Saved::archived` keeps; the oldest go first.
pub const MAX_ARCHIVED: usize = 500;

/// The archive's setting and clock as the store saves them (`Saved::archive`); the rows it took
/// are `Saved::archived`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Archive {
    pub after: ArchiveAfter,
    /// Each unpinned row's last visit (unix ms): when its tab was last hidden, else its first tick.
    pub visited: BTreeMap<ItemId, u64>,
}

/// A row the archive took (`Saved::archived`, newest first): it reopens as itself, in its Space
/// when that still exists.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Archived {
    pub url: String,
    pub title: String,
    /// When (unix ms).
    pub archived_at_ms: u64,
    /// The row it was (ids are never handed out twice), so it reopens as itself.
    pub row: ItemId,
    pub space: SpaceId,
}

/// One row as the archive rule sees it. `keep` are the reasons it is never archived.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tab {
    pub id: ItemId,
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

/// Whether `t` may ever be due: a known stamp, a page on the web, no [`Keep`] reason.
fn archivable(t: &Tab) -> bool {
    let scheme = t.url.split_once(':').map_or("", |(s, _)| s);
    t.last_active_ms > 0
        && !t.url.is_empty()
        && !INTERNAL_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str())
        && !t.keep.any()
}

/// The tabs to archive at `now_ms` (unix milliseconds), in the order given.
///
/// A tab is due once `now_ms - last_active_ms >= after`. Never due: a tab with a [`Keep`]
/// reason; an internal page; one without a URL; a tab whose stamp is unknown (0) or in the
/// future (the clock went back).
pub fn due(tabs: &[Tab], after: ArchiveAfter, now_ms: i64) -> Vec<ItemId> {
    let Some(limit) = after.millis() else {
        return vec![];
    };
    tabs.iter()
        .filter(|t| archivable(t) && now_ms - t.last_active_ms >= limit)
        .map(|t| t.id)
        .collect()
}

/// When (unix ms) the first of `tabs` falls due, as [`due`] reads them; `None` while none will.
pub fn next_due(tabs: &[Tab], after: ArchiveAfter) -> Option<i64> {
    let limit = after.millis()?;
    tabs.iter()
        .filter(|t| archivable(t))
        .map(|t| t.last_active_ms.saturating_add(limit))
        .min()
}

/// The store's rows as the rule sees them: every row its Spaces show (essentials and pinned rows
/// kept as pinned), with its live tab's page and facts, and its stamp (0: none yet).
pub fn tabs(state: &State) -> Vec<Tab> {
    let (saved, session) = (&state.saved, &state.session);
    let shown: Vec<ItemId> = session
        .windows
        .values()
        .filter_map(|s| saved.space(*s)?.active)
        .collect();
    let split: Vec<ItemId> = saved
        .spaces
        .iter()
        .flat_map(|s| s.split.iter().flat_map(|split| split.rows.clone()))
        .collect();
    let pinned = saved
        .essentials
        .values()
        .chain(saved.spaces.iter().map(|s| &s.pinned));
    let rows = pinned
        .flat_map(|nodes| saved.flatten(nodes).into_iter().map(|r| (r, true)))
        .chain(
            saved
                .spaces
                .iter()
                .flat_map(|s| saved.flatten(&s.tabs).into_iter().map(|r| (r, false))),
        );
    rows.map(|(id, pinned)| {
        let tab = session
            .tab_of(Holder::Row(id))
            .and_then(|t| session.tabs.get(&t));
        Tab {
            id,
            url: state.page_of(id).map(|p| p.url.clone()).unwrap_or_default(),
            last_active_ms: saved.archive.visited.get(&id).map_or(0, |&at| at as i64),
            keep: Keep {
                shown: shown.contains(&id) || tab.is_some_and(|t| t.hidden_since.is_none()),
                pinned,
                busy: tab.is_some_and(|t| t.busy.iter().any(|b| *b != Busy::Audible)),
                audible: tab.is_some_and(|t| t.busy.contains(&Busy::Audible)),
                split: split.contains(&id),
                windowed: false,
                private: false,
            },
        }
    })
    .collect()
}

/// Rows of the archive rule's [`tabs`] that have no stamp yet and get one at the next tick.
pub fn unstamped(tabs: &[Tab]) -> impl Iterator<Item = ItemId> + '_ {
    tabs.iter()
        .filter(|t| !t.keep.pinned && t.last_active_ms == 0)
        .map(|t| t.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;
    const LATE: i64 = 1_000 + 24 * H;

    fn tab(id: u64) -> Tab {
        Tab {
            id: ItemId(id),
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
                vec![ItemId(1)],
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
            vec![ItemId(3), ItemId(1)]
        );
    }

    #[test]
    fn next_due_is_the_first_archivable_stamp_plus_the_limit() {
        let busy = Tab {
            last_active_ms: 1,
            keep: Keep {
                busy: true,
                ..Keep::default()
            },
            ..tab(2)
        };
        let later = Tab {
            last_active_ms: 5_000,
            ..tab(3)
        };
        let unknown = Tab {
            last_active_ms: 0,
            ..tab(4)
        };
        let tabs = [later, busy, tab(1), unknown];
        assert_eq!(next_due(&tabs, ArchiveAfter::Hours12), Some(1_000 + 12 * H));
        assert_eq!(next_due(&tabs, ArchiveAfter::Off), None);
        assert_eq!(next_due(&tabs[1..2], ArchiveAfter::Hours24), None);
        assert_eq!(unstamped(&tabs).collect::<Vec<_>>(), [ItemId(4)]);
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
