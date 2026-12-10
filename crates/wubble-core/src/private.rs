//! Private windows: the store of an off-the-record profile (Chrome's incognito window, Ctrl+Shift+N), as wubble
//! 0.6.6 drew them (`Space::private`, `model/windows.rs` `add_private_window`). The host makes it for the profile's
//! first private window and gives it nothing to load; [`Action::Private`] turns it private with its profile's settings
//! and keeps them in line (its profile's store owns them). Nothing of it is saved: the host has no file for it, and it
//! runs none of the effects its profile's store owns ([`parents`]). Each private window shows a private Space of its
//! own, made with it and gone with it; the window is locked to it, and has no Boost editor (reduce.rs refuses them).
//!
//! [`Action::Private`]: crate::Action::Private

use crate::Effect;
use crate::archive::ArchiveAfter;
use crate::state::{ItemId, Node, Saved, Space, SpaceId, State, WindowId, default_space};

/// A private window's Space: its name, icon (an emoji, as the Agent space's) and the design's space whose colours it
/// takes (0.6.6's `PRIVATE_TINT`, the second swatch: lilac, as Firefox's private purple).
pub const PRIVATE_SPACE: (&str, &str, usize) = ("Private", "\u{1F576}\u{FE0F}", 1);

/// The effects a private store never runs: its profile's store owns them. Its document is never written (`Persist`),
/// the page scripts are the profile's (Boosts apply in private windows from its table), an agent never works in a
/// private window (`Hosting`), and the history it would expire is the profile's (`ExpireHistory`).
pub fn parents(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Persist
            | Effect::PageScripts { .. }
            | Effect::Hosting { .. }
            | Effect::ExpireHistory { .. }
    )
}

/// `Action::Private`: the store is a private window's from now on, with `parent`'s settings. The first turns it private
/// (a fresh document: one private Space, nothing else); each later one only follows the settings.
pub fn private(state: &mut State, parent: &Saved) {
    if !std::mem::replace(&mut state.private, true) {
        state.saved = emptied(&state.saved);
    }
    follow(&mut state.saved, parent);
}

/// `Action::Private`'s `parent`, read through a JSON value: `Action` is internally tagged, so serde buffers its fields,
/// and a buffered map no longer reads its keys ("4") as the ids `Saved`'s maps are keyed by (`archive.visited`).
pub fn parent_from_json<'de, D: serde::Deserializer<'de>>(json: D) -> Result<Box<Saved>, D::Error> {
    let value = <serde_json::Value as serde::Deserialize>::deserialize(json)?;
    serde_json::from_value(value)
        .map(Box::new)
        .map_err(serde::de::Error::custom)
}

/// The Space `window` (opening now) shows: `space` (the one the store would pick) while no window shows it; in a
/// private store, a new private Space when one does (each private window has its own).
pub fn own_space(state: &mut State, space: SpaceId) -> SpaceId {
    let shown = state.session.windows.values().any(|s| *s == space);
    match state.private && shown {
        true => add_space(&mut state.saved),
        false => space,
    }
}

/// Whether `row` is in another private window's Space than `window`'s: activating it there would swap the two
/// windows' Spaces, so a private store refuses it. An essential belongs to no Space (every window has it).
pub fn elsewhere(state: &State, window: WindowId, row: ItemId) -> bool {
    let saved = &state.saved;
    let space = saved
        .locate(Node::Row(row))
        .and_then(|(place, _)| saved.space_of(&place));
    state.private && space.is_some_and(|s| state.session.windows.get(&window) != Some(&s))
}

/// A private window closed: its Space goes with its rows and folders, unrecorded (no undo); with the last, everything
/// private goes and one fresh Space waits for the next window. A normal store keeps its Spaces.
pub fn window_closed(state: &mut State, space: SpaceId) {
    if !state.private {
        return;
    }
    let saved = &mut state.saved;
    if saved.spaces.len() < 2 {
        *saved = emptied(saved);
        return;
    }
    let Some(i) = saved.spaces.iter().position(|s| s.id == space) else {
        return;
    };
    let s = saved.spaces.remove(i);
    let nodes = [s.pinned.as_slice(), s.tabs.as_slice()].concat();
    for row in saved.flatten(&nodes) {
        saved.rows.remove(&row);
    }
    for folder in saved.folders_under(&nodes) {
        saved.folders.remove(&folder);
    }
    saved.closed.retain(|c| c.space != space);
    if saved.last_space == space {
        saved.last_space = saved.spaces[0].id;
    }
}

/// The settings a private store takes from its profile's: how the sidebar, the panes, motion, sleep, video controls,
/// Boosts, SponsorBlock, page tools, page themes, browsing, quitting and the media downloader behave. Not the Spaces,
/// rows, routes or imports (the profile's own), agents and their apps (never in a private window), the updater (the
/// profile's store checks) or the archive (a private row is never archived).
fn follow(own: &mut Saved, parent: &Saved) {
    own.sidebar = parent.sidebar;
    own.sleep = parent.sleep;
    own.appearance = parent.appearance;
    own.video.clone_from(&parent.video);
    own.boosts.clone_from(&parent.boosts);
    own.boosting = parent.boosting;
    own.sponsor.clone_from(&parent.sponsor);
    own.pagetools.clone_from(&parent.pagetools);
    own.page_themes.clone_from(&parent.page_themes);
    own.media.clone_from(&parent.media);
    own.panel_width = parent.panel_width;
    own.devtools_width = parent.devtools_width;
    own.browse.clone_from(&parent.browse);
    own.warn_quit = parent.warn_quit;
}

/// A private document with nothing open: `saved`'s settings and ids, one private Space.
fn emptied(saved: &Saved) -> Saved {
    let mut out = Saved {
        next_id: saved.next_id,
        spaces: Vec::new(),
        ..Saved::default()
    };
    out.archive.after = ArchiveAfter::Off;
    follow(&mut out, saved);
    out.last_space = add_space(&mut out);
    out
}

/// A new private Space, after the others.
fn add_space(saved: &mut Saved) -> SpaceId {
    let (name, icon, colours) = PRIVATE_SPACE;
    let id = SpaceId(saved.fresh_id());
    saved.spaces.push(Space {
        name: name.into(),
        icon: icon.into(),
        ..default_space(colours, id)
    });
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        Closed, Holder, ItemId, Node, Page, Place, SidebarMode, Tab, TabId, WindowId,
    };
    use crate::{Action, reduce};

    const W1: WindowId = WindowId(1);
    const W2: WindowId = WindowId(2);

    /// A profile's store with settings of its own and rows, Spaces and routes a private store must not take.
    fn parent() -> Saved {
        let mut p = Saved::default();
        p.sidebar.mode = SidebarMode::Rail;
        p.sidebar.width = 200;
        p.appearance.calm = true;
        p.boosting = false;
        p.agents.host = true;
        p.update.check = true;
        p.browse.full_urls = true;
        p.warn_quit = !p.warn_quit;
        let row = p.add_page(Page {
            url: "https://parent.test/".into(),
            title: String::new(),
        });
        p.spaces[0].tabs.push(Node::Row(row));
        p.archive.visited.insert(row, 1_796_877_453_947);
        p
    }

    /// A private store as the host makes it: a new store, then `Private`, as JSON (the host sends the profile's saved
    /// document: its maps keyed by id have string keys).
    fn private_store() -> State {
        let mut s = State::default();
        let json = serde_json::to_string(&Action::Private {
            parent: Box::new(parent()),
        })
        .unwrap();
        let fx = reduce(&mut s, serde_json::from_str(&json).expect("Private parses"));
        assert!(fx.iter().all(|e| !parents(e)), "{fx:?}");
        s
    }

    fn opened(s: &mut State, window: WindowId) -> SpaceId {
        reduce(s, Action::WindowOpened { window });
        s.session.windows[&window]
    }

    /// Adds a live row to `space`'s tabs (and a closed one of it), as browsing in its window would.
    fn browse(s: &mut State, space: SpaceId) -> ItemId {
        let page = Page {
            url: "https://private.test/".into(),
            title: String::new(),
        };
        let row = s.saved.add_page(page.clone());
        s.saved.space_mut(space).unwrap().tabs.push(Node::Row(row));
        let window = s.session.windows.iter().find(|(_, sp)| **sp == space);
        let window = *window.expect("a window shows it").0;
        let tab = Tab::new(Holder::Row(row), window, page.clone(), Default::default());
        s.session.tabs.insert(TabId(row.0 + 100), tab);
        s.saved.closed.push(Closed {
            row: Some(ItemId(999)),
            page,
            space,
            index: 0,
            group: None,
        });
        row
    }

    #[test]
    fn a_private_store_takes_the_settings_and_nothing_else() {
        let s = private_store();
        let p = parent();
        let cases: [(&str, bool); 13] = [
            ("private", s.private),
            ("sidebar", s.saved.sidebar == p.sidebar),
            ("appearance", s.saved.appearance == p.appearance),
            ("boosting", s.saved.boosting == p.boosting),
            ("one Space", s.saved.spaces.len() == 1),
            ("named Private", s.saved.spaces[0].name == PRIVATE_SPACE.0),
            ("shown next", s.saved.last_space == s.saved.spaces[0].id),
            ("no rows", s.saved.rows.is_empty()),
            ("browsing", s.saved.browse == p.browse),
            ("quitting", s.saved.warn_quit == p.warn_quit),
            ("no agents", !s.saved.agents.host),
            ("no update checks", !s.saved.update.check),
            ("never archived", s.saved.archive.after == ArchiveAfter::Off),
        ];
        for (name, ok) in cases {
            assert!(ok, "{name}");
        }
    }

    #[test]
    fn a_later_private_follows_the_settings_and_keeps_the_windows() {
        let mut s = private_store();
        let space = opened(&mut s, W1);
        let row = browse(&mut s, space);
        let mut p = parent();
        p.appearance.breathe = true;
        p.sidebar.mode = SidebarMode::Hidden;
        reduce(
            &mut s,
            Action::Private {
                parent: Box::new(p),
            },
        );
        assert!(s.saved.appearance.breathe);
        assert_eq!(s.saved.sidebar.mode, SidebarMode::Hidden);
        assert_eq!(s.session.windows[&W1], space);
        assert!(s.saved.rows.contains_key(&row));
    }

    #[test]
    fn each_private_window_shows_a_space_of_its_own() {
        let mut s = private_store();
        let first = s.saved.spaces[0].id;
        assert_eq!(
            opened(&mut s, W1),
            first,
            "the first takes the waiting Space"
        );
        let second = opened(&mut s, W2);
        assert_ne!(second, first, "the second gets a new one");
        assert_eq!(s.saved.spaces.len(), 2);
        assert_eq!(s.saved.space(second).unwrap().name, PRIVATE_SPACE.0);
        assert_eq!(
            opened(&mut s, W2),
            second,
            "a window opened twice keeps its Space"
        );
    }

    #[test]
    fn a_normal_store_never_makes_private_spaces() {
        let mut s = State::default();
        let spaces = s.saved.spaces.len();
        for w in 1..=5 {
            opened(&mut s, WindowId(w));
        }
        assert_eq!(s.saved.spaces.len(), spaces);
        let space = s.session.windows[&W1];
        reduce(&mut s, Action::WindowClosed { window: W1 });
        assert!(s.saved.space(space).is_some(), "its Space stays");
    }

    #[test]
    fn a_closed_private_window_takes_its_space_with_it() {
        let mut s = private_store();
        let first = opened(&mut s, W1);
        let second = opened(&mut s, W2);
        let gone = browse(&mut s, second);
        let kept = browse(&mut s, first);
        reduce(&mut s, Action::WindowClosed { window: W2 });
        assert!(s.saved.space(second).is_none());
        assert!(!s.saved.rows.contains_key(&gone));
        assert!(s.saved.closed.iter().all(|c| c.space != second), "no undo");
        assert!(s.saved.rows.contains_key(&kept));
        // the last: everything private goes, one fresh Space waits
        reduce(&mut s, Action::WindowClosed { window: W1 });
        assert_eq!(s.saved.spaces.len(), 1);
        assert_ne!(s.saved.spaces[0].id, first);
        assert!(s.saved.rows.is_empty() && s.saved.closed.is_empty());
        assert_eq!(s.saved.appearance, parent().appearance, "the settings stay");
        assert!(s.private);
    }

    #[test]
    fn a_private_store_refuses_other_spaces_and_the_boost_editor() {
        let mut s = private_store();
        let first = opened(&mut s, W1);
        let second = opened(&mut s, W2);
        let before = s.clone();
        let refused = [
            Action::ActivateSpace {
                window: W1,
                space: second,
            },
            Action::CreateSpace {
                window: W1,
                container: Default::default(),
            },
            Action::AddSpace,
            Action::DeleteSpace { space: first },
            Action::MoveSpace {
                space: second,
                index: 0,
            },
            Action::SetSpaceContainer {
                space: first,
                container: crate::state::ContainerId("work".into()),
            },
            Action::NewBoost { window: W1 },
            Action::EditBoost { window: W1, id: 1 },
            Action::ToggleBoost { window: W1, id: 1 },
        ];
        for action in refused {
            let name = format!("{action:?}");
            assert_eq!(reduce(&mut s, action), [], "{name}");
            assert_eq!(s, before, "{name}");
        }
    }

    #[test]
    fn a_row_of_another_private_window_stays_there() {
        let mut s = private_store();
        let first = opened(&mut s, W1);
        let second = opened(&mut s, W2);
        let mine = browse(&mut s, first);
        let theirs = browse(&mut s, second);
        let before = s.clone();
        let refused = Action::Activate {
            window: W1,
            row: theirs,
        };
        assert_eq!(reduce(&mut s, refused), []);
        assert_eq!(s, before, "no Space swapped");
        // its own row still activates
        reduce(
            &mut s,
            Action::Activate {
                window: W1,
                row: mine,
            },
        );
        assert_eq!(s.saved.space(first).unwrap().active, Some(mine));
        assert_eq!(
            (s.session.windows[&W1], s.session.windows[&W2]),
            (first, second)
        );
        // a normal store still switches the window to the row's Space
        let mut normal = State::default();
        opened(&mut normal, W1);
        let other = normal.saved.spaces[1].id;
        let row = normal.saved.add_page(Page::default());
        normal
            .saved
            .space_mut(other)
            .unwrap()
            .tabs
            .push(Node::Row(row));
        reduce(&mut normal, Action::Activate { window: W1, row });
        assert_eq!(normal.session.windows[&W1], other);
    }

    #[test]
    fn a_private_store_runs_nothing_its_profile_owns() {
        let mut s = private_store();
        let space = opened(&mut s, W1);
        // a change of the document: a normal store would persist it
        let action = Action::CreateFolder {
            to: Place::Tabs(space),
            index: 0,
            name: "F".into(),
        };
        assert_eq!(reduce(&mut s, action), []);
        let mut normal = State::default();
        let action = Action::CreateFolder {
            to: Place::Tabs(normal.saved.spaces[0].id),
            index: 0,
            name: "F".into(),
        };
        assert_eq!(reduce(&mut normal, action), [Effect::Persist]);
    }

    #[test]
    fn a_row_opened_in_another_profile_goes_unrecorded() {
        let mut s = private_store();
        let space = opened(&mut s, W1);
        let start = browse(&mut s, space);
        s.saved.closed.clear();
        reduce(
            &mut s,
            Action::Open {
                window: W1,
                url: "chrome://wubble-settings/".into(),
                mode: crate::OpenMode::NewTab,
                transition: Default::default(),
            },
        );
        let (&request, _) = s.session.requests.iter().next().expect("an open waits");
        reduce(&mut s, Action::OpenedElsewhere { request });
        assert!(!s.session.requests.contains_key(&request));
        assert!(s.saved.closed.is_empty(), "no undo of it");
        let left = s.saved.space(space).unwrap();
        assert_eq!(left.tabs, [Node::Row(start)], "its row went");
        assert_eq!(left.active, Some(start), "the row before is selected again");
        // nothing waits: nothing happens
        assert_eq!(reduce(&mut s, Action::OpenedElsewhere { request }), []);
    }
}
