//! DevTools docked beside the page: wubble 0.6.6's dock (`crates/wubble-core/src/devtools.rs` there), on Chrome's own
//! docking. Chrome docks a tab's DevTools in a window wubble draws (engine/patches/devtools-pane.patch) and the host
//! reports it (`Action::DevTools`); the tabs whose DevTools is docked are the store's rows. The window's pane, the one the
//! extension panels use (extpanel.rs, shell/src/browser/ext-panel.tsx), shows the DevTools of the tab the window shows,
//! on the split's seam: its width is the store's (`Saved::devtools_width`, 0.6.6's range), set by the seam and by
//! Ctrl+Alt+Shift+Left/Right. The pane's buttons close DevTools or undock it into Chrome's own window: the row goes at
//! once and Chrome is told ([`Effect::LeaveDevTools`]), so a pane Chrome forgets to report cannot stay on screen.

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::boosting::shown_tab;
use crate::state::{DEVTOOLS_MAX, DEVTOOLS_MIN, DEVTOOLS_STEP, State, WindowId};

/// What the window's DevTools pane asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// The seam settled at `width` px.
    Width(u32),
    /// Ctrl+Alt+Shift+Left: a step wider.
    Wider,
    /// Ctrl+Alt+Shift+Right: a step narrower.
    Narrower,
    /// The pane's close button, or its seam pulled shut.
    Close,
    /// The pane's undock button: DevTools moves to a window of its own.
    Undock,
}

/// How DevTools leaves the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leave {
    Close,
    Undock,
}

/// `None`: nothing changed (no window, or its page has no DevTools docked).
pub fn apply(
    state: &mut State,
    window: WindowId,
    event: Event,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let tab = shown_tab(state, window).filter(|t| state.session.devtools.contains(t))?;
    let width = state.saved.devtools_width;
    let (width, leave) = match event {
        Event::Width(w) => (w, None),
        Event::Wider => (width.saturating_add(DEVTOOLS_STEP), None),
        Event::Narrower => (width.saturating_sub(DEVTOOLS_STEP), None),
        Event::Close => (width, Some(Leave::Close)),
        Event::Undock => (width, Some(Leave::Undock)),
    };
    if let Some(leave) = leave {
        state.session.devtools.remove(&tab);
        fx.push(Effect::LeaveDevTools { tab, leave });
        return Some(());
    }
    let width = width.clamp(DEVTOOLS_MIN, DEVTOOLS_MAX);
    (width != state.saved.devtools_width).then(|| state.saved.devtools_width = width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::reduce::reduce;
    use crate::state::{
        ContainerId, DEVTOOLS_DEFAULT, Holder, Node, Page, Place, SpaceId, Tab, TabId,
    };

    const W: WindowId = WindowId(1);
    const T: TabId = TabId(7);

    /// A window showing tab `T` in its space's selected row (as boosting.rs's tests).
    fn showing() -> State {
        let mut s = State::default();
        let space = SpaceId(1);
        let page = Page {
            url: "https://a.test/".into(),
            title: String::new(),
        };
        let row = s.saved.add_page(page.clone());
        let tabs = s.saved.list_mut(&Place::Tabs(space)).unwrap();
        tabs.push(Node::Row(row));
        s.saved.space_mut(space).unwrap().active = Some(row);
        let tab = Tab::new(Holder::Row(row), W, page, ContainerId::default());
        s.session.tabs.insert(T, tab);
        s.session.windows.insert(W, space);
        s
    }

    fn docked(s: &mut State, tab: TabId, docked: bool) -> Vec<Effect> {
        reduce(s, A::DevTools { tab, docked })
    }

    fn pane(s: &mut State, event: Event) -> Vec<Effect> {
        reduce(s, A::DockPane { window: W, event })
    }

    #[test]
    fn the_rows_follow_chromes_reports_and_the_tabs() {
        let mut s = showing();
        assert_eq!(docked(&mut s, T, true), []);
        assert!(s.session.devtools.contains(&T));
        // the same report again changes nothing; Chrome's going report drops it
        docked(&mut s, T, true);
        docked(&mut s, T, false);
        assert!(s.session.devtools.is_empty());
        // a tab the store does not know of has no row
        docked(&mut s, TabId(99), true);
        assert!(s.session.devtools.is_empty());
        // its tab closing, or its window, takes it
        docked(&mut s, T, true);
        reduce(&mut s, A::TabClosed { tab: T });
        assert!(s.session.devtools.is_empty());
        let mut s = showing();
        docked(&mut s, T, true);
        reduce(&mut s, A::WindowClosed { window: W });
        assert!(s.session.devtools.is_empty());
    }

    #[test]
    fn the_buttons_drop_the_row_and_tell_chrome() {
        for (event, leave) in [(Event::Close, Leave::Close), (Event::Undock, Leave::Undock)] {
            let mut s = showing();
            // nothing docked: nothing to leave
            assert_eq!(pane(&mut s, event), [], "{event:?}");
            docked(&mut s, T, true);
            assert_eq!(
                pane(&mut s, event),
                [Effect::LeaveDevTools { tab: T, leave }],
                "{event:?}"
            );
            assert!(s.session.devtools.is_empty(), "{event:?}");
            // Chrome's report of it going is nothing new
            assert_eq!(docked(&mut s, T, false), [], "{event:?}");
        }
    }

    #[test]
    fn the_width_is_clamped_stepped_and_kept() {
        let mut s = showing();
        assert_eq!(s.saved.devtools_width, DEVTOOLS_DEFAULT);
        // no DevTools on the shown page: the seam and keys change nothing
        pane(&mut s, Event::Wider);
        assert_eq!(s.saved.devtools_width, DEVTOOLS_DEFAULT);
        docked(&mut s, T, true);
        let cases = [
            ("seam", Event::Width(500), 500),
            ("wider", Event::Wider, 500 + DEVTOOLS_STEP),
            ("narrower", Event::Narrower, 500),
            ("too narrow", Event::Width(10), DEVTOOLS_MIN),
            ("narrower at the least", Event::Narrower, DEVTOOLS_MIN),
            ("too wide", Event::Width(5000), DEVTOOLS_MAX),
            ("wider at the most", Event::Wider, DEVTOOLS_MAX),
        ];
        for (name, event, want) in cases {
            pane(&mut s, event);
            assert_eq!(s.saved.devtools_width, want, "{name}");
        }
        // the next DevTools opens at it
        pane(&mut s, Event::Close);
        docked(&mut s, T, true);
        assert_eq!(s.saved.devtools_width, DEVTOOLS_MAX);
    }
}
