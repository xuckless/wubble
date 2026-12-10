//! A sidebar row dragged out of the tab list through `reduce` (`reduce/drag.rs`): the ghost, a new
//! window, a split, the Spaces popup; and the tab menu's Move to Window.

use super::*;
use crate::tabdrag::{Input, OnPopup, Over, SPACE_HOVER, Side};
use crate::tabmenu::{Point, Target};

const AT: Point = Point { x: 900.0, y: 300.0 };

fn drag(input: Input, now: u64) -> A {
    A::TabDrag {
        window: W,
        input,
        now,
    }
}

fn mv(row: ItemId, over: Over, now: u64) -> A {
    drag(Input::Move { row, at: AT, over }, now)
}

fn phase(s: &State, surface: Surface) -> Phase {
    let phases = s.session.surfaces.get(&W);
    phases
        .and_then(|p| p.get(&surface))
        .copied()
        .unwrap_or_default()
}

fn space_of(s: &State, row: ItemId) -> Option<SpaceId> {
    let (place, _) = s.saved.locate(Node::Row(row))?;
    s.saved.space_of(&place)
}

#[test]
fn the_ghost_shows_off_the_list_and_goes_back_in_it() {
    let (mut s, [_, b, ..]) = world();
    let fx = reduce(&mut s, mv(b, Over::Window, 0));
    assert_eq!(fx, [overlay(Surface::TabDrag, Step::Show)]);
    assert_eq!(phase(&s, Surface::TabDrag), Phase::Opening);
    reduce(&mut s, surface(Surface::TabDrag, SurfaceEvent::Presented));
    let fx = reduce(&mut s, mv(b, Over::List, 1));
    assert_eq!(fx, [overlay(Surface::TabDrag, Step::ClearGlass)]);
    assert!(s.session.drags.contains_key(&W), "the drag goes on");
    // dropped back in the list: the row physics' reorder; nothing for the store
    assert_eq!(reduce(&mut s, drag(Input::Drop, 2)), []);
    assert!(s.session.drags.is_empty());
    // a closed window takes its drag with it
    reduce(&mut s, mv(b, Over::Window, 3));
    reduce(&mut s, A::WindowClosed { window: W });
    assert!(s.session.drags.is_empty());
}

#[test]
fn another_page_in_front_ends_the_drag_and_its_ghost() {
    let (mut s, [a, b, ..]) = world();
    reduce(&mut s, mv(b, Over::Window, 0));
    reduce(&mut s, surface(Surface::TabDrag, SurfaceEvent::Presented));
    let fx = reduce(&mut s, A::TabActivated { tab: tab(a) });
    assert!(s.session.drags.is_empty());
    assert!(
        fx.contains(&overlay(Surface::TabDrag, Step::ClearGlass)),
        "{fx:?}"
    );
    assert_eq!(phase(&s, Surface::TabDrag), Phase::Closing);
    // with no drag a page in front changes nothing of it
    reduce(&mut s, A::TabActivated { tab: tab(b) });
    assert!(s.session.drags.is_empty());
}

#[test]
fn a_row_dropped_outside_opens_a_new_window_with_it() {
    let (mut s, [a, b, ..]) = world();
    reduce(&mut s, mv(b, Over::Outside, 0));
    let fx = reduce(&mut s, drag(Input::Drop, 1));
    assert!(fx.contains(&E::NewWindow { tab: Some(tab(b)) }), "{fx:?}");
    assert!(
        fx.contains(&overlay(Surface::TabDrag, Step::Hide)),
        "{fx:?}"
    );
    // the first Space no window shows takes it, selected; the window keeps its selection
    assert_eq!(space_of(&s, b), Some(S2));
    assert_eq!(s.saved.space(S2).unwrap().active, Some(b));
    assert_eq!(shown(&s), (S1, Some(a)));
    // Chrome's new window shows that Space and its tab arrives there
    reduce(&mut s, A::WindowOpened { window: W2 });
    assert_eq!(s.session.windows[&W2], S2);
    reduce(
        &mut s,
        A::TabMoved {
            tab: tab(b),
            window: W2,
        },
    );
    reduce(&mut s, A::TabActivated { tab: tab(b) });
    assert_eq!(s.session.tabs[&tab(b)].window, W2);
    assert_eq!(
        (space_of(&s, b), s.saved.space(S2).unwrap().active),
        (Some(S2), Some(b))
    );
    assert_eq!(shown(&s), (S1, Some(a)));
}

#[test]
fn a_new_window_takes_a_new_space_when_every_space_is_shown() {
    let (mut s, [_, b, ..]) = world();
    s.session.windows.insert(W2, S2);
    s.session.windows.insert(WindowId(3), S3);
    let spaces = s.saved.spaces.len();
    reduce(&mut s, mv(b, Over::Outside, 0));
    reduce(&mut s, drag(Input::Drop, 1));
    let new = s.saved.spaces.last().unwrap();
    assert_eq!(s.saved.spaces.len(), spaces + 1);
    assert_eq!(new.name, format!("Space {}", spaces + 1));
    assert_eq!((space_of(&s, b), new.active), (Some(new.id), Some(b)));
    let new = new.id;
    reduce(
        &mut s,
        A::WindowOpened {
            window: WindowId(4),
        },
    );
    assert_eq!(s.session.windows[&WindowId(4)], new);
}

#[test]
fn the_selected_row_dropped_outside_hands_the_window_its_heir() {
    let (mut s, [a, b, ..]) = world();
    reduce(&mut s, mv(a, Over::Outside, 0));
    let fx = reduce(&mut s, drag(Input::Drop, 1));
    assert!(fx.contains(&E::ActivateTab { tab: tab(b) }), "{fx:?}");
    assert!(fx.contains(&E::NewWindow { tab: Some(tab(a)) }), "{fx:?}");
    assert_eq!(shown(&s), (S1, Some(b)));
    assert_eq!(space_of(&s, a), Some(S2));
}

#[test]
fn a_row_without_a_tab_opens_in_the_new_windows_start_page() {
    let (mut s, [..]) = world();
    let cold = add(&mut s, Place::Pinned(S1), "https://cold.test/", false);
    reduce(&mut s, mv(cold, Over::Outside, 0));
    let fx = reduce(&mut s, drag(Input::Drop, 1));
    assert!(fx.contains(&E::NewWindow { tab: None }), "{fx:?}");
    assert_eq!(s.saved.space(S2).unwrap().active, Some(cold));
    reduce(&mut s, A::WindowOpened { window: W2 });
    let start = A::StartPage {
        tab: TabId(500),
        window: W2,
        page: page(NEW_TAB),
        container: ContainerId::default(),
        now: 0,
    };
    let fx = reduce(&mut s, start);
    assert!(fx.contains(&E::CloseTab { tab: TabId(500) }), "{fx:?}");
    assert!(
        fx.iter().any(|e| matches!(e, E::OpenTab { window, url, .. }
            if *window == W2 && url == "https://cold.test/")),
        "{fx:?}"
    );
}

#[test]
fn a_drop_on_the_pages_edge_splits_where_it_takes_the_row() {
    let cases = [
        ("left edge", Side::Left, true),
        ("right edge", Side::Right, false),
    ];
    for (name, side, left) in cases {
        let (mut s, [a, b, ..]) = world();
        reduce(&mut s, mv(b, Over::Edge(side), 0));
        assert_eq!(s.session.drags[&W].over, Over::Edge(side), "{name}");
        reduce(&mut s, drag(Input::Drop, 1));
        let rows = if left { vec![b, a] } else { vec![a, b] };
        let split = s.saved.space(S1).unwrap().split.clone();
        assert_eq!(split.map(|s| s.rows), Some(rows), "{name}");
        assert_eq!(selected(&s), b, "{name}");
    }
    // into a split of two, at its left end
    let (mut s, [a, b, c, _]) = world();
    reduce(&mut s, A::SplitWith { window: W, row: b });
    reduce(&mut s, A::Activate { window: W, row: a });
    reduce(&mut s, mv(c, Over::Edge(Side::Left), 0));
    reduce(&mut s, drag(Input::Drop, 1));
    let split = s.saved.space(S1).unwrap().split.clone().unwrap();
    assert_eq!((split.rows, split.stops), (vec![c, a, b], even(3)));
}

#[test]
fn a_page_edge_that_cannot_take_the_row_is_no_target() {
    let (mut s, [a, b, c, _]) = world();
    let e = add(&mut s, Place::Tabs(S1), "https://e.test/", true);
    // the selected row beside itself
    reduce(&mut s, mv(a, Over::Edge(Side::Right), 0));
    assert_eq!(s.session.drags[&W].over, Over::Window, "the selected row");
    let fx = reduce(&mut s, drag(Input::Drop, 1));
    assert_eq!(fx, [overlay(Surface::TabDrag, Step::Hide)]);
    // a full split takes no fourth pane
    reduce(&mut s, A::SplitWith { window: W, row: b });
    reduce(&mut s, A::SplitWith { window: W, row: c });
    reduce(&mut s, mv(e, Over::Edge(Side::Left), 0));
    assert_eq!(s.session.drags[&W].over, Over::Window, "full");
    reduce(&mut s, drag(Input::Cancel, 1));
    assert_eq!(
        s.saved
            .space(S1)
            .unwrap()
            .split
            .as_ref()
            .unwrap()
            .rows
            .len(),
        3
    );
}

#[test]
fn a_rest_on_the_switcher_opens_the_spaces_popup_and_a_row_takes_the_tab() {
    let (mut s, [_, b, ..]) = world();
    reduce(&mut s, mv(b, Over::Switcher, 1_000));
    assert_eq!(s.next_deadline(), Some(1_000 + SPACE_HOVER));
    let tick = |now| A::Tick { now, wall: 0 };
    assert!(
        !reduce(&mut s, tick(1_000 + SPACE_HOVER - 1))
            .contains(&overlay(Surface::Spaces, Step::Show))
    );
    let fx = reduce(&mut s, tick(1_000 + SPACE_HOVER));
    assert!(fx.contains(&overlay(Surface::Spaces, Step::Show)), "{fx:?}");
    assert_eq!(phase(&s, Surface::Spaces), Phase::Opening);
    // TOP finds the pointer on Space 3's row; the release moves the row there and the popup goes
    let on = |on| drag(Input::Popup { on: Some(on) }, 1_600);
    reduce(&mut s, mv(b, Over::List, 1_550));
    reduce(&mut s, on(OnPopup::Space(S3)));
    assert_eq!(
        phase(&s, Surface::TabDrag),
        Phase::Opening,
        "over the list, on the popup"
    );
    let fx = reduce(&mut s, drag(Input::Drop, 1_700));
    assert!(fx.contains(&overlay(Surface::Spaces, Step::Hide)), "{fx:?}");
    assert_eq!(space_of(&s, b), Some(S3));
    assert_eq!(s.next_deadline(), None);
}

#[test]
fn the_popup_closes_a_while_after_the_drag_left_it() {
    let (mut s, [_, b, ..]) = world();
    reduce(&mut s, mv(b, Over::Switcher, 0));
    reduce(
        &mut s,
        A::Tick {
            now: SPACE_HOVER,
            wall: 0,
        },
    );
    reduce(&mut s, mv(b, Over::Window, 600));
    assert_eq!(s.next_deadline(), Some(600 + SPACE_HOVER));
    let fx = reduce(
        &mut s,
        A::Tick {
            now: 600 + SPACE_HOVER,
            wall: 0,
        },
    );
    assert!(fx.contains(&overlay(Surface::Spaces, Step::Hide)), "{fx:?}");
    assert_eq!(
        reduce(&mut s, drag(Input::Drop, 2_000))[..],
        [overlay(Surface::TabDrag, Step::Hide)]
    );
}

#[test]
fn new_space_on_the_popup_takes_the_row_into_a_new_space() {
    let (mut s, [_, b, ..]) = world();
    let spaces = s.saved.spaces.len();
    reduce(&mut s, mv(b, Over::Switcher, 0));
    reduce(
        &mut s,
        A::Tick {
            now: SPACE_HOVER,
            wall: 0,
        },
    );
    reduce(
        &mut s,
        drag(
            Input::Popup {
                on: Some(OnPopup::NewSpace),
            },
            600,
        ),
    );
    reduce(&mut s, drag(Input::Drop, 700));
    let new = s.saved.spaces.last().unwrap().id;
    assert_eq!(s.saved.spaces.len(), spaces + 1);
    assert_eq!(space_of(&s, b), Some(new));
    // its own Space's row takes nothing
    reduce(&mut s, mv(b, Over::Switcher, 1_000));
    reduce(
        &mut s,
        A::Tick {
            now: 2_000,
            wall: 0,
        },
    );
    let fx = reduce(
        &mut s,
        drag(
            Input::Popup {
                on: Some(OnPopup::Space(new)),
            },
            2_100,
        ),
    );
    assert_eq!(fx, []);
    reduce(&mut s, drag(Input::Drop, 2_200));
    assert_eq!(space_of(&s, b), Some(new));
    assert_eq!(tabs_of(&s, new), [Node::Row(b)]);
}

#[test]
fn move_to_window_from_the_tab_menu() {
    let (mut s, [a, b, ..]) = world();
    s.session.windows.insert(W2, S2);
    reduce(
        &mut s,
        A::OpenMenu {
            window: W,
            target: Target::Row(b),
            at: AT,
        },
    );
    let labels: Vec<String> = s.session.menus[&W]
        .entries
        .iter()
        .map(|e| e.label.clone())
        .collect();
    let index = labels
        .iter()
        .position(|l| l == "Move to Window: Work")
        .unwrap_or_else(|| panic!("{labels:?}"));
    assert!(labels.contains(&"Move to New Window".to_string()));
    let fx = reduce(
        &mut s,
        A::MenuPick {
            window: W,
            index,
            now: 0,
        },
    );
    assert!(
        fx.contains(&E::MoveTab {
            tab: tab(b),
            window: W2
        }),
        "{fx:?}"
    );
    assert!(fx.contains(&E::ActivateTab { tab: tab(b) }), "{fx:?}");
    assert_eq!(s.session.tabs[&tab(b)].window, W2);
    assert_eq!(
        (space_of(&s, b), s.saved.space(S2).unwrap().active),
        (Some(S2), Some(b))
    );
    assert_eq!(shown(&s), (S1, Some(a)));
    // Chrome reports the move it made: nothing more
    let moved = A::TabMoved {
        tab: tab(b),
        window: W2,
    };
    assert_eq!(reduce(&mut s, moved), []);
    // an essential stays in its container: no window entries
    let e = add(
        &mut s,
        Place::Essentials(ContainerId::default()),
        "https://e.test/",
        true,
    );
    reduce(
        &mut s,
        A::OpenMenu {
            window: W,
            target: Target::Row(e),
            at: AT,
        },
    );
    let entries = &s.session.menus[&W].entries;
    assert!(
        !entries
            .iter()
            .any(|e| e.label.starts_with("Move to New Window"))
    );
}
