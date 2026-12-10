//! The tab list's tools through `reduce`: auto-archive, tidy, duplicates, mutes and the menus
//! (`reduce/tabs.rs`).

use super::*;
use crate::archive::{ArchiveAfter, Archived, MAX_ARCHIVED};
use crate::sitesound::Mute;
use crate::tabmarks::{Marks, Sound};
use crate::tabmenu::{Entry, List, Point, Run, Target};
use std::collections::BTreeMap;

const H: u64 = 3_600_000;
/// The wall clock of the tests' first visit (unix ms).
const T0: u64 = 1_000 * H;

fn hide(row: ItemId, now: u64, wall: u64) -> A {
    A::TabHidden {
        tab: tab(row),
        now,
        wall,
    }
}

fn archived(s: &State) -> Vec<ItemId> {
    s.saved.archived.iter().map(|a| a.row).collect()
}

#[test]
fn a_row_unvisited_for_the_setting_closes_into_the_archive() {
    let (mut s, [a, b, c, _]) = world();
    let pinned = add(&mut s, Place::Pinned(S1), "https://p.test/", true);
    for row in [b, c, pinned] {
        s.session.tabs.get_mut(&tab(row)).unwrap().hidden_since = Some(0);
    }
    reduce(&mut s, hide(b, 0, T0));
    reduce(&mut s, hide(c, 0, T0 + H));
    // the first tick stamps the rows that have none (the selected a, the pinned row is not stamped)
    reduce(
        &mut s,
        A::Tick {
            now: 1,
            wall: T0 + H,
        },
    );
    let visited = &s.saved.archive.visited;
    assert_eq!(
        (visited.get(&a), visited.get(&b), visited.get(&pinned)),
        (Some(&(T0 + H)), Some(&T0), None)
    );
    // 24 hours after b's visit: b goes; c, a day after its own, and the shown a stay
    let fx = reduce(
        &mut s,
        A::Tick {
            now: 2,
            wall: T0 + 24 * H,
        },
    );
    assert!(fx.contains(&E::CloseTab { tab: tab(b) }), "{fx:?}");
    assert!(fx.contains(&E::Persist));
    assert_eq!(archived(&s), [b]);
    assert_eq!(
        s.saved.archived[0],
        Archived {
            url: "https://b.test/".into(),
            title: String::new(),
            archived_at_ms: T0 + 24 * H,
            row: b,
            space: S1,
        }
    );
    assert!(
        s.saved.closed.is_empty(),
        "the archive is not the undo list"
    );
    assert_eq!(tabs_of(&s, S1), [Node::Row(a), Node::Row(c)]);
    // archived at load, before Chrome restored its tab: the tab closes, no row comes back
    let restored = A::TabRestored {
        tab: TabId(77),
        window: W,
        row: b,
        page: page("https://b.test/"),
        container: ContainerId::default(),
    };
    assert_eq!(reduce(&mut s, restored), [E::CloseTab { tab: TabId(77) }]);
    assert_eq!(tabs_of(&s, S1), [Node::Row(a), Node::Row(c)]);
    // newest first; the pinned row never goes
    reduce(
        &mut s,
        A::Tick {
            now: 3,
            wall: T0 + 25 * H,
        },
    );
    assert_eq!(archived(&s), [c, b]);
    reduce(
        &mut s,
        A::Tick {
            now: 4,
            wall: T0 + 999 * H,
        },
    );
    assert!(s.saved.locate(Node::Row(pinned)).is_some());
    assert_eq!(
        s.saved.locate(Node::Row(a)).map(|p| p.0),
        Some(Place::Tabs(S1))
    );
}

#[test]
fn the_archive_keeps_the_newest_rows() {
    let (mut s, [_, b, ..]) = world();
    let old = |i: u64| Archived {
        url: format!("https://old.test/{i}"),
        archived_at_ms: i,
        row: ItemId(10_000 + i),
        ..Archived::default()
    };
    s.saved.archived = (0..MAX_ARCHIVED as u64).rev().map(old).collect();
    s.session.tabs.get_mut(&tab(b)).unwrap().hidden_since = Some(0);
    reduce(&mut s, hide(b, 0, T0));
    reduce(
        &mut s,
        A::Tick {
            now: 1,
            wall: T0 + 30 * H,
        },
    );
    let rows = archived(&s);
    assert_eq!(rows.len(), MAX_ARCHIVED);
    assert_eq!(rows[0], b);
    assert_eq!(rows.last(), Some(&ItemId(10_001)), "the oldest went");
}

#[test]
fn archive_off_or_a_busy_row_or_a_split_pane_stays() {
    for (name, edit) in [
        (
            "off",
            (|s: &mut State, _| s.saved.archive.after = ArchiveAfter::Off)
                as fn(&mut State, ItemId),
        ),
        ("audible", |s, b| {
            s.session
                .tabs
                .get_mut(&tab(b))
                .unwrap()
                .busy
                .insert(Busy::Audible);
        }),
        ("loading", |s, b| {
            s.session
                .tabs
                .get_mut(&tab(b))
                .unwrap()
                .busy
                .insert(Busy::Loading);
        }),
        ("visible", |s, b| {
            s.session.tabs.get_mut(&tab(b)).unwrap().hidden_since = None
        }),
        ("a split pane", |s, b| {
            let a = s.saved.space(S1).unwrap().active.unwrap();
            s.saved.space_mut(S1).unwrap().split = Some(Split {
                rows: vec![a, b],
                stops: even(2),
            });
        }),
        ("an internal page", |s, b| {
            s.session.tabs.get_mut(&tab(b)).unwrap().page = page("chrome://settings/")
        }),
    ] {
        let (mut s, [_, b, ..]) = world();
        s.session.tabs.get_mut(&tab(b)).unwrap().hidden_since = Some(0);
        reduce(&mut s, hide(b, 0, T0));
        edit(&mut s, b);
        reduce(
            &mut s,
            A::Tick {
                now: 1,
                wall: T0 + 999 * H,
            },
        );
        assert!(s.saved.archived.is_empty(), "{name}");
    }
}

#[test]
fn the_archive_deadline_is_on_the_ticks_clock() {
    let (mut s, [_, b, c, _]) = world();
    s.saved.sleep = SleepPolicy::NEVER;
    assert_eq!(s.next_deadline(), None, "no time told yet");
    for row in [b, c] {
        s.session.tabs.get_mut(&tab(row)).unwrap().hidden_since = Some(0);
    }
    reduce(&mut s, hide(b, 500, T0));
    // a is not stamped yet: a tick at once
    assert_eq!(s.next_deadline(), Some(500));
    reduce(
        &mut s,
        A::Tick {
            now: 1_000,
            wall: T0 + 500,
        },
    );
    // b falls due 24 hours after its visit: 23:59:59.5 after this tick
    assert_eq!(s.next_deadline(), Some(1_000 + 24 * H - 500));
    reduce(
        &mut s,
        A::SetArchive {
            after: ArchiveAfter::Hours12,
        },
    );
    assert_eq!(s.next_deadline(), Some(1_000 + 12 * H - 500));
    reduce(
        &mut s,
        A::SetArchive {
            after: ArchiveAfter::Off,
        },
    );
    assert_eq!(s.next_deadline(), None);
}

#[test]
fn an_archived_row_reopens_as_itself_and_can_be_forgotten() {
    let (mut s, [a, b, c, _]) = world();
    for row in [b, c] {
        s.session.tabs.get_mut(&tab(row)).unwrap().hidden_since = Some(0);
        reduce(&mut s, hide(row, 0, T0));
    }
    reduce(
        &mut s,
        A::Tick {
            now: 1,
            wall: T0 + 30 * H,
        },
    );
    assert_eq!(archived(&s), [c, b]);
    let fx = reduce(&mut s, A::Unarchive { window: W, row: b });
    assert_eq!(selected(&s), b);
    assert_eq!(tabs_of(&s, S1), [Node::Row(a), Node::Row(b)]);
    assert!(
        fx.contains(&open_tab(
            0,
            "https://b.test/",
            ContainerId::default(),
            Host::Window,
            true
        )),
        "{fx:?}"
    );
    assert_eq!(
        reduce(&mut s, A::Unarchive { window: W, row: b }),
        [],
        "once"
    );
    reduce(
        &mut s,
        A::ClearArchive {
            row: Some(ItemId(999)),
        },
    );
    assert_eq!(archived(&s), [c]);
    reduce(&mut s, A::ClearArchive { row: None });
    assert!(s.saved.archived.is_empty());
}

#[test]
fn tidy_groups_a_sites_rows_into_an_unpinned_folder() {
    let mut s = State::default();
    s.session.windows.insert(W, S1);
    let x1 = add(&mut s, Place::Tabs(S1), "https://a.x.test/", false);
    let solo = add(&mut s, Place::Tabs(S1), "https://solo.test/", false);
    let x2 = add(&mut s, Place::Tabs(S1), "https://b.x.test/", false);
    let y = add(&mut s, Place::Tabs(S1), "https://y.test/", false);
    let site = |url: &str| {
        crate::url::host_key(url).map(|h| {
            h.trim_start_matches("a.")
                .trim_start_matches("b.")
                .to_owned()
        })
    };
    let sites: BTreeMap<String, String> = s
        .saved
        .rows
        .values()
        .filter_map(|p| Some((p.url.clone(), site(&p.url)?)))
        .collect();
    let tidy = |sites: &BTreeMap<String, String>| A::TidyTabs {
        window: W,
        sites: sites.clone(),
        now: 0,
    };
    assert_eq!(
        reduce(&mut s, tidy(&sites)),
        [overlay(Surface::Toast, Step::Show), E::Persist]
    );
    assert_eq!(
        s.session.notices[&W].toast.of.text,
        "Grouped 2 tabs into 1 folder"
    );
    let folder = match tabs_of(&s, S1)[..] {
        [Node::Folder(f), Node::Row(r1), Node::Row(r2)] if [r1, r2] == [solo, y] => f,
        ref other => panic!("{other:?}"),
    };
    let f = &s.saved.folders[&folder];
    assert_eq!(
        (f.name.as_str(), f.children.clone()),
        ("x.test", vec![Node::Row(x1), Node::Row(x2)])
    );
    assert!(
        s.saved.unpinned(&Place::Folder(folder)),
        "the rows stay unpinned"
    );
    assert_eq!(reduce(&mut s, tidy(&sites)), [], "nothing left to group");
    // a lone row joins the folder of its site's name
    let x3 = add(&mut s, Place::Tabs(S1), "https://a.x.test/3", false);
    let mut sites = sites;
    sites.insert("https://a.x.test/3".into(), "x.test".into());
    reduce(&mut s, tidy(&sites));
    assert_eq!(
        s.saved.folders[&folder].children.last(),
        Some(&Node::Row(x3))
    );
}

#[test]
fn undo_tidy_puts_the_rows_back_and_keeps_what_came_since() {
    let mut s = State::default();
    s.session.windows.insert(W, S1);
    let x1 = add(&mut s, Place::Tabs(S1), "https://a.x.test/", false);
    let y = add(&mut s, Place::Tabs(S1), "https://y.test/", false);
    let x2 = add(&mut s, Place::Tabs(S1), "https://b.x.test/", false);
    let sites: BTreeMap<String, String> = [
        ("https://a.x.test/", "x.test"),
        ("https://b.x.test/", "x.test"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect();
    let undo = || A::UndoTidyTabs { window: W, now: 0 };
    // nothing tidied: it says so
    reduce(&mut s, undo());
    assert_eq!(s.session.notices[&W].toast.of.text, "Nothing to undo");
    let before = tabs_of(&s, S1);
    reduce(
        &mut s,
        A::TidyTabs {
            window: W,
            sites,
            now: 0,
        },
    );
    assert_ne!(tabs_of(&s, S1), before);
    // the toast's Undo is this action; a row opened and a row closed since: the first stays, at the end
    let z = add(&mut s, Place::Tabs(S1), "https://z.test/", false);
    s.saved
        .list_mut(&Place::Tabs(S1))
        .unwrap()
        .retain(|n| *n != Node::Row(y));
    s.saved.rows.remove(&y);
    reduce(&mut s, undo());
    assert_eq!(
        tabs_of(&s, S1),
        [Node::Row(x1), Node::Row(x2), Node::Row(z)]
    );
    assert!(s.saved.folders.is_empty(), "the folder tidy made is gone");
    reduce(&mut s, undo());
    assert_eq!(s.session.notices[&W].toast.of.text, "Nothing to undo");
}

#[test]
fn close_duplicates_keeps_the_pinned_and_the_shown() {
    let (mut s, [a, b, ..]) = world();
    let pinned = add(&mut s, Place::Pinned(S1), "https://b.test/", false);
    s.session.tabs.get_mut(&tab(b)).unwrap().hidden_since = Some(0);
    let again = add(&mut s, Place::Tabs(S1), "https://www.a.test/#x", false);
    let fx = reduce(&mut s, A::CloseDuplicates { window: W });
    assert!(fx.contains(&E::CloseTab { tab: tab(b) }), "{fx:?}");
    assert!(s.saved.locate(Node::Row(again)).is_none());
    assert!(s.saved.locate(Node::Row(a)).is_some() && s.saved.locate(Node::Row(pinned)).is_some());
    assert_eq!(reduce(&mut s, A::CloseDuplicates { window: W }), []);
}

fn muted(sites: &[&str]) -> A {
    A::SitesMuted {
        sites: sites.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn the_mute_of_a_tab_and_of_its_site() {
    let (mut s, [a, b, ..]) = world();
    let set = |row: ItemId, muted| E::SetMuted {
        tab: tab(row),
        muted,
    };
    let sound = |site: &str, muted| E::SiteSound {
        site: site.into(),
        muted,
    };
    assert_eq!(reduce(&mut s, A::ToggleMute { row: a }), [set(a, true)]);
    assert_eq!(s.session.tabs[&tab(a)].mute, Mute::ByUser);
    // Mute Site asks Chrome; the list is Chrome's, so nothing changes until it reports it
    assert_eq!(
        reduce(&mut s, A::ToggleMuteSite { row: b }),
        [sound("b.test", true)]
    );
    assert!(s.session.muted_sites.is_empty());
    // Chrome's list (from the menu, or from its own settings page): b's page mutes, unsaved
    assert_eq!(reduce(&mut s, muted(&["b.test"])), [set(b, true)]);
    assert_eq!(
        reduce(&mut s, muted(&["b.test"])),
        [],
        "the same list again"
    );
    // a's own mute stays whatever its site does; a page of the site mutes when it comes
    let to = |url: &str| A::TabUpdated {
        tab: tab(a),
        page: page(url),
    };
    assert_eq!(reduce(&mut s, to("https://docs.b.test/")), [E::Persist]);
    assert_eq!(reduce(&mut s, A::ToggleMute { row: a }), [set(a, false)]);
    assert_eq!(
        reduce(&mut s, to("https://b.test/x")),
        [set(a, true), E::Persist]
    );
    assert_eq!(s.session.tabs[&tab(a)].mute, Mute::BySite);
    // the entry covering a's page comes off
    assert_eq!(
        reduce(&mut s, A::ToggleMuteSite { row: a }),
        [sound("b.test", false)]
    );
    let fx = reduce(&mut s, muted(&[]));
    assert!(
        fx.contains(&set(a, false)) && fx.contains(&set(b, false)),
        "{fx:?}"
    );
    // a new tab of a muted site starts muted; not a web page: no site to mute
    reduce(&mut s, muted(&["b.test"]));
    let fx = opened(&mut s, None, 900, "https://b.test/new", None);
    let new = E::SetMuted {
        tab: TabId(900),
        muted: true,
    };
    assert!(fx.contains(&new), "{fx:?}");
    let internal = add(&mut s, Place::Tabs(S1), "chrome://settings/", false);
    assert_eq!(reduce(&mut s, A::ToggleMuteSite { row: internal }), []);
}

#[test]
fn marks_follow_sound_agents_and_muted_sites() {
    let (mut s, [a, b, c, _]) = world();
    let gone = add(&mut s, Place::Pinned(S1), "https://m.test/", false);
    reduce(&mut s, muted(&["m.test"]));
    s.session
        .tabs
        .get_mut(&tab(a))
        .unwrap()
        .busy
        .insert(Busy::Audible);
    s.session.tabs.get_mut(&tab(b)).unwrap().agent = true;
    reduce(&mut s, A::ToggleMute { row: c });
    let marks = s.marks();
    let sound = |m: &Marks| m.sound;
    assert_eq!(marks.get(&a).map(sound), Some(Some(Sound::Playing)));
    assert_eq!(
        marks.get(&b).map(|m| (m.agent, m.sound)),
        Some((true, None))
    );
    assert_eq!(marks.get(&c).map(sound), Some(Some(Sound::Muted)));
    assert_eq!(
        marks.get(&gone).map(sound),
        Some(Some(Sound::Muted)),
        "a muted site's row without a tab"
    );
    assert_eq!(marks.len(), 4, "blank rows are left out");
}

fn menu(target: Target) -> A {
    A::OpenMenu {
        window: W,
        target,
        at: Point { x: 10.0, y: 20.0 },
    }
}

fn labels(s: &State) -> Vec<String> {
    s.session.menus[&W]
        .entries
        .iter()
        .map(|e| e.label.clone())
        .collect()
}

fn pick(s: &mut State, label: &str) -> Vec<E> {
    let index = labels(s)
        .iter()
        .position(|l| l == label)
        .unwrap_or_else(|| panic!("{label} in {:?}", labels(s)));
    reduce(
        s,
        A::MenuPick {
            window: W,
            index,
            now: 0,
        },
    )
}

#[test]
fn a_rows_menu_opens_as_a_surface_and_runs_its_pick() {
    let (mut s, [a, b, c, _]) = world();
    let fx = reduce(&mut s, menu(Target::Row(b)));
    assert_eq!(fx, [overlay(Surface::Menu, Step::Show)]);
    let l = labels(&s);
    for want in [
        "New Tab Below",
        "Pin Tab",
        "Open in Split View",
        "Mute Tab",
        "Mute Site",
        "Never Sleep in This Space",
        "Close Tabs Below",
        "Move to Work",
    ] {
        assert!(l.contains(&want.to_string()), "{want}: {l:?}");
    }
    // a pick closes the menu and runs: Close Tabs Below closes c
    let fx = pick(&mut s, "Close Tabs Below");
    assert_eq!(
        fx[0],
        overlay(Surface::Menu, Step::Hide),
        "never presented: hidden at once"
    );
    assert!(fx.contains(&E::CloseTab { tab: tab(c) }));
    assert!(s.session.menus.is_empty(), "its entries go with it");
    assert_eq!(
        reduce(
            &mut s,
            A::MenuPick {
                window: W,
                index: 0,
                now: 0
            }
        ),
        [],
        "no menu, no pick"
    );
    // the selected row offers no split with itself; pin moves it to the pinned tree
    reduce(&mut s, menu(Target::Row(a)));
    assert!(!labels(&s).contains(&"Open in Split View".to_string()));
    pick(&mut s, "Pin Tab");
    assert_eq!(
        s.saved.locate(Node::Row(a)).map(|p| p.0),
        Some(Place::Pinned(S1))
    );
    // Mute Site, then Copy Link and Duplicate
    reduce(&mut s, menu(Target::Row(b)));
    assert_eq!(
        pick(&mut s, "Mute Site")[1..],
        [E::SiteSound {
            site: "b.test".into(),
            muted: true
        }]
    );
    reduce(&mut s, menu(Target::Row(b)));
    assert_eq!(
        pick(&mut s, "Copy Link")[1..],
        [
            E::Clipboard {
                text: "https://b.test/".into()
            },
            overlay(Surface::Toast, Step::Show)
        ]
    );
    assert_eq!(
        s.session.notices[&W].toast.of.text,
        "Copied https://b.test/"
    );
    reduce(&mut s, menu(Target::Row(b)));
    pick(&mut s, "Duplicate Tab");
    let dup = newest_row(&s);
    assert_eq!(
        (selected(&s), s.saved.rows[&dup].url.as_str()),
        (dup, "https://b.test/")
    );
}

#[test]
fn the_essentials_menu_adds_and_removes_and_keeps_to_its_own() {
    let (mut s, [a, b, ..]) = world();
    reduce(&mut s, menu(Target::Row(b)));
    pick(&mut s, "Add to Essentials");
    let container = s.saved.space(S1).unwrap().container.clone();
    assert_eq!(
        s.saved.locate(Node::Row(b)).map(|p| p.0),
        Some(Place::Essentials(container))
    );
    reduce(&mut s, menu(Target::Row(b)));
    let l = labels(&s);
    assert!(l.contains(&"Remove from Essentials".to_string()), "{l:?}");
    for gone in ["Add to Essentials", "Close Other Tabs", "Move to Work"] {
        assert!(!l.contains(&gone.to_string()), "{gone}: {l:?}");
    }
    pick(&mut s, "Remove from Essentials");
    assert_eq!(
        s.saved.locate(Node::Row(b)).map(|p| p.0),
        Some(Place::Tabs(S1))
    );
    // a full container offers no more
    for i in 0..MAX_ESSENTIALS {
        let row = ItemId(900 + i as u64);
        s.saved
            .essentials
            .entry(ContainerId::default())
            .or_default()
            .push(Node::Row(row));
    }
    reduce(&mut s, menu(Target::Row(a)));
    assert!(!labels(&s).contains(&"Add to Essentials".to_string()));
}

#[test]
fn each_tab_knows_its_space_and_whether_it_never_sleeps() {
    let (mut s, [a, _, _, d]) = world();
    s.saved.space_mut(S1).unwrap().sleep = Some(SleepPolicy::NEVER);
    let sleeps = s.sleeps();
    assert_eq!(sleeps[&tab(a)], (S1, true));
    assert_eq!(sleeps[&tab(d)], (S2, false));
    let essential = add(
        &mut s,
        Place::Essentials(ContainerId::default()),
        "https://e.test/",
        true,
    );
    assert!(
        !s.sleeps().contains_key(&tab(essential)),
        "an essential has no Space"
    );
}

#[test]
fn a_closed_folder_and_a_closed_space_come_back_whole() {
    let (mut s, _) = world();
    let f = add_folder(&mut s, Place::Tabs(S1));
    add(&mut s, Place::Folder(f), "https://x.test/", false);
    add(&mut s, Place::Folder(f), "https://y.test/", false);
    let before = s.saved.rows.len();
    reduce(&mut s, A::DeleteFolder { folder: f });
    let closed = s.saved.closed.last().unwrap().clone();
    let group = closed.group.clone().unwrap();
    assert_eq!((group.kind, group.name.as_str()), (GroupKind::Folder, "F"));
    assert_eq!(group.members.len(), 2);
    assert_eq!(s.saved.rows.len(), before - 2);
    // Ctrl+Shift+T: the folder is back with fresh rows of the same pages, the first shown
    let fx = reduce(&mut s, A::Reopen { window: W });
    assert!(s.saved.closed.is_empty() && !fx.is_empty());
    let (place, _) = s.saved.locate(Node::Row(selected(&s))).unwrap();
    let Place::Folder(back) = place else {
        panic!("{place:?}")
    };
    let urls: Vec<_> = s.saved.folders[&back]
        .children
        .iter()
        .map(|n| match n {
            Node::Row(r) => s.saved.rows[r].url.clone(),
            Node::Folder(_) => String::new(),
        })
        .collect();
    assert_eq!(urls, ["https://x.test/", "https://y.test/"]);
    // an empty folder leaves nothing to bring back
    let empty = add_folder(&mut s, Place::Tabs(S1));
    reduce(&mut s, A::DeleteFolder { folder: empty });
    assert!(s.saved.closed.is_empty());
    // a Space: rows, a pinned one and a folder's, then the Space
    add(&mut s, Place::Pinned(S2), "https://p.test/", false);
    let folder = add_folder(&mut s, Place::Tabs(S2));
    add(&mut s, Place::Folder(folder), "https://q.test/", false);
    reduce(&mut s, A::DeleteSpace { space: S2 });
    let group = s.saved.closed.last().unwrap().group.clone().unwrap();
    assert_eq!(group.kind, GroupKind::Space);
    let sat: Vec<_> = group
        .members
        .iter()
        .map(|m| (m.pinned, m.folder.clone()))
        .collect();
    // S2 held d, a pinned row, and the folder's row
    assert!(
        sat.contains(&(true, None)) && sat.contains(&(false, Some("F".into()))),
        "{sat:?}"
    );
    let spaces = s.saved.spaces.len();
    reduce(&mut s, A::Reopen { window: W });
    assert_eq!(s.saved.spaces.len(), spaces + 1);
    let back = s.saved.spaces[1].clone();
    assert_eq!(s.session.windows[&W], back.id, "at the index it had, shown");
    assert_eq!((back.pinned.len(), back.tabs.len()), (1, 2));
}

#[test]
fn new_folder_with_tab_and_the_folder_menu() {
    let (mut s, [_, b, ..]) = world();
    reduce(&mut s, menu(Target::Row(b)));
    pick(&mut s, "New Folder with Tab");
    let Some((Place::Folder(f), 0)) = s.saved.locate(Node::Row(b)) else {
        panic!()
    };
    assert_eq!(s.saved.locate(Node::Folder(f)), Some((Place::Tabs(S1), 1)));
    reduce(&mut s, menu(Target::Folder(f)));
    assert_eq!(
        labels(&s),
        ["Rename Folder", "Collapse", "Ungroup", "Close Folder"]
    );
    pick(&mut s, "Rename Folder");
    assert_eq!(s.session.renaming.get(&W), Some(&f));
    reduce(
        &mut s,
        A::RenameFolder {
            folder: f,
            name: "Reading".into(),
        },
    );
    assert!(s.session.renaming.is_empty());
    reduce(&mut s, menu(Target::Folder(f)));
    pick(&mut s, "Collapse");
    assert!(s.saved.folders[&f].collapsed);
    reduce(&mut s, menu(Target::Folder(f)));
    pick(&mut s, "Ungroup");
    assert_eq!(s.saved.locate(Node::Row(b)), Some((Place::Tabs(S1), 1)));
    assert!(!s.saved.folders.contains_key(&f));
}

#[test]
fn a_menu_opens_over_the_transient_surfaces_and_a_popup_closes_it() {
    let (mut s, [_, b, ..]) = world();
    reduce(&mut s, surface(Surface::CommandBar, SurfaceEvent::Open));
    let fx = reduce(&mut s, menu(Target::Row(b)));
    assert_eq!(fx, [overlay(Surface::Menu, Step::Show)], "the bar stays");
    reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Presented));
    reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Close));
    assert!(s.session.menus.contains_key(&W), "kept while it leaves");
    reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Closed));
    assert!(s.session.menus.is_empty());
    reduce(&mut s, menu(Target::Row(b)));
    let fx = reduce(&mut s, surface(Surface::Spaces, SurfaceEvent::Open));
    assert!(fx.contains(&overlay(Surface::Menu, Step::Hide)), "{fx:?}");
    assert!(s.session.menus.is_empty());
}

/// Chrome's menu 9 in W: Back (disabled), a divider, Copy, an extension's submenu holding Block
/// element and a greyed submenu, Inspect.
fn chrome_entries() -> Vec<Entry> {
    let e = |label: &str, run: Run, parent: Option<usize>, disabled: bool| Entry {
        label: label.into(),
        run,
        parent,
        disabled,
        ..Entry::default()
    };
    vec![
        e("Back", Run::Chrome(0), None, true),
        e("", Run::Separator, None, false),
        e("Copy", Run::Chrome(2), None, false),
        e("uBlock Origin", Run::Sub, None, false),
        e("Block element…", Run::Chrome(4), Some(3), false),
        e("More", Run::Sub, Some(3), true),
        e("Deeper", Run::Chrome(6), Some(5), false),
        e("Inspect", Run::Chrome(7), None, false),
    ]
}

fn chrome(menu: u64, entries: Vec<Entry>) -> A {
    A::ChromeMenu {
        window: W,
        menu,
        at: Point { x: 5.0, y: 6.0 },
        entries,
        list: None,
    }
}

fn done(menu: u64, item: Option<u32>) -> E {
    E::ChromeMenuDone {
        window: W,
        menu,
        item,
    }
}

#[test]
fn chromes_menu_shows_as_the_menu_and_answers_its_pick_once() {
    let (mut s, _) = world();
    let fx = reduce(&mut s, chrome(9, chrome_entries()));
    assert_eq!(fx, [overlay(Surface::Menu, Step::Show)]);
    assert_eq!(s.session.menus[&W].target, Target::Chrome(9));
    reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Presented));
    // a submenu's row is picked like any other
    let fx = reduce(
        &mut s,
        A::MenuPick {
            window: W,
            index: 4,
            now: 0,
        },
    );
    assert_eq!(
        fx,
        [done(9, Some(4)), overlay(Surface::Menu, Step::ClearGlass)]
    );
    assert!(
        s.session.menus.is_empty(),
        "the shell keeps the leaving one"
    );
    let fx = reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Closed));
    assert_eq!(fx, [overlay(Surface::Menu, Step::Hide)], "answered once");
}

#[test]
fn what_a_pick_may_not_choose() {
    for (name, index) in [
        ("disabled", 0),
        ("a divider", 1),
        ("a submenu's row", 3),
        ("past the end", 8),
    ] {
        let (mut s, _) = world();
        reduce(&mut s, chrome(9, chrome_entries()));
        let fx = reduce(
            &mut s,
            A::MenuPick {
                window: W,
                index,
                now: 0,
            },
        );
        assert_eq!(fx, [], "{name}");
        assert!(s.session.menus.contains_key(&W), "{name}: still open");
    }
}

#[test]
fn chromes_menu_is_answered_when_it_closes_or_gives_way() {
    let (mut s, [a, ..]) = world();
    // closed: answered once it is gone, not as it starts to leave
    reduce(&mut s, chrome(1, chrome_entries()));
    reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Presented));
    let fx = reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Close));
    assert!(!fx.contains(&done(1, None)), "{fx:?}");
    let fx = reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Closed));
    assert_eq!(fx, [overlay(Surface::Menu, Step::Hide), done(1, None)]);
    // another menu in its place: Chrome's next one, or a row's
    reduce(&mut s, chrome(2, chrome_entries()));
    let fx = reduce(&mut s, chrome(3, chrome_entries()));
    assert_eq!(fx, [done(2, None)]);
    let fx = reduce(&mut s, menu(Target::Row(a)));
    assert_eq!(fx, [done(3, None)]);
    // a popup over it closes it
    let (mut s, _) = world();
    reduce(&mut s, chrome(4, chrome_entries()));
    let fx = reduce(&mut s, surface(Surface::Spaces, SurfaceEvent::Open));
    assert!(fx.contains(&done(4, None)), "{fx:?}");
    // its window closing takes it along, quietly: the host's menu goes with its page
    reduce(&mut s, chrome(5, chrome_entries()));
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W }), []);
    assert!(s.session.menus.is_empty());
}

#[test]
fn a_select_list_lights_only_an_option_a_pick_may_choose() {
    for (name, chosen, lit) in [
        ("an option", Some(2), Some(2)),
        ("none chosen", None, None),
        ("a greyed one", Some(0), None),
        ("a divider", Some(1), None),
        ("a submenu's row", Some(3), None),
        ("past the end", Some(8), None),
    ] {
        let (mut s, _) = world();
        let list = List {
            top: 4.0,
            width: 120.0,
            chosen,
        };
        let fx = reduce(
            &mut s,
            A::ChromeMenu {
                window: W,
                menu: 9,
                at: Point { x: 5.0, y: 30.0 },
                entries: chrome_entries(),
                list: Some(list),
            },
        );
        assert_eq!(fx, [overlay(Surface::Menu, Step::Show)], "{name}");
        let shown = List {
            chosen: lit,
            ..list
        };
        assert_eq!(s.session.menus[&W].list, Some(shown), "{name}");
    }
    // other menus hang from no field
    let (mut s, _) = world();
    reduce(&mut s, chrome(9, chrome_entries()));
    assert_eq!(s.session.menus[&W].list, None);
}

#[test]
fn a_chrome_menu_with_nothing_to_show_is_answered_at_once() {
    for (name, window, entries) in [
        ("no entries", W, vec![]),
        ("no such window", W2, chrome_entries()),
    ] {
        let (mut s, _) = world();
        let fx = reduce(
            &mut s,
            A::ChromeMenu {
                window,
                menu: 5,
                at: Point::default(),
                entries,
                list: None,
            },
        );
        let answer = E::ChromeMenuDone {
            window,
            menu: 5,
            item: None,
        };
        assert_eq!(fx, [answer], "{name}");
        assert!(s.session.menus.is_empty(), "{name}");
    }
    // the shell never opens Chrome's itself
    let (mut s, _) = world();
    assert_eq!(reduce(&mut s, menu(Target::Chrome(5))), []);
}

#[test]
fn submenus_open_as_a_chain_of_the_menus_rows() {
    for (name, open, shown) in [
        ("the extension's", vec![3], vec![3]),
        ("none", vec![], vec![]),
        ("not a submenu's row", vec![2], vec![3]),
        ("a greyed submenu", vec![3, 5], vec![3]),
        ("not the menu's own", vec![5], vec![3]),
        ("past the end", vec![12], vec![3]),
    ] {
        let (mut s, _) = world();
        reduce(&mut s, chrome(9, chrome_entries()));
        reduce(
            &mut s,
            A::MenuSub {
                window: W,
                open: vec![3],
            },
        );
        reduce(&mut s, A::MenuSub { window: W, open });
        assert_eq!(s.session.menus[&W].open, shown, "{name}");
    }
}

/// A sidebar drop of `node` onto `onto`, in `W`.
fn drop_onto(node: Node, onto: Node) -> A {
    A::DropOnto {
        window: W,
        node,
        onto,
    }
}

#[test]
fn a_drop_onto_a_line_makes_or_fills_a_folder() {
    // Space 1: pinned p and folder H(h), unpinned a b c and folder F(e, G(g)), essential x.
    let start = "p H(h) | a b c F(e G(g)) | x";
    let world = || {
        let (mut s, [a, b, c, _]) = world();
        let p = add(&mut s, Place::Pinned(S1), "https://p.test/", true);
        let fh = add_folder(&mut s, Place::Pinned(S1));
        let h = add(&mut s, Place::Folder(fh), "https://h.test/", true);
        let ff = add_folder(&mut s, Place::Tabs(S1));
        let e = add(&mut s, Place::Folder(ff), "https://e.test/", true);
        let fg = add_folder(&mut s, Place::Folder(ff));
        let g = add(&mut s, Place::Folder(fg), "https://g.test/", true);
        let essentials = Place::Essentials(s.saved.space(S1).unwrap().container.clone());
        let x = add(&mut s, essentials, "https://x.test/", true);
        for (f, name) in [(fh, "H"), (ff, "F"), (fg, "G")] {
            s.saved.folders.get_mut(&f).unwrap().name = name.into();
        }
        let rows = [
            (a, "a"),
            (b, "b"),
            (c, "c"),
            (e, "e"),
            (g, "g"),
            (h, "h"),
            (p, "p"),
            (x, "x"),
        ];
        (s, BTreeMap::from(rows))
    };
    /// A Space's lists as letters, folders as `name(children)`.
    fn sketch(s: &State, names: &BTreeMap<ItemId, &str>, nodes: &[Node]) -> String {
        let line = |n: &Node| match n {
            Node::Row(r) => names[r].to_string(),
            Node::Folder(f) => {
                let f = &s.saved.folders[f];
                format!("{}({})", f.name, sketch(s, names, &f.children))
            }
        };
        nodes.iter().map(line).collect::<Vec<_>>().join(" ")
    }
    let space = |s: &State, names: &BTreeMap<ItemId, &str>| {
        let sp = s.saved.space(S1).unwrap();
        let essentials = s
            .saved
            .list(&Place::Essentials(sp.container.clone()))
            .unwrap();
        let [pinned, tabs, essentials] =
            [&sp.pinned, &sp.tabs, essentials].map(|l| sketch(s, names, l));
        format!("{pinned} | {tabs} | {essentials}")
    };
    use SidebarMode::{Extended, Rail};
    // (case, sidebar, dragged, onto, Space 1 after, a new folder named to edit)
    for (name, mode, node, onto, want, renames) in [
        (
            "a row onto a row below: a folder of both where that row was",
            Extended,
            "b",
            "c",
            "p H(h) | a New folder(c b) F(e G(g)) | x",
            true,
        ),
        (
            "a row onto a row above",
            Extended,
            "c",
            "a",
            "p H(h) | New folder(a c) b F(e G(g)) | x",
            true,
        ),
        (
            "in the rail the folder is made unnamed to edit",
            Rail,
            "b",
            "c",
            "p H(h) | a New folder(c b) F(e G(g)) | x",
            false,
        ),
        ("a row onto itself", Extended, "b", "b", start, false),
        (
            "a row onto a folder goes in last",
            Extended,
            "a",
            "F",
            "p H(h) | b c F(e G(g) a) | x",
            false,
        ),
        (
            "a row onto a folder in a folder",
            Extended,
            "a",
            "G",
            "p H(h) | b c F(e G(g a)) | x",
            false,
        ),
        (
            "a row out of a folder onto a row",
            Extended,
            "e",
            "a",
            "p H(h) | New folder(a e) b c F(G(g)) | x",
            true,
        ),
        (
            "a pinned row onto an unpinned row is unpinned",
            Extended,
            "p",
            "a",
            "H(h) | New folder(a p) b c F(e G(g)) | x",
            true,
        ),
        (
            "an unpinned row onto a pinned row is pinned",
            Extended,
            "a",
            "p",
            "New folder(p a) H(h) | b c F(e G(g)) | x",
            true,
        ),
        (
            "an essential onto a row",
            Extended,
            "x",
            "a",
            "p H(h) | New folder(a x) b c F(e G(g)) | ",
            true,
        ),
        (
            "a row onto an essential: the essentials hold rows only",
            Extended,
            "a",
            "x",
            start,
            false,
        ),
        (
            "a folder onto a folder nests, as the store's folders do",
            Extended,
            "F",
            "H",
            "p H(h F(e G(g))) | a b c | x",
            false,
        ),
        (
            "a folder onto a folder inside it",
            Extended,
            "F",
            "G",
            start,
            false,
        ),
        ("a folder onto itself", Extended, "F", "F", start, false),
        ("a folder onto a row", Extended, "F", "a", start, false),
    ] {
        let (mut s, names) = world();
        s.saved.sidebar.mode = mode;
        let folders: BTreeMap<_, _> = s
            .saved
            .folders
            .iter()
            .map(|(f, d)| (d.name.clone(), *f))
            .collect();
        let node_of = |n: &str| match folders.get(n) {
            Some(f) => Node::Folder(*f),
            None => Node::Row(*names.iter().find(|(_, l)| **l == n).unwrap().0),
        };
        assert_eq!(space(&s, &names), start, "{name}: the world");
        let fx = reduce(&mut s, drop_onto(node_of(node), node_of(onto)));
        assert_eq!(space(&s, &names), want, "{name}");
        assert_eq!(fx.contains(&E::Persist), want != start, "{name}: saved");
        let renaming = s
            .session
            .renaming
            .get(&W)
            .map(|f| s.saved.folders[f].name.as_str());
        assert_eq!(
            renaming,
            renames.then_some("New folder"),
            "{name}: renaming"
        );
    }
}

#[test]
fn a_drop_onto_a_row_at_the_deepest_level_makes_no_folder() {
    let (mut s, [a, b, ..]) = world();
    let mut place = Place::Tabs(S1);
    for _ in 0..MAX_FOLDER_DEPTH {
        place = Place::Folder(add_folder(&mut s, place));
    }
    let into = A::Move {
        node: Node::Row(b),
        to: place.clone(),
        index: 0,
    };
    reduce(&mut s, into);
    assert_eq!(reduce(&mut s, drop_onto(Node::Row(a), Node::Row(b))), []);
    assert_eq!(s.saved.locate(Node::Row(b)), Some((place, 0)));
    assert!(s.session.renaming.is_empty());
}
