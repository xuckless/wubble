//! Where a sidebar row dragged out of the tab list goes: one state value per window ([`Drag`])
//! and one pure [`transition`].
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble-core/src/tabdrag.rs`, the owner's own):
//! inside the tab list the row physics (the shell's `tabs.tsx`) keep owning the drag; this machine
//! decides what a drag that leaves the list means. Onto the sidebar's Spaces switcher: after a
//! rest of [`SPACE_HOVER`] the Spaces popup opens, a release on one of its Space rows moves the
//! row there, on its New Space row into a new Space; the popup closes when the drag ends or has
//! been off it for [`SPACE_HOVER`]. Onto the page's left or right edge: a split. Outside the
//! window: a new window. Changed: the window's regions are the shell's to find (BOTTOM reports
//! [`Over`], TOP the popup's line under the pointer, [`OnPopup`]), and another wubble window
//! under the pointer is never named (on Wayland no client can know it): a release outside the
//! window is always a new window. Time comes in as data (ms on the store's clock).

use serde::{Deserialize, Serialize};

use crate::state::{ItemId, SpaceId};
use crate::tabmenu::Point;

/// How long a dragged row rests on the Spaces switcher before the popup opens, and how long it
/// may be off the open popup before the popup closes, ms (0.6.6's).
pub const SPACE_HOVER: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
}

/// What is under the pointer, as BOTTOM finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Over {
    /// The sidebar: the row physics reorder.
    List,
    /// The sidebar's Spaces switcher.
    Switcher,
    /// The page's left or right edge: a split there (the store names it only when the split
    /// takes the row).
    Edge(Side),
    /// Anywhere else in the window: nothing takes the row.
    Window,
    /// Beyond the window.
    Outside,
}

/// The open Spaces popup's part under the pointer, as TOP finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnPopup {
    /// The popup, on none of its rows.
    Panel,
    Space(SpaceId),
    NewSpace,
}

/// The Spaces popup, as this drag opened it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Popup {
    Closed,
    Open,
    /// Open, the pointer off it since then (ms).
    Left(u64),
}

/// A window's drag of `row` out of its tab list.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Drag {
    pub row: ItemId,
    /// The pointer, window CSS px.
    pub at: Point,
    pub over: Over,
    /// When the pointer came over `over`.
    pub since: u64,
    pub popup: Popup,
    /// The popup's part under the pointer while it is open.
    pub on: Option<OnPopup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Input {
    /// BOTTOM: the pointer moved, dragging `row`.
    Move { row: ItemId, at: Point, over: Over },
    /// TOP: the open popup's part under the pointer.
    Popup { on: Option<OnPopup> },
    /// The button went up.
    Drop,
    /// Escape, or the pointer was taken away.
    Cancel,
}

/// What the store does for a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    OpenSpaces,
    CloseSpaces,
    ToSpace {
        row: ItemId,
        space: SpaceId,
    },
    /// A new Space, then the row moves there.
    ToNewSpace {
        row: ItemId,
    },
    Split {
        row: ItemId,
        side: Side,
    },
    NewWindow {
        row: ItemId,
    },
}

impl Drag {
    /// Whether the ghost shows: the pointer is off the list, or on the popup.
    pub fn ghost(&self) -> bool {
        self.over != Over::List || self.on.is_some()
    }

    /// When a rest opens the popup, or a time off it closes it (ms); `None` while nothing waits.
    pub fn deadline(&self) -> Option<u64> {
        match (self.over, self.popup) {
            (_, Popup::Left(left)) => Some(left + SPACE_HOVER),
            (Over::Switcher, Popup::Closed) => Some(self.since + SPACE_HOVER),
            _ => None,
        }
    }

    /// The popup after the pointer came over `over` and `on` at `now`: kept open while on the
    /// switcher or the popup, left (a while to come back) as soon as it is off both.
    fn popup(&self, now: u64) -> Popup {
        let keeps = self.over == Over::Switcher || self.on.is_some();
        match self.popup {
            Popup::Closed => Popup::Closed,
            _ if keeps => Popup::Open,
            Popup::Open => Popup::Left(now),
            left => left,
        }
    }

    /// What a release here does: a popup row over the window's regions.
    fn drop(&self) -> Option<Do> {
        let row = self.row;
        match (self.on, self.over) {
            (Some(OnPopup::Space(space)), _) => Some(Do::ToSpace { row, space }),
            (Some(OnPopup::NewSpace), _) => Some(Do::ToNewSpace { row }),
            (Some(OnPopup::Panel), _) => None,
            (None, Over::Edge(side)) => Some(Do::Split { row, side }),
            (None, Over::Outside) => Some(Do::NewWindow { row }),
            (None, Over::List | Over::Switcher | Over::Window) => None,
        }
    }

    fn closing(&self) -> Option<Do> {
        (self.popup != Popup::Closed).then_some(Do::CloseSpaces)
    }
}

/// The one transition of a window's drag (`None`: no drag). Every input is an arm here: add
/// behaviour as an arm or a [`Do`], not as state beside the drag.
pub fn transition(d: Option<Drag>, input: Input, now: u64) -> (Option<Drag>, Vec<Do>) {
    match (d, input) {
        (Some(d), Input::Move { row, at, over }) if d.row == row => {
            let since = if over == d.over { d.since } else { now };
            let moved = Drag {
                at,
                over,
                since,
                ..d
            };
            let next = Drag {
                popup: moved.popup(now),
                ..moved
            };
            tick(Some(next), now)
        }
        // a new drag (one of another row was never ended: its popup goes)
        (old, Input::Move { row, at, over }) => {
            let drag = Drag {
                row,
                at,
                over,
                since: now,
                popup: Popup::Closed,
                on: None,
            };
            let (next, mut todo) = tick(Some(drag), now);
            todo.splice(0..0, old.and_then(|o| o.closing()));
            (next, todo)
        }
        // only an open popup has a part under the pointer
        (Some(d), Input::Popup { on }) if d.popup != Popup::Closed => {
            let moved = Drag { on, ..d };
            let next = Drag {
                popup: moved.popup(now),
                ..moved
            };
            tick(Some(next), now)
        }
        (Some(d), Input::Popup { .. }) => (Some(d), vec![]),
        (Some(d), Input::Drop) => (None, d.drop().into_iter().chain(d.closing()).collect()),
        (Some(d), Input::Cancel) => (None, d.closing().into_iter().collect()),
        (None, Input::Popup { .. } | Input::Drop | Input::Cancel) => (None, vec![]),
    }
}

/// Time passed: a rest on the switcher opens the popup, a time off the open popup closes it.
pub fn tick(d: Option<Drag>, now: u64) -> (Option<Drag>, Vec<Do>) {
    let Some(d) = d else { return (None, vec![]) };
    match d.deadline() {
        Some(due) if now >= due => match d.popup {
            Popup::Closed => (
                Some(Drag {
                    popup: Popup::Open,
                    ..d
                }),
                vec![Do::OpenSpaces],
            ),
            _ => (
                Some(Drag {
                    popup: Popup::Closed,
                    on: None,
                    ..d
                }),
                vec![Do::CloseSpaces],
            ),
        },
        _ => (Some(d), vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: ItemId = ItemId(7);
    const S: SpaceId = SpaceId(2);
    const AT: Point = Point { x: 10.0, y: 20.0 };

    fn mv(over: Over) -> Input {
        Input::Move {
            row: R,
            at: AT,
            over,
        }
    }

    fn drag(over: Over, popup: Popup, on: Option<OnPopup>) -> Drag {
        Drag {
            row: R,
            at: AT,
            over,
            since: 0,
            popup,
            on,
        }
    }

    /// One row per (state, input) → (next, what the store does), at 100 ms.
    #[test]
    fn transitions() {
        let left = Popup::Left(50);
        let on_space = Some(OnPopup::Space(S));
        let other = Drag {
            row: ItemId(9),
            ..drag(Over::Switcher, Popup::Open, None)
        };
        #[allow(clippy::type_complexity)]
        let cases: Vec<(&str, Option<Drag>, Input, Option<Drag>, Vec<Do>)> = vec![
            (
                "a move out of the list starts a drag",
                None,
                mv(Over::Outside),
                Some(Drag {
                    since: 100,
                    ..drag(Over::Outside, Popup::Closed, None)
                }),
                vec![],
            ),
            (
                "a move of another row ends the old drag's popup",
                Some(other),
                mv(Over::Window),
                Some(Drag {
                    since: 100,
                    ..drag(Over::Window, Popup::Closed, None)
                }),
                vec![Do::CloseSpaces],
            ),
            (
                "the same target keeps its time",
                Some(drag(Over::Switcher, Popup::Closed, None)),
                mv(Over::Switcher),
                Some(drag(Over::Switcher, Popup::Closed, None)),
                vec![],
            ),
            (
                "a new target restarts the time",
                Some(drag(Over::Window, Popup::Closed, None)),
                mv(Over::Switcher),
                Some(Drag {
                    since: 100,
                    ..drag(Over::Switcher, Popup::Closed, None)
                }),
                vec![],
            ),
            (
                "off the switcher, the open popup is left",
                Some(drag(Over::Switcher, Popup::Open, None)),
                mv(Over::List),
                Some(Drag {
                    since: 100,
                    ..drag(Over::List, Popup::Left(100), None)
                }),
                vec![],
            ),
            (
                "back on the switcher, the popup stays",
                Some(drag(Over::Window, left, None)),
                mv(Over::Switcher),
                Some(Drag {
                    since: 100,
                    ..drag(Over::Switcher, Popup::Open, None)
                }),
                vec![],
            ),
            (
                "on a popup row, the popup stays",
                Some(drag(Over::List, left, None)),
                Input::Popup { on: on_space },
                Some(drag(Over::List, Popup::Open, on_space)),
                vec![],
            ),
            (
                "off the popup rows, the popup is left",
                Some(drag(Over::List, Popup::Open, on_space)),
                Input::Popup { on: None },
                Some(drag(Over::List, Popup::Left(100), None)),
                vec![],
            ),
            (
                "a closed popup has no rows",
                Some(drag(Over::List, Popup::Closed, None)),
                Input::Popup { on: on_space },
                Some(drag(Over::List, Popup::Closed, None)),
                vec![],
            ),
            (
                "no drag: a popup line is ignored",
                None,
                Input::Popup { on: on_space },
                None,
                vec![],
            ),
            (
                "a drop on the page's edge splits",
                Some(drag(Over::Edge(Side::Right), Popup::Closed, None)),
                Input::Drop,
                None,
                vec![Do::Split {
                    row: R,
                    side: Side::Right,
                }],
            ),
            (
                "a drop outside opens a new window",
                Some(drag(Over::Outside, Popup::Closed, None)),
                Input::Drop,
                None,
                vec![Do::NewWindow { row: R }],
            ),
            (
                "a drop on a Space row moves it there and closes the popup",
                Some(drag(Over::List, Popup::Open, on_space)),
                Input::Drop,
                None,
                vec![Do::ToSpace { row: R, space: S }, Do::CloseSpaces],
            ),
            (
                "a drop on New Space",
                Some(drag(Over::List, Popup::Open, Some(OnPopup::NewSpace))),
                Input::Drop,
                None,
                vec![Do::ToNewSpace { row: R }, Do::CloseSpaces],
            ),
            (
                "a drop on the popup's panel only closes it",
                Some(drag(Over::List, Popup::Open, Some(OnPopup::Panel))),
                Input::Drop,
                None,
                vec![Do::CloseSpaces],
            ),
            (
                "a drop back in the list is the row physics'",
                Some(drag(Over::List, Popup::Closed, None)),
                Input::Drop,
                None,
                vec![],
            ),
            (
                "a drop on the switcher does nothing",
                Some(drag(Over::Switcher, Popup::Closed, None)),
                Input::Drop,
                None,
                vec![],
            ),
            (
                "a drop elsewhere in the window does nothing",
                Some(drag(Over::Window, left, None)),
                Input::Drop,
                None,
                vec![Do::CloseSpaces],
            ),
            (
                "a cancel closes the popup it opened",
                Some(drag(Over::Outside, Popup::Open, None)),
                Input::Cancel,
                None,
                vec![Do::CloseSpaces],
            ),
            (
                "a cancel with the popup closed",
                Some(drag(Over::Outside, Popup::Closed, None)),
                Input::Cancel,
                None,
                vec![],
            ),
            ("no drag: a drop", None, Input::Drop, None, vec![]),
            ("no drag: a cancel", None, Input::Cancel, None, vec![]),
        ];
        for (name, d, input, want, todo) in cases {
            assert_eq!(transition(d, input, 100), (want, todo), "{name}");
        }
    }

    /// The rest on the switcher and the time off the popup, by the clock.
    #[test]
    fn the_popup_opens_after_a_rest_and_closes_after_a_time_away() {
        let resting = drag(Over::Switcher, Popup::Closed, None);
        let left = drag(Over::Window, Popup::Left(1_000), Some(OnPopup::Panel));
        let cases = [
            (
                "resting, too soon",
                resting,
                SPACE_HOVER - 1,
                resting,
                vec![],
            ),
            (
                "resting long enough",
                resting,
                SPACE_HOVER,
                drag(Over::Switcher, Popup::Open, None),
                vec![Do::OpenSpaces],
            ),
            (
                "away, too soon",
                left,
                1_000 + SPACE_HOVER - 1,
                left,
                vec![],
            ),
            (
                "away long enough",
                left,
                1_000 + SPACE_HOVER,
                drag(Over::Window, Popup::Closed, None),
                vec![Do::CloseSpaces],
            ),
            (
                "open and on the switcher: nothing waits",
                drag(Over::Switcher, Popup::Open, None),
                99_999,
                drag(Over::Switcher, Popup::Open, None),
                vec![],
            ),
            (
                "elsewhere with the popup closed: nothing waits",
                drag(Over::Outside, Popup::Closed, None),
                99_999,
                drag(Over::Outside, Popup::Closed, None),
                vec![],
            ),
        ];
        for (name, d, now, want, todo) in cases {
            assert_eq!(tick(Some(d), now), (Some(want), todo), "{name}");
        }
        assert_eq!(tick(None, 5), (None, vec![]), "no drag");
        assert_eq!(resting.deadline(), Some(SPACE_HOVER));
        assert_eq!(left.deadline(), Some(1_000 + SPACE_HOVER));
        // a move that rests long enough opens it at once
        let (d, todo) = transition(Some(resting), mv(Over::Switcher), SPACE_HOVER);
        assert_eq!(
            (d.map(|d| d.popup), todo),
            (Some(Popup::Open), vec![Do::OpenSpaces])
        );
    }

    #[test]
    fn the_ghost_shows_off_the_list_or_on_the_popup() {
        let cases = [
            ("in the list", drag(Over::List, Popup::Closed, None), false),
            (
                "on the popup over the list",
                drag(Over::List, Popup::Open, Some(OnPopup::Panel)),
                true,
            ),
            (
                "on the switcher",
                drag(Over::Switcher, Popup::Closed, None),
                true,
            ),
            ("outside", drag(Over::Outside, Popup::Closed, None), true),
        ];
        for (name, d, want) in cases {
            assert_eq!(d.ghost(), want, "{name}");
        }
    }
}
