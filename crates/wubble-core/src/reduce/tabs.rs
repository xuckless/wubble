//! The tab list's tools as the reducer runs them: auto-archive (`archive.rs`), tidy and duplicates
//! (`tidy.rs`), the mute of a tab and of a site (`sitesound.rs`), and the row and folder menus
//! (`tabmenu.rs`). Each is an arm of the parent's `apply`, kept here so `reduce.rs` stays one line
//! per action; they reuse its row helpers (`close_row`, `activate`, `apply`).

use std::collections::{BTreeMap, BTreeSet};

use super::{activate, add_row, after, apply, close_row, put_row, step, unpinned};
use crate::action::{Action, Effect};
use crate::archive;
use crate::notices::{self, ToastButton};
use crate::sitesound::{self, MuteEvent, Toggle};
use crate::sleep::SleepPolicy;
use crate::state::{
    Folder, Holder, ItemId, MAX_ESSENTIALS, NEW_TAB, Node, Page, Place, SidebarMode, State, TabId,
    WindowId,
};
use crate::surface::{Surface, SurfaceEvent};
use crate::tabmenu::{self, Entry, List, Menu, Point, Run, Target};
use crate::tidy::{self, Tidied};

/// The name of a folder the menu's "New Folder with Tab" or a drop onto a row makes (the design's
/// `newFolder`).
pub(super) const NEW_FOLDER: &str = "New folder";

/// A tab was hidden at `wall` (unix ms; 0: unknown): its unpinned row's last visit.
pub(super) fn visited(state: &mut State, holder: Holder, now: u64, wall: u64) {
    if wall == 0 {
        return;
    }
    state.session.clock = Some((now, wall));
    if let Holder::Row(row) = holder
        && unpinned(state, row)
    {
        state.saved.archive.visited.insert(row, wall);
    }
}

/// The archive's part of a tick: rows without a stamp get `wall` (or the time the last pair says,
/// when the tick has none), stamps of rows gone are dropped, and the rows due close into it.
pub(super) fn archive_tick(state: &mut State, now: u64, wall: u64, fx: &mut Vec<Effect>) {
    let wall = match (wall, state.session.clock) {
        (0, None) => return,
        (0, Some((then, at))) => at + now.saturating_sub(then),
        (wall, _) => {
            state.session.clock = Some((now, wall));
            wall
        }
    };
    let tabs = archive::tabs(state);
    let loose: BTreeSet<ItemId> = tabs
        .iter()
        .filter(|t| !t.keep.pinned)
        .map(|t| t.id)
        .collect();
    let visited = &mut state.saved.archive.visited;
    visited.retain(|row, _| loose.contains(row));
    visited.extend(archive::unstamped(&tabs).map(|row| (row, wall)));
    let after = state.saved.archive.after;
    for row in archive::due(&tabs, after, i64::try_from(wall).unwrap_or(i64::MAX)) {
        close_row(state, row, Some(wall), fx);
    }
}

/// The archived `row` back as itself, in its Space (else `window`'s), after that Space's
/// selection, and shown in `window`.
pub(super) fn unarchive(
    state: &mut State,
    window: WindowId,
    row: ItemId,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let shown = *state.session.windows.get(&window)?;
    let at = state.saved.archived.iter().position(|a| a.row == row)?;
    let gone = state.saved.archived.remove(at);
    let page = Page {
        url: gone.url,
        title: gone.title,
    };
    let space = match state.saved.space(gone.space) {
        Some(_) => gone.space,
        None => shown,
    };
    let index = after(state, space, state.saved.space(space)?.active);
    let row = match state.saved.rows.contains_key(&gone.row) {
        false => put_row(state, space, index, gone.row, page)?,
        true => add_row(state, space, index, page)?,
    };
    activate(state, window, row, fx);
    Some(())
}

/// Tidy as 0.6.6's `Model::tidy_tabs`: each site's unpinned top-level rows of `window`'s Space go
/// into the top-level folder of the site's name there, else into a new one where the site's first
/// row was.
pub(super) fn tidy(
    state: &mut State,
    window: WindowId,
    sites: &BTreeMap<String, String>,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let space = *state.session.windows.get(&window)?;
    let s = state.saved.space(space)?;
    let rows: Vec<(ItemId, String)> = s
        .tabs
        .iter()
        .filter_map(|n| match n {
            Node::Row(r) => Some((*r, state.page_of(*r)?.url.clone())),
            Node::Folder(_) => None,
        })
        .collect();
    let folders: Vec<(ItemId, String)> = s
        .tabs
        .iter()
        .filter_map(|n| match n {
            Node::Folder(f) => Some((*f, state.saved.folders.get(f)?.name.clone())),
            Node::Row(_) => None,
        })
        .collect();
    let rows: Vec<(ItemId, &str)> = rows.iter().map(|(r, u)| (*r, u.as_str())).collect();
    let names: Vec<&str> = folders.iter().map(|(_, n)| n.as_str()).collect();
    let groups = tidy::plan_groups(|url| sites.get(url).cloned(), &rows, &names);
    if groups.is_empty() {
        return None;
    }
    let mut undo = Tidied {
        space,
        tabs: s.tabs.clone(),
        folders: vec![],
        made: vec![],
    };
    let (moved, made) = (groups.iter().map(|g| g.tabs.len()).sum(), groups.len());
    for g in groups {
        let named = folders
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(&g.name));
        let folder = match named {
            Some((f, _)) => {
                if !undo.folders.iter().any(|(u, _)| u == f) {
                    undo.folders.push((*f, state.saved.folders.get(f)?.clone()));
                }
                *f
            }
            None => {
                let f = ItemId(state.saved.fresh_id());
                undo.made.push(f);
                let name = g.name.clone();
                state.saved.folders.insert(
                    f,
                    Folder {
                        name,
                        ..Default::default()
                    },
                );
                let list = &mut state.saved.space_mut(space)?.tabs;
                let at = list.iter().position(|n| *n == Node::Row(g.tabs[0]))?;
                list.insert(at, Node::Folder(f));
                f
            }
        };
        let list = &mut state.saved.space_mut(space)?.tabs;
        list.retain(|n| !matches!(n, Node::Row(r) if g.tabs.contains(r)));
        let children = &mut state.saved.folders.get_mut(&folder)?.children;
        children.extend(g.tabs.iter().map(|r| Node::Row(*r)));
    }
    state.session.tidied = Some(undo);
    let undo = ToastButton {
        label: "Undo".into(),
        then: Box::new(Action::UndoTidyTabs { window, now }),
    };
    notices::toast(
        state,
        window,
        tidy::summary(moved, made),
        Some(undo),
        false,
        now,
        fx,
    );
    Some(())
}

/// Puts `window`'s Space back as the last tidy found it (`Tidied`). A row closed since is not
/// brought back; one opened since stays, at the end; one the user put in another folder since
/// stays there.
pub(super) fn undo_tidy(
    state: &mut State,
    window: WindowId,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let Some(undo) = state.session.tidied.take() else {
        notices::toast(
            state,
            window,
            "Nothing to undo".into(),
            None,
            false,
            now,
            fx,
        );
        return Some(());
    };
    let saved = &mut state.saved;
    let before = saved.flatten(&saved.space(undo.space)?.tabs);
    // the rows of the folders tidy did not touch are where the user keeps them
    let touched: Vec<ItemId> = undo.folders.iter().map(|(f, _)| *f).collect();
    let made = &undo.made;
    let elsewhere: BTreeSet<ItemId> = saved
        .folders_under(&saved.space(undo.space)?.tabs)
        .into_iter()
        .filter(|f| !touched.contains(f) && !made.contains(f))
        .filter_map(|f| saved.folders.get(&f))
        .flat_map(|f| saved.flatten(&f.children))
        .collect();
    for f in made {
        saved.folders.remove(f);
    }
    for (f, folder) in undo.folders {
        saved.folders.insert(f, folder);
    }
    let live = |rows: &BTreeMap<ItemId, Page>, nodes: &mut Vec<Node>| {
        nodes.retain(|n| match n {
            Node::Row(r) => rows.contains_key(r) && !elsewhere.contains(r),
            Node::Folder(_) => true,
        })
    };
    let mut tabs = undo.tabs;
    live(&saved.rows, &mut tabs);
    tabs.retain(|n| !matches!(n, Node::Folder(f) if !saved.folders.contains_key(f)));
    for f in touched {
        live(&saved.rows, &mut saved.folders.get_mut(&f)?.children);
    }
    let now_there: BTreeSet<ItemId> = saved.flatten(&tabs).into_iter().collect();
    tabs.extend(
        before
            .into_iter()
            .filter(|r| {
                saved.rows.contains_key(r) && !now_there.contains(r) && !elsewhere.contains(r)
            })
            .map(Node::Row),
    );
    saved.space_mut(undo.space)?.tabs = tabs;
    Some(())
}

/// Closes the duplicate rows of `window`'s Space (`tidy::duplicates`) as the user would.
pub(super) fn close_duplicates(
    state: &mut State,
    window: WindowId,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let space = *state.session.windows.get(&window)?;
    let container = state.saved.space(space)?.container.clone();
    let session = &state.session;
    let tabs: Vec<tidy::Tab> = state
        .saved
        .visible(space)
        .into_iter()
        .map(|row| {
            let tab = session
                .tab_of(Holder::Row(row))
                .and_then(|t| session.tabs.get(&t));
            tidy::Tab {
                id: row,
                url: state
                    .page_of(row)
                    .map(|p| p.url.clone())
                    .unwrap_or_default(),
                container: container.clone(),
                pinned: !unpinned(state, row),
                shown: tab.is_some_and(|t| t.hidden_since.is_none()),
                windowed: false,
            }
        })
        .collect();
    let dupes = tidy::duplicates(&tabs);
    if dupes.is_empty() {
        return None;
    }
    for row in dupes {
        close_row(state, row, None, fx);
    }
    Some(())
}

/// Runs `event` through `tab`'s mute (`sitesound::transition`); Chrome's view follows.
pub(super) fn mute(state: &mut State, tab: TabId, event: MuteEvent, fx: &mut Vec<Effect>) {
    let Some(t) = state.session.tabs.get_mut(&tab) else {
        return;
    };
    let (next, set) = sitesound::transition(t.mute, event);
    t.mute = next;
    if let Some(muted) = set {
        fx.push(Effect::SetMuted { tab, muted });
    }
}

/// `tab`'s page is new, or the muted list changed: whether its site is muted now.
pub(super) fn site_mute(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    let Some(t) = state.session.tabs.get(&tab) else {
        return;
    };
    let on = sitesound::is_muted(&state.session.muted_sites, &t.page.url);
    mute(state, tab, MuteEvent::Site(on), fx);
}

/// The menu's "Mute Site": Chrome adds the row's site to its muted list or takes the entry
/// covering it off; the list comes back as `SitesMuted`.
pub(super) fn toggle_site(state: &State, row: ItemId, fx: &mut Vec<Effect>) -> Option<()> {
    let url = &state.page_of(row)?.url;
    fx.push(match sitesound::toggle(&state.session.muted_sites, url)? {
        Toggle::Add(site) => Effect::SiteSound { site, muted: true },
        Toggle::Remove(site) => Effect::SiteSound { site, muted: false },
    });
    Some(())
}

/// Chrome's muted sites changed: every tab hears whether its site is muted now.
pub(super) fn sites_muted(
    state: &mut State,
    sites: Vec<String>,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    if state.session.muted_sites == sites {
        return None;
    }
    state.session.muted_sites = sites;
    let tabs: Vec<TabId> = state.session.tabs.keys().copied().collect();
    for tab in tabs {
        site_mute(state, tab, fx);
    }
    Some(())
}

/// Opens `target`'s menu at `at` in `window`, its entries as the store has the row or folder now.
pub(super) fn open_menu(
    state: &mut State,
    window: WindowId,
    target: Target,
    at: Point,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let shown = *state.session.windows.get(&window)?;
    let entries = match target {
        // the host opens Chrome's, with its entries (chrome_menu)
        Target::Chrome(_) => return None,
        Target::Folder(f) => {
            let d = state.saved.folders.get(&f)?;
            let (collapsed, empty) = (d.collapsed, d.children.is_empty());
            tabmenu::folder_entries(tabmenu::Folder {
                id: f,
                collapsed,
                empty,
            })
        }
        // opened by `open_history`, never by a click on a row
        Target::History(_) => return None,
        Target::Row(row) => {
            let saved = &state.saved;
            let (place, _) = saved.locate(Node::Row(row))?;
            let url = state.page_of(row)?.url.clone();
            let space = saved.space_of(&place);
            let home = saved.space(space.unwrap_or(shown))?;
            let loose = saved.flatten(&home.tabs);
            let at = loose.iter().position(|r| *r == row);
            let session = &state.session;
            let tab = session
                .tab_of(Holder::Row(row))
                .and_then(|t| session.tabs.get(&t));
            let window_space = saved.space(shown)?;
            let in_split = window_space
                .split
                .as_ref()
                .is_some_and(|s| s.rows.contains(&row));
            let beside = window_space.active != Some(row) && saved.visible(shown).contains(&row);
            let nodes = [home.pinned.as_slice(), home.tabs.as_slice()].concat();
            let essential = matches!(place, Place::Essentials(_));
            tabmenu::entries(&tabmenu::Tab {
                id: row,
                pinned: !saved.unpinned(&place),
                essential,
                room: saved.essentials.get(&home.container).map_or(0, Vec::len) < MAX_ESSENTIALS,
                muted: tab.is_some_and(|t| t.mute.muted()),
                site_muted: sitesound::is_muted(&session.muted_sites, &url),
                folder: match place {
                    Place::Folder(f) => Some(f),
                    _ => None,
                },
                foldable: !matches!(place, Place::Essentials(_)),
                folders: saved
                    .folders_under(&nodes)
                    .into_iter()
                    .filter_map(|f| Some((f, saved.folders.get(&f)?.name.clone())))
                    .collect(),
                spaces: saved
                    .spaces
                    .iter()
                    .filter(|s| !essential && s.id != home.id)
                    .map(|s| (s.id, s.name.clone()))
                    .collect(),
                // a row of a Space (an essential is the container's), to the other windows' Spaces
                movable: space.is_some(),
                windows: session
                    .windows
                    .iter()
                    .filter(|(_, s)| **s != home.id)
                    .filter_map(|(w, s)| Some((*w, saved.space(*s)?.name.clone())))
                    .collect(),
                below: at.map_or_else(Vec::new, |i| loose[i + 1..].to_vec()),
                has_others: !essential && loose.iter().any(|r| *r != row),
                split: (in_split || beside).then_some(in_split),
                sleep: space.map(|s| (s, home.sleep == Some(SleepPolicy::NEVER))),
                url,
            })
        }
    };
    show_menu(state, window, target, at, entries, None, fx);
    Some(())
}

/// Chrome's context menu `menu` in `window`, as the host gives its entries: shown as the tab
/// menu is; answered at once when there is nothing to show (no such window, no entries). A
/// `<select>` list lights its chosen option only when a pick may choose it.
pub(super) fn chrome_menu(
    state: &mut State,
    window: WindowId,
    menu: u64,
    at: Point,
    entries: Vec<Entry>,
    list: Option<List>,
    fx: &mut Vec<Effect>,
) {
    if entries.is_empty() || !state.session.windows.contains_key(&window) {
        fx.push(Effect::ChromeMenuDone {
            window,
            menu,
            item: None,
        });
        return;
    }
    let list = list.map(|l| List {
        chosen: l
            .chosen
            .filter(|&i| entries.get(i).is_some_and(Entry::choosable)),
        ..l
    });
    show_menu(state, window, Target::Chrome(menu), at, entries, list, fx);
}

/// `window`'s menu is this one now; one it shows already is answered, as closed.
fn show_menu(
    state: &mut State,
    window: WindowId,
    target: Target,
    at: Point,
    entries: Vec<Entry>,
    list: Option<List>,
    fx: &mut Vec<Effect>,
) {
    drop_menu(state, window, None, fx);
    let open = vec![];
    let menu = Menu {
        target,
        at,
        entries,
        open,
        list,
    };
    state.session.menus.insert(window, menu);
    step(state, window, Surface::Menu, SurfaceEvent::Open, fx);
}

/// Takes `window`'s menu away (the shell keeps drawing a leaving one); Chrome's hears what was
/// chosen of it (`item`; none when it closed), so each is answered exactly once.
pub(super) fn drop_menu(
    state: &mut State,
    window: WindowId,
    item: Option<u32>,
    fx: &mut Vec<Effect>,
) {
    if let Some(Menu {
        target: Target::Chrome(menu),
        ..
    }) = state.session.menus.remove(&window)
    {
        fx.push(Effect::ChromeMenuDone { window, menu, item });
    }
}

/// The menu of a tab's history under the back or forward button: at most `MAX_HISTORY` entries (Chrome's own
/// menu lists 12), each `(title, offset)` as the host listed them; a title is cut to `MAX_TITLE` characters.
pub(super) fn open_history(
    state: &mut State,
    window: WindowId,
    row: ItemId,
    at: Point,
    entries: Vec<(String, i32)>,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    const MAX_HISTORY: usize = 12;
    const MAX_TITLE: usize = 80;
    state.session.windows.get(&window)?;
    let tab = state.session.tab_of(Holder::Row(row))?;
    let entries: Vec<Entry> = entries
        .into_iter()
        .filter(|(_, offset)| *offset != 0)
        .take(MAX_HISTORY)
        .map(|(title, offset)| Entry {
            label: title.chars().take(MAX_TITLE).collect(),
            icon: (if offset < 0 { "back" } else { "forward" }).into(),
            run: Run::Go { tab, offset },
            ..Entry::default()
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    show_menu(state, window, Target::History(tab), at, entries, None, fx);
    Some(())
}

/// A new folder holding `row`, where `row` was (the menu's "New Folder with Tab", a drop onto it).
fn folder_with(state: &mut State, row: ItemId, fx: &mut Vec<Effect>) -> Option<ItemId> {
    let (to, index) = state.saved.locate(Node::Row(row))?;
    let name = NEW_FOLDER.into();
    apply(state, Action::CreateFolder { to, index, name }, fx)?;
    // CreateFolder took the last id handed out
    let folder = ItemId(state.saved.next_id - 1);
    let into = Action::Move {
        node: Node::Row(row),
        to: Place::Folder(folder),
        index: 0,
    };
    apply(state, into, fx)?;
    Some(folder)
}

/// What a drop onto a line (not between lines) does; every case is an arm here: add a pairing
/// as an arm, not as a branch in `drop_onto`.
enum Onto {
    /// A folder of both, where the line was, named to edit at once.
    NewFolder(ItemId),
    /// Into the folder, last.
    Into(ItemId),
}

fn onto(node: Node, target: Node) -> Option<Onto> {
    match (node, target) {
        _ if node == target => None,
        (Node::Row(_), Node::Row(row)) => Some(Onto::NewFolder(row)),
        (_, Node::Folder(folder)) => Some(Onto::Into(folder)),
        // a folder onto a row would bury the folder in a new one: Discord's folders don't nest
        (Node::Folder(_), Node::Row(_)) => None,
    }
}

/// `node` dropped onto `target` in `window`'s sidebar. The store's `Move` keeps its rules: depth,
/// no folder into itself, no folder in the essentials, pinned or not by the place it lands in.
pub(super) fn drop_onto(
    state: &mut State,
    window: WindowId,
    node: Node,
    target: Node,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    state.saved.locate(node)?;
    let to = match onto(node, target)? {
        Onto::Into(folder) => folder,
        Onto::NewFolder(row) => {
            let folder = folder_with(state, row, fx)?;
            // the rail draws no names (Discord's folders): nothing to edit there
            if state.saved.sidebar.mode != SidebarMode::Rail {
                state.session.renaming.insert(window, folder);
            }
            folder
        }
    };
    let index = usize::MAX;
    apply(
        state,
        Action::Move {
            node,
            to: Place::Folder(to),
            index,
        },
        fx,
    )
}

/// What a menu entry does, in `window`: the store's own actions where it has them.
pub(super) fn run_menu(
    state: &mut State,
    window: WindowId,
    run: Run,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let shown = *state.session.windows.get(&window)?;
    // the Space a row is in (an essential's is the window's), and where it is
    let home = |state: &State, row: ItemId| {
        let (place, at) = state.saved.locate(Node::Row(row))?;
        Some((state.saved.space_of(&place).unwrap_or(shown), place, at))
    };
    let mv = |node, to, index| Action::Move { node, to, index };
    match run {
        Run::NewTabBelow(row) | Run::Duplicate(row) => {
            let (space, ..) = home(state, row)?;
            let page = match run {
                Run::Duplicate(_) => state.page_of(row)?.clone(),
                _ => Page {
                    url: NEW_TAB.into(),
                    title: String::new(),
                },
            };
            let index = after(state, space, Some(row));
            let row = add_row(state, space, index, page)?;
            activate(state, window, row, fx);
        }
        Run::Reload(row) => match state.session.tab_of(Holder::Row(row)) {
            Some(tab) => fx.push(Effect::Reload { tab }),
            None => activate(state, window, row, fx),
        },
        Run::Pin(row) => {
            let (space, ..) = home(state, row)?;
            apply(
                state,
                mv(Node::Row(row), Place::Pinned(space), usize::MAX),
                fx,
            )?;
        }
        Run::MakeEssential(row) => {
            let (space, ..) = home(state, row)?;
            let container = state.saved.space(space)?.container.clone();
            let to = Place::Essentials(container);
            apply(state, mv(Node::Row(row), to, usize::MAX), fx)?;
        }
        Run::Unpin(row) => {
            let (space, ..) = home(state, row)?;
            apply(state, mv(Node::Row(row), Place::Tabs(space), 0), fx)?;
        }
        Run::Copy(text) => {
            let said = format!("Copied {text}");
            fx.push(Effect::Clipboard { text });
            notices::toast(state, window, said, None, false, now, fx);
        }
        Run::Go { tab, offset } => fx.push(Effect::GoToOffset { tab, offset }),
        Run::NewFolderWith(row) => _ = folder_with(state, row, fx)?,
        Run::MoveToFolder { tab, folder } => apply(
            state,
            mv(Node::Row(tab), Place::Folder(folder), usize::MAX),
            fx,
        )?,
        Run::OutOfFolder(row) => {
            let (_, Place::Folder(f), _) = home(state, row)? else {
                return None;
            };
            let (parent, at) = state.saved.locate(Node::Folder(f))?;
            apply(state, mv(Node::Row(row), parent, at + 1), fx)?;
        }
        Run::MoveToSpace { tab, space } => {
            let to = match unpinned(state, tab) {
                true => (Place::Tabs(space), 0),
                false => (Place::Pinned(space), usize::MAX),
            };
            apply(state, mv(Node::Row(tab), to.0, to.1), fx)?;
        }
        Run::MoveToWindow { tab, to } => super::drag::to_window(state, tab, to, fx)?,
        Run::ToggleMute(row) => apply(state, Action::ToggleMute { row }, fx)?,
        Run::ToggleMuteSite(row) => toggle_site(state, row, fx)?,
        Run::SplitWith(row) => apply(state, Action::SplitWith { window, row }, fx)?,
        Run::Unsplit(row) => apply(state, Action::Unsplit { window, row }, fx)?,
        Run::SpaceSleep { space, never } => {
            let sleep = never.then_some(SleepPolicy::NEVER);
            apply(state, Action::SetSpaceSleep { space, sleep }, fx)?
        }
        // Chromium's CloseOtherTabs: the unpinned rows of its Space but this one
        Run::CloseOthers(row) => {
            let (space, ..) = home(state, row)?;
            let rows = state.saved.flatten(&state.saved.space(space)?.tabs);
            for other in rows.into_iter().filter(|r| *r != row) {
                close_row(state, other, None, fx);
            }
        }
        Run::CloseTabs(rows) => {
            for row in rows {
                close_row(state, row, None, fx);
            }
        }
        Run::Close(row) => close_row(state, row, None, fx)?,
        Run::RenameFolder(folder) => {
            state.saved.folders.get(&folder)?;
            state.session.renaming.insert(window, folder);
        }
        Run::SetFolderCollapsed { folder, collapsed } => {
            state.saved.folders.get_mut(&folder)?.collapsed = collapsed
        }
        Run::Ungroup(folder) => {
            let (place, at) = state.saved.locate(Node::Folder(folder))?;
            let children = state.saved.folders.remove(&folder)?.children;
            state.saved.list_mut(&place)?.splice(at..=at, children);
        }
        Run::CloseFolder(folder) => apply(state, Action::DeleteFolder { folder }, fx)?,
        // its answer went with the menu (drop_menu)
        Run::Chrome(_) => {}
        Run::Sub | Run::Separator => return None,
    }
    Some(())
}
