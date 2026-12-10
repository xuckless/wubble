//! The undo list's groups: a closed folder or Space keeps its rows (`Closed::group`) and comes back
//! whole through the same `Reopen` and `ReopenClosed` as a closed tab, newest first
//! (Chromium's `TabRestoreService` group entries). A closed window loses nothing (its rows stay in
//! its Space), so it is no entry. An agent Space's folders and the Space itself are never kept.

use std::collections::BTreeMap;

use super::{activate, enter_space};
use crate::action::Effect;
use crate::state::{
    Closed, Folder, Group, GroupKind, ItemId, MAX_CLOSED, Member, Node, Page, Saved, Space,
    SpaceId, State, WindowId,
};

/// Puts `closed` newest on the undo list, which keeps `MAX_CLOSED`.
pub(super) fn push(saved: &mut Saved, closed: Closed) {
    saved.closed.push(closed);
    if saved.closed.len() > MAX_CLOSED {
        saved.closed.remove(0);
    }
}

/// The rows under `nodes` as members, a folder's rows tagged with its name (the innermost).
fn members(
    saved: &Saved,
    nodes: &[Node],
    pinned: bool,
    folder: Option<&str>,
    out: &mut Vec<Member>,
) {
    for node in nodes {
        match node {
            Node::Row(row) => out.extend(saved.rows.get(row).map(|page| Member {
                page: page.clone(),
                pinned,
                folder: folder.map(str::to_owned),
            })),
            Node::Folder(f) => {
                if let Some(f) = saved.folders.get(f) {
                    members(saved, &f.children, pinned, Some(&f.name), out);
                }
            }
        }
    }
}

fn entry(saved: &mut Saved, space: SpaceId, index: usize, group: Group) {
    if group.members.is_empty() {
        return;
    }
    let row = Some(ItemId(saved.fresh_id()));
    let page = Page {
        url: String::new(),
        title: group.name.clone(),
    };
    push(
        saved,
        Closed {
            row,
            page,
            space,
            index,
            group: Some(group),
        },
    );
}

/// `folder` is about to be deleted with its rows: they go on the list as one entry.
pub(super) fn remember_folder(state: &mut State, folder: ItemId) {
    let saved = &mut state.saved;
    let Some((place, index)) = saved.locate(Node::Folder(folder)) else {
        return;
    };
    let Some(space) = saved
        .space_of(&place)
        .filter(|s| saved.space(*s).is_some_and(|s| !s.agent))
    else {
        return;
    };
    let Some(f) = saved.folders.get(&folder) else {
        return;
    };
    let (name, children) = (f.name.clone(), f.children.clone());
    let mut rows = Vec::new();
    members(saved, &children, !saved.unpinned(&place), None, &mut rows);
    let container = saved.container_of(&place).unwrap_or_default();
    let group = Group {
        kind: GroupKind::Folder,
        name,
        container,
        members: rows,
        ..Default::default()
    };
    entry(saved, space, index, group);
}

/// `space` is about to be deleted with its rows: they go on the list as one entry.
pub(super) fn remember_space(state: &mut State, space: SpaceId) {
    let saved = &mut state.saved;
    let Some(index) = saved.spaces.iter().position(|s| s.id == space) else {
        return;
    };
    let s = &saved.spaces[index];
    if s.agent {
        return;
    }
    let (name, icon, theme, container) = (
        s.name.clone(),
        s.icon.clone(),
        s.theme.clone(),
        s.container.clone(),
    );
    let (pinned, tabs) = (s.pinned.clone(), s.tabs.clone());
    let mut rows = Vec::new();
    members(saved, &pinned, true, None, &mut rows);
    members(saved, &tabs, false, None, &mut rows);
    let group = Group {
        kind: GroupKind::Space,
        name,
        icon,
        theme,
        container,
        members: rows,
    };
    entry(saved, space, index, group);
}

/// Brings `closed`'s group back, in `window` (a folder in its Space when that is there, else in
/// the window's), and shows its first row.
pub(super) fn reopen(
    state: &mut State,
    window: WindowId,
    closed: Closed,
    group: Group,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let shown = *state.session.windows.get(&window)?;
    let saved = &mut state.saved;
    let first = match group.kind {
        GroupKind::Folder => {
            let space = Some(closed.space)
                .filter(|s| saved.space(*s).is_some())
                .unwrap_or(shown);
            let pinned = group.members.first().is_some_and(|m| m.pinned);
            let folder = ItemId(saved.fresh_id());
            let rows: Vec<Node> = group
                .members
                .into_iter()
                .map(|m| Node::Row(saved.add_page(m.page)))
                .collect();
            let first = rows
                .iter()
                .find_map(|n| if let Node::Row(r) = n { Some(*r) } else { None });
            saved.folders.insert(
                folder,
                Folder {
                    name: group.name,
                    children: rows,
                    ..Default::default()
                },
            );
            let space = saved.space_mut(space)?;
            let list = if pinned {
                &mut space.pinned
            } else {
                &mut space.tabs
            };
            list.insert(closed.index.min(list.len()), Node::Folder(folder));
            first
        }
        GroupKind::Space => {
            let id = SpaceId(saved.fresh_id());
            let (mut pinned, mut tabs) = (Vec::new(), Vec::new());
            let mut folders: BTreeMap<(bool, String), ItemId> = BTreeMap::new();
            let mut first = None;
            for m in group.members {
                let row = saved.add_page(m.page);
                first = first.or(Some(row));
                let list = if m.pinned { &mut pinned } else { &mut tabs };
                let Some(name) = m.folder else {
                    list.push(Node::Row(row));
                    continue;
                };
                let folder = *folders.entry((m.pinned, name.clone())).or_insert_with(|| {
                    let folder = ItemId(saved.next_id);
                    saved.next_id += 1;
                    saved.folders.insert(
                        folder,
                        Folder {
                            name,
                            ..Default::default()
                        },
                    );
                    list.push(Node::Folder(folder));
                    folder
                });
                saved
                    .folders
                    .get_mut(&folder)?
                    .children
                    .push(Node::Row(row));
            }
            let space = Space {
                id,
                name: group.name,
                icon: group.icon,
                theme: group.theme,
                container: group.container,
                pinned,
                tabs,
                ..Default::default()
            };
            saved
                .spaces
                .insert(closed.index.min(saved.spaces.len()), space);
            enter_space(state, window, id, fx);
            first
        }
    };
    if let Some(row) = first {
        activate(state, window, row, fx);
    }
    Some(())
}
