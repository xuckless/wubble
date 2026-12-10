//! Find in page: the bar over the selected page's top right corner (`Surface::Find`) and the search Chromium runs for it
//! (`FindTabHelper`, which counts the matches and reports them as they are scoped).
//!
//! One [`Finding`] per window while its bar shows: the page it searches, the text, and what the page last reported.
//! The shell draws it; the host runs [`Effect::FindStart`] and [`Effect::FindStop`] and reports the counts
//! (`Action::FindResult`). Chrome's own find bar never shows in a hosted window (`IDC_FIND` is a page tool).
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-engine/src/find.rs and crates/wubble-ui/ui/components/
//! find-bar.slint, the owner's own): the same keys (Enter steps on, Shift+Enter back, Escape closes), the count as
//! "n of m", a query that finds nothing. Chromium's own bar (find_bar_view.cc) loses the highlights as the page
//! navigates, and so does this one: the bar leaves with the document it searched. A shut bar opens on the page's last
//! search (Ctrl+F, or the next match key), which `Tools::find_last` keeps.

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::pagetools::selected;
use crate::reduce::step;
use crate::state::{State, TabId, WindowId};
use crate::surface::{Phase, Surface, SurfaceEvent};

/// A window's find bar and its search.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Finding {
    /// The page searched.
    pub tab: TabId,
    pub query: String,
    /// The page's last report: the matches, the active one's number (from 1), and whether every frame has been
    /// scoped. All 0 while the query is empty or before the first report.
    pub count: u32,
    pub active: u32,
    pub done: bool,
    /// How often the key asked for the bar: a bar already open takes the focus again, query selected, when it grows.
    pub asked: u32,
}

impl Finding {
    /// A finished search that found nothing.
    pub fn none(&self) -> bool {
        self.done && self.count == 0 && !self.query.is_empty()
    }
}

/// What a find key asks of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    /// Ctrl+F: the bar, or its field again.
    Open,
    /// Ctrl+G, F3 (forward) and Ctrl+Shift+G, Shift+F3: the next or previous match; the bar opens if it was shut.
    Step { forward: bool },
}

fn shown(state: &State, window: WindowId) -> bool {
    let phase = state
        .session
        .surfaces
        .get(&window)
        .and_then(|s| s.get(&Surface::Find));
    matches!(phase, Some(Phase::Opening | Phase::Open))
}

/// A key of the find bar (a page tool).
pub(crate) fn ask(
    state: &mut State,
    window: WindowId,
    ask: Ask,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let tab = selected(state, window)?;
    // a page of the web: Chrome's own pages and the start page have no find either way, but a search of a tab with no
    // document is no use
    state.session.tabs.get(&tab)?;
    if shown(state, window) {
        match ask {
            Ask::Open => {
                let find = state.session.pagetools.finds.get_mut(&window)?;
                find.asked += 1;
                fx.push(Effect::FindFocus { window });
            }
            Ask::Step { forward } => stepped(state, window, forward, fx)?,
        }
        return Some(());
    }
    // a shut bar opens on the page's last search (the next match key with none does nothing)
    let last = state.session.pagetools.find_last.get(&tab).cloned();
    if last.is_none() && ask != Ask::Open {
        return None;
    }
    let query = last.unwrap_or_default();
    let forward = ask != Ask::Step { forward: false };
    let text = query.clone();
    let finding = Finding {
        tab,
        query,
        ..Finding::default()
    };
    state.session.pagetools.finds.insert(window, finding);
    step(state, window, Surface::Find, SurfaceEvent::Open, fx);
    if !text.is_empty() {
        fx.push(Effect::FindStart { tab, text, forward });
    }
    Some(())
}

/// The bar's field changed: a search of the new text from the top (nothing, for an empty one).
pub(crate) fn query(
    state: &mut State,
    window: WindowId,
    query: String,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let find = state.session.pagetools.finds.get_mut(&window)?;
    let tab = find.tab;
    (find.query != query).then_some(())?;
    find.query.clone_from(&query);
    (find.count, find.active, find.done) = (0, 0, false);
    if !query.is_empty() {
        state.session.pagetools.find_last.insert(tab, query.clone());
    }
    fx.push(if query.is_empty() {
        Effect::FindStop { tab, clear: true }
    } else {
        Effect::FindStart {
            tab,
            text: query,
            forward: true,
        }
    });
    Some(())
}

/// To the next (`forward`) or the previous match of the text; Chromium continues the search it has.
pub(crate) fn stepped(
    state: &mut State,
    window: WindowId,
    forward: bool,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let find = state.session.pagetools.finds.get(&window)?;
    (!find.query.is_empty()).then_some(())?;
    fx.push(Effect::FindStart {
        tab: find.tab,
        text: find.query.clone(),
        forward,
    });
    Some(())
}

/// The bar leaves (Escape, its button): the page keeps the match selected.
pub(crate) fn close(state: &mut State, window: WindowId, fx: &mut Vec<Effect>) -> Option<()> {
    let find = state.session.pagetools.finds.remove(&window)?;
    fx.push(Effect::FindStop {
        tab: find.tab,
        clear: false,
    });
    step(state, window, Surface::Find, SurfaceEvent::Close, fx);
    Some(())
}

/// `tab`'s page reported its matches; a report for a search the bar no longer holds (a stale one) changes nothing.
pub(crate) fn result(
    state: &mut State,
    tab: TabId,
    count: u32,
    active: u32,
    done: bool,
) -> Option<()> {
    let finds = &mut state.session.pagetools.finds;
    let find = finds.values_mut().find(|f| f.tab == tab)?;
    (!find.query.is_empty()).then_some(())?;
    // an interim report without an active match (0) keeps the one shown: Chromium sends the ordinal with the match itself
    let active = if active == 0 && count > 0 {
        find.active
    } else {
        active
    };
    (find.count, find.active, find.done) = (count, active, done);
    Some(())
}

/// A new document in `tab`: the search of the old one is over.
pub(crate) fn page_started(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    let at = (state.session.pagetools.finds.iter()).find(|(_, f)| f.tab == tab);
    if let Some(window) = at.map(|(w, _)| *w) {
        close(state, window, fx);
    }
}

/// After every action: a bar whose page is not its window's selected one, or is gone, leaves, and the page it
/// searched loses its highlights.
pub(crate) fn settle(state: &mut State, fx: &mut Vec<Effect>) {
    let strays: Vec<WindowId> = (state.session.pagetools.finds.iter())
        .filter(|(w, f)| {
            !state.session.tabs.contains_key(&f.tab) || selected(state, **w) != Some(f.tab)
        })
        .map(|(w, _)| *w)
        .collect();
    for window in strays {
        if let Some(find) = state.session.pagetools.finds.remove(&window) {
            fx.push(Effect::FindStop {
                tab: find.tab,
                clear: true,
            });
            step(state, window, Surface::Find, SurfaceEvent::Close, fx);
        }
    }
    // what a gone page searched for goes with it
    let tabs = &state.session.tabs;
    state
        .session
        .pagetools
        .find_last
        .retain(|t, _| tabs.contains_key(t));
    // a window gone with its bar
    let windows = &state.session.windows;
    state
        .session
        .pagetools
        .finds
        .retain(|w, _| windows.contains_key(w));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::pagetools::Tool;
    use crate::reduce::reduce;
    use crate::state::{Holder, Node, Page, Place, SpaceId, Tab};
    use crate::surface::Step;

    const W: WindowId = WindowId(1);
    const S1: SpaceId = SpaceId(1);
    const T1: TabId = TabId(101);
    const T2: TabId = TabId(102);

    /// Window `W` shows space 1 with two live rows, the first selected.
    fn world() -> State {
        let mut s = State::default();
        for (n, url) in [(1, "https://a.test/"), (2, "https://b.test/")] {
            let page = Page {
                url: url.into(),
                title: String::new(),
            };
            let row = s.saved.add_page(page.clone());
            let list = s.saved.list_mut(&Place::Tabs(S1)).unwrap();
            list.push(Node::Row(row));
            let tab = Tab::new(Holder::Row(row), W, page, Default::default());
            s.session.tabs.insert(TabId(100 + n), tab);
            if n == 1 {
                s.saved.space_mut(S1).unwrap().active = Some(row);
            }
        }
        s.session.windows.insert(W, S1);
        s
    }

    fn tool(tool: Tool) -> A {
        A::PageTool {
            window: W,
            tool,
            now: 1_000,
        }
    }

    fn typed(query: &str) -> A {
        A::FindQuery {
            window: W,
            query: query.into(),
        }
    }

    fn start(text: &str, forward: bool) -> Effect {
        Effect::FindStart {
            tab: T1,
            text: text.into(),
            forward,
        }
    }

    fn overlay(step: Step) -> Effect {
        Effect::Overlay {
            window: W,
            surface: Surface::Find,
            step,
        }
    }

    fn found(s: &State) -> &Finding {
        &s.session.pagetools.finds[&W]
    }

    #[test]
    fn the_key_opens_the_bar_and_asking_again_takes_the_focus() {
        let mut s = world();
        assert_eq!(reduce(&mut s, tool(Tool::Find)), [overlay(Step::Show)]);
        assert_eq!((found(&s).tab, found(&s).query.as_str()), (T1, ""));
        let fx = reduce(&mut s, tool(Tool::Find));
        assert_eq!(fx, [Effect::FindFocus { window: W }]);
        assert_eq!(found(&s).asked, 1);
    }

    #[test]
    fn a_shut_bar_opens_on_the_last_search() {
        let mut s = world();
        assert!(reduce(&mut s, tool(Tool::FindNext)).is_empty());
        assert!(
            s.session.pagetools.finds.is_empty(),
            "no search to go on with"
        );
        reduce(&mut s, tool(Tool::Find));
        reduce(&mut s, typed("cat"));
        reduce(&mut s, A::FindClose { window: W });
        assert_eq!(
            reduce(&mut s, tool(Tool::Find)),
            [overlay(Step::Show), start("cat", true)]
        );
        assert_eq!(found(&s).query, "cat");
        reduce(&mut s, A::FindClose { window: W });
        let fx = reduce(&mut s, tool(Tool::FindPrevious));
        assert_eq!(fx, [overlay(Step::Show), start("cat", false)]);
    }

    #[test]
    fn typing_searches_from_the_top_and_an_empty_field_stops() {
        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        assert_eq!(reduce(&mut s, typed("cat")), [start("cat", true)]);
        assert!(reduce(&mut s, typed("cat")).is_empty());
        let stop = Effect::FindStop {
            tab: T1,
            clear: true,
        };
        assert_eq!(reduce(&mut s, typed("")), [stop]);
    }

    #[test]
    fn the_page_reports_and_stale_reports_change_nothing() {
        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        let result = |tab, count, active, done| A::FindResult {
            tab,
            count,
            active,
            done,
        };
        reduce(&mut s, result(T1, 3, 1, false)); // before any text
        assert_eq!(found(&s).count, 0);
        reduce(&mut s, typed("cat"));
        reduce(&mut s, result(T1, 3, 1, false));
        assert_eq!((found(&s).count, found(&s).active), (3, 1));
        assert!(!found(&s).none());
        reduce(&mut s, result(T1, 5, 0, false));
        assert_eq!(
            (found(&s).count, found(&s).active),
            (5, 1),
            "no ordinal keeps the shown one"
        );
        reduce(&mut s, result(T1, 3, 1, false));
        reduce(&mut s, result(T2, 9, 9, true));
        assert_eq!(found(&s).count, 3);
        reduce(&mut s, result(T1, 0, 0, true));
        assert!(found(&s).none());
        reduce(&mut s, typed("dog"));
        assert!(!found(&s).none(), "a new search has not finished");
    }

    #[test]
    fn steps_go_through_chromium() {
        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        reduce(&mut s, typed("cat"));
        let back = A::FindStep {
            window: W,
            forward: false,
        };
        assert_eq!(reduce(&mut s, back), [start("cat", false)]);
        assert_eq!(reduce(&mut s, tool(Tool::FindNext)), [start("cat", true)]);
        assert_eq!(
            reduce(&mut s, tool(Tool::FindPrevious)),
            [start("cat", false)]
        );
    }

    #[test]
    fn closing_keeps_the_selection_and_forgets_the_search() {
        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        reduce(&mut s, typed("cat"));
        step(
            &mut s,
            W,
            Surface::Find,
            SurfaceEvent::Presented,
            &mut vec![],
        );
        let fx = reduce(&mut s, A::FindClose { window: W });
        let stop = Effect::FindStop {
            tab: T1,
            clear: false,
        };
        assert_eq!(fx, [stop, overlay(Step::ClearGlass)]);
        assert!(s.session.pagetools.finds.is_empty());
        assert!(reduce(&mut s, A::FindClose { window: W }).is_empty());
    }

    #[test]
    fn the_bar_leaves_with_its_page() {
        let stop = Effect::FindStop {
            tab: T1,
            clear: true,
        };
        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        reduce(&mut s, typed("cat"));
        let row = match s.session.tabs[&T2].holder {
            Holder::Row(r) => r,
            _ => unreachable!(),
        };
        s.saved.space_mut(S1).unwrap().active = Some(row);
        let fx = reduce(&mut s, A::PageLoaded { tab: T2 });
        assert!(fx.contains(&stop), "another page was selected: {fx:?}");
        assert!(s.session.pagetools.finds.is_empty());

        let mut s = world();
        reduce(&mut s, tool(Tool::Find));
        reduce(&mut s, typed("cat"));
        let fx = reduce(&mut s, A::PageStarted { tab: T1 });
        assert!(fx.iter().any(|e| matches!(e, Effect::FindStop { .. })));
        assert!(s.session.pagetools.finds.is_empty());
    }
}
