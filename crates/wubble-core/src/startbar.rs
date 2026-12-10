//! Where the command bar has its field (owner, 2026-11-19: "for start page the center address bar
//! should be the only driver"): over the start page it is the page's own search capsule, its
//! results dropping beneath it; over any other page it is the overlay at the page's top. The start
//! page reports its capsule's box ([`Action::StartCapsule`]); the bar opening in a mode
//! ([`Action::OpenCommandBar`]) takes its place from the window's selected page then, and keeps it
//! until it has closed. TOP's command.tsx draws it there, the start page hides its capsule's face
//! while the bar is in it.
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble-core/src/chrome.rs` `Placement`,
//! `for_mode`; `crates/wubble-ui/src/driver.rs` `on_command_open`), the owner's own.

use serde::{Deserialize, Serialize};

use crate::action::{Action, Effect};
use crate::boosting::shown_tab;
use crate::reduce::step;
use crate::state::{State, TabId, is_start_page};
use crate::surface::{Surface, SurfaceEvent};

/// What opened the bar, as the host's key table and the shell's openers write it: the address
/// (`here`), a new row (`new`), a page beside (`split`), tab search (`tabs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarMode {
    Here,
    New,
    Split,
    Tabs,
}

/// Where a window's bar has its field while it is not closed (`Session::bars`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    /// The overlay panel at the top of the page.
    Overlay,
    /// The search capsule of the start page in this tab (`Session::capsules`).
    InPage(TabId),
}

impl Placement {
    /// 0.6.6's `for_mode`: tab search is always the overlay (Chrome's popover; the start page's
    /// capsule is for addresses), any other mode the capsule of `start`, the start page shown.
    pub fn for_mode(mode: BarMode, start: Option<TabId>) -> Self {
        match (mode, start) {
            (BarMode::Tabs, _) | (_, None) => Placement::Overlay,
            (_, Some(tab)) => Placement::InPage(tab),
        }
    }
}

pub(crate) fn apply(state: &mut State, action: Action, fx: &mut Vec<Effect>) -> Option<()> {
    match action {
        Action::OpenCommandBar { window, mode } => {
            state.session.windows.get(&window)?;
            // the selected row's tab, while it shows the start page and its capsule is known
            let session = &state.session;
            let start = shown_tab(state, window).filter(|tab| {
                session.capsules.contains_key(tab)
                    && session
                        .tabs
                        .get(tab)
                        .is_some_and(|t| is_start_page(&t.page.url))
            });
            let at = Placement::for_mode(mode, start);
            state.session.bars.insert(window, at);
            step(state, window, Surface::CommandBar, SurfaceEvent::Open, fx);
        }
        Action::StartCapsule { tab, capsule } => {
            state.session.tabs.get(&tab)?;
            state.session.capsules.insert(tab, capsule);
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reduce;
    use crate::state::{ContainerId, Holder, NEW_TAB, Node, Page, Tab, WindowId};
    use crate::surface::Phase;
    use crate::video::Rect;

    const W: WindowId = WindowId(1);
    const T: TabId = TabId(7);
    const BOX: Rect = Rect {
        x: 361.0,
        y: 420.0,
        w: 479.0,
        h: 43.0,
    };

    /// Window `W` shows a Space whose selected row's tab `T` shows `url`.
    fn showing(url: &str) -> State {
        let mut s = State::default();
        let space = s.saved.spaces[0].id;
        let page = Page {
            url: url.into(),
            title: String::new(),
        };
        let row = s.saved.add_page(page.clone());
        let sp = s.saved.space_mut(space).unwrap();
        sp.tabs.push(Node::Row(row));
        sp.active = Some(row);
        let tab = Tab::new(Holder::Row(row), W, page, ContainerId::default());
        s.session.tabs.insert(T, tab);
        s.session.windows.insert(W, space);
        s
    }

    fn capsule(s: &mut State) {
        reduce(
            s,
            Action::StartCapsule {
                tab: T,
                capsule: BOX,
            },
        );
    }

    fn open(s: &mut State, mode: BarMode) {
        reduce(s, Action::OpenCommandBar { window: W, mode });
    }

    #[test]
    fn the_bar_sits_in_the_start_page_capsule_except_for_tab_search() {
        use BarMode::{Here, New, Split, Tabs};
        let start = "chrome://wubble-start/";
        let web = "https://a.test/";
        // (mode, the selected page, its capsule reported, where the field goes)
        let cases = [
            (Here, start, true, Placement::InPage(T)),
            (New, start, true, Placement::InPage(T)),
            (Split, start, true, Placement::InPage(T)),
            (Tabs, start, true, Placement::Overlay),
            (Here, NEW_TAB, true, Placement::InPage(T)),
            (Tabs, NEW_TAB, true, Placement::Overlay),
            (Here, web, true, Placement::Overlay),
            (New, web, true, Placement::Overlay),
            (Split, web, true, Placement::Overlay),
            (Tabs, web, true, Placement::Overlay),
            // no capsule yet (the page has not laid out): the overlay
            (Here, start, false, Placement::Overlay),
            (New, start, false, Placement::Overlay),
            (Here, "chrome://wubble-settings/", true, Placement::Overlay),
            (
                Here,
                "https://a.test/?chrome://wubble-start/",
                true,
                Placement::Overlay,
            ),
        ];
        for (mode, url, reported, at) in cases {
            let mut s = showing(url);
            if reported {
                capsule(&mut s);
            }
            open(&mut s, mode);
            let case = format!("{mode:?} on {url}, capsule {reported}");
            assert_eq!(s.session.bars.get(&W), Some(&at), "{case}");
            let phase = s.session.surfaces[&W].get(&Surface::CommandBar);
            assert_eq!(phase, Some(&Phase::Opening), "{case}");
        }
    }

    #[test]
    fn the_capsule_is_kept_by_its_tab_until_it_closes() {
        let mut s = showing("chrome://wubble-start/");
        capsule(&mut s);
        assert_eq!(s.session.capsules.get(&T), Some(&BOX));
        // a tab the store does not know reports nothing
        let other = Action::StartCapsule {
            tab: TabId(99),
            capsule: BOX,
        };
        reduce(&mut s, other);
        assert!(!s.session.capsules.contains_key(&TabId(99)));
        reduce(&mut s, Action::TabClosed { tab: T });
        assert!(s.session.capsules.is_empty());
    }

    #[test]
    fn the_place_lives_while_the_bar_does() {
        let mut s = showing("chrome://wubble-start/");
        capsule(&mut s);
        open(&mut s, BarMode::Here);
        // a key choosing another mode on the open bar places it again: tab search goes to the top
        open(&mut s, BarMode::Tabs);
        assert_eq!(s.session.bars.get(&W), Some(&Placement::Overlay));
        open(&mut s, BarMode::Here);
        assert_eq!(s.session.bars.get(&W), Some(&Placement::InPage(T)));
        let surface = |event| Action::Surface {
            window: W,
            surface: Surface::CommandBar,
            event,
        };
        reduce(&mut s, surface(SurfaceEvent::Presented));
        reduce(&mut s, surface(SurfaceEvent::Close));
        // still in the capsule while it leaves
        assert_eq!(s.session.bars.get(&W), Some(&Placement::InPage(T)));
        reduce(&mut s, surface(SurfaceEvent::Closed));
        assert!(s.session.bars.is_empty());
        // a window that is not the store's opens nothing
        reduce(
            &mut s,
            Action::OpenCommandBar {
                window: WindowId(9),
                mode: BarMode::Here,
            },
        );
        assert!(s.session.bars.is_empty());
        open(&mut s, BarMode::Here);
        reduce(&mut s, Action::WindowClosed { window: W });
        assert!(s.session.bars.is_empty() && s.session.capsules.is_empty());
    }

    #[test]
    fn a_window_showing_no_tab_opens_the_overlay() {
        let mut s = showing("chrome://wubble-start/");
        capsule(&mut s);
        let space = s.session.windows[&W];
        s.saved.space_mut(space).unwrap().active = None;
        open(&mut s, BarMode::Here);
        assert_eq!(s.session.bars.get(&W), Some(&Placement::Overlay));
    }
}
