//! The tab row's context menu as one table ([`ROWS`]) and the map from each row to what it does
//! ([`entries`]); the folder header's menu the same way ([`FOLDER_ROWS`], [`folder_entries`]).
//! Pure: the store fills [`Tab`] from its state, splices its split and sleep entries in for the
//! placeholders, keeps the open menu as a surface row ([`Menu`]) and runs the chosen [`Run`].
//!
//! The design has only a demo of this menu (`pages/touch.tsx` `MENU_ROWS`: Duplicate, Move to
//! Space, Copy link, Close tab, with icons, shortcuts and a danger row); the rows here are the
//! roadmap's (pin, duplicate, move to Space, split with, move to a window, mute, sleep, close
//! others, close), written new, with Chromium's "New Tab to the Right" (as "New Tab Below": the
//! sidebar is vertical) and "Mute Site". "Close other tabs" keeps pinned tabs, as Chromium's
//! `CloseOtherTabs` does.
//!
//! Dropped from 0.6.6: the per-tab "Never Sleep" row (a tab's never-sleep reason is gone: a
//! Space's `SleepPolicy::NEVER` replaces it, offered through the host's [`Row::SleepScopes`]
//! entries) and the model walk (the host states the facts).

use serde::{Deserialize, Serialize};

use crate::state::{ItemId, SpaceId, TabId, WindowId};
use crate::url::is_web;

/// One kind of row. Order in [`ROWS`] is the menu's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Chromium's "New Tab to the Right": a start tab right under this one.
    NewTabBelow,
    Reload,
    Pin,
    /// "Add to Essentials": the row joins its container's favourites (Zen's essentials).
    Essential,
    Duplicate,
    /// The page's address on the clipboard (the design's `MENU_ROWS` "Copy link").
    CopyLink,
    /// New folder with the tab, move it to each other folder, take it out of its folder.
    Folders,
    /// One entry per other Space.
    MoveToSpace,
    /// A new window, and each other window (0.6.6's `window_entries`).
    Windows,
    /// Beside the selected row, or out of the split.
    Split,
    Mute,
    /// Chromium's "Mute Site": the tab's site on the muted list (`sitesound`), or off it.
    MuteSite,
    /// Whether the tab's Space sleeps.
    SleepScopes,
    CloseOthers,
    /// Chromium's "Close Tabs Below": the unpinned tabs under it in its Space.
    CloseBelow,
    Close,
}

/// A row of the table: its kind, icon name (the shell's `Icon`), and whether it is
/// destructive (drawn in the danger colour). `row: None` is a divider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRow {
    pub row: Option<Row>,
    pub icon: &'static str,
    pub danger: bool,
}

const fn row(row: Row, icon: &'static str, danger: bool) -> MenuRow {
    MenuRow {
        row: Some(row),
        icon,
        danger,
    }
}

const SEPARATOR: MenuRow = MenuRow {
    row: None,
    icon: "",
    danger: false,
};

// Every row of the menu is one line here; add a row as a `Row` and a line, with its entries in `tab_rows`.
pub const ROWS: &[MenuRow] = &[
    row(Row::NewTabBelow, "plus", false),
    SEPARATOR,
    row(Row::Reload, "reload", false),
    row(Row::Pin, "pin", false),
    row(Row::Essential, "star", false),
    row(Row::Duplicate, "duplicate", false),
    row(Row::CopyLink, "link", false),
    SEPARATOR,
    row(Row::Folders, "folder", false),
    row(Row::MoveToSpace, "move", false),
    row(Row::Windows, "move", false),
    row(Row::Split, "split", false),
    SEPARATOR,
    row(Row::Mute, "muted", false),
    row(Row::MuteSite, "muted", false),
    row(Row::SleepScopes, "awake", false),
    SEPARATOR,
    row(Row::CloseOthers, "close", true),
    row(Row::CloseBelow, "close", true),
    row(Row::Close, "close", true),
];

/// What choosing an entry does; the store runs each as its actions and effects.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Run {
    NewTabBelow(ItemId),
    /// Reload the tab's page (Chrome owns it).
    Reload(ItemId),
    Pin(ItemId),
    Unpin(ItemId),
    /// Into its Space's container's essentials.
    MakeEssential(ItemId),
    Duplicate(ItemId),
    /// Put this text on the clipboard.
    Copy(String),
    NewFolderWith(ItemId),
    MoveToFolder {
        tab: ItemId,
        folder: ItemId,
    },
    /// Out of its folder, just below it.
    OutOfFolder(ItemId),
    MoveToSpace {
        tab: ItemId,
        space: SpaceId,
    },
    /// Into the Space window `to` shows, there selected; `None`: a new window's.
    MoveToWindow {
        tab: ItemId,
        to: Option<WindowId>,
    },
    /// Flip the tab's mute (Chrome owns it).
    ToggleMute(ItemId),
    /// Put the tab's site on the muted list, or take the entry covering it off
    /// (`sitesound::toggle`).
    ToggleMuteSite(ItemId),
    /// The row beside the window's selected row.
    SplitWith(ItemId),
    /// The row out of its Space's split.
    Unsplit(ItemId),
    /// The Space never sleeps (`never`), or follows the global policy again.
    SpaceSleep {
        space: SpaceId,
        never: bool,
    },
    CloseOthers(ItemId),
    CloseTabs(Vec<ItemId>),
    Close(ItemId),
    RenameFolder(ItemId),
    SetFolderCollapsed {
        folder: ItemId,
        collapsed: bool,
    },
    /// Its tabs stay, at its place.
    Ungroup(ItemId),
    /// Closes its tabs and the folder.
    CloseFolder(ItemId),
    /// Item `0` of Chrome's menu ([`Target::Chrome`]): the host runs it through Chrome's model.
    Chrome(u32),
    /// Opens the submenu of the entries whose `parent` is this one; never chosen.
    Sub,
    #[default]
    Separator,
    /// Chrome's navigation history of `tab`, `offset` entries from the current one (the back and
    /// forward buttons' menu).
    Go {
        tab: TabId,
        offset: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Entry {
    pub label: String,
    /// A glyph's name (the shell's `Icon`), a `data:` URL (an extension's icon), or empty.
    pub icon: String,
    pub danger: bool,
    pub run: Run,
    /// Shown greyed; never chosen.
    #[serde(default)]
    pub disabled: bool,
    /// The [`Run::Sub`] entry whose submenu lists this one; `None` in the menu itself.
    #[serde(default)]
    pub parent: Option<usize>,
    /// The key that does the same, as Chrome prints it; empty for none.
    #[serde(default)]
    pub key: String,
}

impl Entry {
    /// What a pick may choose: not a divider, a submenu's row or a greyed entry.
    pub fn choosable(&self) -> bool {
        !self.disabled && !matches!(self.run, Run::Separator | Run::Sub)
    }
}

/// What the menu of one tab needs, stated by the host.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Tab {
    pub id: ItemId,
    pub url: String,
    pub pinned: bool,
    /// An essential: its menu leaves out what only a Space's own rows have (move to Space, close others).
    pub essential: bool,
    /// Its container's essentials have room for one more.
    pub room: bool,
    pub muted: bool,
    /// The tab's site is on the muted list (`sitesound::is_muted`).
    pub site_muted: bool,
    /// The folder holding the tab, if any.
    pub folder: Option<ItemId>,
    /// Whether the tab may go in a folder at all (the host's rule for where folders live).
    pub foldable: bool,
    /// The Space's folders by name, the tab's own included (it is left out of the menu).
    pub folders: Vec<(ItemId, String)>,
    /// The other Spaces it may move to: empty for a private window's tab, which never crosses.
    pub spaces: Vec<(SpaceId, String)>,
    /// Whether it may go to another window at all (an essential stays), and the other windows
    /// with the name of the Space each shows.
    pub movable: bool,
    pub windows: Vec<(WindowId, String)>,
    /// The unpinned tabs under it in its Space.
    pub below: Vec<ItemId>,
    /// Any other unpinned tab in its Space.
    pub has_others: bool,
    /// `None` when it cannot go beside the window's selected row (it is that row, or not in the
    /// window's Space); else whether it is in the split already.
    pub split: Option<bool>,
    /// Its Space and whether that Space never sleeps; `None` for an essential.
    pub sleep: Option<(SpaceId, bool)>,
}

/// The entries `r` gives for `t`: none when the row does not apply, several for the
/// folder, Space and similar rows.
fn tab_rows(r: Row, t: &Tab) -> Vec<(String, Run)> {
    let id = t.id;
    let one = |label: &str, run: Run| vec![(label.to_owned(), run)];
    let when = |on: bool, v: Vec<(String, Run)>| if on { v } else { vec![] };
    let pick = |on: bool, a: &str, b: &str| (if on { a } else { b }).to_owned();
    match r {
        Row::NewTabBelow => one("New Tab Below", Run::NewTabBelow(id)),
        Row::Reload => one("Reload", Run::Reload(id)),
        Row::Pin => vec![if t.essential {
            ("Remove from Essentials".into(), Run::Unpin(id))
        } else if t.pinned {
            ("Unpin Tab".into(), Run::Unpin(id))
        } else {
            ("Pin Tab".into(), Run::Pin(id))
        }],
        Row::Essential => when(
            !t.essential && t.room,
            one("Add to Essentials", Run::MakeEssential(id)),
        ),
        Row::Duplicate => one("Duplicate Tab", Run::Duplicate(id)),
        Row::CopyLink => when(
            !t.url.is_empty(),
            one("Copy Link", Run::Copy(t.url.clone())),
        ),
        Row::Folders if !t.foldable => vec![],
        Row::Folders => {
            let mut out = one("New Folder with Tab", Run::NewFolderWith(id));
            out.extend(t.folders.iter().filter(|(f, _)| Some(*f) != t.folder).map(
                |(folder, name)| {
                    (
                        format!("Move to {name}"),
                        Run::MoveToFolder {
                            tab: id,
                            folder: *folder,
                        },
                    )
                },
            ));
            out.extend(when(
                t.folder.is_some(),
                one("Remove from Folder", Run::OutOfFolder(id)),
            ));
            out
        }
        Row::MoveToSpace => t
            .spaces
            .iter()
            .map(|(space, name)| {
                (
                    format!("Move to {name}"),
                    Run::MoveToSpace {
                        tab: id,
                        space: *space,
                    },
                )
            })
            .collect(),
        Row::Windows if !t.movable => vec![],
        Row::Windows => {
            let mut out = one(
                "Move to New Window",
                Run::MoveToWindow { tab: id, to: None },
            );
            out.extend(t.windows.iter().map(|(w, name)| {
                (
                    format!("Move to Window: {name}"),
                    Run::MoveToWindow {
                        tab: id,
                        to: Some(*w),
                    },
                )
            }));
            out
        }
        Row::Split => match t.split {
            None => vec![],
            Some(true) => one("Remove from Split View", Run::Unsplit(id)),
            Some(false) => one("Open in Split View", Run::SplitWith(id)),
        },
        Row::SleepScopes => t.sleep.map_or_else(Vec::new, |(space, never)| {
            let label = pick(never, "Let This Space Sleep", "Never Sleep in This Space");
            vec![(
                label,
                Run::SpaceSleep {
                    space,
                    never: !never,
                },
            )]
        }),
        Row::Mute => vec![(pick(t.muted, "Unmute Tab", "Mute Tab"), Run::ToggleMute(id))],
        // a web page only: Chromium's sound exception names a site
        Row::MuteSite => when(
            is_web(&t.url),
            vec![(
                pick(t.site_muted, "Unmute Site", "Mute Site"),
                Run::ToggleMuteSite(id),
            )],
        ),
        Row::CloseOthers => when(t.has_others, one("Close Other Tabs", Run::CloseOthers(id))),
        Row::CloseBelow => when(
            !t.pinned && !t.below.is_empty(),
            one("Close Tabs Below", Run::CloseTabs(t.below.clone())),
        ),
        Row::Close => one("Close Tab", Run::Close(id)),
    }
}

/// The entries of a tab's row menu, in [`ROWS`]' order. Rows that do not apply are left out;
/// separators never lead, trail or double.
pub fn entries(t: &Tab) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for r in ROWS {
        let Some(kind) = r.row else {
            if out.last().is_some_and(|e| e.run != Run::Separator) {
                out.push(Entry {
                    icon: r.icon.into(),
                    danger: r.danger,
                    ..Entry::default()
                });
            }
            continue;
        };
        out.extend(tab_rows(kind, t).into_iter().map(|(label, run)| Entry {
            label,
            icon: r.icon.into(),
            danger: r.danger,
            run,
            ..Entry::default()
        }));
    }
    if out.last().is_some_and(|e| e.run == Run::Separator) {
        out.pop();
    }
    out
}

/// One kind of row of a folder header's menu. Order in [`FOLDER_ROWS`] is the menu's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRow {
    Rename,
    Collapse,
    Ungroup,
    Close,
}

/// A folder header's menu table: (row, icon, danger).
pub const FOLDER_ROWS: &[(FolderRow, &str, bool)] = &[
    (FolderRow::Rename, "folder", false),
    (FolderRow::Collapse, "chevron", false),
    (FolderRow::Ungroup, "stack", false),
    (FolderRow::Close, "close", true),
];

/// A folder header, as the host states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: ItemId,
    pub collapsed: bool,
    pub empty: bool,
}

/// The entries of a folder header's menu.
pub fn folder_entries(f: Folder) -> Vec<Entry> {
    let folder = f.id;
    FOLDER_ROWS
        .iter()
        .map(|&(row, icon, danger)| {
            let (label, run) = match row {
                FolderRow::Rename => ("Rename Folder", Run::RenameFolder(folder)),
                FolderRow::Collapse => (
                    if f.collapsed { "Expand" } else { "Collapse" },
                    Run::SetFolderCollapsed {
                        folder,
                        collapsed: !f.collapsed,
                    },
                ),
                FolderRow::Ungroup => ("Ungroup", Run::Ungroup(folder)),
                // nothing to close in an empty one: its menu row deletes it
                FolderRow::Close if f.empty => ("Delete Folder", Run::Ungroup(folder)),
                FolderRow::Close => ("Close Folder", Run::CloseFolder(folder)),
            };
            Entry {
                label: label.into(),
                icon: icon.into(),
                danger,
                run,
                ..Entry::default()
            }
        })
        .collect()
}

/// What a menu is of: a row of the sidebar, a folder's header, or Chrome's context menu (a page's, or a field's
/// in wubble's own UI), by the host's number for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Row(ItemId),
    Folder(ItemId),
    Chrome(u64),
    /// The back and forward buttons' menu of this tab (`Action::OpenHistory`).
    History(TabId),
}

/// Where in the window (CSS px) the menu grows out of: the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A window's open menu (`Surface::Menu`): its entries as they were when it opened. The shell
/// reports the chosen entry by its index, so it never names a `Run` itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Menu {
    pub target: Target,
    pub at: Point,
    pub entries: Vec<Entry>,
    /// The submenus shown, outermost first: each a [`Run::Sub`] entry of the one before (of the
    /// menu itself, first).
    #[serde(default)]
    pub open: Vec<usize>,
    /// A page's `<select>` list: how it hangs from its field (Chrome's menu only).
    #[serde(default)]
    pub list: Option<List>,
}

/// A page's `<select>` list shown as Chrome's menu (//wubble/pickers.cc): it hangs below the field
/// (`Menu::at` is the field's bottom-left corner), or above it where the window ends, at least as
/// wide as the field, its chosen option lit and in view.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct List {
    /// The field's top edge (window CSS px): the list's bottom edge when it goes above.
    pub top: f64,
    pub width: f64,
    /// The entry of the option the field holds, when a pick may choose it.
    pub chosen: Option<usize>,
}

impl Menu {
    /// Whether `open` is a chain of submenus of this menu ([`Menu::open`]'s rule).
    pub fn opens(&self, open: &[usize]) -> bool {
        open.iter().enumerate().all(|(k, &i)| {
            self.entries.get(i).is_some_and(|e| {
                e.run == Run::Sub && !e.disabled && e.parent == k.checked_sub(1).map(|k| open[k])
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> Tab {
        Tab {
            id: ItemId(1),
            url: "https://0.test/".into(),
            foldable: true,
            below: vec![ItemId(2)],
            has_others: true,
            split: Some(false),
            sleep: Some((SpaceId(1), false)),
            ..Tab::default()
        }
    }

    fn labels(t: &Tab) -> Vec<String> {
        entries(t).into_iter().map(|e| e.label).collect()
    }

    #[test]
    fn the_base_rows_come_in_table_order() {
        let t = ItemId(1);
        let runs: Vec<Run> = entries(&tab()).into_iter().map(|e| e.run).collect();
        assert_eq!(
            runs,
            vec![
                Run::NewTabBelow(t),
                Run::Separator,
                Run::Reload(t),
                Run::Pin(t),
                Run::Duplicate(t),
                Run::Copy("https://0.test/".into()),
                Run::Separator,
                Run::NewFolderWith(t),
                Run::SplitWith(t),
                Run::Separator,
                Run::ToggleMute(t),
                Run::ToggleMuteSite(t),
                Run::SpaceSleep {
                    space: SpaceId(1),
                    never: true
                },
                Run::Separator,
                Run::CloseOthers(t),
                Run::CloseTabs(vec![ItemId(2)]),
                Run::Close(t),
            ]
        );
    }

    #[test]
    fn rows_follow_the_facts() {
        for (name, edit, present, absent) in [
            (
                "pinned",
                (|t: &mut Tab| t.pinned = true) as fn(&mut Tab),
                "Unpin Tab",
                "Close Tabs Below",
            ),
            ("muted", |t| t.muted = true, "Unmute Tab", "Mute Tab"),
            (
                "site muted",
                |t| t.site_muted = true,
                "Unmute Site",
                "Mute Site",
            ),
            (
                "alone",
                |t| t.has_others = false,
                "Close Tab",
                "Close Other Tabs",
            ),
            ("last", |t| t.below.clear(), "Close Tab", "Close Tabs Below"),
            (
                "in the split",
                |t| t.split = Some(true),
                "Remove from Split View",
                "Open in Split View",
            ),
            (
                "the selected row",
                |t| t.split = None,
                "Close Tab",
                "Open in Split View",
            ),
            (
                "a sleepless Space",
                |t| t.sleep = Some((SpaceId(1), true)),
                "Let This Space Sleep",
                "Never Sleep in This Space",
            ),
            (
                "an essential",
                |t| t.sleep = None,
                "Close Tab",
                "Never Sleep in This Space",
            ),
            ("no url", |t| t.url.clear(), "Close Tab", "Copy Link"),
            (
                "internal page",
                |t| t.url = "chrome://settings".into(),
                "Copy Link",
                "Mute Site",
            ),
            (
                "room for an essential",
                |t| t.room = true,
                "Add to Essentials",
                "Remove from Essentials",
            ),
            (
                "an essential of the container",
                |t| {
                    t.room = true;
                    t.pinned = true;
                    t.essential = true;
                },
                "Remove from Essentials",
                "Add to Essentials",
            ),
            (
                "not foldable",
                |t| t.foldable = false,
                "Close Tab",
                "New Folder with Tab",
            ),
            (
                "movable, the only window",
                |t| t.movable = true,
                "Move to New Window",
                "Move to Window: Work",
            ),
            (
                "an essential, other windows",
                |t| t.windows = vec![(WindowId(2), "Work".into())],
                "Close Tab",
                "Move to New Window",
            ),
        ] {
            let mut t = tab();
            edit(&mut t);
            let l = labels(&t);
            assert!(l.contains(&present.to_string()), "{name}: {l:?}");
            assert!(!l.contains(&absent.to_string()), "{name}: {l:?}");
        }
        assert!(
            entries(&tab())
                .iter()
                .filter(|e| e.run == Run::Close(ItemId(1)))
                .all(|e| e.danger)
        );
    }

    #[test]
    fn move_rows_list_the_other_spaces_and_folders() {
        let mut t = tab();
        t.spaces = vec![(SpaceId(2), "Work".into()), (SpaceId(3), "Study".into())];
        t.folders = vec![(ItemId(7), "F".into()), (ItemId(8), "G".into())];
        let l = labels(&t);
        assert!(l.contains(&"Move to Work".into()) && l.contains(&"Move to Study".into()));
        assert!(l.contains(&"Move to F".into()) && !l.contains(&"Remove from Folder".into()));
        // in F: no move into it, a way out of it
        t.folder = Some(ItemId(7));
        let e = entries(&t);
        assert!(!e.iter().any(|e| e.label == "Move to F"));
        assert!(e.iter().any(|e| e.run == Run::OutOfFolder(ItemId(1))));
        assert!(e.iter().any(|e| e.run
            == Run::MoveToFolder {
                tab: ItemId(1),
                folder: ItemId(8)
            }));
        assert!(e.iter().any(|e| e.run
            == Run::MoveToSpace {
                tab: ItemId(1),
                space: SpaceId(2)
            }));
        // a private window's tab has no Space to cross to
        t.spaces.clear();
        assert!(!labels(&t).iter().any(|l| l == "Move to Work"));
        // a new window, then each other window by the Space it shows
        t.movable = true;
        t.windows = vec![(WindowId(2), "Work".into())];
        let runs: Vec<(String, Run)> = entries(&t)
            .into_iter()
            .filter(|e| matches!(e.run, Run::MoveToWindow { .. }))
            .map(|e| (e.label, e.run))
            .collect();
        let to = |to| Run::MoveToWindow { tab: ItemId(1), to };
        assert_eq!(
            runs,
            [
                ("Move to New Window".into(), to(None)),
                ("Move to Window: Work".into(), to(Some(WindowId(2)))),
            ]
        );
    }

    #[test]
    fn separators_never_lead_trail_or_double() {
        for edit in [
            (|_: &mut Tab| {}) as fn(&mut Tab),
            |t| {
                t.url.clear();
                t.has_others = false;
                t.below.clear();
                t.foldable = false;
                t.split = None;
                t.sleep = None
            },
            |t| t.pinned = true,
        ] {
            let mut t = tab();
            edit(&mut t);
            let e = entries(&t);
            assert!(!e.is_empty());
            assert_ne!(e.first().map(|e| &e.run), Some(&Run::Separator));
            assert_ne!(e.last().map(|e| &e.run), Some(&Run::Separator));
            assert!(
                e.windows(2)
                    .all(|w| !(w[0].run == Run::Separator && w[1].run == Run::Separator))
            );
        }
    }

    #[test]
    fn the_folder_header_menu() {
        let f = ItemId(5);
        for (name, folder, want, close) in [
            (
                "open",
                Folder {
                    id: f,
                    collapsed: false,
                    empty: false,
                },
                ["Rename Folder", "Collapse", "Ungroup", "Close Folder"],
                Run::CloseFolder(f),
            ),
            (
                "collapsed",
                Folder {
                    id: f,
                    collapsed: true,
                    empty: false,
                },
                ["Rename Folder", "Expand", "Ungroup", "Close Folder"],
                Run::CloseFolder(f),
            ),
            (
                "empty",
                Folder {
                    id: f,
                    collapsed: false,
                    empty: true,
                },
                ["Rename Folder", "Collapse", "Ungroup", "Delete Folder"],
                Run::Ungroup(f),
            ),
        ] {
            let e = folder_entries(folder);
            assert_eq!(
                e.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
                want,
                "{name}"
            );
            assert_eq!(e[3].run, close, "{name}");
            assert!(e[3].danger);
        }
        assert_eq!(
            folder_entries(Folder {
                id: f,
                collapsed: true,
                empty: false
            })[1]
                .run,
            Run::SetFolderCollapsed {
                folder: f,
                collapsed: false
            }
        );
    }
}
