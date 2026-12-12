//! The reducer's transitions, through `reduce` only. Zen's and the design's behaviors are named
//! where a case comes from one.

use crate::action::{Action as A, Effect as E, Host, ImportReport, OpenMode, Shortcut, Transition};
use crate::arc::{Bookmark, Imported, ImportedRoute, ImportedSpace};
use crate::harness::Moment;
use crate::reduce;
use crate::routing::{Match, Route};
use crate::sleep::{Busy, Liveness, SleepPolicy};
use crate::split::{Split, even};
use crate::state::*;
use crate::surface::{LAYERS, Phase, Step, Surface, SurfaceEvent};
use serde_json::json;
use std::collections::BTreeMap;

const S1: SpaceId = SpaceId(1);
const S2: SpaceId = SpaceId(2);
const S3: SpaceId = SpaceId(3);
const W: WindowId = WindowId(1);
const W2: WindowId = WindowId(2);

fn page(url: &str) -> Page {
    Page {
        url: url.into(),
        title: String::new(),
    }
}

/// The tab a test gives a live row.
/// An import of Arc's sidebar from the source `src` at 1 ms.
fn import(arc: Imported) -> A {
    A::Import {
        source: "src".into(),
        at: 1,
        arc: Some(arc),
    }
}

/// The report of the `Effect::Imported` among `fx`.
fn report_of(fx: Vec<E>) -> ImportReport {
    let report = fx.into_iter().find_map(|e| match e {
        E::Imported { report, .. } => report,
        _ => None,
    });
    report.expect("an import answers with its report")
}

fn tab(row: ItemId) -> TabId {
    TabId(row.0 + 100)
}

fn work() -> ContainerId {
    ContainerId("work".into())
}

/// Adds a row showing `url` at the end of `place`, with a live tab in `W` when `live`.
fn add(s: &mut State, place: Place, url: &str, live: bool) -> ItemId {
    let row = s.saved.add_page(page(url));
    s.saved.list_mut(&place).unwrap().push(Node::Row(row));
    if live {
        let container = s.saved.container_of(&place).unwrap();
        let t = Tab::new(Holder::Row(row), W, page(url), container);
        s.session.tabs.insert(tab(row), t);
    }
    row
}

/// A new folder at the end of `place`.
fn add_folder(s: &mut State, place: Place) -> ItemId {
    let action = A::CreateFolder {
        to: place,
        index: usize::MAX,
        name: "F".into(),
    };
    assert_eq!(reduce(s, action), [E::Persist]);
    ItemId(s.saved.next_id - 1)
}

/// Window `W` shows space 1 with live unpinned rows a, b, c (a selected); space 2 has a live
/// row d selected.
fn world() -> (State, [ItemId; 4]) {
    let mut s = State::default();
    let a = add(&mut s, Place::Tabs(S1), "https://a.test/", true);
    let b = add(&mut s, Place::Tabs(S1), "https://b.test/", true);
    let c = add(&mut s, Place::Tabs(S1), "https://c.test/", true);
    let d = add(&mut s, Place::Tabs(S2), "https://d.test/", true);
    s.saved.space_mut(S1).unwrap().active = Some(a);
    s.saved.space_mut(S2).unwrap().active = Some(d);
    s.session.windows.insert(W, S1);
    (s, [a, b, c, d])
}

/// A tab the store opens by itself (`Transition::Auto`: a row's own page, a peek).
fn open_tab(request: u64, url: &str, container: ContainerId, host: Host, active: bool) -> E {
    E::OpenTab {
        request: RequestId(request),
        window: W,
        url: url.into(),
        container,
        host,
        active,
        transition: Transition::Auto,
    }
}

/// `W`'s strip holds the tabs of these rows.
fn order(rows: &[ItemId]) -> E {
    E::OrderTabs {
        window: W,
        tabs: rows.iter().map(|r| tab(*r)).collect(),
    }
}

fn tabs_of(s: &State, space: SpaceId) -> Vec<Node> {
    s.saved.space(space).unwrap().tabs.clone()
}

/// What `W` shows, and that space's selection.
fn shown(s: &State) -> (SpaceId, Option<ItemId>) {
    let space = s.session.windows[&W];
    (space, s.saved.space(space).unwrap().active)
}

fn selected(s: &State) -> ItemId {
    shown(s).1.unwrap()
}

fn newest_row(s: &State) -> ItemId {
    *s.saved.rows.keys().last().unwrap()
}

/// Chrome reports tab `tab` in `W`, opened in the foreground at time 0.
fn opened(
    s: &mut State,
    request: Option<u64>,
    tab: u64,
    url: &str,
    opener: Option<TabId>,
) -> Vec<E> {
    let action = A::TabOpened {
        request: request.map(RequestId),
        tab: TabId(tab),
        window: W,
        page: page(url),
        container: ContainerId::default(),
        opener,
        active: true,
        now: 0,
        agent: false,
        little: false,
    };
    reduce(s, action)
}

/// A surface event in `W`.
fn surface(surface: Surface, event: SurfaceEvent) -> A {
    A::Surface {
        window: W,
        surface,
        event,
    }
}

/// An overlay step in `W`.
fn overlay(surface: Surface, step: Step) -> E {
    E::Overlay {
        window: W,
        surface,
        step,
    }
}

// ----- spaces and windows

#[test]
fn activate_space_shows_its_selection() {
    let (mut s, [_, _, _, d]) = world();
    let fx = reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S2,
        },
    );
    assert_eq!(
        fx,
        [E::ActivateTab { tab: tab(d) }, order(&[d]), E::Persist],
        "the strip follows the space"
    );
    assert_eq!((shown(&s), s.saved.last_space), ((S2, Some(d)), S2));
    let again = reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S2,
        },
    );
    assert_eq!(
        again,
        [E::ActivateTab { tab: tab(d) }],
        "again: shown again"
    );
    assert_eq!(
        reduce(
            &mut s,
            A::ActivateSpace {
                window: W,
                space: SpaceId(99)
            }
        ),
        [],
        "a missing space"
    );
    assert_eq!(
        reduce(
            &mut s,
            A::ActivateSpace {
                window: W2,
                space: S1
            }
        ),
        [],
        "a missing window"
    );

    // Without a selection: the first row, opened (a row restored from disk has no tab).
    let (mut s, _) = world();
    let pin = add(&mut s, Place::Pinned(S3), "https://pin.test/", false);
    let fx = reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S3,
        },
    );
    let open = open_tab(
        0,
        "https://pin.test/",
        ContainerId::default(),
        Host::Window,
        true,
    );
    assert_eq!(fx, [open, order(&[]), E::Persist]);
    assert_eq!(shown(&s), (S3, Some(pin)));
    assert_eq!(
        reduce(
            &mut s,
            A::Activate {
                window: W,
                row: pin
            }
        ),
        [],
        "already opening: no second tab"
    );

    // An empty space: the design's start page.
    let (mut s, _) = world();
    let fx = reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S3,
        },
    );
    let open = open_tab(0, NEW_TAB, ContainerId::default(), Host::Window, true);
    assert_eq!(fx, [open, order(&[]), E::Persist]);
    assert_eq!(tabs_of(&s, S3).len(), 1);
}

#[test]
fn each_window_shows_its_own_space() {
    let (mut s, [a, b, c, d]) = world();
    s.session.windows.clear();
    // A new window shows the last space; a second one the first space no window shows.
    assert_eq!(
        reduce(&mut s, A::WindowOpened { window: W }),
        [order(&[a, b, c])]
    );
    assert_eq!(
        reduce(&mut s, A::WindowOpened { window: W2 }),
        [E::OrderTabs {
            window: W2,
            tabs: vec![tab(d)]
        }]
    );
    assert_eq!(s.session.windows, [(W, S1), (W2, S2)].into());
    assert_eq!(
        reduce(&mut s, A::WindowOpened { window: W2 }),
        [],
        "reported twice"
    );
    // Focus decides what the next window shows.
    assert_eq!(
        reduce(&mut s, A::WindowFocused { window: W2 }),
        [E::Persist]
    );
    assert_eq!(s.saved.last_space, S2);
    // A space is in one window: showing another window's space swaps them.
    reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S2,
        },
    );
    assert_eq!(s.session.windows, [(W, S2), (W2, S1)].into());
    // Chrome selecting a tab selects it in the tab's window.
    s.session.tabs.get_mut(&tab(a)).unwrap().window = W2;
    reduce(&mut s, A::TabActivated { tab: tab(a) });
    assert_eq!(
        (s.session.windows[&W2], s.saved.space(S1).unwrap().active),
        (S1, Some(a))
    );
}

#[test]
fn a_closed_window_takes_its_tabs_and_leaves_its_rows() {
    let (mut s, [a, b, c, d]) = world();
    s.session.tabs.get_mut(&tab(d)).unwrap().window = W2;
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W }), []);
    assert!(
        s.saved.rows.contains_key(&a)
            && s.saved.rows.contains_key(&b)
            && s.saved.rows.contains_key(&c)
    );
    assert_eq!(
        s.session.tabs.keys().copied().collect::<Vec<_>>(),
        [tab(d)],
        "another window's tab stays"
    );
    assert_eq!(
        reduce(&mut s, A::TabClosed { tab: tab(a) }),
        [],
        "Chrome's closes after it are known"
    );
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W }), []);
    // Reopened, the rows open lazily.
    reduce(&mut s, A::WindowOpened { window: W });
    let fx = reduce(
        &mut s,
        A::ActivateSpace {
            window: W,
            space: S1,
        },
    );
    assert_eq!(
        fx,
        [open_tab(
            0,
            "https://a.test/",
            ContainerId::default(),
            Host::Window,
            true
        )]
    );
}

#[test]
fn chrome_selecting_a_tab_selects_its_space() {
    // Zen browser_select_tab_switches_space.
    let (mut s, [_, _, _, d]) = world();
    assert_eq!(
        reduce(&mut s, A::TabActivated { tab: tab(d) }),
        [order(&[d]), E::Persist]
    );
    assert_eq!(shown(&s), (S2, Some(d)));
    assert_eq!(
        reduce(&mut s, A::TabActivated { tab: TabId(9) }),
        [],
        "an unknown tab"
    );
}

#[test]
fn create_space_enters_it() {
    let (mut s, _) = world();
    let action = A::CreateSpace {
        window: W,
        container: work(),
    };
    let fx = reduce(&mut s, action);
    let id = s.saved.spaces.last().unwrap().id;
    assert_eq!(
        fx,
        [
            open_tab(0, NEW_TAB, work(), Host::Window, true),
            order(&[]),
            E::Persist
        ]
    );
    assert_eq!(shown(&s).0, id);
    let made = &s.saved.spaces[3];
    assert_eq!(
        (s.saved.spaces.len(), made.name.as_str(), made.icon.as_str()),
        (4, "Space 4", "personal"),
        "named and dressed by the store, the default looks in turn"
    );
    assert_eq!(made.container, work());
}

#[test]
fn add_space_makes_one_no_window_shows() {
    let (mut s, _) = world();
    let before = shown(&s);
    assert_eq!(reduce(&mut s, A::AddSpace), [E::Persist]);
    let made = &s.saved.spaces[3];
    assert_eq!(
        (s.saved.spaces.len(), made.name.as_str()),
        (4, "Space 4"),
        "named by the store, as CreateSpace names it"
    );
    assert_eq!(shown(&s), before, "the window stays where it was");
}

#[test]
fn delete_space_closes_its_tabs_and_forgets_routes_to_it() {
    let (mut s, [a, b, c, d]) = world();
    let f = add_folder(&mut s, Place::Pinned(S1));
    let p = add(&mut s, Place::Folder(f), "https://p.test/", true);
    let route = |space| Route {
        pattern: "x".into(),
        matching: Match::Contains,
        space,
    };
    s.saved.routes = vec![route(S1), route(S2)];
    let fx = reduce(&mut s, A::DeleteSpace { space: S1 });
    let closed = [p, a, b, c].map(|r| E::CloseTab { tab: tab(r) });
    let want = [
        vec![E::ActivateTab { tab: tab(d) }],
        closed.to_vec(),
        vec![order(&[d]), E::Persist],
    ]
    .concat();
    assert_eq!(fx, want, "the next space shows before the tabs go");
    assert_eq!((shown(&s).0, s.saved.last_space), (S2, S2));
    assert_eq!(s.saved.routes, [route(S2)]);
    assert!(s.saved.rows.len() == 1 && s.saved.folders.is_empty());

    let mut one = State::default();
    one.saved.spaces.truncate(1);
    assert_eq!(
        reduce(&mut one, A::DeleteSpace { space: S1 }),
        [],
        "the last space stays"
    );
}

#[test]
fn move_space_ignores_a_bad_position() {
    // Zen reorderWorkspace.
    let ids = |s: &State| s.saved.spaces.iter().map(|s| s.id.0).collect::<Vec<_>>();
    let cases = [
        ("to the end", 1, 2, vec![2, 3, 1]),
        ("to the top", 3, 0, vec![3, 1, 2]),
        ("past the end", 1, 3, vec![1, 2, 3]),
        ("missing", 9, 0, vec![1, 2, 3]),
    ];
    for (name, space, index, want) in cases {
        let mut s = State::default();
        reduce(
            &mut s,
            A::MoveSpace {
                space: SpaceId(space),
                index,
            },
        );
        assert_eq!(ids(&s), want, "{name}");
    }
}

#[test]
fn setters_change_one_field_and_persist() {
    let never = Some(SleepPolicy::NEVER);
    let theme = Theme {
        accent: "#fff".into(),
        ..Theme::default()
    };
    let routes = vec![Route {
        pattern: "a".into(),
        matching: Match::EqualTo,
        space: S2,
    }];
    type Check = fn(&Saved) -> bool;
    let cases: Vec<(&str, A, Check)> = vec![
        (
            "rename",
            A::RenameSpace {
                space: S1,
                name: "N".into(),
            },
            |s| s.spaces[0].name == "N",
        ),
        (
            "icon",
            A::SetSpaceIcon {
                space: S1,
                icon: "x".into(),
            },
            |s| s.spaces[0].icon == "x",
        ),
        ("theme", A::SetSpaceTheme { space: S1, theme }, |s| {
            s.spaces[0].theme.accent == "#fff"
        }),
        (
            "theme dyes",
            A::SetSpaceTheme {
                space: S1,
                theme: Theme {
                    accent: "#B8A6FF".into(),
                    ..Theme::default()
                },
            },
            |s| s.spaces[0].theme.dye[0] == "#6A4FD0",
        ),
        (
            "theme edit",
            A::EditSpaceTheme {
                space: S1,
                edit: crate::theme::Edit::Intensity(0.25),
            },
            |s| s.spaces[0].theme.intensity == 0.25,
        ),
        (
            "space sleep",
            A::SetSpaceSleep {
                space: S1,
                sleep: never,
            },
            |s| s.spaces[0].sleep == Some(SleepPolicy::NEVER),
        ),
        (
            "sleep",
            A::SetSleep {
                sleep: SleepPolicy::NEVER,
            },
            |s| s.sleep == SleepPolicy::NEVER,
        ),
        (
            "sidebar mode",
            A::SetSidebarMode {
                mode: SidebarMode::Rail,
            },
            |s| s.sidebar.mode == SidebarMode::Rail,
        ),
        ("width", A::SetSidebarWidth { width: 250 }, |s| {
            s.sidebar.width == 250
        }),
        ("width below", A::SetSidebarWidth { width: 10 }, |s| {
            s.sidebar.width == SIDEBAR_MIN
        }),
        ("width above", A::SetSidebarWidth { width: 9999 }, |s| {
            s.sidebar.width == SIDEBAR_MAX
        }),
        ("routes", A::SetRoutes { routes }, |s| s.routes.len() == 1),
        (
            "routes that never match stay out",
            A::SetRoutes {
                routes: [(" ", S1), ("a", SpaceId(9)), ("b", S1)]
                    .map(|(pattern, space)| Route {
                        pattern: pattern.into(),
                        matching: Match::Contains,
                        space,
                    })
                    .to_vec(),
            },
            |s| s.routes.len() == 1 && s.routes[0].pattern == "b",
        ),
        (
            "breathe",
            A::SetAppearance {
                appearance: Appearance {
                    breathe: true,
                    ..Appearance::default()
                },
            },
            |s| s.appearance.breathe && !s.appearance.calm,
        ),
        (
            "calm",
            A::SetAppearance {
                appearance: Appearance {
                    calm: true,
                    ..Appearance::default()
                },
            },
            |s| s.appearance.calm && !s.appearance.breathe,
        ),
    ];
    for (name, action, check) in cases {
        let mut s = State::default();
        assert_eq!(reduce(&mut s, action), [E::Persist], "{name}");
        assert!(check(&s.saved), "{name}");
    }
    let mut s = State::default();
    let rename = A::RenameSpace {
        space: SpaceId(9),
        name: "N".into(),
    };
    assert_eq!(reduce(&mut s, rename), [], "a missing space");
    for (space, accent) in [(SpaceId(9), "#7CC8FF"), (S1, "sky")] {
        let edit = A::EditSpaceTheme {
            space,
            edit: crate::theme::Edit::Colour(accent.into()),
        };
        assert_eq!(
            reduce(&mut s, edit),
            [],
            "{accent}: a missing space or no colour"
        );
    }
    for name in ["", "  "] {
        let blank = A::RenameSpace {
            space: S1,
            name: name.into(),
        };
        assert_eq!(reduce(&mut s, blank), [], "a blank name");
    }
    reduce(
        &mut s,
        A::RenameSpace {
            space: S1,
            name: " Home ".into(),
        },
    );
    assert_eq!(s.saved.spaces[0].name, "Home", "trimmed");
    let same = A::SetSidebarMode {
        mode: SidebarMode::Extended,
    };
    assert_eq!(reduce(&mut s, same), [], "the same value: nothing to save");
    let same = A::SetAppearance {
        appearance: Appearance::default(),
    };
    assert_eq!(
        reduce(&mut s, same),
        [],
        "the same appearance: nothing to save"
    );
}

#[test]
fn a_new_scheme_has_every_page_told_again() {
    let (mut s, rows) = world();
    let scheme = |scheme| A::SetAppearance {
        appearance: Appearance {
            scheme,
            ..Appearance::default()
        },
    };
    let mut all: Vec<TabId> = rows
        .iter()
        .filter_map(|r| s.session.tab_of(Holder::Row(*r)))
        .collect();
    all.sort();
    assert_eq!(
        Appearance::default().scheme,
        Scheme::System,
        "pages follow the device at first"
    );
    for (name, to, want) in [
        (
            "dark",
            Scheme::Dark,
            vec![E::PageTheme { tabs: all.clone() }, E::Persist],
        ),
        ("the same", Scheme::Dark, vec![]),
        (
            "the device's",
            Scheme::System,
            vec![E::PageTheme { tabs: all.clone() }, E::Persist],
        ),
    ] {
        assert_eq!(reduce(&mut s, scheme(to)), want, "{name}");
    }
}

#[test]
fn started_pages_take_their_space_s_selection_tint() {
    use crate::theme::{Edit, selection_css};
    let (mut s, [a, b, _, d]) = world();
    type Tints = Vec<(TabId, String)>;
    let tints = |fx: Vec<E>| -> Tints {
        let tints = fx.into_iter().filter_map(|e| match e {
            E::SelectionTint { tab, css } => Some((tab, css)),
            _ => None,
        });
        tints.collect()
    };
    let accent = |s: &State, space| s.saved.space(space).unwrap().theme.accent.clone();
    let (sky, mine) = (selection_css(&accent(&s, S1)), selection_css("#123456"));
    let lilac = selection_css(&accent(&s, S2));
    let appearance = |on| A::SetAppearance {
        appearance: Appearance {
            selection_tint: on,
            ..Appearance::default()
        },
    };
    let recolour = A::EditSpaceTheme {
        space: S1,
        edit: Edit::Colour("#123456".into()),
    };
    let started = |row| A::PageStarted { tab: tab(row) };
    let cases: Vec<(&str, A, Tints)> = vec![
        (
            "a started page: its Space's",
            started(a),
            vec![(tab(a), sky.clone())],
        ),
        ("another Space's", started(d), vec![(tab(d), lilac.clone())]),
        (
            "a new document of the same tab",
            started(a),
            vec![(tab(a), sky.clone())],
        ),
        (
            "the accent changes: started pages only",
            recolour,
            vec![(tab(a), mine.clone())],
        ),
        (
            "off: taken away",
            appearance(false),
            vec![(tab(a), String::new()), (tab(d), String::new())],
        ),
        ("a page started while off: nothing", started(b), vec![]),
        (
            "on again",
            appearance(true),
            vec![
                (tab(a), mine.clone()),
                (tab(b), mine.clone()),
                (tab(d), lilac),
            ],
        ),
        ("the same again: nothing", appearance(true), vec![]),
        (
            "a tab gone: forgotten",
            A::TabClosed { tab: tab(b) },
            vec![],
        ),
    ];
    for (name, action, want) in cases {
        assert_eq!(tints(reduce(&mut s, action)), want, "{name}");
    }
    assert!(!s.session.tints.contains_key(&tab(b)));
    // a page that is not on the web gets none
    let c = add(&mut s, Place::Tabs(S1), "chrome://settings/", true);
    assert_eq!(tints(reduce(&mut s, started(c))), vec![]);
}

#[test]
fn the_page_colour_is_read_only_while_settings_shows_it() {
    let (mut s, [a, b, c, d]) = world();
    let colour = |on| A::SetAppearance {
        appearance: Appearance {
            page_colour: on,
            ..Appearance::default()
        },
    };
    let found = |row, colour: Option<&str>| A::PageColour {
        tab: tab(row),
        colour: colour.map(String::from),
    };
    let sample = |rows: &[ItemId]| -> Vec<E> {
        let tabs = rows.iter().map(|r| E::SamplePageColour { tab: tab(*r) });
        tabs.collect()
    };
    let kept = |s: &State| -> Vec<(TabId, String)> {
        s.session.page_colours.clone().into_iter().collect()
    };
    type Kept<'a> = Vec<(TabId, &'a str)>;
    let cases: Vec<(&str, A, Vec<E>, Kept)> = vec![
        (
            "off: a load reads nothing",
            A::PageLoaded { tab: tab(a) },
            vec![],
            vec![],
        ),
        (
            "off: an answer is refused",
            found(a, Some("#abcdef")),
            vec![],
            vec![],
        ),
        (
            "on: every web page is read",
            colour(true),
            [sample(&[a, b, c, d]), vec![E::Persist]].concat(),
            vec![],
        ),
        (
            "an answer is kept",
            found(a, Some("#abcdef")),
            vec![],
            vec![(tab(a), "#ABCDEF")],
        ),
        (
            "another",
            found(b, Some("#000000")),
            vec![],
            vec![(tab(a), "#ABCDEF"), (tab(b), "#000000")],
        ),
        (
            "none: an error page",
            found(b, None),
            vec![],
            vec![(tab(a), "#ABCDEF")],
        ),
        (
            "no colour: none",
            found(b, Some("red")),
            vec![],
            vec![(tab(a), "#ABCDEF")],
        ),
        (
            "a load reads it again",
            A::PageLoaded { tab: tab(a) },
            sample(&[a]),
            vec![(tab(a), "#ABCDEF")],
        ),
        (
            "a tab gone",
            A::TabClosed { tab: tab(c) },
            vec![E::Persist],
            vec![(tab(a), "#ABCDEF")],
        ),
        (
            "an answer for a tab gone",
            found(c, Some("#111111")),
            vec![],
            vec![(tab(a), "#ABCDEF")],
        ),
        ("off: forgotten", colour(false), vec![E::Persist], vec![]),
    ];
    for (name, action, fx, want) in cases {
        let got: Vec<E> = reduce(&mut s, action)
            .into_iter()
            .filter(|e| matches!(e, E::SamplePageColour { .. } | E::Persist))
            .collect();
        assert_eq!(got, fx, "{name}");
        let want: Vec<(TabId, String)> = want.into_iter().map(|(t, c)| (t, c.into())).collect();
        assert_eq!(kept(&s), want, "{name}");
    }
    // a page off the web has none
    reduce(&mut s, colour(true));
    reduce(&mut s, found(a, Some("#abcdef")));
    s.session.tabs.get_mut(&tab(a)).unwrap().page.url = "chrome://settings/".into();
    let fx = reduce(&mut s, A::PageLoaded { tab: tab(a) });
    assert!(!fx.iter().any(|e| matches!(e, E::SamplePageColour { .. })));
    assert!(s.session.page_colours.is_empty());
}

#[test]
fn a_space_container_moves_its_live_tabs() {
    let (mut s, [a, b, c, _]) = world();
    let unloaded = add(&mut s, Place::Pinned(S1), "https://p.test/", false);
    let fx = reduce(
        &mut s,
        A::SetSpaceContainer {
            space: S1,
            container: work(),
        },
    );
    let moved: Vec<E> = [a, b, c]
        .iter()
        .map(|r| E::SetPartition {
            tab: tab(*r),
            container: work(),
        })
        .collect();
    assert_eq!(
        fx,
        [moved, vec![E::Persist]].concat(),
        "{unloaded:?} has no tab to move"
    );
    assert_eq!(s.session.tabs[&tab(a)].container, work());
}

// ----- rows

#[test]
fn close_passes_the_selection_on() {
    // The design's closeTab: the row below takes the selection, else the one above, else a start
    // page; the heir shows before the tab goes.
    let (mut s, [a, b, c, _]) = world();
    let fx = reduce(&mut s, A::Close { row: a });
    assert_eq!(
        fx,
        [
            E::ActivateTab { tab: tab(b) },
            E::CloseTab { tab: tab(a) },
            order(&[b, c]),
            E::Persist
        ]
    );
    assert_eq!(
        s.saved.closed,
        [Closed {
            row: Some(a),
            page: page("https://a.test/"),
            space: S1,
            index: 0,
            group: None
        }]
    );
    reduce(&mut s, A::Activate { window: W, row: c });
    let fx = reduce(&mut s, A::Close { row: c });
    assert_eq!(
        fx,
        [
            E::ActivateTab { tab: tab(b) },
            E::CloseTab { tab: tab(c) },
            order(&[b]),
            E::Persist
        ]
    );
    let fx = reduce(&mut s, A::Close { row: b });
    let open = open_tab(0, NEW_TAB, ContainerId::default(), Host::Window, true);
    assert_eq!(
        fx,
        [open, E::CloseTab { tab: tab(b) }, order(&[]), E::Persist]
    );
    assert_eq!(s.saved.closed.len(), 3);

    let (mut s, [a, b, c, _]) = world();
    let fx = reduce(&mut s, A::Close { row: b });
    assert_eq!(
        fx,
        [E::CloseTab { tab: tab(b) }, order(&[a, c]), E::Persist],
        "not selected: no reselect"
    );
    assert_eq!(shown(&s), (S1, Some(a)));
    assert_eq!(
        reduce(&mut s, A::Close { row: ItemId(999) }),
        [],
        "a missing row"
    );

    let (mut s, [_, _, _, d]) = world();
    let fx = reduce(&mut s, A::Close { row: d });
    assert_eq!(
        fx,
        [E::CloseTab { tab: tab(d) }, E::Persist],
        "a hidden space opens nothing"
    );
    assert_eq!(s.saved.space(S2).unwrap().active, None);
}

#[test]
fn closing_a_pinned_row_unloads_it() {
    // Arc and Zen (browser_pinned_close): the pin stays, its tab goes; essentials too.
    let (mut s, [a, ..]) = world();
    let pin = add(&mut s, Place::Pinned(S1), "https://pin.test/", true);
    let essential = add(
        &mut s,
        Place::Essentials(ContainerId::default()),
        "https://e.test/",
        true,
    );
    for row in [pin, essential] {
        reduce(&mut s, A::Activate { window: W, row });
        let fx = reduce(&mut s, A::Close { row });
        assert_eq!(
            fx[..2],
            [
                E::ActivateTab { tab: tab(a) },
                E::CloseTab { tab: tab(row) }
            ],
            "{row:?}"
        );
        assert!(s.saved.rows.contains_key(&row) && s.session.tab_of(Holder::Row(row)).is_none());
    }
    assert!(s.saved.closed.is_empty(), "pins are no undo");
    // Activating it again opens its home page.
    let fx = reduce(
        &mut s,
        A::Activate {
            window: W,
            row: pin,
        },
    );
    let open = open_tab(
        0,
        "https://pin.test/",
        ContainerId::default(),
        Host::Window,
        true,
    );
    assert_eq!(fx, [open, E::Persist]);
    // Closed while its tab was opening: the late tab is closed, not attached.
    reduce(&mut s, A::Close { row: pin });
    assert_eq!(
        opened(&mut s, Some(0), 9, "https://pin.test/", None),
        [E::CloseTab { tab: TabId(9) }]
    );
    assert_eq!(s.session.tab_of(Holder::Row(pin)), None);
}

#[test]
fn chrome_closing_the_selected_tab_names_the_heir() {
    // The host re-activates the store's heir over Chrome's own pick.
    let (mut s, [a, b, c, d]) = world();
    let fx = reduce(&mut s, A::TabClosed { tab: tab(a) });
    assert_eq!(
        fx,
        [E::ActivateTab { tab: tab(b) }, order(&[b, c]), E::Persist],
        "no CloseTab back"
    );
    assert!(!s.saved.rows.contains_key(&a));
    assert_eq!(reduce(&mut s, A::TabClosed { tab: tab(a) }), [], "twice");
    // The host reports Chrome's own pick (another space's tab), then the heir's activation the
    // store asked for: the window ends on the heir, in its space.
    reduce(&mut s, A::TabActivated { tab: tab(d) });
    reduce(&mut s, A::TabActivated { tab: tab(b) });
    assert_eq!(shown(&s), (S1, Some(b)));
}

#[test]
fn the_undo_list_is_capped() {
    let mut s = State::default();
    let rows: Vec<ItemId> = (0..MAX_CLOSED + 2)
        .map(|i| {
            add(
                &mut s,
                Place::Tabs(S1),
                &format!("https://{i}.test/"),
                false,
            )
        })
        .collect();
    for row in rows {
        reduce(&mut s, A::Close { row });
    }
    assert_eq!(s.saved.closed.len(), MAX_CLOSED);
    assert_eq!(
        s.saved.closed[0].page.url, "https://2.test/",
        "the oldest go first"
    );
}

#[test]
fn reopen_brings_the_last_closed_tab_back_where_it_was() {
    let (mut s, [a, b, ..]) = world();
    reduce(&mut s, A::Close { row: b });
    let fx = reduce(&mut s, A::Reopen { window: W });
    let open = open_tab(
        0,
        "https://b.test/",
        ContainerId::default(),
        Host::Window,
        true,
    );
    assert_eq!(fx, [open, E::Persist]);
    let back = selected(&s);
    assert_eq!(tabs_of(&s, S1)[1], Node::Row(back), "its old slot");
    assert_eq!(back, b, "the row it was, so its stamp still finds it");
    assert_ne!(back, a);
    assert_eq!(reduce(&mut s, A::Reopen { window: W }), [], "nothing left");

    let (mut s, [.., d]) = world();
    reduce(&mut s, A::Close { row: d });
    reduce(&mut s, A::DeleteSpace { space: S2 });
    s.saved.closed.push(Closed {
        row: None,
        page: page("https://gone.test/"),
        space: S2,
        index: 7,
        group: None,
    });
    reduce(&mut s, A::Reopen { window: W });
    assert_eq!(
        shown(&s).0,
        S1,
        "a deleted space's tab comes back in the window's"
    );
    assert_eq!(*tabs_of(&s, S1).last().unwrap(), Node::Row(selected(&s)));
}

#[test]
fn deleting_a_space_rehomes_every_window_showing_it() {
    // more windows than spaces is legal; two windows can show the one space being deleted
    let (mut s, _) = world();
    s.session.windows.insert(W, S2);
    s.session.windows.insert(W2, S2);
    reduce(&mut s, A::DeleteSpace { space: S2 });
    let live: Vec<SpaceId> = s.saved.spaces.iter().map(|sp| sp.id).collect();
    assert!(
        s.session.windows.values().all(|sp| live.contains(sp)),
        "no window keeps pointing at the deleted space: {:?}",
        s.session.windows
    );
    assert_eq!(s.session.windows.len(), 2, "both windows survive");
}

#[test]
fn history_reopens_or_forgets_any_closed_tab() {
    let (mut s, [a, b, c, _]) = world();
    for row in [a, b, c] {
        reduce(&mut s, A::Close { row });
    }
    let urls =
        |s: &State| -> Vec<String> { s.saved.closed.iter().map(|c| c.page.url.clone()).collect() };
    let before = urls(&s);

    // Not on the list, or no such window: nothing happens, nothing is lost.
    let unknown = ItemId(999);
    assert_eq!(
        reduce(
            &mut s,
            A::ReopenClosed {
                window: W,
                row: unknown
            }
        ),
        []
    );
    assert_eq!(
        reduce(&mut s, A::ReopenClosed { window: W2, row: a }),
        [],
        "no window"
    );
    assert_eq!(reduce(&mut s, A::ForgetClosed { row: Some(unknown) }), []);
    assert_eq!(urls(&s), before);

    // The oldest comes back as itself, where it was; the others stay in order.
    let fx = reduce(&mut s, A::ReopenClosed { window: W, row: a });
    assert_eq!(selected(&s), a, "the row it was");
    assert!(fx.contains(&E::Persist));
    assert_eq!(urls(&s), before[1..], "only that one leaves the list");
    assert_eq!(
        reduce(&mut s, A::ReopenClosed { window: W, row: a }),
        [],
        "twice"
    );

    // Forget one, then all.
    assert_eq!(
        reduce(&mut s, A::ForgetClosed { row: Some(c) }),
        [E::Persist]
    );
    assert_eq!(urls(&s), before[1..2]);
    assert_eq!(reduce(&mut s, A::ForgetClosed { row: None }), [E::Persist]);
    assert!(s.saved.closed.is_empty());
    assert_eq!(
        reduce(&mut s, A::ForgetClosed { row: None }),
        [],
        "already empty"
    );
    assert_eq!(
        reduce(&mut s, A::Reopen { window: W }),
        [],
        "nothing left to reopen"
    );
}

#[test]
fn open_modes() {
    let url = "https://n.test/".to_owned();
    let (mut s, [a, ..]) = world();
    let fx = reduce(
        &mut s,
        A::Open {
            window: W,
            url: url.clone(),
            mode: OpenMode::Here,
            transition: Transition::Generated,
        },
    );
    assert_eq!(
        fx,
        [E::Navigate {
            tab: tab(a),
            url: url.clone(),
            transition: Transition::Generated,
        }]
    );

    let (mut s, [a, ..]) = world();
    let fx = reduce(
        &mut s,
        A::Open {
            window: W,
            url: url.clone(),
            mode: OpenMode::NewTab,
            transition: Transition::Typed,
        },
    );
    let typed = E::OpenTab {
        request: RequestId(0),
        window: W,
        url: url.clone(),
        container: ContainerId::default(),
        host: Host::Window,
        active: true,
        transition: Transition::Typed,
    };
    assert_eq!(
        fx,
        [typed.clone(), E::Persist],
        "as typed, not as a lazy row"
    );
    assert_eq!(
        tabs_of(&s, S1)[..2],
        [Node::Row(a), Node::Row(selected(&s))],
        "after the selected row"
    );

    let mut s = State::default();
    s.session.windows.insert(W, S1);
    let fx = reduce(
        &mut s,
        A::Open {
            window: W,
            url: url.clone(),
            mode: OpenMode::Here,
            transition: Transition::Typed,
        },
    );
    assert_eq!(fx, [typed, E::Persist], "here with no tab: a new one");

    let (mut s, [a, ..]) = world();
    reduce(
        &mut s,
        A::Open {
            window: W,
            url,
            mode: OpenMode::Beside,
            transition: Transition::Typed,
        },
    );
    let split = Split {
        rows: vec![a, selected(&s)],
        stops: even(2),
    };
    assert_eq!(s.saved.space(S1).unwrap().split, Some(split));
}

#[test]
fn tabs_chrome_opens() {
    let (mut s, [a, b, c, d]) = world();
    s.saved.routes = vec![
        Route {
            pattern: "gone.test".into(),
            matching: Match::Contains,
            space: SpaceId(9),
        },
        Route {
            pattern: "mail.test".into(),
            matching: Match::Contains,
            space: S2,
        },
    ];
    // A link from b opens after b, and joins the strip there.
    let fx = opened(&mut s, None, 1, "https://x.test/", Some(tab(b)));
    let x = newest_row(&s);
    let strip = E::OrderTabs {
        window: W,
        tabs: vec![tab(a), tab(b), TabId(1), tab(c)],
    };
    let stamp = E::StampRow {
        tab: TabId(1),
        row: x,
    };
    assert_eq!(fx, [stamp, strip, E::Persist]);
    assert_eq!(tabs_of(&s, S1)[2], Node::Row(x));
    // Without an opener, a routed URL goes to the top of its space (Zen onBeforeAddTab).
    opened(&mut s, None, 2, "https://mail.test/inbox", None);
    assert_eq!(tabs_of(&s, S2), [Node::Row(newest_row(&s)), Node::Row(d)]);
    // A route to a missing space does nothing: after the selection.
    opened(&mut s, None, 3, "https://gone.test/", None);
    assert_eq!(
        tabs_of(&s, S1)[..2],
        [Node::Row(a), Node::Row(newest_row(&s))]
    );
    // A routed URL with an opener stays with its opener.
    opened(&mut s, None, 4, "https://mail.test/", Some(tab(a)));
    assert_eq!(tabs_of(&s, S1).len(), 6);
    assert_eq!(
        opened(&mut s, None, 4, "https://mail.test/", None),
        [],
        "reported twice"
    );
    // Without an opener or a route: the space its window shows.
    s.session.windows.insert(W2, S3);
    let action = A::TabOpened {
        request: None,
        tab: TabId(5),
        window: W2,
        page: page("https://y.test/"),
        container: ContainerId::default(),
        opener: None,
        active: true,
        now: 0,
        agent: false,
        little: false,
    };
    reduce(&mut s, action);
    assert_eq!(tabs_of(&s, S3), [Node::Row(newest_row(&s))]);

    // A tab in another partition than its space's moves.
    let (mut s, [a, b, c, _]) = world();
    s.saved.space_mut(S1).unwrap().container = work();
    let fx = opened(&mut s, None, 1, "https://x.test/", None);
    let strip = E::OrderTabs {
        window: W,
        tabs: vec![tab(a), TabId(1), tab(b), tab(c)],
    };
    assert_eq!(
        fx,
        [
            E::SetPartition {
                tab: TabId(1),
                container: work()
            },
            E::StampRow {
                tab: TabId(1),
                row: newest_row(&s)
            },
            strip,
            E::Persist
        ]
    );
}

#[test]
fn agent_tabs_open_in_the_agent_space() {
    let (mut s, [a, ..]) = world();
    s.saved.routes = vec![Route {
        pattern: "mail.test".into(),
        matching: Match::Contains,
        space: S2,
    }];
    let agent = |tab: u64, url: &str, opener: Option<TabId>| A::TabOpened {
        request: None,
        tab: TabId(tab),
        window: W,
        page: page(url),
        container: ContainerId::default(),
        opener,
        active: false,
        now: 0,
        agent: true,
        little: false,
    };
    // The first makes the Agent space, after the others; the window still shows its own.
    let fx = reduce(&mut s, agent(1, "https://mail.test/", None));
    let space = s.saved.spaces.last().unwrap().clone();
    let (name, icon, _) = AGENT_SPACE;
    assert_eq!(
        (space.name.as_str(), space.icon.as_str(), space.agent),
        (name, icon, true)
    );
    let x = newest_row(&s);
    assert_eq!(space.tabs, [Node::Row(x)], "an agent's tab is not routed");
    assert_eq!(shown(&s), (S1, Some(a)));
    assert_eq!(
        fx,
        [
            E::StampRow {
                tab: TabId(1),
                row: x
            },
            E::Persist
        ],
        "not in the shown space's strip"
    );
    // The next joins it, and so does a tab its page opens.
    reduce(&mut s, agent(2, "https://y.test/", None));
    opened(&mut s, None, 3, "https://z.test/", Some(TabId(1)));
    assert_eq!(s.saved.spaces.iter().filter(|s| s.agent).count(), 1);
    assert_eq!(tabs_of(&s, space.id).len(), 3);
    // Deleted by the user: the next agent tab makes it again.
    reduce(&mut s, A::DeleteSpace { space: space.id });
    reduce(&mut s, agent(4, "https://y.test/", None));
    let again = s.saved.spaces.last().unwrap();
    assert!(again.agent && again.id != space.id);
    assert_eq!(again.tabs.len(), 1);
}

#[test]
fn hosting_follows_the_setting() {
    let host = |on| A::SetAgents {
        agents: Agents { host: on },
    };
    let apps = |moment| E::McpApps {
        moment,
        only: None,
        added: BTreeMap::new(),
        left_out: Default::default(),
    };
    let mut s = State::default();
    assert_eq!(
        reduce(&mut s, host(true)),
        [apps(Moment::TurnOn), E::Hosting { on: true }, E::Persist]
    );
    assert_eq!(reduce(&mut s, host(true)), [], "already hosting");
    assert_eq!(reduce(&mut s, A::WindowOpened { window: W }), []);
    // A store that loads with hosting on tells the host with its first action: its entries are
    // kept current, none added.
    let mut loaded = State::load(s.save().as_bytes()).unwrap();
    assert_eq!(
        reduce(&mut loaded, A::WindowOpened { window: W }),
        [E::Hosting { on: true }, apps(Moment::Resume)]
    );
    assert_eq!(
        reduce(&mut s, host(false)),
        [apps(Moment::TurnOff), E::Hosting { on: false }, E::Persist]
    );
    // Off by default: a new store tells the host nothing.
    assert_eq!(
        reduce(&mut State::default(), A::WindowOpened { window: W }),
        []
    );
}

#[test]
fn an_agent_app_is_added_and_removed_from_settings() {
    let only = |moment, id: &str, added: &[(&str, i32)], left_out: &[&str]| E::McpApps {
        moment,
        only: Some(id.into()),
        added: added.iter().map(|(k, v)| ((*k).into(), json!(v))).collect(),
        left_out: left_out.iter().map(|k| (*k).into()).collect(),
    };
    let mut s = State::default();
    // not hosting: Add only lifts the opt-out, nothing is written
    reduce(&mut s, A::AgentAppRemove { id: "zed".into() });
    assert!(s.saved.mcp_apps.left_out.contains("zed"));
    assert_eq!(
        reduce(&mut s, A::AgentAppAdd { id: "zed".into() }),
        [E::Persist]
    );
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    // the host answers with what wubble owns
    assert_eq!(
        reduce(
            &mut s,
            A::AgentAppRecorded {
                id: "zed".into(),
                entry: Some(json!(1))
            }
        ),
        [E::Persist]
    );
    assert_eq!(
        reduce(&mut s, A::AgentAppRemove { id: "zed".into() }),
        [
            only(Moment::TurnOff, "zed", &[("zed", 1)], &["zed"]),
            E::Persist
        ]
    );
    reduce(
        &mut s,
        A::AgentAppRecorded {
            id: "zed".into(),
            entry: None,
        },
    );
    assert!(s.saved.mcp_apps.added.is_empty());
    // hosting: Add writes it again
    assert_eq!(
        reduce(&mut s, A::AgentAppAdd { id: "zed".into() }),
        [only(Moment::TurnOn, "zed", &[], &[]), E::Persist]
    );
}

#[test]
fn agent_apps_wait_for_the_user() {
    let ask = |ask, window| A::AgentAsked {
        ask,
        client: "Claude Code".into(),
        window,
        asking: Asking::Connect,
    };
    let answer = |ask, allow| A::SheetAnswered {
        ask,
        window: W,
        allow,
        login: 0,
    };
    let answered = |ask, allow| E::AnswerAgent {
        ask,
        allow,
        login: None,
    };
    let mut s = State::default();
    reduce(&mut s, A::WindowOpened { window: W });
    reduce(&mut s, A::WindowOpened { window: W2 });
    let refused = |ask| [answered(ask, false)];
    assert_eq!(reduce(&mut s, ask(1, W)), refused(1), "not hosting");
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    assert_eq!(
        reduce(&mut s, ask(2, W)),
        [overlay(Surface::Sheet, Step::Show)]
    );
    assert_eq!(reduce(&mut s, ask(3, W)), [], "waits behind the shown one");
    assert_eq!(reduce(&mut s, ask(3, W)), [], "asked once");
    assert_eq!(
        reduce(&mut s, ask(4, WindowId(9))),
        refused(4),
        "no such window"
    );
    assert_eq!(
        reduce(&mut s, answer(3, true)),
        [],
        "only the shown one is answered"
    );
    assert_eq!(
        reduce(&mut s, answer(2, true)),
        [answered(2, true)],
        "the next one shows"
    );
    let open = |s: &State| {
        s.session
            .surfaces
            .get(&W)
            .and_then(|w| w.get(&Surface::Sheet))
            .copied()
    };
    assert_eq!(open(&s), Some(Phase::Opening));
    assert_eq!(
        reduce(&mut s, answer(3, false)),
        [answered(3, false), overlay(Surface::Sheet, Step::Hide)]
    );
    // Turning hosting off, or closing the window, refuses what still waits.
    reduce(&mut s, ask(5, W2));
    reduce(&mut s, ask(6, W));
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W2 }), refused(5));
    let fx = reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: false },
        },
    );
    assert_eq!(
        fx[1..3],
        [answered(6, false), overlay(Surface::Sheet, Step::Hide)]
    );
    assert!(s.session.asks.is_empty());
}

#[test]
fn agent_fills_name_a_login() {
    let fill = |ask, logins: &[&str]| A::AgentAsked {
        ask,
        client: "Claude Code".into(),
        window: W,
        asking: Asking::Fill {
            site: "https://a.test/".into(),
            logins: logins.iter().map(|l| (*l).into()).collect(),
        },
    };
    let answer = |ask, allow, login| A::SheetAnswered {
        ask,
        window: W,
        allow,
        login,
    };
    let answered = |ask, allow, login| E::AnswerAgent { ask, allow, login };
    let shown = [overlay(Surface::Sheet, Step::Show)];
    let closes = |e| vec![e, overlay(Surface::Sheet, Step::Hide)];
    let two = &["ann", "bo"][..];
    // (name, the ask's logins, the answer: allow, login; the effects)
    type Case<'a> = (&'a str, &'a [&'a str], bool, usize, Vec<E>);
    let cases: [Case; 7] = [
        (
            "first login",
            two,
            true,
            0,
            closes(answered(1, true, Some(0))),
        ),
        (
            "second login",
            two,
            true,
            1,
            closes(answered(1, true, Some(1))),
        ),
        ("no such login: the sheet stays", two, true, 2, vec![]),
        (
            "deny names no login",
            two,
            false,
            1,
            closes(answered(1, false, None)),
        ),
        (
            "deny past the list too",
            two,
            false,
            9,
            closes(answered(1, false, None)),
        ),
        (
            "one login without a name",
            &[""],
            true,
            0,
            closes(answered(1, true, Some(0))),
        ),
        ("no saved login: refused at once", &[], true, 0, vec![]),
    ];
    for (name, logins, allow, login, want) in cases {
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        reduce(
            &mut s,
            A::SetAgents {
                agents: Agents { host: true },
            },
        );
        if logins.is_empty() {
            // a fill with nothing to pick is refused at once, nothing shows
            assert_eq!(
                reduce(&mut s, fill(1, logins)),
                [answered(1, false, None)],
                "{name}"
            );
            assert!(s.session.asks.is_empty(), "{name}");
            continue;
        }
        assert_eq!(reduce(&mut s, fill(1, logins)), shown, "{name}: shown");
        assert_eq!(reduce(&mut s, answer(1, allow, login)), want, "{name}");
    }
    // A connection's Allow carries no login, whatever the shell sends.
    let mut s = State::default();
    reduce(&mut s, A::WindowOpened { window: W });
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    reduce(
        &mut s,
        A::AgentAsked {
            ask: 2,
            client: "c".into(),
            window: W,
            asking: Asking::Connect,
        },
    );
    assert_eq!(
        reduce(&mut s, answer(2, true, 4)),
        closes(answered(2, true, None))
    );
}

#[test]
fn agent_asks_end_with_what_they_wait_for() {
    let ask = |ask, asking| A::AgentAsked {
        ask,
        client: "c".into(),
        window: W,
        asking,
    };
    let more = |sites: &[&str]| Asking::MoreSites {
        sites: sites.iter().map(|s| (*s).into()).collect(),
    };
    let refused = |ask| E::AnswerAgent {
        ask,
        allow: false,
        login: None,
    };
    let show = overlay(Surface::Sheet, Step::Show);
    let hide = overlay(Surface::Sheet, Step::Hide);
    let mut s = State::default();
    reduce(&mut s, A::WindowOpened { window: W });
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    // (what happens, the action, the effects, the asks left)
    let cases = [
        (
            "no site to add",
            ask(1, more(&[])),
            vec![refused(1)],
            vec![],
        ),
        (
            "a page's question is never an agent's",
            ask(10, Asking::Page(Question::default())),
            vec![refused(10)],
            vec![],
        ),
        (
            "sites to add",
            ask(2, more(&["b.test"])),
            vec![show],
            vec![2],
        ),
        ("one behind it", ask(3, Asking::Connect), vec![], vec![2, 3]),
        (
            "an unknown one goes",
            A::AgentAskGone { ask: 9 },
            vec![],
            vec![2, 3],
        ),
        (
            "the shown one goes",
            A::AgentAskGone { ask: 2 },
            vec![],
            vec![3],
        ),
        (
            "the last goes",
            A::AgentAskGone { ask: 3 },
            vec![hide.clone()],
            vec![],
        ),
    ];
    for (name, action, want, left) in cases {
        assert_eq!(reduce(&mut s, action), want, "{name}");
        let asks: Vec<u64> = s.session.asks.iter().map(|a| a.ask).collect();
        assert_eq!(asks, left, "{name}");
    }
    // Allowing sites names no login.
    reduce(&mut s, ask(4, more(&["b.test"])));
    let allowed = reduce(
        &mut s,
        A::SheetAnswered {
            ask: 4,
            window: W,
            allow: true,
            login: 3,
        },
    );
    assert_eq!(
        allowed,
        [
            E::AnswerAgent {
                ask: 4,
                allow: true,
                login: None,
            },
            hide,
        ]
    );
}

#[test]
fn pages_ask_in_the_sheet() {
    let question = Question {
        title: "a.test says".into(),
        accept: "OK".into(),
        ..Question::default()
    };
    let ask = |ask, window| A::SheetAsked {
        ask,
        window,
        question: question.clone(),
    };
    let agent = |ask| A::AgentAsked {
        ask,
        client: "c".into(),
        window: W,
        asking: Asking::Connect,
    };
    let answer = |ask, allow| A::SheetAnswered {
        ask,
        window: W,
        allow,
        login: 3,
    };
    let answered = |ask, allow| E::AnswerSheet { ask, allow };
    let show = overlay(Surface::Sheet, Step::Show);
    let hide = overlay(Surface::Sheet, Step::Hide);
    let mut s = State::default();
    reduce(&mut s, A::WindowOpened { window: W });
    reduce(&mut s, A::WindowOpened { window: W2 });
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    // (what happens, the action, the effects, the asks left: id and whether an agent's)
    let cases = [
        (
            "a page asks",
            ask(1, W),
            vec![show.clone()],
            vec![(1, false)],
        ),
        ("asked once", ask(1, W), vec![], vec![(1, false)]),
        (
            "no such window: refused",
            ask(2, WindowId(9)),
            vec![answered(2, false)],
            vec![(1, false)],
        ),
        (
            "an agent's of the same id waits behind it",
            agent(1),
            vec![],
            vec![(1, false), (1, true)],
        ),
        (
            "only the shown one is answered",
            answer(2, true),
            vec![],
            vec![(1, false), (1, true)],
        ),
        (
            "the agent's going leaves the page's",
            A::AgentAskGone { ask: 1 },
            vec![],
            vec![(1, false)],
        ),
        (
            "another id going changes nothing",
            A::SheetGone { ask: 7 },
            vec![],
            vec![(1, false)],
        ),
        (
            "accepted: the host hears it, with no login",
            answer(1, true),
            vec![answered(1, true), hide.clone()],
            vec![],
        ),
        (
            "another asks",
            ask(3, W),
            vec![show.clone()],
            vec![(3, false)],
        ),
        (
            "an agent's id going leaves a page's",
            A::AgentAskGone { ask: 3 },
            vec![],
            vec![(3, false)],
        ),
        (
            "it goes unanswered",
            A::SheetGone { ask: 3 },
            vec![hide.clone()],
            vec![],
        ),
        ("one more", ask(4, W), vec![show], vec![(4, false)]),
        (
            "cancelled (Escape too)",
            answer(4, false),
            vec![answered(4, false), hide],
            vec![],
        ),
        ("in the other window", ask(5, W2), vec![], vec![(5, false)]),
        (
            "its window closes: cancelled",
            A::WindowClosed { window: W2 },
            vec![answered(5, false)],
            vec![],
        ),
    ];
    let asks = |s: &State| -> Vec<(u64, bool)> {
        let asks = s.session.asks.iter();
        asks.map(|a| (a.ask, a.asking.agent())).collect()
    };
    for (name, action, want, left) in cases {
        let fx = reduce(&mut s, action);
        // (the other window's sheet runs its own steps)
        let fx: Vec<E> = fx
            .into_iter()
            .filter(|e| !matches!(e, E::Overlay { window, .. } if *window == W2))
            .collect();
        assert_eq!(fx, want, "{name}");
        assert_eq!(asks(&s), left, "{name}");
    }
    // A page's question outlives an agent's hosting; an agent's does not.
    reduce(&mut s, ask(6, W));
    reduce(&mut s, agent(7));
    let fx = reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: false },
        },
    );
    assert!(fx.contains(&E::AnswerAgent {
        ask: 7,
        allow: false,
        login: None,
    }));
    assert!(!fx.iter().any(|e| matches!(e, E::AnswerSheet { .. })));
    assert_eq!(asks(&s), [(6, false)]);
}

#[test]
fn questions_read_as_the_host_writes_them() {
    let asked = |question: &str| {
        let json = format!(r#"{{"type":"SheetAsked","ask":2,"window":1,"question":{question}}}"#);
        match serde_json::from_str::<A>(&json) {
            Ok(A::SheetAsked { question, .. }) => Some(question),
            _ => None,
        }
    };
    let q = |field, remember: &str, enter| Question {
        title: "t".into(),
        accept: "OK".into(),
        field,
        remember: remember.into(),
        enter,
        ..Question::default()
    };
    let text = |t: &str| Field::Text { text: t.into() };
    // (the host's JSON, the question it reads as)
    let cases = [
        (
            r#"{"title":"t","accept":"OK"}"#,
            Some(q(Field::None, "", false)),
        ),
        (
            r#"{"title":"t","accept":"OK","field":{"Text":{"text":"hi"}},"enter":true}"#,
            Some(q(text("hi"), "", true)),
        ),
        (
            r#"{"title":"t","accept":"OK","field":"SignIn","enter":true}"#,
            Some(q(Field::SignIn, "", true)),
        ),
        (
            r#"{"title":"t","accept":"OK","remember":"Always","lines":[]}"#,
            Some(q(Field::None, "Always", false)),
        ),
        (
            r#"{"title":"t","accept":"OK","field":{"Bookmark":{"name":"n","folder":2,"folders":[{"id":2,"label":"Other","depth":1}],"can_remove":true}}}"#,
            Some(q(
                Field::Bookmark {
                    name: "n".into(),
                    folder: 2,
                    folders: vec![FolderChoice {
                        id: 2,
                        label: "Other".into(),
                        depth: 1,
                    }],
                    can_remove: true,
                },
                "",
                false,
            )),
        ),
        (r#"{"title":"t","field":"Password"}"#, None),
    ];
    for (json, want) in cases {
        assert_eq!(asked(json), want, "{json}");
    }
}

#[test]
fn background_tabs_start_hidden() {
    let (mut s, [_, b, ..]) = world();
    let action = |id, active| A::TabOpened {
        request: None,
        tab: TabId(id),
        window: W,
        page: page("https://x.test/"),
        container: ContainerId::default(),
        opener: Some(tab(b)),
        active,
        now: 1_000,
        agent: false,
        little: false,
    };
    reduce(&mut s, action(1, false));
    reduce(&mut s, action(2, true));
    assert_eq!(s.session.tabs[&TabId(1)].hidden_since, Some(1_000));
    assert_eq!(s.session.tabs[&TabId(2)].hidden_since, None);
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 61_000,
                wall: 0
            }
        ),
        [E::Freeze { tab: TabId(1) }],
        "asleep a minute after it opened"
    );
}

#[test]
fn background_tabs_without_an_opener_keep_their_order() {
    let (mut s, _) = world();
    let before = tabs_of(&s, S1);
    for id in [1, 2, 3] {
        reduce(
            &mut s,
            A::TabOpened {
                request: None,
                tab: TabId(id),
                window: W,
                page: page(&format!("https://u{id}.test/")),
                container: ContainerId::default(),
                opener: None,
                active: false,
                now: 0,
                agent: false,
                little: false,
            },
        );
    }
    let after = tabs_of(&s, S1);
    let urls: Vec<_> = after[before.len()..]
        .iter()
        .map(|n| match n {
            Node::Row(r) => s.saved.rows[r].url.clone(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(
        urls,
        ["https://u1.test/", "https://u2.test/", "https://u3.test/"]
    );
}

#[test]
fn tabs_the_store_asked_for() {
    let (mut s, [a, b, c, _]) = world();
    reduce(
        &mut s,
        A::Open {
            window: W,
            url: "https://n.test/".into(),
            mode: OpenMode::NewTab,
            transition: Transition::Typed,
        },
    );
    let row = selected(&s);
    let strip = E::OrderTabs {
        window: W,
        tabs: vec![tab(a), TabId(7), tab(b), tab(c)],
    };
    let stamp = E::StampRow { tab: TabId(7), row };
    let fx = opened(&mut s, Some(0), 7, "https://n.test/", None);
    assert_eq!(fx, [stamp, strip]);
    assert_eq!(s.session.tab_of(Holder::Row(row)), Some(TabId(7)));
    let twice = opened(&mut s, Some(0), 8, "https://n.test/", None);
    assert_eq!(
        twice,
        [E::CloseTab { tab: TabId(8) }],
        "a request answered twice"
    );
    let unknown = opened(&mut s, Some(55), 9, "https://n.test/", None);
    assert_eq!(
        unknown,
        [E::CloseTab { tab: TabId(9) }],
        "an unknown request"
    );

    // The row closed while its tab was opening: the tab is owed a close.
    let (mut s, _) = world();
    reduce(
        &mut s,
        A::Open {
            window: W,
            url: "https://n.test/".into(),
            mode: OpenMode::NewTab,
            transition: Transition::Typed,
        },
    );
    let row = selected(&s);
    reduce(&mut s, A::Close { row });
    assert_eq!(
        opened(&mut s, Some(0), 7, "https://n.test/", None),
        [E::CloseTab { tab: TabId(7) }]
    );
}

#[test]
fn opens_chrome_did_not_make_are_forgotten() {
    let (mut s, _) = world();
    let typed = |s: &mut State| {
        let url = "https://n.test/".into();
        let (mode, transition) = (OpenMode::NewTab, Transition::Typed);
        reduce(
            s,
            A::Open {
                window: W,
                url,
                mode,
                transition,
            },
        )
    };
    typed(&mut s);
    let row = selected(&s);
    assert_eq!(
        reduce(
            &mut s,
            A::OpenFailed {
                request: RequestId(0)
            }
        ),
        []
    );
    assert!(s.session.requests.is_empty(), "nobody waits for it");
    assert_eq!(
        reduce(
            &mut s,
            A::OpenFailed {
                request: RequestId(0)
            }
        ),
        [],
        "twice"
    );
    let again = reduce(&mut s, A::Activate { window: W, row });
    let tab1 = open_tab(
        1,
        "https://n.test/",
        ContainerId::default(),
        Host::Window,
        true,
    );
    assert_eq!(again, [tab1], "the row opens again when selected");
}

#[test]
fn tabs_moved_into_another_window_join_its_space() {
    let (mut base, [a, b, c, d]) = world();
    base.session.windows.insert(W2, S2);
    base.session.tabs.get_mut(&tab(d)).unwrap().window = W2;
    let little = TabId(77);
    let t = Tab::new(
        Holder::LittleWindow,
        W,
        page("https://l.test/"),
        ContainerId::default(),
    );
    base.session.tabs.insert(little, t);
    let order2 = |rows: &[ItemId]| E::OrderTabs {
        window: W2,
        tabs: rows.iter().map(|r| tab(*r)).collect(),
    };
    let activate = E::ActivateTab { tab: tab(b) };
    // (name, tab, into, effects, space 1's rows and selection, space 2's rows)
    let cases = [
        (
            "an unselected row",
            tab(b),
            W2,
            vec![order(&[a, c]), order2(&[d, b]), E::Persist],
            vec![a, c],
            Some(a),
            vec![d, b],
        ),
        (
            "the selected row passes the selection on",
            tab(a),
            W2,
            vec![activate, order(&[b, c]), order2(&[d, a]), E::Persist],
            vec![b, c],
            Some(b),
            vec![d, a],
        ),
        (
            "the window it is in",
            tab(b),
            W,
            vec![],
            vec![a, b, c],
            Some(a),
            vec![d],
        ),
        (
            "an unknown tab",
            TabId(999),
            W2,
            vec![],
            vec![a, b, c],
            Some(a),
            vec![d],
        ),
        (
            "an unknown window",
            tab(b),
            WindowId(9),
            vec![],
            vec![a, b, c],
            Some(a),
            vec![d],
        ),
        (
            "a little window's tab",
            little,
            W2,
            vec![],
            vec![a, b, c],
            Some(a),
            vec![d],
        ),
    ];
    let rows = |nodes: Vec<Node>| -> Vec<ItemId> {
        nodes
            .into_iter()
            .map(|n| match n {
                Node::Row(r) => r,
                Node::Folder(f) => f,
            })
            .collect()
    };
    for (name, moved, into, fx, one, selected, two) in cases {
        let mut s = base.clone();
        assert_eq!(
            reduce(
                &mut s,
                A::TabMoved {
                    tab: moved,
                    window: into
                }
            ),
            fx,
            "{name}"
        );
        let space1 = (rows(tabs_of(&s, S1)), s.saved.space(S1).unwrap().active);
        assert_eq!(space1, (one, selected), "{name}");
        assert_eq!(rows(tabs_of(&s, S2)), two, "{name}");
        if let Some(t) = s.session.tabs.get(&moved).filter(|_| !fx.is_empty()) {
            assert_eq!(t.window, into, "{name}");
        }
    }
    let mut s = base.clone();
    reduce(
        &mut s,
        A::TabMoved {
            tab: little,
            window: W2,
        },
    );
    assert_eq!(
        s.session.tabs[&little].window, W2,
        "a little window's tab follows Chrome"
    );
}

#[test]
fn restored_tabs_rebind_their_rows() {
    // Chrome's session restore brings the tabs back; the store binds them without opening any.
    let (mut s, [a, b, c, _]) = world();
    s.session.tabs.clear();
    let pin = add(&mut s, Place::Pinned(S1), "https://pin.test/", false);
    let restored = |tab, row, url: &str| A::TabRestored {
        tab,
        window: W,
        row,
        page: page(url),
        container: ContainerId::default(),
    };
    let fx = reduce(&mut s, restored(tab(a), a, "https://a.test/later"));
    let stamp = E::StampRow {
        tab: tab(a),
        row: a,
    };
    assert_eq!(fx, [stamp, order(&[a]), E::Persist]);
    assert_eq!(
        s.saved.rows[&a].url, "https://a.test/later",
        "an unpinned row takes the restored page"
    );
    reduce(&mut s, restored(tab(pin), pin, "https://pin.test/away"));
    assert_eq!(
        s.saved.rows[&pin].url, "https://pin.test/",
        "a pin keeps its home"
    );
    assert_eq!(
        reduce(&mut s, restored(tab(a), a, "x")),
        [],
        "reported twice"
    );
    // A lazy open in flight gives way to the restored tab.
    reduce(&mut s, A::Activate { window: W, row: b });
    reduce(&mut s, restored(tab(b), b, "https://b.test/"));
    assert_eq!(
        opened(&mut s, Some(0), 99, "https://b.test/", None),
        [E::CloseTab { tab: TabId(99) }]
    );
    // A tab whose row is gone (or taken) becomes a row of the window's space.
    reduce(
        &mut s,
        restored(TabId(500), ItemId(999), "https://lost.test/"),
    );
    let lost = newest_row(&s);
    assert_eq!(
        (s.saved.rows[&lost].url.as_str(), tabs_of(&s, S1)[2]),
        ("https://lost.test/", Node::Row(lost))
    );
    let fx = reduce(&mut s, restored(TabId(501), a, "https://dup.test/"));
    let dup = newest_row(&s);
    assert_eq!(s.session.tabs[&TabId(501)].holder, Holder::Row(dup));
    let stamp = E::StampRow {
        tab: TabId(501),
        row: dup,
    };
    assert_eq!(fx[0], stamp, "the new row replaces the stamp");
    assert!(
        s.session.tab_of(Holder::Row(c)).is_none(),
        "c still opens lazily"
    );
}

#[test]
fn a_row_keeps_its_title_where_chrome_has_none() {
    // Chrome has no title for a restored tab it has not loaded, nor for a page still loading: the
    // host sends none (not the address Chrome shows instead), and the row keeps the one it had
    // for that address.
    const A_URL: &str = "https://a.test/";
    const OTHER: &str = "https://other.test/";
    let titled = |url: &str, title: &str| Page {
        url: url.into(),
        title: title.into(),
    };
    let restored: fn(ItemId, Page) -> A = |row, page| A::TabRestored {
        tab: tab(row),
        window: W,
        row,
        page,
        container: ContainerId::default(),
    };
    let updated: fn(ItemId, Page) -> A = |row, page| A::TabUpdated {
        tab: tab(row),
        page,
    };
    let cases = [
        ("restored, no title yet", true, page(A_URL), "Saved"),
        ("restored, its own title", true, titled(A_URL, "New"), "New"),
        ("restored elsewhere, no title", true, page(OTHER), ""),
        ("loading, no title yet", false, page(A_URL), "Saved"),
        ("loaded, its own title", false, titled(A_URL, "New"), "New"),
        ("a new address, no title yet", false, page(OTHER), ""),
    ];
    for (name, restore, page, title) in cases {
        let (mut s, [a, ..]) = world();
        s.saved.rows.insert(a, titled(A_URL, "Saved"));
        s.session.tabs.get_mut(&tab(a)).unwrap().page = titled(A_URL, "Saved");
        if restore {
            s.session.tabs.clear();
        }
        let action = if restore { restored } else { updated };
        reduce(&mut s, action(a, page));
        let row = s.saved.rows[&a].title.as_str();
        assert_eq!(
            (row, s.session.tabs[&tab(a)].page.title.as_str()),
            (title, title),
            "{name}"
        );
    }
    // A row opened again (its tab was gone): its new tab has no title until the page loads.
    let (mut s, [_, b, ..]) = world();
    s.saved.rows.insert(b, titled("https://b.test/", "Saved"));
    s.session.tabs.remove(&tab(b));
    reduce(&mut s, A::Activate { window: W, row: b });
    opened(&mut s, Some(0), 99, "https://b.test/", None);
    assert_eq!(s.session.tabs[&TabId(99)].page.title, "Saved");
}

#[test]
fn a_restarted_window_shows_the_space_it_showed() {
    // Chrome restores each window's active tab first and activates it (the host keeps Chrome's
    // saved selection right through OrderTabs): the window shows that row's space, whatever a new
    // window would show, and the window's other tabs do not change it.
    let (mut s, [a, b, _, d]) = world();
    s.session = Session::default();
    let restored = |tab, window, row| A::TabRestored {
        tab,
        window,
        row,
        page: page("https://x.test/"),
        container: ContainerId::default(),
    };
    reduce(&mut s, A::WindowOpened { window: W });
    assert_eq!(shown(&s).0, S1, "the last shown space, until Chrome says");
    reduce(&mut s, restored(tab(d), W, d));
    let fx = reduce(&mut s, A::TabActivated { tab: tab(d) });
    assert_eq!(shown(&s), (S2, Some(d)));
    assert!(fx.contains(&order(&[d])), "its strip starts with its space");
    reduce(&mut s, restored(tab(a), W, a));
    assert_eq!(shown(&s), (S2, Some(d)), "a background tab changes nothing");
    // A second window with Personal's tab active shows Personal.
    reduce(&mut s, A::WindowOpened { window: W2 });
    reduce(&mut s, restored(tab(b), W2, b));
    reduce(&mut s, A::TabActivated { tab: tab(b) });
    assert_eq!(s.session.windows[&W2], S1);
    assert_eq!(shown(&s), (S2, Some(d)), "each window its own");
}

#[test]
fn the_setup_page_opened_at_every_launch_is_one_row() {
    let (mut s, _) = world();
    s.session.tabs.clear();
    let setup = |s: &mut State, tab| opened(s, None, tab, "chrome://setup/", None);
    // The first launch: a row like any page.
    let rows = s.saved.rows.len();
    assert!(!setup(&mut s, 20).contains(&E::CloseTab { tab: TabId(20) }));
    assert_eq!(s.saved.rows.len(), rows + 1);
    // The next launch: session restore brought it back, and Helium opens it again: that one closes.
    assert_eq!(setup(&mut s, 21), [E::CloseTab { tab: TabId(21) }]);
    assert_eq!(s.saved.rows.len(), rows + 1, "no second row");
    // Once it is closed (setup done or the row closed), the next launch opens it as a row again.
    s.session.tabs.remove(&TabId(20));
    assert!(!setup(&mut s, 22).contains(&E::CloseTab { tab: TabId(22) }));
}

#[test]
fn a_start_page_gives_way_to_the_selected_row() {
    let start = |s: &mut State, window, url: &str| {
        let action = A::StartPage {
            tab: TabId(9),
            window,
            page: page(url),
            container: ContainerId::default(),
            now: 0,
        };
        reduce(s, action)
    };
    let gives_way = [
        open_tab(
            0,
            "https://a.test/",
            ContainerId::default(),
            Host::Window,
            true,
        ),
        E::CloseTab { tab: TabId(9) },
    ];
    // A launch without a session to restore: the selected row opens, Chrome's page closes.
    let (mut s, [a, ..]) = world();
    s.session.tabs.clear();
    assert_eq!(start(&mut s, W, NEW_TAB), gives_way);
    assert_eq!(s.saved.rows.len(), 4, "no stray row");
    assert_eq!(selected(&s), a);
    // Without a selection: the space's first row.
    let (mut s, _) = world();
    s.session.tabs.clear();
    s.saved.space_mut(S1).unwrap().active = None;
    let selects = [&gives_way[..], &[E::Persist]].concat();
    assert_eq!(start(&mut s, W, NEW_TAB), selects);
    // Another page (a URL on the command line) is a row of its own, as Chrome opened it.
    let (mut s, _) = world();
    s.session.tabs.clear();
    start(&mut s, W, "https://cli.test/");
    let row = newest_row(&s);
    assert_eq!(s.saved.rows[&row].url, "https://cli.test/");
    assert_eq!(s.session.tab_of(Holder::Row(row)), Some(TabId(9)));
    // A space without rows (a new window's), or whose selection is shown elsewhere: the page is its row.
    let (mut s, [a, ..]) = world();
    s.session.windows.insert(W2, S3);
    start(&mut s, W2, NEW_TAB);
    let row = newest_row(&s);
    assert_eq!(tabs_of(&s, S3), [Node::Row(row)]);
    assert_eq!(s.session.tab_of(Holder::Row(row)), Some(TabId(9)));
    let (mut s, _) = world();
    s.session.windows.insert(W2, S1);
    start(&mut s, W2, NEW_TAB);
    assert_ne!(newest_row(&s), a, "a's tab stays where it is");
    assert_eq!(
        s.session.tabs[&TabId(9)].holder,
        Holder::Row(newest_row(&s))
    );
    // A window the store does not know: as TabOpened, after the last shown space's selection.
    let (mut s, _) = world();
    start(&mut s, WindowId(7), NEW_TAB);
    assert_eq!(tabs_of(&s, S1)[1], Node::Row(newest_row(&s)));
}

#[test]
fn shortcuts_step_through_the_sidebar() {
    // Ctrl+Tab, Ctrl+Shift+Tab and Ctrl+1–9 in the sidebar's order: (name, selected, key, then selected).
    let cases = [
        ("next", 0, Shortcut::Next, Some(1)),
        ("next wraps", 2, Shortcut::Next, Some(0)),
        ("previous", 2, Shortcut::Previous, Some(1)),
        ("previous wraps", 0, Shortcut::Previous, Some(2)),
        ("an index", 0, Shortcut::Index(2), Some(2)),
        ("the selected index", 1, Shortcut::Index(1), Some(1)),
        ("past the end", 0, Shortcut::Index(7), None),
        ("last", 0, Shortcut::Last, Some(2)),
    ];
    for (name, from, shortcut, to) in cases {
        let (mut s, [a, b, c, _]) = world();
        let rows = [a, b, c];
        s.saved.space_mut(S1).unwrap().active = Some(rows[from]);
        let fx = reduce(
            &mut s,
            A::Shortcut {
                window: W,
                shortcut,
                now: 0,
            },
        );
        match to {
            Some(i) => {
                assert_eq!(selected(&s), rows[i], "{name}");
                assert_eq!(fx[0], E::ActivateTab { tab: tab(rows[i]) }, "{name}");
            }
            None => assert_eq!(fx, [], "{name}"),
        }
    }
}

#[test]
fn shortcuts_close_reopen_and_open_lazily() {
    let key = |shortcut| A::Shortcut {
        window: W,
        shortcut,
        now: 0,
    };
    // Ctrl+W closes the selected row as its close button does; Ctrl+Shift+T reopens as Reopen.
    let (mut s, [a, b, ..]) = world();
    let mut closed = s.clone();
    let want = reduce(&mut closed, A::Close { row: a });
    assert_eq!(reduce(&mut s, key(Shortcut::Close)), want);
    assert_eq!(selected(&s), b);
    let mut reopened = s.clone();
    let want = reduce(&mut reopened, A::Reopen { window: W });
    assert_eq!(reduce(&mut s, key(Shortcut::Reopen)), want);
    assert_eq!(s, reopened);
    // The essentials come first, and a row without a tab opens.
    let e = add(
        &mut s,
        Place::Essentials(ContainerId::default()),
        "https://e.test/",
        false,
    );
    let fx = reduce(&mut s, key(Shortcut::Index(0)));
    assert_eq!(selected(&s), e);
    assert!(matches!(fx[0], E::OpenTab { .. }), "opened lazily");
    // A window the store does not know: nothing. A space without rows: Ctrl+W is Chrome's own
    // close (the key never does nothing), the others nothing.
    let in_w2 = |shortcut| A::Shortcut {
        window: W2,
        shortcut,
        now: 0,
    };
    assert_eq!(reduce(&mut s, in_w2(Shortcut::Next)), []);
    assert_eq!(reduce(&mut s, in_w2(Shortcut::Close)), []);
    s.session.windows.insert(W2, S3);
    s.saved.essentials.clear();
    assert_eq!(
        reduce(&mut s, in_w2(Shortcut::Close)),
        [E::CloseActiveTab { window: W2 }]
    );
    for shortcut in [
        Shortcut::Next,
        Shortcut::Previous,
        Shortcut::Index(0),
        Shortcut::Last,
    ] {
        assert_eq!(reduce(&mut s, in_w2(shortcut)), [], "{shortcut:?}");
    }
}

#[test]
fn shortcuts_make_a_space_and_a_folder() {
    let key = |window, shortcut| A::Shortcut {
        window,
        shortcut,
        now: 0,
    };
    // New Space, twice: after the last, in the design's look next in turn, named for its place,
    // and the window shows it.
    let (mut s, _) = world();
    for n in [3, 4] {
        reduce(&mut s, key(W, Shortcut::NewSpace));
        let space = s.saved.spaces.last().unwrap();
        let look = default_space(n, space.id);
        assert_eq!(
            (s.saved.spaces.len(), &space.name, &space.icon, &space.theme),
            (n + 1, &format!("Space {}", n + 1), &look.icon, &look.theme),
        );
        assert_eq!(s.session.windows[&W], space.id, "the window shows it");
    }
    // New Folder: at the end of the window's Space's pinned rows.
    let (mut s, _) = world();
    let pin = add(&mut s, Place::Pinned(S1), "https://pin.test/", true);
    reduce(&mut s, key(W, Shortcut::NewFolder));
    let pinned = &s.saved.space(S1).unwrap().pinned;
    let [first, Node::Folder(f)] = pinned[..] else {
        panic!("{pinned:?}")
    };
    assert_eq!(first, Node::Row(pin));
    assert_eq!(s.saved.folders[&f].name, "New folder");
    // A window the store does not know: neither.
    let before = s.clone();
    for shortcut in [Shortcut::NewSpace, Shortcut::NewFolder] {
        assert_eq!(reduce(&mut s, key(W2, shortcut)), [], "{shortcut:?}");
    }
    assert_eq!(s, before);
}

#[test]
fn shortcuts_spaces_split_move_pin_and_copy() {
    let key = |shortcut| A::Shortcut {
        window: W,
        shortcut,
        now: 0,
    };
    let (mut s, [a, b, c, _]) = world();
    let ids: Vec<SpaceId> = s.saved.spaces.iter().map(|sp| sp.id).collect();
    // Spaces by number, and around, wrapping
    reduce(&mut s, key(Shortcut::Space(1)));
    assert_eq!(shown(&s).0, ids[1]);
    assert_eq!(reduce(&mut s, key(Shortcut::Space(99))), []);
    reduce(&mut s, key(Shortcut::NextSpace));
    assert_eq!(shown(&s).0, ids[2 % ids.len()]);
    reduce(&mut s, key(Shortcut::PreviousSpace));
    assert_eq!(shown(&s).0, ids[1]);
    let mut s = world().0;
    // move the selected row down and up; the ends stay
    assert_eq!(reduce(&mut s, key(Shortcut::MoveUp)), []);
    reduce(&mut s, key(Shortcut::MoveDown));
    assert_eq!(tabs_of(&s, S1), [Node::Row(b), Node::Row(a), Node::Row(c)]);
    reduce(&mut s, key(Shortcut::MoveUp));
    assert_eq!(tabs_of(&s, S1), [Node::Row(a), Node::Row(b), Node::Row(c)]);
    // pin, then unpin
    reduce(&mut s, key(Shortcut::Pin));
    assert_eq!(s.saved.space(S1).unwrap().pinned, [Node::Row(a)]);
    reduce(&mut s, key(Shortcut::Pin));
    assert!(s.saved.space(S1).unwrap().pinned.is_empty());
    // copy the address, and say so in the toast as the tab menu's Copy Link does
    assert_eq!(
        reduce(&mut s, key(Shortcut::CopyUrl)),
        [
            E::Clipboard {
                text: "https://a.test/".into()
            },
            overlay(Surface::Toast, Step::Show),
        ]
    );
    // split with the next row, and out again
    reduce(&mut s, key(Shortcut::Split));
    assert!(s.saved.space(S1).unwrap().split.is_some());
    reduce(&mut s, key(Shortcut::Unsplit));
    assert!(s.saved.space(S1).unwrap().split.is_none());
}

#[test]
fn history_menu_lists_offsets_and_goes() {
    let (mut s, [a, ..]) = world();
    let open = |row, entries: Vec<(&str, i32)>| A::OpenHistory {
        window: W,
        row,
        at: Default::default(),
        entries: entries
            .into_iter()
            .map(|(t, o)| (t.to_owned(), o))
            .collect(),
    };
    // an unknown tab, or nothing but the current entry: no menu
    assert_eq!(reduce(&mut s, open(ItemId(999), vec![("x", -1)])), []);
    assert_eq!(reduce(&mut s, open(a, vec![("here", 0)])), []);
    let fx = reduce(&mut s, open(a, vec![("one", -1), ("two", -2), ("here", 0)]));
    assert!(!fx.is_empty());
    let menu = &s.session.menus[&W];
    assert_eq!(menu.target, crate::tabmenu::Target::History(tab(a)));
    assert_eq!(menu.entries.len(), 2);
    let fx = reduce(
        &mut s,
        A::MenuPick {
            window: W,
            index: 1,
            now: 0,
        },
    );
    assert!(fx.contains(&E::GoToOffset {
        tab: tab(a),
        offset: -2
    }));
}

#[test]
fn tab_updates_move_unpinned_rows_only() {
    let (mut s, [a, ..]) = world();
    let pin = add(&mut s, Place::Pinned(S1), "https://pin.test/", true);
    let new = Page {
        url: "https://a.test/2".into(),
        title: "A2".into(),
    };
    assert_eq!(
        reduce(
            &mut s,
            A::TabUpdated {
                tab: tab(a),
                page: new.clone()
            }
        ),
        [E::Persist]
    );
    assert_eq!(
        s.saved.rows[&a], new,
        "an unpinned row reopens where it was"
    );
    let ticking = Page {
        title: "A2 (1)".into(),
        ..new.clone()
    };
    let fx = reduce(
        &mut s,
        A::TabUpdated {
            tab: tab(a),
            page: ticking.clone(),
        },
    );
    assert_eq!(fx, [], "a title alone is not written");
    assert_eq!(s.saved.rows[&a], ticking, "the next write takes it");
    assert_eq!(
        reduce(
            &mut s,
            A::TabUpdated {
                tab: tab(pin),
                page: new.clone()
            }
        ),
        [],
        "a pin keeps its home"
    );
    assert_eq!(
        (
            s.saved.rows[&pin].url.as_str(),
            &s.session.tabs[&tab(pin)].page
        ),
        ("https://pin.test/", &new)
    );
    // Back to its home page (Zen resetPinnedTab), and a new home (replace with current).
    let reset = E::Navigate {
        tab: tab(pin),
        url: "https://pin.test/".into(),
        transition: Transition::Auto,
    };
    assert_eq!(reduce(&mut s, A::ResetPin { row: pin }), [reset]);
    assert_eq!(
        reduce(
            &mut s,
            A::SetPinPage {
                row: pin,
                page: new.clone()
            }
        ),
        [E::Persist]
    );
    assert_eq!(s.saved.rows[&pin], new);
    assert_eq!(
        reduce(&mut s, A::ResetPin { row: a }),
        [],
        "an unpinned row has no home"
    );
    assert_eq!(
        reduce(
            &mut s,
            A::SetPinPage {
                row: a,
                page: page("x")
            }
        ),
        []
    );
}

// ----- the sidebar tree

#[test]
fn moves() {
    let (mut base, [a, b, c, d]) = world();
    let f = add_folder(&mut base, Place::Pinned(S1));
    let inner = add_folder(&mut base, Place::Folder(f));
    let pin = add(&mut base, Place::Folder(inner), "https://pin.test/", true);
    let home = || Place::Essentials(ContainerId::default());
    // (name, node, to, index, accepted, where it ends up)
    type Case = (
        &'static str,
        Node,
        Place,
        usize,
        bool,
        Option<(Place, usize)>,
    );
    let cases: Vec<Case> = vec![
        (
            "reorder down",
            Node::Row(a),
            Place::Tabs(S1),
            2,
            true,
            Some((Place::Tabs(S1), 2)),
        ),
        (
            "reorder past the end",
            Node::Row(a),
            Place::Tabs(S1),
            99,
            true,
            Some((Place::Tabs(S1), 2)),
        ),
        (
            "pin",
            Node::Row(b),
            Place::Pinned(S1),
            0,
            true,
            Some((Place::Pinned(S1), 0)),
        ),
        (
            "into a folder",
            Node::Row(c),
            Place::Folder(inner),
            0,
            true,
            Some((Place::Folder(inner), 0)),
        ),
        (
            "unpin",
            Node::Row(pin),
            Place::Tabs(S1),
            0,
            true,
            Some((Place::Tabs(S1), 0)),
        ),
        (
            "essential",
            Node::Row(a),
            home(),
            0,
            true,
            Some((home(), 0)),
        ),
        (
            "folder out of a folder",
            Node::Folder(inner),
            Place::Pinned(S1),
            0,
            true,
            Some((Place::Pinned(S1), 0)),
        ),
        (
            "folder into itself",
            Node::Folder(f),
            Place::Folder(f),
            0,
            false,
            None,
        ),
        (
            "folder into its child",
            Node::Folder(f),
            Place::Folder(inner),
            0,
            false,
            None,
        ),
        (
            "folder among tabs (unpinned folders, as 0.6.6's tidy made them)",
            Node::Folder(f),
            Place::Tabs(S1),
            0,
            true,
            Some((Place::Tabs(S1), 0)),
        ),
        (
            "folder among essentials",
            Node::Folder(f),
            home(),
            0,
            false,
            None,
        ),
        (
            "to a missing folder",
            Node::Row(a),
            Place::Folder(ItemId(999)),
            0,
            false,
            None,
        ),
        (
            "a missing row",
            Node::Row(ItemId(999)),
            Place::Tabs(S1),
            0,
            false,
            None,
        ),
        (
            "to another space",
            Node::Row(d),
            Place::Tabs(S1),
            1,
            true,
            Some((Place::Tabs(S1), 1)),
        ),
    ];
    for (name, node, to, index, accepted, want) in cases {
        let mut s = base.clone();
        let before = s.saved.locate(node);
        let fx = reduce(&mut s, A::Move { node, to, index });
        assert_eq!(fx.contains(&E::Persist), accepted, "{name}");
        assert_eq!(
            s.saved.locate(node),
            if accepted { want } else { before },
            "{name}"
        );
    }
    // The strip follows the sidebar.
    let mut s = base.clone();
    let fx = reduce(
        &mut s,
        A::Move {
            node: Node::Row(a),
            to: Place::Tabs(S1),
            index: 2,
        },
    );
    assert_eq!(fx, [order(&[pin, b, c, a]), E::Persist]);
    // An unpinned row follows its tab's page; a pinned one keeps its home until then.
    let mut s = base.clone();
    s.session.tabs.get_mut(&tab(pin)).unwrap().page = page("https://moved.test/");
    reduce(
        &mut s,
        A::Move {
            node: Node::Row(pin),
            to: Place::Tabs(S1),
            index: 0,
        },
    );
    assert_eq!(s.saved.rows[&pin].url, "https://moved.test/");
}

#[test]
fn folders_nest_five_deep() {
    // Zen browser_folder_max_subfolders: levels 0 to 4.
    let mut s = State::default();
    let mut place = Place::Pinned(S1);
    let mut folders = Vec::new();
    for _ in 0..MAX_FOLDER_DEPTH {
        let f = add_folder(&mut s, place);
        folders.push(f);
        place = Place::Folder(f);
    }
    let create = |to| A::CreateFolder {
        to,
        index: 0,
        name: "F".into(),
    };
    let deepest = Place::Folder(folders[MAX_FOLDER_DEPTH - 1]);
    assert_eq!(reduce(&mut s, create(deepest)), [], "a sixth level");
    assert_eq!(
        reduce(&mut s, create(Place::Tabs(S1))),
        [E::Persist],
        "among tabs"
    );
    // A three-level folder fits under level 1 but not under level 2.
    let top = add_folder(&mut s, Place::Pinned(S1));
    let mid = add_folder(&mut s, Place::Folder(top));
    add_folder(&mut s, Place::Folder(mid));
    let node = Node::Folder(top);
    assert_eq!(
        reduce(
            &mut s,
            A::Move {
                node,
                to: Place::Folder(folders[2]),
                index: 0
            }
        ),
        []
    );
    assert_eq!(
        reduce(
            &mut s,
            A::Move {
                node,
                to: Place::Folder(folders[1]),
                index: 0
            }
        ),
        [E::Persist]
    );
}

#[test]
fn essentials_are_capped_per_container() {
    // Zen zen.tabs.essentials.max, essentials per container (zen.workspaces.separate-essentials).
    let mut s = State::default();
    let home = Place::Essentials(ContainerId::default());
    for i in 0..MAX_ESSENTIALS {
        add(&mut s, home.clone(), &format!("https://{i}.test/"), false);
    }
    let row = add(&mut s, Place::Tabs(S1), "https://x.test/", false);
    assert_eq!(
        reduce(
            &mut s,
            A::Move {
                node: Node::Row(row),
                to: home.clone(),
                index: 0
            }
        ),
        [],
        "full"
    );
    let first = s.saved.essentials[&ContainerId::default()][0];
    assert_eq!(
        reduce(
            &mut s,
            A::Move {
                node: first,
                to: home,
                index: 5
            }
        ),
        [E::Persist],
        "reordering a full list"
    );
    let other = Place::Essentials(work());
    assert_eq!(
        reduce(
            &mut s,
            A::Move {
                node: Node::Row(row),
                to: other,
                index: 0
            }
        ),
        [E::Persist],
        "another container's"
    );
    assert!(
        !s.saved.visible(S1).contains(&row),
        "shown only in that container's spaces"
    );
}

#[test]
fn moving_to_another_space() {
    // Zen moveTabsToWorkspace: the tab's partition follows its space; it leaves its split.
    let (mut s, [a, b, c, d]) = world();
    s.saved.space_mut(S2).unwrap().container = work();
    s.saved.space_mut(S1).unwrap().split = Some(Split {
        rows: vec![a, b],
        stops: even(2),
    });
    let fx = reduce(
        &mut s,
        A::Move {
            node: Node::Row(b),
            to: Place::Tabs(S2),
            index: 0,
        },
    );
    assert_eq!(
        fx,
        [
            E::SetPartition {
                tab: tab(b),
                container: work()
            },
            order(&[a, c]),
            E::Persist
        ]
    );
    assert_eq!(s.saved.space(S1).unwrap().split, None);
    assert_eq!(shown(&s), (S1, Some(a)));
    // The shown row goes with its space: its window shows the space with it.
    let fx = reduce(
        &mut s,
        A::Move {
            node: Node::Row(a),
            to: Place::Tabs(S2),
            index: 0,
        },
    );
    assert_eq!(
        fx,
        [
            E::SetPartition {
                tab: tab(a),
                container: work()
            },
            order(&[a, b, d]),
            E::Persist
        ]
    );
    assert_eq!(shown(&s), (S2, Some(a)));
    // A folder takes its rows' tabs along.
    let (mut s, [a, b, c, _]) = world();
    s.saved.space_mut(S2).unwrap().container = work();
    let f = add_folder(&mut s, Place::Pinned(S1));
    let p = add(&mut s, Place::Folder(f), "https://p.test/", true);
    let fx = reduce(
        &mut s,
        A::Move {
            node: Node::Folder(f),
            to: Place::Pinned(S2),
            index: 0,
        },
    );
    assert_eq!(
        fx,
        [
            E::SetPartition {
                tab: tab(p),
                container: work()
            },
            order(&[a, b, c]),
            E::Persist
        ]
    );
}

#[test]
fn folder_toggles_and_deletes() {
    let (mut s, [a, b, c, _]) = world();
    let f = add_folder(&mut s, Place::Pinned(S1));
    let sub = add_folder(&mut s, Place::Folder(f));
    let p = add(&mut s, Place::Folder(sub), "https://p.test/", true);
    let q = add(&mut s, Place::Folder(f), "https://q.test/", false);
    assert_eq!(reduce(&mut s, A::ToggleFolder { folder: f }), [E::Persist]);
    assert!(s.saved.folders[&f].collapsed);
    reduce(&mut s, A::ToggleFolder { folder: f });
    assert!(
        !s.saved.folders[&f].collapsed,
        "Zen browser_folder_basic_toggle"
    );
    reduce(
        &mut s,
        A::RenameFolder {
            folder: f,
            name: "Docs".into(),
        },
    );
    assert_eq!(s.saved.folders[&f].name, "Docs");

    reduce(&mut s, A::Activate { window: W, row: p });
    let fx = reduce(&mut s, A::DeleteFolder { folder: f });
    assert_eq!(
        fx,
        [
            E::ActivateTab { tab: tab(a) },
            E::CloseTab { tab: tab(p) },
            order(&[a, b, c]),
            E::Persist
        ]
    );
    assert!(
        s.saved.folders.is_empty()
            && !s.saved.rows.contains_key(&p)
            && !s.saved.rows.contains_key(&q)
    );
    assert_eq!(s.saved.space(S1).unwrap().pinned, []);
    assert_eq!(reduce(&mut s, A::DeleteFolder { folder: f }), []);
}

// ----- split view

#[test]
fn split_with() {
    // The design's splitWith: a pair, then a third beside the focused page; never more than three.
    let (mut s, [a, b, c, d]) = world();
    let cases = [
        ("itself", a, false, None),
        ("another space's row", d, false, None),
        ("a pair", b, true, Some(vec![a, b])),
        ("already in", a, false, Some(vec![a, b])),
        ("a third beside the focused", c, true, Some(vec![a, b, c])),
    ];
    let rows = |s: &State| {
        s.saved
            .space(S1)
            .unwrap()
            .split
            .as_ref()
            .map(|s| s.rows.clone())
    };
    for (name, row, accepted, want) in cases {
        let fx = reduce(&mut s, A::SplitWith { window: W, row });
        assert_eq!(
            fx.first() == Some(&E::ActivateTab { tab: tab(row) }),
            accepted,
            "{name}"
        );
        assert_eq!(rows(&s), want, "{name}");
    }
    let x = add(&mut s, Place::Tabs(S1), "https://x.test/", true);
    assert_eq!(
        reduce(&mut s, A::SplitWith { window: W, row: x }),
        [],
        "full"
    );
    // Focused outside the split: a new pair replaces it.
    reduce(&mut s, A::Activate { window: W, row: x });
    reduce(&mut s, A::SplitWith { window: W, row: a });
    assert_eq!(rows(&s), Some(vec![x, a]));
}

#[test]
fn split_next_and_unsplit() {
    // The design's splitNext: the next row down not already beside it, else a new tab beside.
    let (mut s, [a, b, c, _]) = world();
    let rows = |s: &State| {
        s.saved
            .space(S1)
            .unwrap()
            .split
            .as_ref()
            .unwrap()
            .rows
            .clone()
    };
    reduce(&mut s, A::SplitNext { window: W });
    assert_eq!(rows(&s), [a, b]);
    reduce(&mut s, A::SplitNext { window: W });
    assert_eq!(rows(&s), [a, b, c]);
    let fx = reduce(&mut s, A::SplitNext { window: W });
    let open = open_tab(0, NEW_TAB, ContainerId::default(), Host::Window, true);
    assert_eq!(fx[0], open, "full: the new tab opens alone");

    // Unsplit: focus passes to the pane that grows into its place; a split of one is none.
    let (mut s, [a, b, c, _]) = world();
    s.saved.space_mut(S1).unwrap().split = Some(Split {
        rows: vec![a, b, c],
        stops: vec![0.2, 0.7],
    });
    reduce(&mut s, A::Activate { window: W, row: b });
    let fx = reduce(&mut s, A::Unsplit { window: W, row: b });
    assert_eq!(fx, [E::ActivateTab { tab: tab(c) }, E::Persist]);
    assert_eq!(
        s.saved.space(S1).unwrap().split,
        Some(Split {
            rows: vec![a, c],
            stops: vec![0.2]
        })
    );
    let fx = reduce(&mut s, A::Unsplit { window: W, row: a });
    assert_eq!(fx, [E::Persist], "not focused: focus stays");
    assert_eq!(s.saved.space(S1).unwrap().split, None);

    let (mut s, [a, b, c, _]) = world();
    reduce(&mut s, A::SplitWith { window: W, row: b });
    assert_eq!(
        reduce(
            &mut s,
            A::SetSplitStops {
                window: W,
                stops: vec![0.3]
            }
        ),
        [E::Persist]
    );
    assert_eq!(
        reduce(
            &mut s,
            A::SetSplitStops {
                window: W,
                stops: vec![1.3]
            }
        ),
        [],
        "outside 0..1"
    );
    let fx = reduce(&mut s, A::Close { row: a });
    assert_eq!(
        fx,
        [E::CloseTab { tab: tab(a) }, order(&[b, c]), E::Persist],
        "b keeps showing"
    );
    assert_eq!(
        s.saved.space(S1).unwrap().split,
        None,
        "closing a pane takes it out"
    );
}

// ----- peek and little windows

/// Chrome reports tab `tab` showing `url`, opened by a Shift+click in `window`'s page, as the peek.
fn peek_in(s: &mut State, window: WindowId, tab: u64, url: &str) -> Vec<E> {
    let action = A::OpenPeek {
        window,
        tab: TabId(tab),
        page: page(url),
        container: ContainerId::default(),
        now: 0,
    };
    reduce(s, action)
}

fn peek(s: &mut State, tab: u64, url: &str) -> Vec<E> {
    peek_in(s, W, tab, url)
}

#[test]
fn peek_opens_closes_and_replaces() {
    let (mut s, [a, b, ..]) = world();
    let fx = peek(&mut s, 50, "https://p.test/");
    assert_eq!(fx, [overlay(Surface::Peek, Step::Show)], "Chrome opened it");
    assert_eq!(
        s.session.peek,
        Some(Peek {
            window: W,
            parent: Some(a)
        })
    );
    let t = &s.session.tabs[&TabId(50)];
    assert_eq!((t.holder, t.hidden_since), (Holder::Peek, Some(0)));
    assert!(s.session.requests.is_empty(), "the store asks for nothing");
    assert_eq!(peek(&mut s, 50, "https://p.test/"), [], "twice");
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Presented));
    let fx = reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Close));
    assert_eq!(
        fx,
        [overlay(Surface::Peek, Step::ClearGlass)],
        "Zen browser_glance_close_select: the parent stays"
    );
    let fx = reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Closed));
    let gone = [
        overlay(Surface::Peek, Step::Hide),
        E::CloseTab { tab: TabId(50) },
    ];
    assert_eq!(fx, gone, "the tab goes once the card is gone");
    assert_eq!((s.session.peek, shown(&s)), (None, (S1, Some(a))));

    // A second peek replaces the first, whose tab closes.
    peek(&mut s, 51, "https://p.test/");
    let fx = peek(&mut s, 52, "https://q.test/");
    assert_eq!(fx, [E::CloseTab { tab: TabId(51) }], "the card stays");
    assert_eq!(s.session.tab_of(Holder::Peek), Some(TabId(52)));
    // Selecting another row closes it; Chrome closing it closes the card.
    let fx = reduce(&mut s, A::Activate { window: W, row: b });
    let want = [
        overlay(Surface::Peek, Step::Hide),
        E::CloseTab { tab: TabId(52) },
        E::ActivateTab { tab: tab(b) },
        E::Persist,
    ];
    assert_eq!(fx, want);
    peek(&mut s, 53, "https://r.test/");
    assert_eq!(
        reduce(&mut s, A::TabClosed { tab: TabId(53) }),
        [overlay(Surface::Peek, Step::Hide)]
    );
    assert_eq!(s.session.peek, None);
    // Its window closing drops it, its tab and its card, quietly.
    peek(&mut s, 54, "https://s.test/");
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W }), []);
    assert_eq!(
        (s.session.peek, s.session.surfaces.is_empty()),
        (None, true)
    );
    assert!(!s.session.tabs.contains_key(&TabId(54)));
    // A window showing no space has no peek: Chrome's tab goes.
    let fx = peek(&mut s, 55, "https://t.test/");
    assert_eq!(fx, [E::CloseTab { tab: TabId(55) }]);
    assert_eq!(
        (s.session.peek, s.session.tabs.contains_key(&TabId(55))),
        (None, false)
    );
}

#[test]
fn closing_a_window_drops_its_rename() {
    let (mut s, [a, ..]) = world();
    s.session.renaming.insert(W, a);
    reduce(&mut s, A::WindowClosed { window: W });
    assert!(
        s.session.renaming.is_empty(),
        "no phantom rename if the window id is ever reused"
    );
}

#[test]
fn a_peek_in_another_window_closes_the_first() {
    let (mut s, [_, _, _, d]) = world();
    s.session.windows.insert(W2, S2);
    peek(&mut s, 50, "https://p.test/");
    let fx = peek_in(&mut s, W2, 51, "https://q.test/");
    let want = [
        overlay(Surface::Peek, Step::Hide),
        E::CloseTab { tab: TabId(50) },
        E::Overlay {
            window: W2,
            surface: Surface::Peek,
            step: Step::Show,
        },
    ];
    assert_eq!(fx, want);
    let p = Some(Peek {
        window: W2,
        parent: Some(d),
    });
    assert_eq!(s.session.peek, p);
}

#[test]
fn chrome_activating_the_peek_expands_it() {
    // An extension's tabs.update(active), the page's window.focus() or Chrome's pick of the next
    // tab makes the peek Chrome's active tab: it becomes a row after its parent, and the card goes.
    let (mut s, [a, b, c, _]) = world();
    peek(&mut s, 50, "https://p.test/");
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Presented));
    let fx = reduce(&mut s, A::TabActivated { tab: TabId(50) });
    let row = selected(&s);
    let want = [
        E::MoveTab {
            tab: TabId(50),
            window: W,
        },
        E::ActivateTab { tab: TabId(50) },
        overlay(Surface::Peek, Step::ClearGlass),
        E::StampRow {
            tab: TabId(50),
            row,
        },
        E::OrderTabs {
            window: W,
            tabs: vec![tab(a), TabId(50), tab(b), tab(c)],
        },
        E::Persist,
    ];
    assert_eq!(fx, want);
    assert_eq!(s.session.peek, None);
    assert_eq!(s.session.tabs[&TabId(50)].holder, Holder::Row(row));
    assert_eq!(tabs_of(&s, S1)[1], Node::Row(row));
    // Chrome's report of the activation the expansion asked for selects the row again: nothing.
    assert_eq!(reduce(&mut s, A::TabActivated { tab: TabId(50) }), []);
    // A peek whose tab the store closed (its parent closed) is not expanded when Chrome reports
    // picking it.
    reduce(&mut s, A::Activate { window: W, row: a });
    peek(&mut s, 51, "https://q.test/");
    reduce(&mut s, A::TabClosed { tab: tab(a) });
    assert_eq!(reduce(&mut s, A::TabActivated { tab: TabId(51) }), []);
    assert_eq!(s.session.peek, None);
}

#[test]
fn a_restored_peek_closes() {
    // Zen does not restore glances: a tab that was a peek at quit comes back and closes.
    let (mut s, [a, ..]) = world();
    let fx = reduce(&mut s, A::PeekRestored { tab: TabId(50) });
    assert_eq!(fx, [E::CloseTab { tab: TabId(50) }]);
    assert!(!s.session.tabs.contains_key(&TabId(50)));
    let known = reduce(&mut s, A::PeekRestored { tab: tab(a) });
    assert_eq!(known, [], "a tab the store knows is not a restored peek");
}

#[test]
fn expand_peek_makes_a_row_after_its_parent() {
    // Zen browser_glance_expand: after the parent, or first among the unpinned when it is pinned.
    let (mut s, [a, ..]) = world();
    let pin = add(&mut s, Place::Pinned(S1), "https://pin.test/", true);
    for (parent, index) in [(a, 1), (pin, 0)] {
        reduce(
            &mut s,
            A::Activate {
                window: W,
                row: parent,
            },
        );
        let t = TabId(60 + parent.0);
        peek(&mut s, t.0, "https://p.test/");
        reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Presented));
        let fx = reduce(&mut s, expand(false));
        let joins = [
            E::MoveTab { tab: t, window: W },
            E::ActivateTab { tab: t },
            overlay(Surface::Peek, Step::ClearGlass),
            E::StampRow {
                tab: t,
                row: selected(&s),
            },
        ];
        assert_eq!(fx[..4], joins, "its row goes into its session data");
        assert!(
            matches!(&fx[4], E::OrderTabs { tabs, .. } if tabs.contains(&t)),
            "it joins the strip"
        );
        assert_eq!(tabs_of(&s, S1)[index], Node::Row(selected(&s)));
        let fx = reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Closed));
        assert_eq!(
            fx,
            [overlay(Surface::Peek, Step::Hide)],
            "the expanded tab stays"
        );
    }
}

/// Expands `W`'s peek, beside its parent when `beside`.
fn expand(beside: bool) -> A {
    A::ExpandPeek { window: W, beside }
}

#[test]
fn expand_peek_beside_splits_with_its_parent() {
    // Zen's glance split button: the page joins its parent in a split, focused.
    let (mut s, [a, ..]) = world();
    peek(&mut s, 60, "https://p.test/");
    let other = A::ExpandPeek {
        window: W2,
        beside: true,
    };
    assert_eq!(reduce(&mut s, other), [], "another window's peek");
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Presented));
    let fx = reduce(&mut s, expand(true));
    let row = selected(&s);
    assert_eq!(
        fx[..3],
        [
            E::MoveTab {
                tab: TabId(60),
                window: W
            },
            E::ActivateTab { tab: TabId(60) },
            overlay(Surface::Peek, Step::ClearGlass),
        ]
    );
    assert_eq!(
        s.saved.space(S1).unwrap().split,
        Some(Split {
            rows: vec![a, row],
            stops: even(2)
        })
    );
    assert_eq!(s.session.tabs[&TabId(60)].holder, Holder::Row(row));
    // No parent to stand beside (its row closed): it expands alone.
    reduce(&mut s, A::Close { row: a });
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Closed));
    s.saved.space_mut(S1).unwrap().active = None;
    peek(&mut s, 61, "https://p.test/");
    reduce(&mut s, expand(true));
    assert_eq!(s.saved.space(S1).unwrap().split, None);
    assert_eq!(s.session.tabs[&TabId(61)].holder, Holder::Row(selected(&s)));
}

#[test]
fn a_split_shows_all_its_panes() {
    // The design's splitShown: selecting a row of the split shows the group, so panes whose rows
    // have no tab (after a restart, unloaded) open theirs behind it.
    let (mut s, [a, b, c, _]) = world();
    s.session.tabs.remove(&tab(b));
    s.session.tabs.remove(&tab(c));
    s.saved.space_mut(S1).unwrap().split = Some(Split {
        rows: vec![a, b, c],
        stops: even(3),
    });
    let fx = reduce(&mut s, A::Activate { window: W, row: a });
    let behind = |request, url| open_tab(request, url, ContainerId::default(), Host::Window, false);
    assert_eq!(
        fx,
        [
            E::ActivateTab { tab: tab(a) },
            behind(0, "https://b.test/"),
            behind(1, "https://c.test/"),
        ]
    );
    assert_eq!(
        reduce(&mut s, A::Activate { window: W, row: a }),
        [E::ActivateTab { tab: tab(a) }],
        "already on their way"
    );
    // A row outside the split shows alone.
    let x = add(&mut s, Place::Tabs(S1), "https://x.test/", true);
    let fx = reduce(&mut s, A::Activate { window: W, row: x });
    assert_eq!(fx, [E::ActivateTab { tab: tab(x) }, E::Persist]);
}

#[test]
fn links_from_other_apps_follow_routes() {
    // Arc's Air Traffic Control: a link another app hands over that a route claims opens at the
    // top of the route's space, in its container, shown in the window; else a little window.
    // (name, the route's space, url, the space it opens in: None for a little window)
    let cases = [
        ("a route claims it", S2, "https://mail.test/inbox", Some(S2)),
        ("its own space", S1, "https://mail.test/", Some(S1)),
        ("no route matches", S2, "https://x.test/", None),
        ("its space is gone", SpaceId(9), "https://mail.test/", None),
    ];
    for (name, space, url, want) in cases {
        let (mut s, [a, ..]) = world();
        s.saved.space_mut(S2).unwrap().container = work();
        s.saved.routes = vec![Route {
            pattern: "mail.test".into(),
            matching: Match::Contains,
            space,
        }];
        let rows = s.saved.rows.len();
        let action = A::OpenLittleWindow {
            window: W,
            url: url.into(),
        };
        let fx = reduce(&mut s, action);
        let open = match want {
            Some(space) => {
                let container = s.saved.space(space).unwrap().container.clone();
                let row = newest_row(&s);
                assert_eq!(shown(&s), (space, Some(row)), "{name}: shown");
                assert_eq!(tabs_of(&s, space)[0], Node::Row(row), "{name}: on top");
                open_tab(0, url, container, Host::Window, true)
            }
            None => {
                assert_eq!(
                    (shown(&s), s.saved.rows.len()),
                    ((S1, Some(a)), rows),
                    "{name}"
                );
                open_tab(0, url, ContainerId::default(), Host::LittleWindow, true)
            }
        };
        assert!(fx.contains(&open), "{name}: {fx:?}");
    }
}

#[test]
fn little_windows() {
    // Zen ZenLittleWindow: its new tabs stay in it; openInSpace moves them into a space.
    let (mut s, [a, _, _, d]) = world();
    s.saved.space_mut(S2).unwrap().container = work();
    let fx = reduce(
        &mut s,
        A::OpenLittleWindow {
            window: W,
            url: "https://l.test/".into(),
        },
    );
    assert_eq!(
        fx,
        [open_tab(
            0,
            "https://l.test/",
            ContainerId::default(),
            Host::LittleWindow,
            true
        )]
    );
    assert_eq!(opened(&mut s, Some(0), 70, "https://l.test/", None), []);
    assert_eq!(
        opened(&mut s, None, 71, "https://m.test/", Some(TabId(70))),
        [],
        "a link in it stays in it"
    );
    assert_eq!(s.session.tabs[&TabId(71)].holder, Holder::LittleWindow);
    // a popup a page made (window.open) opens in a little window of its own, a row's page opened it
    let popup = A::TabOpened {
        request: None,
        tab: TabId(73),
        window: WindowId(9),
        page: page("https://auth.test/"),
        container: ContainerId::default(),
        opener: None,
        active: true,
        now: 0,
        agent: false,
        little: true,
    };
    assert_eq!(reduce(&mut s, popup), []);
    assert_eq!(s.session.tabs[&TabId(73)].holder, Holder::LittleWindow);
    let fx = reduce(
        &mut s,
        A::LittleToSpace {
            tab: TabId(70),
            window: W,
            space: Some(S2),
        },
    );
    let want = [
        E::MoveTab {
            tab: TabId(70),
            window: W,
        },
        E::SetPartition {
            tab: TabId(70),
            container: work(),
        },
        E::ActivateTab { tab: TabId(70) },
        E::StampRow {
            tab: TabId(70),
            row: selected(&s),
        },
        E::OrderTabs {
            window: W,
            tabs: vec![TabId(70), tab(d)],
        },
        E::Persist,
    ];
    assert_eq!(fx, want);
    assert_eq!(
        (shown(&s).0, tabs_of(&s, S2)[0]),
        (S2, Node::Row(selected(&s)))
    );
    let not_little = A::LittleToSpace {
        tab: tab(a),
        window: W,
        space: None,
    };
    assert_eq!(reduce(&mut s, not_little), [], "not a little window's");
    assert_eq!(reduce(&mut s, A::TabClosed { tab: TabId(71) }), []);
    assert!(!s.session.tabs.contains_key(&TabId(71)));
    // A little window closing takes its tabs; it shows no space, so nothing else changes.
    opened(&mut s, None, 72, "https://n.test/", Some(TabId(70)));
    let little = WindowId(9);
    s.session.tabs.get_mut(&TabId(72)).unwrap().window = little;
    s.session.tabs.get_mut(&TabId(72)).unwrap().holder = Holder::LittleWindow;
    let windows = s.session.windows.clone();
    assert_eq!(reduce(&mut s, A::WindowClosed { window: little }), []);
    assert!(!s.session.tabs.contains_key(&TabId(72)));
    assert_eq!(s.session.windows, windows);
}

// ----- surfaces

#[test]
fn the_hidden_sidebar_has_a_button_and_a_peek() {
    use Surface::{SidebarButton as Button, SidebarPeek as Peek};
    let (mut s, _) = world();
    let mode = |mode| A::SetSidebarMode { mode };
    let at = |window, surface, step| E::Overlay {
        window,
        surface,
        step,
    };
    let edge = |event| surface(Peek, event);
    let sidebar = A::Shortcut {
        window: W,
        shortcut: Shortcut::Sidebar,
        now: 0,
    };
    let cases: Vec<(&str, A, Vec<E>)> = vec![
        (
            "the edge over a shown sidebar",
            edge(SurfaceEvent::Open),
            vec![],
        ),
        ("rail: no button", mode(SidebarMode::Rail), vec![]),
        (
            "hidden: the button",
            mode(SidebarMode::Hidden),
            vec![overlay(Button, Step::Show)],
        ),
        ("hidden again", mode(SidebarMode::Hidden), vec![]),
        (
            "the button is on screen",
            surface(Button, SurfaceEvent::Presented),
            vec![overlay(Button, Step::Glass)],
        ),
        (
            "the shell cannot close it",
            surface(Button, SurfaceEvent::Close),
            vec![
                overlay(Button, Step::ClearGlass),
                overlay(Button, Step::Show),
            ],
        ),
        (
            "on screen again",
            surface(Button, SurfaceEvent::Presented),
            vec![overlay(Button, Step::Glass)],
        ),
        (
            "the edge: the peek",
            edge(SurfaceEvent::Open),
            vec![overlay(Peek, Step::Show)],
        ),
        ("the edge again", edge(SurfaceEvent::Open), vec![]),
        (
            "the card is on screen",
            edge(SurfaceEvent::Presented),
            vec![overlay(Peek, Step::Glass)],
        ),
        (
            "the pointer leaves the card",
            edge(SurfaceEvent::Close),
            vec![overlay(Peek, Step::ClearGlass)],
        ),
        (
            "the card is out",
            edge(SurfaceEvent::Closed),
            vec![overlay(Peek, Step::Hide)],
        ),
        (
            "a window opens: its button",
            A::WindowOpened { window: W2 },
            vec![at(W2, Button, Step::Show)],
        ),
        (
            "the edge once more",
            edge(SurfaceEvent::Open),
            vec![overlay(Peek, Step::Show)],
        ),
        (
            "Ctrl+S: extended, both go everywhere",
            sidebar.clone(),
            vec![
                overlay(Button, Step::ClearGlass),
                overlay(Peek, Step::Hide),
                at(W2, Button, Step::Hide),
            ],
        ),
        (
            "Ctrl+S: hidden again",
            sidebar,
            vec![overlay(Button, Step::Show), at(W2, Button, Step::Show)],
        ),
        (
            "extended from the button",
            mode(SidebarMode::Extended),
            vec![overlay(Button, Step::Hide), at(W2, Button, Step::Hide)],
        ),
    ];
    for (name, action, want) in cases {
        let fx = reduce(&mut s, action);
        let overlays: Vec<E> = fx
            .into_iter()
            .filter(|e| matches!(e, E::Overlay { .. }))
            .collect();
        assert_eq!(overlays, want, "{name}");
    }
    assert_eq!(s.saved.sidebar.mode, SidebarMode::Extended);
    // the closing button still says when it is out
    assert_eq!(
        reduce(&mut s, surface(Button, SurfaceEvent::Closed)),
        [],
        "already closed by the mode"
    );
}

#[test]
fn the_downloads_popover_is_a_transient_popover() {
    let (mut s, _) = world();
    reduce(&mut s, surface(Surface::Extensions, SurfaceEvent::Open));
    let fx = reduce(&mut s, surface(Surface::Downloads, SurfaceEvent::Open));
    assert_eq!(
        fx,
        [
            overlay(Surface::Downloads, Step::Show),
            overlay(Surface::Extensions, Step::Hide)
        ],
        "it replaces another popover, as each does"
    );
    reduce(&mut s, surface(Surface::Downloads, SurfaceEvent::Close));
    reduce(&mut s, surface(Surface::Downloads, SurfaceEvent::Closed));
    assert!(s.session.surfaces.is_empty(), "closed, it leaves the table");
}

#[test]
fn surfaces_of_a_layer_show_one_at_a_time() {
    use Phase::{Closed, Closing, Open, Opening};
    let (mut s, _) = world();
    let open = |s: &mut State, which| {
        reduce(s, surface(which, SurfaceEvent::Open));
        reduce(s, surface(which, SurfaceEvent::Presented))
    };
    let phases = |s: &State, window| {
        let surfaces = s.session.surfaces.get(&window);
        LAYERS.map(|(x, _)| {
            surfaces
                .and_then(|w| w.get(&x))
                .copied()
                .unwrap_or_default()
        })
    };
    open(&mut s, Surface::Peek);
    open(&mut s, Surface::CommandBar);
    // LAYERS' order: CommandBar, Menu, Spaces, Extensions, Peek, Sheet, VideoStrip, then the
    // rest, closed (however many surfaces LAYERS lists)
    let rest = vec![Closed; LAYERS.len() - 7];
    let with = |first: [Phase; 7]| [first.as_slice(), &rest].concat();
    assert_eq!(
        phases(&s, W).to_vec(),
        with([Open, Closed, Closed, Closed, Open, Closed, Closed]),
        "the command bar opens over a peek"
    );
    let fx = reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Open));
    assert_eq!(
        fx,
        [overlay(Surface::Menu, Step::Show)],
        "a context menu opens over the command bar (a field's menu)"
    );
    assert_eq!(
        phases(&s, W).to_vec(),
        with([Open, Opening, Closed, Closed, Open, Closed, Closed])
    );
    let fx = reduce(&mut s, surface(Surface::Spaces, SurfaceEvent::Open));
    let want = [
        overlay(Surface::Spaces, Step::Show),
        overlay(Surface::CommandBar, Step::ClearGlass),
        overlay(Surface::Menu, Step::Hide),
    ];
    assert_eq!(
        fx, want,
        "the Spaces popup closes the command bar and a menu, not the peek"
    );
    assert_eq!(
        phases(&s, W).to_vec(),
        with([Closing, Closed, Opening, Closed, Open, Closed, Closed])
    );
    reduce(&mut s, surface(Surface::CommandBar, SurfaceEvent::Closed));
    reduce(&mut s, surface(Surface::Spaces, SurfaceEvent::Close));
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Close));
    reduce(&mut s, surface(Surface::Peek, SurfaceEvent::Closed));
    assert!(
        s.session.surfaces.is_empty(),
        "closed surfaces leave the table"
    );
    let again = reduce(&mut s, surface(Surface::Menu, SurfaceEvent::Close));
    assert_eq!(again, [], "closing a closed surface");
    let elsewhere = A::Surface {
        window: W2,
        surface: Surface::Menu,
        event: SurfaceEvent::Open,
    };
    assert_eq!(
        reduce(&mut s, elsewhere),
        [],
        "a window the store does not know"
    );
}

#[test]
fn each_window_has_its_own_command_bar() {
    let (mut s, _) = world();
    reduce(&mut s, A::WindowOpened { window: W2 });
    let event = |window, surface, event| A::Surface {
        window,
        surface,
        event,
    };
    let show = |window, surface| E::Overlay {
        window,
        surface,
        step: Step::Show,
    };
    for window in [W, W2] {
        let fx = reduce(
            &mut s,
            event(window, Surface::CommandBar, SurfaceEvent::Open),
        );
        assert_eq!(fx, [show(window, Surface::CommandBar)], "{window:?}");
        reduce(
            &mut s,
            event(window, Surface::CommandBar, SurfaceEvent::Presented),
        );
    }
    // A popup in one window leaves the other's command bar open.
    let fx = reduce(&mut s, event(W, Surface::Spaces, SurfaceEvent::Open));
    let closes = E::Overlay {
        window: W,
        surface: Surface::CommandBar,
        step: Step::ClearGlass,
    };
    assert_eq!(fx, [show(W, Surface::Spaces), closes]);
    let bar = |s: &State, window| {
        s.session.surfaces[&window]
            .get(&Surface::CommandBar)
            .copied()
    };
    assert_eq!(
        (bar(&s, W), bar(&s, W2)),
        (Some(Phase::Closing), Some(Phase::Open))
    );
    // A closed window takes its surfaces along, quietly.
    assert_eq!(reduce(&mut s, A::WindowClosed { window: W2 }), []);
    assert!(!s.session.surfaces.contains_key(&W2) && s.session.surfaces.contains_key(&W));
}

// ----- sleep

#[test]
fn ticks_freeze_then_discard_hidden_idle_tabs() {
    type Setup = fn(&mut State, TabId);
    let hide: Setup = |s, t| s.session.tabs.get_mut(&t).unwrap().hidden_since = Some(1_000);
    let busy: Setup = |s, t| {
        let tab = s.session.tabs.get_mut(&t).unwrap();
        tab.hidden_since = Some(0);
        tab.busy.insert(Busy::Audible);
    };
    let never: Setup = |s, t| {
        s.session.tabs.get_mut(&t).unwrap().hidden_since = Some(0);
        s.saved.space_mut(S1).unwrap().sleep = Some(SleepPolicy::NEVER);
    };
    let frozen: Setup = |s, t| {
        let tab = s.session.tabs.get_mut(&t).unwrap();
        tab.hidden_since = Some(0);
        tab.liveness = Liveness::Frozen;
    };
    let devtools: Setup = |s, t| {
        let tab = s.session.tabs.get_mut(&t).unwrap();
        tab.hidden_since = Some(0);
        tab.busy.insert(Busy::DevTools);
    };
    let agent_connected: Setup = |s, t| {
        let tab = s.session.tabs.get_mut(&t).unwrap();
        (tab.hidden_since, tab.agent) = (Some(0), true);
        s.session.connections.insert("c1".into());
    };
    let agent_alone: Setup = |s, t| {
        let tab = s.session.tabs.get_mut(&t).unwrap();
        (tab.hidden_since, tab.agent) = (Some(0), true);
    };
    let other_connected: Setup = |s, t| {
        s.session.tabs.get_mut(&t).unwrap().hidden_since = Some(0);
        s.session.connections.insert("c1".into());
    };
    // (name, setup, now, liveness after, acts)
    let cases: Vec<(&str, Setup, u64, Liveness, bool)> = vec![
        ("visible", |_, _| {}, 10_000_000, Liveness::Awake, false),
        (
            "hidden, not yet",
            hide,
            1_000 + 59_999,
            Liveness::Awake,
            false,
        ),
        ("hidden a minute", hide, 61_000, Liveness::Frozen, true),
        ("hidden fifteen", hide, 901_000, Liveness::Discarded, true),
        ("time ran back", hide, 0, Liveness::Awake, false),
        ("audible", busy, 10_000_000, Liveness::Awake, false),
        (
            "never-sleep space",
            never,
            10_000_000,
            Liveness::Awake,
            false,
        ),
        ("already frozen", frozen, 120_000, Liveness::Frozen, false),
        (
            "a DevTools client",
            devtools,
            10_000_000,
            Liveness::Awake,
            false,
        ),
        (
            "an agent's, while connected",
            agent_connected,
            10_000_000,
            Liveness::Awake,
            false,
        ),
        (
            "an agent's, nobody connected",
            agent_alone,
            61_000,
            Liveness::Frozen,
            true,
        ),
        (
            "not an agent's, while connected",
            other_connected,
            61_000,
            Liveness::Frozen,
            true,
        ),
    ];
    for (name, setup, now, want, acts) in cases {
        let (mut s, [_, b, ..]) = world();
        setup(&mut s, tab(b));
        let fx = reduce(&mut s, A::Tick { now, wall: 0 });
        assert_eq!(s.session.tabs[&tab(b)].liveness, want, "{name}");
        let effect = match want {
            Liveness::Frozen => E::Freeze { tab: tab(b) },
            _ => E::Discard { tab: tab(b) },
        };
        assert_eq!(fx, if acts { vec![effect] } else { vec![] }, "{name}");
    }
    // A window's shown row never sleeps, even hidden (a minimized window).
    let (mut s, [a, ..]) = world();
    reduce(
        &mut s,
        A::TabHidden {
            tab: tab(a),
            now: 0,
            wall: 0,
        },
    );
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 10_000_000,
                wall: 0
            }
        ),
        []
    );
}

#[test]
fn the_next_deadline_is_the_next_tick_that_acts() {
    type Setup = fn(&mut State, [ItemId; 4]);
    fn hide(s: &mut State, row: ItemId, at: u64) {
        s.session.tabs.get_mut(&tab(row)).unwrap().hidden_since = Some(at);
    }
    // (name, setup, deadline)
    let cases: Vec<(&str, Setup, Option<u64>)> = vec![
        ("all visible", |_, _| {}, None),
        ("hidden", |s, [_, b, ..]| hide(s, b, 1_000), Some(61_000)),
        (
            "the earliest of two",
            |s, [_, b, c, _]| {
                hide(s, b, 5_000);
                hide(s, c, 2_000);
            },
            Some(62_000),
        ),
        (
            "frozen waits for the discard",
            |s, [_, b, ..]| {
                hide(s, b, 1_000);
                s.session.tabs.get_mut(&tab(b)).unwrap().liveness = Liveness::Frozen;
            },
            Some(901_000),
        ),
        (
            "discarded never again",
            |s, [_, b, ..]| {
                hide(s, b, 1_000);
                s.session.tabs.get_mut(&tab(b)).unwrap().liveness = Liveness::Discarded;
            },
            None,
        ),
        (
            "busy",
            |s, [_, b, ..]| {
                hide(s, b, 1_000);
                s.session
                    .tabs
                    .get_mut(&tab(b))
                    .unwrap()
                    .busy
                    .insert(Busy::Capture);
            },
            None,
        ),
        ("the shown row", |s, [a, ..]| hide(s, a, 1_000), None),
        (
            "a never-sleep space",
            |s, [_, b, ..]| {
                hide(s, b, 1_000);
                s.saved.space_mut(S1).unwrap().sleep = Some(SleepPolicy::NEVER);
            },
            None,
        ),
        (
            "the space's own policy",
            |s, [_, b, ..]| {
                hide(s, b, 1_000);
                let policy = SleepPolicy {
                    freeze_after: Some(10),
                    discard_after: None,
                };
                s.saved.space_mut(S1).unwrap().sleep = Some(policy);
            },
            Some(1_010),
        ),
    ];
    for (name, setup, want) in cases {
        let (mut s, rows) = world();
        setup(&mut s, rows);
        assert_eq!(s.next_deadline(), want, "{name}");
        let Some(at) = want else { continue };
        let mut early = s.clone();
        assert_eq!(
            reduce(
                &mut early,
                A::Tick {
                    now: at - 1,
                    wall: 0
                }
            ),
            [],
            "{name}: a moment early"
        );
        assert_ne!(
            reduce(&mut s, A::Tick { now: at, wall: 0 }),
            [],
            "{name}: at the deadline"
        );
        assert!(
            s.next_deadline().is_none_or(|next| next > at),
            "{name}: then later"
        );
    }
}

#[test]
fn visibility_and_busy_wake_tabs() {
    let (mut s, [_, b, ..]) = world();
    reduce(
        &mut s,
        A::TabHidden {
            tab: tab(b),
            now: 5,
            wall: 0,
        },
    );
    reduce(
        &mut s,
        A::TabHidden {
            tab: tab(b),
            now: 9,
            wall: 0,
        },
    );
    assert_eq!(
        s.session.tabs[&tab(b)].hidden_since,
        Some(5),
        "hidden twice keeps the first"
    );
    reduce(
        &mut s,
        A::Tick {
            now: 100_000,
            wall: 0,
        },
    );
    let download = |on| A::TabBusy {
        tab: tab(b),
        reason: Busy::Download,
        on,
    };
    assert_eq!(
        reduce(&mut s, download(true)),
        [E::Unfreeze { tab: tab(b) }]
    );
    assert_eq!(reduce(&mut s, download(true)), [], "awake already");
    reduce(&mut s, download(false));
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 100_000,
                wall: 0
            }
        ),
        [E::Freeze { tab: tab(b) }],
        "idle again"
    );
    reduce(&mut s, A::TabShown { tab: tab(b) });
    let t = &s.session.tabs[&tab(b)];
    assert_eq!(
        (t.liveness, t.hidden_since),
        (Liveness::Awake, None),
        "Chrome wakes a shown tab"
    );
}

#[test]
fn agent_tabs_stay_awake_while_an_agent_app_is_connected() {
    let (mut s, [_, b, ..]) = world();
    let host = |host| A::SetAgents {
        agents: Agents { host },
    };
    reduce(&mut s, host(true));
    let connection = |open| A::AgentConnection {
        connection: "c1".into(),
        open,
    };
    let t = s.session.tabs.get_mut(&tab(b)).unwrap();
    (t.hidden_since, t.agent) = (Some(0), true);
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 61_000,
                wall: 0
            }
        ),
        [E::Freeze { tab: tab(b) }],
        "asleep with no agent app"
    );
    assert_eq!(
        reduce(&mut s, connection(true)),
        [E::Unfreeze { tab: tab(b) }],
        "a connection wakes it"
    );
    assert_eq!(reduce(&mut s, connection(true)), [], "the same one again");
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 10_000_000,
                wall: 0
            }
        ),
        [],
        "awake while connected"
    );
    assert_eq!(s.next_deadline(), None, "no deadline while connected");
    reduce(&mut s, connection(false));
    assert!(s.session.connections.is_empty(), "closed");
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: 10_000_000,
                wall: 0
            }
        ),
        [E::Discard { tab: tab(b) }],
        "asleep once it closes"
    );
    assert_eq!(reduce(&mut s, connection(false)), [], "closing twice");
    // Hosting turned off forgets the connections Chrome then closes; none opens while off.
    reduce(&mut s, connection(true));
    reduce(&mut s, host(false));
    assert!(
        s.session.connections.is_empty(),
        "forgotten when hosting stops"
    );
    assert_eq!(reduce(&mut s, connection(true)), [], "not hosting");
    assert!(
        s.session.connections.is_empty(),
        "none opens while not hosting"
    );
}

#[test]
fn an_agent_tabs_pages_are_the_agents() {
    let (mut s, [a, ..]) = world();
    let opened = |tab, opener, agent| A::TabOpened {
        request: None,
        tab: TabId(tab),
        window: W,
        page: page("https://x.test/"),
        container: ContainerId::default(),
        opener,
        active: false,
        now: 0,
        agent,
        little: false,
    };
    // (name, tab, its opener, opened by an agent session, an agent's)
    let cases = [
        ("the agent's own", 900, None, true, true),
        ("opened by the agent's", 901, Some(TabId(900)), false, true),
        ("opened by that one", 902, Some(TabId(901)), false, true),
        ("the user's", 903, None, false, false),
        ("opened by the user's", 904, Some(tab(a)), false, false),
    ];
    for (name, id, opener, agent, want) in cases {
        reduce(&mut s, opened(id, opener, agent));
        assert_eq!(s.session.tabs[&TabId(id)].agent, want, "{name}");
    }
}

#[test]
fn stop_agents_ends_connections_and_refuses_asks() {
    let (mut s, _) = world();
    // the shell's only agent action never turns hosting on
    assert_eq!(reduce(&mut s, A::StopAgents), [], "not hosting");
    assert!(!s.saved.agents.host && !s.session.hosting);
    reduce(
        &mut s,
        A::SetAgents {
            agents: Agents { host: true },
        },
    );
    reduce(
        &mut s,
        A::AgentConnection {
            connection: "c".into(),
            open: true,
        },
    );
    reduce(
        &mut s,
        A::AgentAsked {
            ask: 7,
            client: "x".into(),
            window: W,
            asking: Asking::default(),
        },
    );
    let fx = reduce(&mut s, A::StopAgents);
    assert_eq!(
        fx,
        [
            E::AnswerAgent {
                ask: 7,
                allow: false,
                login: None
            },
            E::Overlay {
                window: W,
                surface: Surface::Sheet,
                step: Step::Hide
            },
            E::StopAgents
        ]
    );
    assert!(s.session.connections.is_empty() && s.session.asks.is_empty());
    assert!(s.saved.agents.host, "the setting stays on");
    // a page's question is not an agent's: it stays, and so does its sheet
    let asked = |ask| A::AgentAsked {
        ask,
        client: "x".into(),
        window: W,
        asking: Asking::default(),
    };
    reduce(&mut s, asked(8));
    let page = A::SheetAsked {
        ask: 9,
        window: W,
        question: Question::default(),
    };
    reduce(&mut s, page);
    let fx = reduce(&mut s, A::StopAgents);
    let refused = E::AnswerAgent {
        ask: 8,
        allow: false,
        login: None,
    };
    assert_eq!(fx, [refused, E::StopAgents]);
    assert_eq!(
        s.session.asks.iter().map(|a| a.ask).collect::<Vec<_>>(),
        [9]
    );
    assert_eq!(
        s.session.surfaces[&W].get(&Surface::Sheet).copied(),
        Some(Phase::Opening)
    );
}

#[test]
fn a_hidden_tab_is_discarded_on_request() {
    let (mut s, [_, b, ..]) = world();
    assert_eq!(
        reduce(&mut s, A::DiscardTab { tab: tab(b) }),
        [],
        "a shown tab stays"
    );
    reduce(
        &mut s,
        A::TabHidden {
            tab: tab(b),
            now: 5,
            wall: 0,
        },
    );
    let fx = reduce(&mut s, A::DiscardTab { tab: tab(b) });
    assert_eq!(fx, [E::Discard { tab: tab(b) }]);
    assert_eq!(s.session.tabs[&tab(b)].liveness, Liveness::Discarded);
    assert_eq!(reduce(&mut s, A::DiscardTab { tab: tab(b) }), [], "once");
}

// ----- import and the document

#[test]
fn import_adds_spaces_essentials_and_routes() {
    let mut s = State::default();
    let docs = Bookmark::Folder {
        name: "Docs".into(),
        children: vec![Bookmark::Page(page("https://b.test/"))],
    };
    let imported = Imported {
        spaces: vec![ImportedSpace {
            id: "s1".into(),
            name: "Arc".into(),
            icon: "💼".into(),
            accent: None,
            dyes: Vec::new(),
            pinned: vec![Bookmark::Page(page("https://a.test/")), docs],
            open: vec![page("https://c.test/")],
        }],
        essentials: vec![page("https://e.test/")],
        routes: vec![
            ImportedRoute {
                pattern: "a.test".into(),
                matching: Match::Contains,
                space: 0,
            },
            ImportedRoute {
                pattern: "x".into(),
                matching: Match::Contains,
                space: 5,
            },
        ],
        skipped: 3,
        favorites: "fav".into(),
    };
    let report = ImportReport {
        spaces: 1,
        essentials: 1,
        skipped: 3,
        ..ImportReport::default()
    };
    let source = "src".to_string();
    assert_eq!(
        reduce(&mut s, import(imported)),
        [
            E::Imported {
                source,
                report: Some(report)
            },
            E::Persist
        ]
    );
    let space = s.saved.spaces.last().unwrap().clone();
    assert_eq!(
        (
            space.name.as_str(),
            space.icon.as_str(),
            s.saved.spaces.len()
        ),
        ("Arc", "💼", 4)
    );
    let urls = |rows: Vec<ItemId>| {
        rows.iter()
            .map(|r| s.saved.rows[r].url.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        urls(s.saved.flatten(&space.pinned)),
        ["https://a.test/", "https://b.test/"]
    );
    assert_eq!(urls(s.saved.flatten(&space.tabs)), ["https://c.test/"]);
    assert_eq!(
        urls(s.saved.visible(space.id))[0],
        "https://e.test/",
        "Favorites are essentials"
    );
    let route = Route {
        pattern: "a.test".into(),
        matching: Match::Contains,
        space: space.id,
    };
    assert_eq!(s.saved.routes, [route], "a route to no space is skipped");
    assert!(
        s.session.tabs.is_empty() && s.saved.last_space == S1,
        "nothing opens until asked"
    );
    let back = State::load(s.save().as_bytes()).unwrap();
    assert_eq!(back.saved, s.saved);
}

#[test]
fn import_takes_a_spaces_colours_where_arc_kept_them() {
    let space = |accent: Option<&str>, dyes: &[&str]| ImportedSpace {
        name: "S".into(),
        accent: accent.map(String::from),
        dyes: dyes.iter().map(|d| d.to_string()).collect(),
        ..ImportedSpace::default()
    };
    let fallback = default_space(crate::theme::TABLE.spaces.len(), SpaceId(0)).theme;
    let cases = [
        ("no colours: wubble's", space(None, &[]), fallback.clone()),
        (
            "an accent alone",
            space(Some("#112233"), &[]),
            Theme {
                accent: "#112233".into(),
                ..fallback.clone()
            }
            .shaded(),
        ),
        (
            "one dye fills all three",
            space(None, &["#AAAAAA"]),
            Theme {
                dye: ["#AAAAAA", "#AAAAAA", "#AAAAAA"].map(String::from),
                ..fallback.clone()
            }
            .shaded(),
        ),
        (
            "two dyes take turns",
            space(Some("#010203"), &["#AAAAAA", "#BBBBBB"]),
            Theme {
                accent: "#010203".into(),
                dye: ["#AAAAAA", "#BBBBBB", "#AAAAAA"].map(String::from),
                ..Theme::default()
            }
            .shaded(),
        ),
    ];
    for (name, imported, want) in cases {
        let mut s = State::default();
        let arc = Imported {
            spaces: vec![imported],
            ..Imported::default()
        };
        reduce(&mut s, import(arc));
        assert_eq!(s.saved.spaces.last().unwrap().theme, want, "{name}");
    }
}

#[test]
fn import_keeps_favorites_past_the_essentials_room_in_a_folder() {
    let favorites = |n: usize| {
        (0..n)
            .map(|i| page(&format!("https://f{i}.test/")))
            .collect()
    };
    let pinned_folder = |s: &State, space: &Space| match space.pinned.first() {
        Some(Node::Folder(f)) => {
            let folder = &s.saved.folders[f];
            (folder.name.clone(), s.saved.flatten(&folder.children).len())
        }
        _ => (String::new(), 0),
    };
    // (name, essentials there before, favorites, spaces imported, essentials after, folder size,
    // spaces reported: the Favorites' own counted)
    let cases = [
        ("all fit", 0, MAX_ESSENTIALS, 1, MAX_ESSENTIALS, 0, 1),
        ("two over", 0, MAX_ESSENTIALS + 2, 1, MAX_ESSENTIALS, 2, 1),
        (
            "room taken before",
            MAX_ESSENTIALS - 1,
            3,
            1,
            MAX_ESSENTIALS,
            2,
            1,
        ),
        (
            "no space: one of their own",
            0,
            MAX_ESSENTIALS + 1,
            0,
            MAX_ESSENTIALS,
            1,
            1,
        ),
        ("none", 0, 0, 1, 0, 0, 1),
        ("nothing at all", 0, 0, 0, 0, 0, 0),
    ];
    for (name, before, n, spaces, after, folder, reported) in cases {
        let mut s = State::default();
        let first = Imported {
            essentials: favorites(before),
            ..Imported::default()
        };
        reduce(&mut s, import(first));
        let count = s.saved.spaces.len();
        let arc = Imported {
            spaces: vec![ImportedSpace::default(); spaces],
            essentials: favorites(n),
            ..Imported::default()
        };
        let report = report_of(reduce(&mut s, import(arc)));
        let essentials = s
            .saved
            .essentials
            .get(&ContainerId::default())
            .map_or(0, Vec::len);
        assert_eq!(essentials, after, "{name}");
        let want = ImportReport {
            spaces: reported,
            essentials: after - before,
            overflow: folder,
            ..ImportReport::default()
        };
        assert_eq!(report, want, "{name}");
        let space = &s.saved.spaces[count.min(s.saved.spaces.len() - 1)];
        let want = if folder > 0 {
            ("Favorites".to_string(), folder)
        } else {
            (String::new(), 0)
        };
        assert_eq!(pinned_folder(&s, space), want, "{name}");
    }
}

#[test]
fn importing_the_same_arc_profile_again_adds_only_what_is_new() {
    let space = |id: &str| ImportedSpace {
        id: id.into(),
        name: id.into(),
        pinned: vec![Bookmark::Page(page(&format!("https://{id}.test/")))],
        ..ImportedSpace::default()
    };
    let arc = |spaces: &[&str], favorites: &str, n: usize| Imported {
        spaces: spaces.iter().map(|id| space(id)).collect(),
        essentials: (0..n)
            .map(|i| page(&format!("https://f{i}.test/")))
            .collect(),
        favorites: favorites.into(),
        // A rule to the first space, as `arc::parse` reads one (only to a space it read).
        routes: (spaces.iter().take(1))
            .map(|_| ImportedRoute {
                pattern: "r.test".into(),
                matching: Match::Contains,
                space: 0,
            })
            .collect(),
        skipped: 0,
    };
    let known = |known| ImportReport {
        known,
        ..ImportReport::default()
    };
    let new = |spaces, essentials, overflow| ImportReport {
        spaces,
        essentials,
        overflow,
        ..ImportReport::default()
    };
    let over = MAX_ESSENTIALS + 2;
    // (name, first import, second import, the second's report, spaces, essentials and routes after)
    let cases = [
        (
            "the same again",
            arc(&["a", "b"], "fav", 2),
            arc(&["a", "b"], "fav", 2),
            known(2),
            5,
            2,
            1,
        ),
        (
            "a space added in Arc since",
            arc(&["a"], "fav", 2),
            arc(&["a", "b"], "fav", 2),
            ImportReport {
                spaces: 1,
                known: 1,
                ..ImportReport::default()
            },
            5,
            2,
            1,
        ),
        (
            "Favorites past the room, again: no second folder or space",
            arc(&["a"], "fav", over),
            arc(&["a"], "fav", over),
            known(1),
            4,
            MAX_ESSENTIALS,
            1,
        ),
        (
            "Favorites alone past the room, again",
            arc(&[], "fav", over),
            arc(&[], "fav", over),
            known(0),
            4,
            MAX_ESSENTIALS,
            0,
        ),
        (
            "another Arc profile's",
            arc(&["a"], "fav", 2),
            arc(&["c"], "fav2", 1),
            new(1, 1, 0),
            5,
            3,
            2,
        ),
        (
            "without Arc's ids nothing is known",
            arc(&[""], "", 1),
            arc(&[""], "", 1),
            new(1, 1, 0),
            5,
            2,
            2,
        ),
        (
            "an id twice in one file",
            Imported::default(),
            arc(&["a", "a"], "", 0),
            ImportReport {
                spaces: 1,
                known: 1,
                ..ImportReport::default()
            },
            4,
            0,
            1,
        ),
    ];
    for (name, first, second, want, spaces, essentials, routes) in cases {
        let mut s = State::default();
        reduce(&mut s, import(first));
        let again = A::Import {
            source: "src".into(),
            at: 2,
            arc: Some(second),
        };
        assert_eq!(report_of(reduce(&mut s, again)), want, "{name}");
        let saved = &s.saved;
        let after = (
            saved.spaces.len(),
            saved
                .essentials
                .get(&ContainerId::default())
                .map_or(0, Vec::len),
            saved.routes.len(),
        );
        assert_eq!(after, (spaces, essentials, routes), "{name}");
        assert_eq!(saved.imported["src"], 2, "{name}: the source's last import");
    }
}

#[test]
fn an_import_without_arc_only_records_its_source() {
    let mut s = State::default();
    let before = s.saved.clone();
    let source = "/home/u/.config/google-chrome/Default".to_string();
    let chrome = |at| A::Import {
        source: source.clone(),
        at,
        arc: None,
    };
    let answer = E::Imported {
        source: source.clone(),
        report: None,
    };
    assert_eq!(reduce(&mut s, chrome(7)), [answer.clone(), E::Persist]);
    assert_eq!(
        reduce(&mut s, chrome(9)),
        [answer, E::Persist],
        "again: a new date"
    );
    let imported = std::mem::take(&mut s.saved.imported);
    assert_eq!(imported.into_iter().collect::<Vec<_>>(), [(source, 9)]);
    assert_eq!(s.saved, before, "nothing else changed");
}

#[test]
fn session_only_changes_do_not_persist() {
    let (mut s, [a, ..]) = world();
    let cases = [
        A::TabHidden {
            tab: tab(a),
            now: 1,
            wall: 0,
        },
        A::TabBusy {
            tab: tab(a),
            reason: Busy::Audible,
            on: true,
        },
        A::Tick { now: 2, wall: 0 },
        surface(Surface::CommandBar, SurfaceEvent::Open),
        A::WindowOpened { window: W2 },
    ];
    for action in cases {
        let name = format!("{action:?}");
        assert!(!reduce(&mut s, action).contains(&E::Persist), "{name}");
    }
}

#[test]
fn actions_and_effects_are_tagged_json() {
    let action: A = serde_json::from_str(r#"{"type":"Activate","window":1,"row":4}"#).unwrap();
    assert_eq!(
        action,
        A::Activate {
            window: W,
            row: ItemId(4)
        }
    );
    let json = r#"{"type":"Move","node":{"Folder":3},"to":{"Essentials":""},"index":0}"#;
    let action: A = serde_json::from_str(json).unwrap();
    let to = Place::Essentials(ContainerId::default());
    assert_eq!(
        action,
        A::Move {
            node: Node::Folder(ItemId(3)),
            to,
            index: 0
        }
    );
    let close = serde_json::to_string(&E::CloseTab { tab: TabId(7) }).unwrap();
    assert_eq!(close, r#"{"type":"CloseTab","tab":7}"#);
    let import = import(Imported::default());
    let back: A = serde_json::from_str(&serde_json::to_string(&import).unwrap()).unwrap();
    assert_eq!(back, import);
    let json = r#"{"type":"Import","source":"/a","at":5,"arc":null}"#;
    let none = A::Import {
        source: "/a".into(),
        at: 5,
        arc: None,
    };
    assert_eq!(serde_json::from_str::<A>(json).unwrap(), none);
}

#[test]
fn the_strip_s_frame_is_a_screenshot_of_the_video_s_box() {
    use crate::shot::{Capture, RectF};
    use crate::video::{Over, VideoCmd};
    let (mut s, [a, ..]) = world();
    let ta = tab(a);
    let clip =
        serde_json::json!({"x": 10, "y": 20, "w": 640, "h": 360, "t": 1, "dur": 10, "doc": 1});
    reduce(
        &mut s,
        A::VideoSnapshot {
            tab: ta,
            site: "a.test".into(),
            video: Some(clip),
            now: 0,
        },
    );
    let fx = reduce(
        &mut s,
        A::VideoCommand {
            window: W,
            tab: ta,
            cmd: VideoCmd::Frame,
            over: Over::Strip,
            now: 1,
        },
    );
    let box_ = RectF {
        x: 10.0,
        y: 20.0,
        w: 640.0,
        h: 360.0,
    };
    assert!(fx.contains(&E::Capture {
        window: W,
        tab: ta,
        capture: Capture::Frame(box_)
    }));
}

#[test]
fn video_controls_follow_the_pointer_through_the_window_s_slot() {
    use crate::video::{Over, PageCmd, STILL_MS, Slot, VideoCmd};
    let (mut s, [a, b, ..]) = world();
    let (ta, tb) = (tab(a), tab(b));
    let clip = serde_json::json!({"x": 0, "y": 0, "w": 640, "h": 360, "t": 1, "dur": 10, "doc": 1});
    let snap = |tab, video: Option<serde_json::Value>| A::VideoSnapshot {
        tab,
        site: "a.test".into(),
        video,
        now: 0,
    };
    let point = |tab, over, now| A::VideoPointer {
        window: W,
        tab,
        over,
        now,
    };
    let cmd = |cmd, now| A::VideoCommand {
        window: W,
        tab: ta,
        cmd,
        over: Over::Strip,
        now,
    };
    let strip = |step| overlay(Surface::VideoStrip, step);

    assert_eq!(reduce(&mut s, snap(ta, None)), [], "a page without a video");
    assert!(s.session.videos.is_empty());
    assert_eq!(reduce(&mut s, snap(ta, Some(clip.clone()))), []);
    assert_eq!(
        reduce(&mut s, point(ta, Over::Video, 1_000)),
        [strip(Step::Show)]
    );
    let until = 1_000 + STILL_MS;
    assert_eq!(
        s.session.strips[&W],
        Slot {
            tab: ta,
            until: Some(until)
        }
    );
    assert_eq!(
        s.next_deadline(),
        Some(until),
        "the store's one timer hides it"
    );
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: until - 1,
                wall: 0
            }
        ),
        []
    );
    assert_eq!(
        reduce(
            &mut s,
            A::Tick {
                now: until,
                wall: 0
            }
        ),
        [strip(Step::Hide)],
        "closed before it presented"
    );
    assert!(s.session.strips.is_empty() && s.next_deadline().is_none());

    // a speed: the page and the site's memory, the controls held a moment
    let fx = reduce(&mut s, cmd(VideoCmd::Rate(1.5), 3_000));
    let want = [
        E::PlayerCommand {
            tab: ta,
            cmd: PageCmd::SetRate(1.5),
        },
        strip(Step::Show),
        E::Persist,
    ];
    assert_eq!(fx, want);
    assert_eq!(s.saved.video.rates.get("a.test"), Some(&150));
    assert_eq!(
        s.session.strips[&W].until, None,
        "the pointer on the strip holds it"
    );
    // the next document of the site gets it
    reduce(&mut s, A::VideoNavigated { tab: ta });
    let fx = reduce(&mut s, snap(ta, Some(clip.clone())));
    assert_eq!(
        fx,
        [E::PlayerCommand {
            tab: ta,
            cmd: PageCmd::SetRate(1.5)
        }]
    );

    // another window's request, or a tab the store does not know, does nothing
    let elsewhere = A::VideoPointer {
        window: W2,
        tab: ta,
        over: Over::Video,
        now: 1,
    };
    assert_eq!(reduce(&mut s, elsewhere), []);
    assert_eq!(reduce(&mut s, point(TabId(999), Over::Video, 1)), []);

    // another page shown: the controls over the one before go
    reduce(&mut s, point(ta, Over::Video, 5_000));
    reduce(
        &mut s,
        surface(Surface::VideoStrip, SurfaceEvent::Presented),
    );
    let fx = reduce(&mut s, A::TabActivated { tab: tb });
    assert!(fx.contains(&strip(Step::ClearGlass)), "{fx:?}");
    assert!(s.session.strips.is_empty());

    // hidden on the site: its next video has none
    reduce(&mut s, A::TabActivated { tab: ta });
    let fx = reduce(&mut s, cmd(VideoCmd::HideSite, 6_000));
    assert!(fx.contains(&E::Persist) && s.saved.video.hidden.contains("a.test"));
    reduce(&mut s, A::VideoNavigated { tab: ta });
    reduce(&mut s, snap(ta, Some(clip.clone())));
    assert_eq!(reduce(&mut s, point(ta, Over::Video, 7_000)), []);

    // a closed tab takes its controls along
    s.saved.video.hidden.clear();
    reduce(&mut s, A::VideoNavigated { tab: ta });
    reduce(&mut s, snap(ta, Some(clip)));
    reduce(&mut s, point(ta, Over::Video, 8_000));
    let fx = reduce(&mut s, A::TabClosed { tab: ta });
    assert!(fx.contains(&strip(Step::Hide)), "{fx:?}");
    assert!(s.session.videos.is_empty() && s.session.strips.is_empty());
}

mod drag;
mod tabs;
// ----- notices (notices.rs)

/// Runs each step in turn: its action gives exactly its effects.
fn script(s: &mut State, steps: Vec<(&str, A, Vec<E>)>) {
    for (name, action, want) in steps {
        assert_eq!(reduce(s, action), want, "{name}");
    }
}

fn at(y: f64) -> crate::video::Rect {
    crate::video::Rect {
        x: 0.0,
        y,
        w: 240.0,
        h: 36.0,
    }
}

fn hover(on: Option<crate::notices::Hovered>, now: u64) -> A {
    A::Hover { window: W, on, now }
}

fn on_row(row: ItemId) -> Option<crate::notices::Hovered> {
    Some(crate::notices::Hovered::Row { row, at: at(40.0) })
}

fn on_button(y: f64) -> Option<crate::notices::Hovered> {
    Some(crate::notices::Hovered::Button {
        text: format!("Button at {y}"),
        keys: String::new(),
        at: at(y),
    })
}

fn tick(now: u64) -> A {
    A::Tick { now, wall: 0 }
}

#[test]
fn the_tab_peek_waits_for_intent_moves_warm_and_leaves_with_the_pointer() {
    use crate::hovercard::Hover;
    let (mut s, [_, b, c, _]) = world();
    let card = |s: &State| s.session.notices[&W].card.hover;
    script(
        &mut s,
        vec![
            ("a row: the intent starts", hover(on_row(b), 1_000), vec![]),
            ("before its time", tick(1_419), vec![]),
            (
                "after 420 ms",
                tick(1_420),
                vec![overlay(Surface::TabCard, Step::Show)],
            ),
            (
                "shown",
                surface(Surface::TabCard, SurfaceEvent::Presented),
                vec![overlay(Surface::TabCard, Step::Glass)],
            ),
            (
                "the next row: at once, the same surface",
                hover(on_row(c), 1_500),
                vec![],
            ),
        ],
    );
    assert_eq!(card(&s), Hover::Shown { key: c });
    assert_eq!(
        s.session.notices[&W].card.of,
        crate::notices::Anchored {
            key: c,
            at: at(40.0)
        }
    );
    script(
        &mut s,
        vec![
            ("left: hidden at the next tick", hover(None, 1_600), vec![]),
            (
                "gone",
                tick(1_600),
                vec![overlay(Surface::TabCard, Step::ClearGlass)],
            ),
            (
                "faded out",
                surface(Surface::TabCard, SurfaceEvent::Closed),
                vec![overlay(Surface::TabCard, Step::Hide)],
            ),
            (
                "back within 600 ms: at once",
                hover(on_row(b), 2_199),
                vec![overlay(Surface::TabCard, Step::Show)],
            ),
        ],
    );
    assert_eq!(s.next_deadline(), None, "nothing waits while a card shows");
    // the warm window over: the intent again
    let (mut s, [_, b, _, _]) = world();
    script(
        &mut s,
        vec![
            ("row", hover(on_row(b), 0), vec![]),
            (
                "shown",
                tick(420),
                vec![overlay(Surface::TabCard, Step::Show)],
            ),
            ("left", hover(None, 500), vec![]),
            (
                "hidden before it presented",
                tick(500),
                vec![overlay(Surface::TabCard, Step::Hide)],
            ),
            ("warm over", tick(1_100), vec![]),
            ("cold again", hover(on_row(b), 1_100), vec![]),
        ],
    );
    assert_eq!(card(&s), Hover::Pending { key: b, due: 1_520 });
    assert_eq!(s.next_deadline(), Some(1_520), "the host's one timer");
}

#[test]
fn the_selected_row_has_no_peek_except_in_the_rail() {
    use crate::hovercard::Hover;
    let (mut s, [a, ..]) = world();
    reduce(&mut s, hover(on_row(a), 0));
    assert_eq!(s.session.notices[&W].card.hover, Hover::Idle, "extended");
    reduce(
        &mut s,
        A::SetSidebarMode {
            mode: SidebarMode::Rail,
        },
    );
    reduce(&mut s, hover(on_row(a), 10));
    assert_eq!(
        s.session.notices[&W].card.hover,
        Hover::Pending { key: a, due: 430 },
        "the rail: how a row says its name"
    );
}

#[test]
fn a_press_a_pick_a_space_or_another_surface_takes_the_peek_and_tooltip_away() {
    let (mut s, [_, b, _, _]) = world();
    let shown = |s: &mut State| {
        reduce(s, A::DismissHover { window: W });
        reduce(s, tick(100_000));
        reduce(s, hover(on_row(b), 0));
        assert_eq!(
            reduce(s, tick(420)),
            [overlay(Surface::TabCard, Step::Show)]
        );
    };
    let cases: Vec<(&str, A, Vec<E>)> = vec![
        (
            "a press or drag",
            A::DismissHover { window: W },
            vec![overlay(Surface::TabCard, Step::Hide)],
        ),
        (
            "the command bar",
            surface(Surface::CommandBar, SurfaceEvent::Open),
            vec![
                overlay(Surface::TabCard, Step::Hide),
                overlay(Surface::CommandBar, Step::Show),
            ],
        ),
        (
            "a pick",
            A::Activate { window: W, row: b },
            vec![
                overlay(Surface::TabCard, Step::Hide),
                E::ActivateTab { tab: tab(b) },
                E::Persist,
            ],
        ),
    ];
    for (name, action, want) in cases {
        shown(&mut s);
        assert_eq!(reduce(&mut s, action), want, "{name}");
        assert_eq!(
            s.session.notices[&W].card.hover,
            crate::hovercard::Hover::Idle,
            "{name}: no instant next card"
        );
    }
}

#[test]
fn a_tooltip_follows_the_buttons_and_gives_way_to_the_rows() {
    use crate::hovercard::Hover;
    let (mut s, [_, b, _, _]) = world();
    script(
        &mut s,
        vec![
            ("a button", hover(on_button(0.0), 0), vec![]),
            (
                "after 280 ms",
                tick(280),
                vec![overlay(Surface::Tooltip, Step::Show)],
            ),
            (
                "the next button: glides",
                hover(on_button(40.0), 300),
                vec![],
            ),
            (
                "onto a row: the tip leaves, the card waits",
                hover(on_row(b), 400),
                vec![],
            ),
            (
                "the tip hides at once",
                tick(400),
                vec![overlay(Surface::Tooltip, Step::Hide)],
            ),
        ],
    );
    let n = &s.session.notices[&W];
    assert_eq!(
        (n.tip.hover, n.card.hover),
        (
            Hover::Cooling { until: 920 },
            Hover::Pending { key: b, due: 820 }
        )
    );
}

fn page_tip(tab: TabId, text: &str, x: f64, now: u64) -> A {
    A::PageTip {
        tab,
        text: text.into(),
        x,
        y: 100.0,
        page: at(0.0),
        now,
    }
}

#[test]
fn a_pages_title_is_the_one_tooltip_at_its_pointer() {
    use crate::hovercard::Hover;
    use crate::notices::{TipAt, TipOn};
    let (mut s, [a, b, ..]) = world();
    let (ta, tb) = (tab(a), tab(b));
    let shown_at = |s: &State| match s.session.notices[&W].tip.of.at {
        TipAt::Pointer { x, .. } => x,
        TipAt::Under(_) => f64::NAN,
    };
    script(
        &mut s,
        vec![
            (
                "a title: the intent starts",
                page_tip(ta, "Save", 10.0, 0),
                vec![],
            ),
            (
                "the pointer moves on it",
                page_tip(ta, "Save", 20.0, 100),
                vec![],
            ),
            (
                "after 280 ms",
                tick(280),
                vec![overlay(Surface::Tooltip, Step::Show)],
            ),
            (
                "moving on the same title",
                page_tip(ta, "Save", 30.0, 300),
                vec![],
            ),
        ],
    );
    assert_eq!(
        shown_at(&s),
        20.0,
        "it shows where the pointer was, and stays"
    );
    script(
        &mut s,
        vec![
            (
                "another title: it moves, shown",
                page_tip(ta, "Open", 50.0, 400),
                vec![],
            ),
            (
                "another page off its text: not ours",
                page_tip(tb, "", 0.0, 410),
                vec![],
            ),
            (
                "the shell's pointer leaving a row: not ours",
                hover(None, 420),
                vec![],
            ),
        ],
    );
    let n = &s.session.notices[&W];
    assert_eq!(
        (n.tip.hover, n.tip.of.text.as_str()),
        (
            Hover::Shown {
                key: TipOn::Page(ta)
            },
            "Open"
        )
    );
    assert_eq!(shown_at(&s), 50.0);
    script(
        &mut s,
        vec![
            ("off the title", page_tip(ta, "", 0.0, 500), vec![]),
            (
                "hidden at once",
                tick(500),
                vec![overlay(Surface::Tooltip, Step::Hide)],
            ),
            (
                "warm: the next title at once",
                page_tip(ta, "Close", 0.0, 600),
                vec![overlay(Surface::Tooltip, Step::Show)],
            ),
            (
                "a shell button after it: glides",
                hover(on_button(0.0), 700),
                vec![],
            ),
        ],
    );
    assert_eq!(s.session.notices[&W].tip.of.at, TipAt::Under(at(0.0)));
}

#[test]
fn a_press_a_key_or_a_scroll_hushes_a_pages_tooltip_until_its_text_changes() {
    use crate::hovercard::Hover;
    use crate::notices::TipOn;
    let (mut s, [a, ..]) = world();
    let ta = tab(a);
    let tip = |s: &State| s.session.notices[&W].tip.hover;
    script(
        &mut s,
        vec![
            ("a title", page_tip(ta, "Save", 0.0, 0), vec![]),
            (
                "shown",
                tick(280),
                vec![overlay(Surface::Tooltip, Step::Show)],
            ),
            (
                "a press in the page",
                A::DismissHover { window: W },
                vec![overlay(Surface::Tooltip, Step::Hide)],
            ),
            (
                "the same title again",
                page_tip(ta, "Save", 5.0, 1_000),
                vec![],
            ),
        ],
    );
    assert_eq!(tip(&s), Hover::Idle, "hushed");
    reduce(&mut s, page_tip(ta, "Open", 5.0, 1_100));
    assert_eq!(
        tip(&s),
        Hover::Pending {
            key: TipOn::Page(ta),
            due: 1_380
        },
        "new words"
    );
    // pressed while it waits, then off the text: the hush is over
    reduce(&mut s, A::DismissHover { window: W });
    reduce(&mut s, page_tip(ta, "Open", 5.0, 1_200));
    assert_eq!(tip(&s), Hover::Idle, "hushed while it waited");
    reduce(&mut s, page_tip(ta, "", 0.0, 1_300));
    assert_eq!(s.session.notices[&W].hushed, None);
    reduce(&mut s, page_tip(ta, "Open", 5.0, 1_400));
    assert_eq!(
        tip(&s),
        Hover::Pending {
            key: TipOn::Page(ta),
            due: 1_680
        }
    );
}

#[test]
fn a_pages_tooltip_goes_with_a_tab_switch_a_new_document_or_its_tab() {
    let (_, [a, b, ..]) = world();
    let (ta, tb) = (tab(a), tab(b));
    let cases: Vec<(&str, A, bool)> = vec![
        ("another page in front", A::TabActivated { tab: tb }, true),
        ("a new document", A::PageStarted { tab: ta }, true),
        ("its page closed", A::TabClosed { tab: ta }, true),
        (
            "a new document elsewhere",
            A::PageStarted { tab: tb },
            false,
        ),
        ("no such tab", page_tip(TabId(999), "Save", 0.0, 400), false),
    ];
    for (name, action, hides) in cases {
        let (mut s, _) = world();
        reduce(&mut s, page_tip(ta, "Save", 0.0, 0));
        reduce(&mut s, tick(280));
        let fx = reduce(&mut s, action);
        let hide = overlay(Surface::Tooltip, Step::Hide);
        assert_eq!(fx.contains(&hide), hides, "{name}");
        assert_eq!(s.session.notices[&W].hushed, None, "{name}: not hushed");
    }
}

fn link(tab: TabId, url: &str, now: u64) -> A {
    let (host, rest) = url.split_once('/').map_or((url, ""), |(h, r)| (h, r));
    A::LinkHovered {
        tab,
        host: host.into(),
        rest: rest.into(),
        now,
    }
}

#[test]
fn the_status_bubble_shows_a_hovered_link_and_goes_with_its_page() {
    let (mut s, [a, b, ..]) = world();
    let (ta, tb) = (tab(a), tab(b));
    script(
        &mut s,
        vec![
            ("a link", link(ta, "x.test/a", 0), vec![]),
            (
                "after 80 ms",
                tick(80),
                vec![overlay(Surface::StatusBubble, Step::Show)],
            ),
            (
                "another link: the words change",
                link(ta, "y.test/b", 100),
                vec![],
            ),
            (
                "another page leaving a link: not ours",
                link(tb, "", 110),
                vec![],
            ),
            ("off the link", link(ta, "", 200), vec![]),
            (
                "250 ms on",
                tick(450),
                vec![overlay(Surface::StatusBubble, Step::Hide)],
            ),
        ],
    );
    assert_eq!(
        s.session.notices[&W].status.of,
        crate::notices::Link {
            tab: ta,
            host: "y.test".into(),
            rest: "b".into()
        },
        "it keeps its words while it fades"
    );
    let cases: Vec<(&str, A, Vec<E>)> = vec![
        (
            "another page in front",
            A::TabActivated { tab: tb },
            vec![overlay(Surface::StatusBubble, Step::Hide), E::Persist],
        ),
        (
            "its page closed",
            A::TabClosed { tab: ta },
            vec![overlay(Surface::StatusBubble, Step::Hide)],
        ),
    ];
    for (name, action, want) in cases {
        let (mut s, _) = world();
        reduce(&mut s, link(ta, "x.test/", 1_000));
        reduce(&mut s, tick(1_080));
        let fx = reduce(&mut s, action);
        assert_eq!(fx[..want.len()], want[..], "{name}");
    }
    assert_eq!(
        reduce(&mut s, link(TabId(999), "x.test/", 0)),
        [],
        "no such tab"
    );
}

#[test]
fn a_toast_shows_for_its_time_and_its_button_runs_its_action() {
    use crate::notices::ToastButton;
    let toast = |text: &str, button: Option<ToastButton>, sticky, now| A::ShowToast {
        window: W,
        text: text.into(),
        button,
        sticky,
        now,
    };
    let rail = ToastButton {
        label: "Undo".into(),
        then: Box::new(A::SetSidebarMode {
            mode: SidebarMode::Rail,
        }),
    };
    let (mut s, _) = world();
    script(
        &mut s,
        vec![
            (
                "plain",
                toast("Copied", None, false, 1_000),
                vec![overlay(Surface::Toast, Step::Show)],
            ),
            (
                "presented",
                surface(Surface::Toast, SurfaceEvent::Presented),
                vec![overlay(Surface::Toast, Step::Glass)],
            ),
            (
                "1.5 s on",
                tick(2_500),
                vec![overlay(Surface::Toast, Step::ClearGlass)],
            ),
            (
                "faded",
                surface(Surface::Toast, SurfaceEvent::Closed),
                vec![overlay(Surface::Toast, Step::Hide)],
            ),
            (
                "with a button",
                toast("Skipped", Some(rail.clone()), false, 3_000),
                vec![overlay(Surface::Toast, Step::Show)],
            ),
        ],
    );
    assert_eq!(s.next_deadline(), Some(3_000 + crate::sponsor::TOAST_MS));
    // a toast over it replaces it in place: the old one's answer is no answer
    script(
        &mut s,
        vec![
            (
                "replaced",
                toast("Saved", Some(rail.clone()), true, 3_100),
                vec![],
            ),
            (
                "the old one's button",
                A::ToastAnswered {
                    window: W,
                    toast: 2,
                    acted: true,
                    alt: false,
                },
                vec![],
            ),
        ],
    );
    assert_eq!(s.next_deadline(), None, "sticky: until answered");
    let fx = reduce(
        &mut s,
        A::ToastAnswered {
            window: W,
            toast: 3,
            acted: true,
            alt: false,
        },
    );
    assert_eq!(fx, [overlay(Surface::Toast, Step::Hide), E::Persist]);
    assert_eq!(
        s.saved.sidebar.mode,
        SidebarMode::Rail,
        "the button's action"
    );
    // closed without its button: nothing runs
    reduce(&mut s, toast("Saved", Some(rail), true, 4_000));
    let fx = reduce(
        &mut s,
        A::ToastAnswered {
            window: W,
            toast: 4,
            acted: false,
            alt: false,
        },
    );
    assert_eq!(fx, [overlay(Surface::Toast, Step::Hide)]);
    // a window the store does not know
    let away = A::ShowToast {
        window: W2,
        text: "x".into(),
        button: None,
        sticky: false,
        now: 0,
    };
    assert_eq!(reduce(&mut s, away), []);
}

#[test]
fn a_sideways_swipe_over_the_sidebar_switches_the_space_once_and_ends_do_not_wrap() {
    let (mut s, _) = world();
    let scroll = |dx, dy, now| A::SidebarScroll {
        window: W,
        dx,
        dy,
        now,
    };
    reduce(&mut s, scroll(-30.0, 0.0, 0));
    assert_eq!(s.session.windows[&W], S1);
    reduce(&mut s, scroll(-40.0, 0.0, 16));
    assert_eq!(s.session.windows[&W], S2, "past 60 px: the next Space");
    reduce(&mut s, scroll(-200.0, 0.0, 32));
    assert_eq!(s.session.windows[&W], S2, "one Space a gesture");
    reduce(&mut s, scroll(100.0, 0.0, 400));
    assert_eq!(s.session.windows[&W], S1, "a new gesture back");
    reduce(&mut s, scroll(100.0, 0.0, 800));
    assert_eq!(s.session.windows[&W], S1, "the first does not wrap");
    assert_eq!(
        reduce(
            &mut s,
            A::SidebarScroll {
                window: W2,
                dx: -100.0,
                dy: 0.0,
                now: 0
            }
        ),
        []
    );
    let json: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert!(
        json["session"].get("swipes").is_none(),
        "input is not published"
    );
}

#[test]
fn touch_sizing_follows_a_finger_unless_the_setting_forces_it() {
    use crate::touch::{InputEvent, Sizing};
    let (mut s, _) = world();
    let point = |input| A::Pointer { input };
    let look = |touch| A::SetAppearance {
        appearance: Appearance {
            touch,
            ..Appearance::default()
        },
    };
    let cases: Vec<(&str, A, bool)> = vec![
        (
            "a finger",
            point(InputEvent::Touch { x: 10.0, y: 10.0 }),
            true,
        ),
        (
            "its own emulated move",
            point(InputEvent::MouseMove { x: 11.0, y: 10.0 }),
            true,
        ),
        (
            "a real mouse",
            point(InputEvent::MouseMove { x: 80.0, y: 10.0 }),
            false,
        ),
        ("forced touch", look(Sizing::Touch), true),
        (
            "forced touch, mouse moves",
            point(InputEvent::MouseMove { x: 9.0, y: 9.0 }),
            true,
        ),
        ("forced mouse", look(Sizing::Mouse), false),
        (
            "auto again: the last was a mouse",
            look(Sizing::Auto),
            false,
        ),
    ];
    for (name, action, touch) in cases {
        reduce(&mut s, action);
        assert_eq!(s.session.touch, touch, "{name}");
    }
}

#[test]
fn notices_are_not_saved_and_go_with_their_window() {
    let (mut s, [_, b, _, _]) = world();
    assert_eq!(
        reduce(&mut s, hover(on_row(b), 0)),
        [],
        "no write for a hover"
    );
    assert!(!s.save().contains("notices"));
    reduce(&mut s, A::WindowClosed { window: W });
    assert!(s.session.notices.is_empty() && s.next_deadline().is_none());
    assert_eq!(
        reduce(&mut s, hover(on_row(b), 0)),
        [],
        "a window that is gone"
    );
}

// ----- the updater (update.rs)

#[test]
fn the_updater_asks_only_while_on_and_its_toasts_open_the_release_page_or_restart() {
    use crate::update::{Failure, Status};
    let fetch = || E::FetchUpdates {
        url: "https://github.com/xuckless/wubble/releases/download/updates/stable.json".into(),
    };
    let answer = |body: Option<&str>, now| A::UpdateManifest {
        body: body.map(String::from),
        now,
    };
    let newer = r#"{"schema":1,"version":"99.0.0","platforms":
        {"linux-x86_64":{},"macos-aarch64":{},"macos-x86_64":{}}}"#;
    let pressed = |toast| A::ToastAnswered {
        window: W,
        toast,
        acted: true,
        alt: false,
    };
    // off by default: opening asks nothing, "Check now" neither, and off forgets a check on its way
    let (mut s, _) = world();
    script(
        &mut s,
        vec![
            ("opened, off", A::UpdateOpened { wall: 5 }, vec![]),
            ("check now, off", A::CheckUpdates, vec![]),
            ("on", A::SetUpdates { on: true }, vec![E::Persist]),
            ("check now", A::CheckUpdates, vec![fetch()]),
            ("off", A::SetUpdates { on: false }, vec![E::Persist]),
            ("its late answer", answer(Some(newer), 1_000), vec![]),
        ],
    );
    assert_eq!(s.session.update, Status::Idle);
    assert_eq!(
        s.saved.update.last_check, 0,
        "a check now is not the check on open"
    );
    // on: opening asks and records when, so opening again within 6 h does not
    s.saved.update.check = true;
    script(
        &mut s,
        vec![(
            "opened",
            A::UpdateOpened { wall: 5 },
            vec![fetch(), E::Persist],
        )],
    );
    let mut again = State::load(s.save().as_bytes()).unwrap();
    assert_eq!(again.session.update, Status::Idle, "not saved");
    assert_eq!(reduce(&mut again, A::UpdateOpened { wall: 6 }), []);
    // what came back
    script(
        &mut s,
        vec![
            ("offline", answer(None, 1_000), vec![]),
            ("check now", A::CheckUpdates, vec![fetch()]),
            (
                "newer: a toast",
                answer(Some(newer), 1_000),
                vec![overlay(Surface::Toast, Step::Show)],
            ),
        ],
    );
    assert_eq!(
        s.session.update,
        Status::Available {
            version: "99.0.0".into()
        }
    );
    let fx = reduce(&mut s, pressed(1));
    let opened = fx.iter().any(|e| {
        matches!(e, E::OpenTab { url, window: W, .. }
            if url == "https://github.com/xuckless/wubble/releases/tag/v99.0.0")
    });
    assert!(opened, "Get it opens the release page: {fx:?}");
    // the program on disk was replaced: a toast whose button restarts, and nothing moves on
    let fx = reduce(&mut s, A::UpdateInstalled { now: 2_000 });
    assert_eq!(fx, [overlay(Surface::Toast, Step::Show)]);
    assert_eq!(
        reduce(&mut s, A::UpdateInstalled { now: 2_100 }),
        [],
        "once"
    );
    assert_eq!(
        reduce(&mut s, pressed(2)),
        [overlay(Surface::Toast, Step::Hide), E::Relaunch]
    );
    assert_eq!(reduce(&mut s, A::CheckUpdates), [], "ready stays");
    assert_eq!(
        reduce(&mut s, A::RestartToUpdate),
        [E::Relaunch],
        "Settings' button"
    );
    // nothing installed: the restart does nothing
    let (mut s, _) = world();
    assert_eq!(reduce(&mut s, A::RestartToUpdate), []);
    s.saved.update.check = true;
    reduce(&mut s, A::CheckUpdates);
    reduce(&mut s, answer(Some("not json"), 0));
    assert_eq!(
        s.session.update,
        Status::Failed {
            why: Failure::Unreadable
        }
    );
}

#[test]
fn the_shell_hears_who_draws_the_traffic_lights() {
    let (s, _) = world();
    let loaded = State::load(s.save().as_bytes()).unwrap();
    let want = if cfg!(target_os = "macos") {
        "Native"
    } else {
        "Drawn"
    };
    for (name, state) in [("new", s), ("loaded", loaded)] {
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!(
            json["session"]["lights"], want,
            "{name}: the system's on macOS, the shell's elsewhere"
        );
    }
}

#[test]
fn the_system_scheme_is_the_systems() {
    let (mut s, _) = world();
    assert!(!s.session.system_dark, "light until the host says");
    // as the host sends it (scheme.cc): at start, then on each change of Chrome's native theme
    for (name, dark) in [
        ("dark", true),
        ("dark again", true),
        ("light", false),
        ("light again", false),
        ("dark after light", true),
    ] {
        let action: A =
            serde_json::from_value(json!({"type": "SystemScheme", "dark": dark})).unwrap();
        assert_eq!(reduce(&mut s, action), [], "{name}: no effects");
        assert_eq!(s.session.system_dark, dark, "{name}");
    }
}
