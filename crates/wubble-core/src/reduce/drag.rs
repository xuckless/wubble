//! A sidebar row dragged out of the tab list (`tabdrag.rs`) as the reducer runs it, and the moves
//! a drop ends in that the tab menu shares (Move to Window, a new Space). Arms of the parent's
//! `apply`, kept here so `reduce.rs` stays one line per action; they reuse its row helpers
//! (`rehome`, `split_into`, `activate`, `step`).

use super::{activate, rehome, split_adding, split_into, step, tabs, unshown, window_of};
use crate::action::Effect;
use crate::state::{Holder, ItemId, Node, Space, SpaceId, State, WindowId, default_space};
use crate::surface::{Phase, Surface, SurfaceEvent};
use crate::tabdrag::{self, Do, Drag, Input, Over};
use crate::tabmenu::Run;

/// `input` of `window`'s drag at `now`.
pub(super) fn input(
    state: &mut State,
    window: WindowId,
    input: Input,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    state.session.windows.get(&window)?;
    // a page edge counts only where a split takes the row
    let input = match input {
        Input::Move {
            row,
            at,
            over: Over::Edge(side),
        } if split_adding(state, window, row, Some(side)).is_none() => Input::Move {
            row,
            at,
            over: Over::Window,
        },
        input => input,
    };
    let d = state.session.drags.remove(&window);
    let (next, todo) = tabdrag::transition(d, input, now);
    follow(state, window, next, todo, fx);
    Some(())
}

/// Time passed: each window's drag waits on the Spaces switcher or off the popup.
pub(super) fn tick(state: &mut State, now: u64, fx: &mut Vec<Effect>) {
    let windows: Vec<WindowId> = state.session.drags.keys().copied().collect();
    for window in windows {
        let d = state.session.drags.remove(&window);
        let (next, todo) = tabdrag::tick(d, now);
        follow(state, window, next, todo, fx);
    }
}

/// Keeps `window`'s drag, does what it asks, then shows its ghost while the drag wants one.
fn follow(
    state: &mut State,
    window: WindowId,
    next: Option<Drag>,
    todo: Vec<Do>,
    fx: &mut Vec<Effect>,
) {
    if let Some(d) = next {
        state.session.drags.insert(window, d);
    }
    for d in todo {
        run(state, window, d, fx);
    }
    let ghost = state.session.drags.get(&window).is_some_and(Drag::ghost);
    let phase = state.session.surfaces.get(&window);
    let phase = phase.and_then(|s| s.get(&Surface::TabDrag)).copied();
    let shown = matches!(phase, Some(Phase::Opening | Phase::Open));
    if ghost != shown {
        let event = match ghost {
            true => SurfaceEvent::Open,
            false => SurfaceEvent::Close,
        };
        step(state, window, Surface::TabDrag, event, fx);
    }
}

/// What a drag asks of the store, in `window`.
fn run(state: &mut State, window: WindowId, d: Do, fx: &mut Vec<Effect>) {
    match d {
        Do::OpenSpaces => step(state, window, Surface::Spaces, SurfaceEvent::Open, fx),
        Do::CloseSpaces => step(state, window, Surface::Spaces, SurfaceEvent::Close, fx),
        Do::ToSpace { row, space } => _ = to_space(state, window, row, space, fx),
        Do::ToNewSpace { row } => {
            let space = new_space(state);
            _ = to_space(state, window, row, space, fx);
        }
        Do::Split { row, side } => _ = split_into(state, window, row, Some(side), fx),
        Do::NewWindow { row } => _ = to_window(state, row, None, fx),
    }
}

/// `row` into `space`, as the tab menu's Move to Space moves it; nothing when it is there.
fn to_space(
    state: &mut State,
    window: WindowId,
    row: ItemId,
    space: SpaceId,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let (place, _) = state.saved.locate(Node::Row(row))?;
    if state.saved.space_of(&place) == Some(space) {
        return None;
    }
    tabs::run_menu(state, window, Run::MoveToSpace { tab: row, space }, fx)
}

/// A new Space as the Spaces popup's New Space makes one (the shell's `act.newSpace`: "Space n",
/// the design's looks in turn).
fn new_space(state: &mut State) -> SpaceId {
    let n = state.saved.spaces.len();
    let id = SpaceId(state.saved.fresh_id());
    state.saved.spaces.push(Space {
        name: format!("Space {}", n + 1),
        ..default_space(n, id)
    });
    id
}

/// `row` of a Space into the Space window `to` shows, selected there and the window in front;
/// `None`: into the Space the next window shows (the first no window shows, else a new one, as
/// 0.6.6's `space_for_window`), and that window opens with it (`Effect::NewWindow`). The Space it
/// left passes its selection on. Ported from wubble 0.6.6 (`model/windows.rs`
/// `move_tab_to_window`).
pub(super) fn to_window(
    state: &mut State,
    row: ItemId,
    to: Option<WindowId>,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let (place, _) = state.saved.locate(Node::Row(row))?;
    let from = state.saved.space_of(&place)?;
    let space = match to {
        Some(window) => *state.session.windows.get(&window)?,
        None => match unshown(state, state.saved.last_space) {
            free if window_of(state, free).is_none() => free,
            _ => new_space(state),
        },
    };
    if space == from {
        return None;
    }
    let tab = state.session.tab_of(Holder::Row(row));
    let page = match tab {
        Some(tab) => state.session.tabs.get(&tab)?.page.clone(),
        None => state.saved.rows.get(&row)?.clone(),
    };
    rehome(state, row, page, space, fx)?;
    state.saved.space_mut(space)?.active = Some(row);
    let Some(window) = to else {
        fx.push(Effect::NewWindow { tab });
        return Some(());
    };
    if let Some(tab) = tab {
        state.session.tabs.get_mut(&tab)?.window = window;
        fx.push(Effect::MoveTab { tab, window });
    }
    activate(state, window, row, fx);
    Some(())
}
