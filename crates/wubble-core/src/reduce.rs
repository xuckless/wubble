//! The one reducer: every transition of the store is an arm of [`apply`]. Add behavior as an arm
//! (or a row of a table it reads), never as state beside it.
//!
// Ported from the design, xuckless/the-wallpaper-project `src/wubble/browser/model.ts` (`act`: closing
// selects the row below, closing the last opens a start page, closed-tab undo, `open`, `splitWith`,
// `openBeside`, `splitNext`, `unsplit`), the owner's own; and from Zen (MPL-2.0):
// `src/zen/spaces/ZenSpaceManager.mjs` (`reorderWorkspace` ignores a bad position, `removeWorkspace`
// closes the space's tabs, `moveTabsToWorkspace`, selecting a tab selects its space),
// `src/zen/tabs/ZenPinnedTabManager.mjs` (closing a pinned tab unloads it, reset to the pinned URL,
// `canEssentialBeAdded`), `src/zen/folders/ZenFolders.mjs` (`canDropElement`, deleting a folder closes
// its tabs), `src/zen/glance/ZenGlanceManager.mjs` and its tests (a glance is a tab of its own, closing
// it reselects its parent, expanding puts it after its parent or first among the unpinned tabs),
// `src/zen/little-window/ZenLittleWindow.sys.mjs` (`openInSpace`, new tabs of a little window stay in
// it), `src/zen/space-routing/ZenSpaceRoutingManager.sys.mjs` (`onBeforeAddTab`: a route to a missing
// space does nothing).

use std::collections::BTreeMap;

mod closed;
mod drag;
mod tabs;

use crate::action::{Action, Effect, Host, ImportReport, OpenMode, Shortcut, Transition};
use crate::arc::{Bookmark, ImportedSpace};
use crate::archive::{Archived, MAX_ARCHIVED};
use crate::autofill;
use crate::autoscroll;
use crate::boosting;
use crate::devtools;
use crate::extpanel;
use crate::harness::Moment;
use crate::media::downloader;
use crate::notices;
use crate::offers;
use crate::routing::Route;
use crate::sitesound::MuteEvent;
use crate::sleep::Liveness;
use crate::split::Split;
use crate::state::{
    AGENT_SPACE, Ask, Asking, Closed, ContainerId, Folder, Holder, ItemId, MAX_ESSENTIALS,
    MAX_FOLDER_DEPTH, NEW_TAB, Node, Page, Peek, Place, RequestId, SETUP, SIDEBAR_MAX, SIDEBAR_MIN,
    SidebarMode, Space, SpaceId, State, Tab, TabId, WindowId, default_space, is_start_page,
};
use crate::surface::{LAYERS, Phase, Surface, SurfaceEvent, transition};
use crate::tabdrag::Side;
use crate::tabmenu::Run;
use crate::video::{
    self, Fold, Over, Slot, StripMenu, Ui, VideoCmd, VideoEffect, VideoInput, VideoState,
};

/// Applies `action` and returns what Chrome must do, in order: the action's effects, then what
/// `boosting::follow` keeps in line (editors, page scripts, SponsorBlock), then
/// `StampRow` for each tab that shows another row than before, then `OrderTabs` for each window
/// whose strip order changed, then `Hosting` when the host hosts otherwise than the setting says,
/// then `Persist` when the saved document changed (beyond a tab's title).
pub fn reduce(state: &mut State, action: Action) -> Vec<Effect> {
    let mut saved = state.saved.clone();
    let strips = strips(state);
    let rows = rows(state);
    let updated = matches!(action, Action::TabUpdated { .. });
    let mut fx = Vec::new();
    apply(state, action, &mut fx);
    boosting::follow(state, &saved, &mut fx);
    crate::theme::follow(state, &mut fx);
    crate::pagetools::settle(state, &mut fx);
    crate::find::settle(state, &mut fx);
    crate::prompts::settle(state, &mut fx);
    // A tab's new title alone is not worth a write (a page may tick it every second): the next
    // write takes it, and the host writes once more as the profile goes.
    if updated {
        for (row, page) in &mut saved.rows {
            if let Some(now) = state.saved.rows.get(row).filter(|now| now.url == page.url) {
                page.title.clone_from(&now.title);
            }
        }
    }
    for (tab, row) in self::rows(state) {
        if rows.get(&tab) != Some(&row) {
            fx.push(Effect::StampRow { tab, row });
        }
    }
    for (window, tabs) in self::strips(state) {
        // Chrome moves each listed tab into its window.
        for tab in &tabs {
            if let Some(t) = state.session.tabs.get_mut(tab) {
                t.window = window;
            }
        }
        if strips.get(&window).map_or(&[][..], Vec::as_slice) != tabs.as_slice() {
            fx.push(Effect::OrderTabs { window, tabs });
        }
    }
    let on = state.saved.agents.host;
    // An ask outlives not its window, nor an agent's hosting.
    let (asks, gone) = std::mem::take(&mut state.session.asks)
        .into_iter()
        .partition(|a| (on || !a.asking.agent()) && state.session.windows.contains_key(&a.window));
    state.session.asks = asks;
    for Ask {
        ask,
        window,
        asking,
        ..
    } in gone
    {
        fx.push(match asking {
            Asking::Page(_) => Effect::AnswerSheet { ask, allow: false },
            _ => Effect::AnswerAgent {
                ask,
                allow: false,
                login: None,
            },
        });
        close_sheet(state, window, &mut fx);
    }
    state.session.touch = crate::touch::is_touch(state.saved.appearance.touch, state.session.input);
    hidden_sidebar(state, &mut fx);
    autofill::settle(state, &mut fx);
    if std::mem::replace(&mut state.session.hosting, on) != on {
        fx.push(Effect::Hosting { on });
        // a start with hosting already on (the setting changing asked above): wubble's own entries
        // kept current
        if on && !fx.iter().any(|e| matches!(e, Effect::McpApps { .. })) {
            mcp_apps(state, Moment::Resume, None, &mut fx);
        }
    }
    state.session.media.view = downloader::view(state);
    if state.saved != saved {
        fx.push(Effect::Persist);
    }
    // A private store runs nothing its profile's store owns (`private.rs`).
    if state.private {
        fx.retain(|e| !crate::private::parents(e));
    }
    fx
}

/// One `Effect::McpApps`: the agent apps' files brought to `moment` (all of them, or `only` one).
fn mcp_apps(state: &State, moment: Moment, only: Option<String>, fx: &mut Vec<Effect>) {
    let apps = &state.saved.mcp_apps;
    fx.push(Effect::McpApps {
        moment,
        only,
        added: apps.added.clone(),
        left_out: apps.left_out.clone(),
    });
}

/// The hidden sidebar's surfaces live only while it is hidden: its button shows in every window
/// then, and its peek only when the window's left edge asks for it; any other mode closes both.
fn hidden_sidebar(state: &mut State, fx: &mut Vec<Effect>) {
    let hidden = state.saved.sidebar.mode == SidebarMode::Hidden;
    let windows: Vec<WindowId> = state.session.windows.keys().copied().collect();
    for window in windows {
        for surface in [Surface::SidebarButton, Surface::SidebarPeek] {
            let phase = state
                .session
                .surfaces
                .get(&window)
                .and_then(|s| s.get(&surface));
            let shown = matches!(phase, Some(Phase::Opening | Phase::Open));
            let event = match (hidden, shown, surface) {
                (true, false, Surface::SidebarButton) => SurfaceEvent::Open,
                (false, true, _) => SurfaceEvent::Close,
                _ => continue,
            };
            step(state, window, surface, event, fx);
        }
    }
}

/// Each window's strip: the live tabs of its space in sidebar order. A space shown by two
/// windows (more windows than spaces) has its tabs in the first.
fn strips(state: &State) -> BTreeMap<WindowId, Vec<TabId>> {
    let mut seen = Vec::new();
    let mut out = BTreeMap::new();
    for (&window, &space) in &state.session.windows {
        let rows = if seen.contains(&space) {
            Vec::new()
        } else {
            state.saved.visible(space)
        };
        seen.push(space);
        let tabs = rows
            .iter()
            .filter_map(|r| state.session.tab_of(Holder::Row(*r)));
        out.insert(window, tabs.collect());
    }
    out
}

/// The row each live tab shows.
fn rows(state: &State) -> BTreeMap<TabId, ItemId> {
    let tabs = state.session.tabs.iter();
    tabs.filter_map(|(&tab, t)| match t.holder {
        Holder::Row(row) => Some((tab, row)),
        Holder::Peek | Holder::LittleWindow => None,
    })
    .collect()
}

/// `None` is a rejected action: it changed nothing (or only what it owed, such as closing a tab
/// nobody waits for).
fn apply(state: &mut State, action: Action, fx: &mut Vec<Effect>) -> Option<()> {
    match action {
        Action::TabOpened {
            request,
            tab,
            window,
            page,
            container,
            opener,
            active,
            now,
            agent,
            little,
        } => {
            if state.session.tabs.contains_key(&tab) {
                return None;
            }
            let opener = opener.and_then(|o| state.session.tabs.get(&o));
            // A page an agent's tab opens is the agent's too.
            let agent_tab = agent || opener.is_some_and(|o| o.agent);
            let opener = opener.map(|o| o.holder);
            let holder = match request.map(|r| state.session.requests.remove(&r)) {
                Some(Some(Holder::Row(row)))
                    if state.saved.rows.contains_key(&row)
                        && state.session.tab_of(Holder::Row(row)).is_none() =>
                {
                    Holder::Row(row)
                }
                Some(Some(Holder::LittleWindow)) => Holder::LittleWindow,
                // Nobody waits for it any more (its row closed).
                Some(_) => {
                    fx.push(Effect::CloseTab { tab });
                    return None;
                }
                None if little || opener == Some(Holder::LittleWindow) => Holder::LittleWindow,
                // Helium opens its setup page at every launch until the setup is done, and session restore has
                // already brought the one of the last run back: the page is one row.
                None if page.url.starts_with(SETUP)
                    && state
                        .session
                        .tabs
                        .values()
                        .any(|t| t.page.url.starts_with(SETUP)) =>
                {
                    fx.push(Effect::CloseTab { tab });
                    return None;
                }
                None => {
                    // An agent session's tab is a row of the Agent space.
                    let agent = agent.then(|| agent_space(state));
                    let saved = &state.saved;
                    // Only a tab without an opener is routed (Arc's Air Traffic Control).
                    let routed = (opener.is_none() && agent.is_none())
                        .then(|| saved.route(&page.url))
                        .flatten();
                    let opener_row = match opener {
                        Some(Holder::Row(r)) => Some(r),
                        _ => None,
                    };
                    let opener_space = opener_row
                        .and_then(|r| saved.locate(Node::Row(r)))
                        .and_then(|(place, _)| saved.space_of(&place));
                    let shown = state.session.windows.get(&window).copied();
                    let space = agent
                        .or(routed)
                        .or(opener_space)
                        .or(shown)
                        .unwrap_or(saved.last_space);
                    let anchor = match routed {
                        Some(_) => None,
                        None => opener_row.or(saved.space(space)?.active),
                    };
                    // A background tab with no opener (the rest of a command line's URLs, Helium's setup page) goes
                    // to the end, so a batch keeps its order; each after the selected row would reverse it.
                    let index = match (opener_row, active) {
                        (None, false) => saved.space(space)?.tabs.len(),
                        _ => after(state, space, anchor),
                    };
                    Holder::Row(add_row(state, space, index, page.clone())?)
                }
            };
            let page = match holder {
                Holder::Row(row) => page.titled(state.saved.rows.get(&row)),
                _ => page,
            };
            let url = page.url.clone();
            let t = Tab {
                hidden_since: (!active).then_some(now),
                agent: agent_tab,
                ..Tab::new(holder, window, page, container)
            };
            bind(state, tab, t, fx);
            downloader::page(state, tab, None, &url, fx);
        }
        Action::TabRestored {
            tab,
            window,
            row,
            page,
            container,
        } => {
            if state.session.tabs.contains_key(&tab) {
                return None;
            }
            // The load's first tick archives before Chrome restores the tabs: the archive keeps the row.
            if state.saved.archived.iter().any(|a| a.row == row) {
                fx.push(Effect::CloseTab { tab });
                return None;
            }
            let free = state.saved.locate(Node::Row(row)).is_some()
                && state.session.tab_of(Holder::Row(row)).is_none();
            let row = match free {
                true => row,
                // Its row is gone: an unpinned row in the window's space.
                false => {
                    let space = state.session.windows.get(&window).copied();
                    let space = space.unwrap_or(state.saved.last_space);
                    let anchor = state.saved.space(space)?.active;
                    let index = after(state, space, anchor);
                    add_row(state, space, index, page.clone())?
                }
            };
            let page = page.titled(state.saved.rows.get(&row));
            // A lazy open in flight would make a second tab.
            let opening = Holder::Row(row);
            state.session.requests.retain(|_, h| *h != opening);
            if unpinned(state, row) {
                state.saved.rows.insert(row, page.clone());
            }
            let t = Tab::new(Holder::Row(row), window, page, container);
            bind(state, tab, t, fx);
        }
        Action::StartPage {
            tab,
            window,
            page,
            container,
            now,
        } => {
            let space = state.session.windows.get(&window).copied();
            let s = space.and_then(|s| state.saved.space(s));
            let selected = s
                .and_then(|s| s.active)
                .filter(|r| state.saved.rows.contains_key(r));
            let row = selected.or_else(|| state.saved.visible(s?.id).first().copied());
            let free = row.filter(|r| state.session.tab_of(Holder::Row(*r)).is_none());
            match free {
                Some(row) if is_start_page(&page.url) => {
                    activate(state, window, row, fx);
                    fx.push(Effect::CloseTab { tab });
                }
                _ => {
                    let opened = Action::TabOpened {
                        request: None,
                        tab,
                        window,
                        page,
                        container,
                        opener: None,
                        active: true,
                        now,
                        agent: false,
                        little: false,
                    };
                    apply(state, opened, fx)?
                }
            }
        }
        Action::PeekRestored { tab } => {
            if state.session.tabs.contains_key(&tab) {
                return None;
            }
            fx.push(Effect::CloseTab { tab });
        }
        Action::TabActivated { tab } => {
            let t = state.session.tabs.get(&tab)?;
            let window = t.window;
            // another page in front: the bubble of a link in the one before goes
            notices::unlink(state, window, |t| t != tab, fx);
            // and a row's drag out of the list ends with its ghost (a cancel reads no clock): BOTTOM
            // ends its drags, this is the store's own end should one be left
            drag::input(state, window, crate::tabdrag::Input::Cancel, 0, fx);
            // Another page shows now: the controls over the one before go.
            if state
                .session
                .strips
                .get(&window)
                .is_some_and(|s| s.tab != tab)
            {
                show_strip(state, window, None, fx);
            }
            let t = state.session.tabs.get(&tab)?;
            match (t.holder, t.window) {
                (Holder::Row(row), window) => _ = select(state, window, row, fx),
                // Chrome made the peek's page its active tab (an extension's tabs.update, the
                // page's window.focus(), its pick of the next tab): the page becomes the row it
                // would expand into, so it is never in the card and the window at once. Following
                // Chrome, rather than activating the parent again, never fights whoever asked.
                (Holder::Peek, window) => {
                    let beside = false;
                    apply(state, Action::ExpandPeek { window, beside }, fx)?
                }
                (Holder::LittleWindow, _) => {}
            }
        }
        Action::TabUpdated { tab, page } => {
            let t = state.session.tabs.get_mut(&tab)?;
            let page = page.titled(Some(&t.page));
            let before = std::mem::replace(&mut t.page, page.clone());
            let holder = t.holder;
            // a new page: its site's mute applies (sitesound.rs)
            if before.url != page.url {
                tabs::site_mute(state, tab, fx);
            }
            downloader::page(state, tab, Some(&before.url), &page.url, fx);
            let Holder::Row(row) = holder else {
                return None;
            };
            // An unpinned row reopens where its tab was; a pinned row keeps its home.
            if unpinned(state, row) {
                state.saved.rows.insert(row, page);
            }
        }
        Action::TabClosed { tab } => {
            forget_video(state, tab, fx);
            state.session.devtools.remove(&tab);
            state.session.capsules.remove(&tab);
            if let Some(window) = state.session.tabs.get(&tab).map(|t| t.window) {
                notices::unlink(state, window, |t| t == tab, fx);
            }
            downloader::tab_closed(state, tab);
            match state.session.tabs.remove(&tab)?.holder {
                Holder::Row(row) => close_row(state, row, None, fx)?,
                Holder::Peek => {
                    let peek = state.session.peek.take()?;
                    step(state, peek.window, Surface::Peek, SurfaceEvent::Close, fx);
                }
                Holder::LittleWindow => {}
            }
        }
        Action::TabMoved { tab, window } => {
            let space = *state.session.windows.get(&window)?;
            let t = state
                .session
                .tabs
                .get_mut(&tab)
                .filter(|t| t.window != window)?;
            t.window = window;
            let (Holder::Row(row), page) = (t.holder, t.page.clone()) else {
                return Some(());
            };
            if state.saved.visible(space).contains(&row) {
                return Some(());
            }
            rehome(state, row, page, space, fx)?;
        }
        Action::OpenFailed { request } => {
            // A row stays without a tab (selecting it opens it again).
            state.session.requests.remove(&request)?;
        }
        Action::TabShown { tab } => {
            let t = state.session.tabs.get_mut(&tab)?;
            t.hidden_since = None;
            t.liveness = Liveness::Awake;
        }
        Action::TabHidden { tab, now, wall } => {
            let t = state.session.tabs.get_mut(&tab)?;
            t.hidden_since.get_or_insert(now);
            let holder = t.holder;
            tabs::visited(state, holder, now, wall);
        }
        Action::TabBusy { tab, reason, on } => {
            let t = state.session.tabs.get_mut(&tab)?;
            if on {
                t.busy.insert(reason);
            } else {
                t.busy.remove(&reason);
            }
            if on && t.liveness == Liveness::Frozen {
                t.liveness = Liveness::Awake;
                fx.push(Effect::Unfreeze { tab });
            }
        }
        Action::Tick { now, wall } => {
            tabs::archive_tick(state, now, wall, fx);
            notices::tick(state, now, fx);
            offers::tick(state, now, fx);
            drag::tick(state, now, fx);
            let strips = &state.session.strips;
            let over: Vec<WindowId> = strips
                .iter()
                .filter(|(_, s)| video::expire(Some(**s), now).is_none())
                .map(|(w, _)| *w)
                .collect();
            for window in over {
                show_strip(state, window, None, fx);
            }
            let sleepers: Vec<_> = state.sleepers().collect();
            for (id, hidden, policy, liveness) in sleepers {
                let target = policy.target(now.saturating_sub(hidden));
                if target <= liveness {
                    continue;
                }
                state.session.tabs.get_mut(&id)?.liveness = target;
                fx.push(match target {
                    Liveness::Frozen => Effect::Freeze { tab: id },
                    _ => Effect::Discard { tab: id },
                });
            }
        }
        Action::WindowOpened { window } => {
            if state.session.windows.contains_key(&window) {
                return None;
            }
            let space = unshown(state, state.saved.last_space);
            let space = crate::private::own_space(state, space);
            state.session.windows.insert(window, space);
            fx.extend(
                state
                    .saved
                    .browse
                    .history_days
                    .map(|days| Effect::ExpireHistory { days }),
            );
        }
        Action::WindowClosed { window } => {
            // Its tabs, peek and surfaces go with it: no effects for a host view that is gone. A
            // little window shows no space: only its tabs go.
            state.session.tabs.retain(|_, t| t.window != window);
            let space = state.session.windows.remove(&window)?;
            crate::private::window_closed(state, space);
            state.session.surfaces.remove(&window);
            state.session.strips.remove(&window);
            state.session.notices.remove(&window);
            offers::window_closed(state, window, fx);
            state.session.autoscroll.remove(&window);
            state.session.panels.remove(&window);
            let tabs = &state.session.tabs;
            state.session.devtools.retain(|t| tabs.contains_key(t));
            state.session.swipes.remove(&window);
            state.session.menus.remove(&window);
            state.session.drags.remove(&window);
            state.session.bars.remove(&window);
            state.session.renaming.remove(&window);
            let tabs = &state.session.tabs;
            state.session.videos.retain(|t, _| tabs.contains_key(t));
            state.session.capsules.retain(|t, _| tabs.contains_key(t));
            if state.session.peek.is_some_and(|p| p.window == window) {
                state.session.peek = None;
            }
        }
        Action::WindowFocused { window } => {
            state.saved.last_space = *state.session.windows.get(&window)?;
        }

        // What a private store refuses (`private.rs`): its window is locked to its own Space (0.6.6's:
        // no switching, making, deleting, moving or containers), and it has no Boost editor (the
        // table is its profile's: decisions.md "Boosts").
        Action::ActivateSpace { .. }
        | Action::CreateSpace { .. }
        | Action::AddSpace
        | Action::DeleteSpace { .. }
        | Action::MoveSpace { .. }
        | Action::SetSpaceContainer { .. }
        | Action::NewBoost { .. }
        | Action::EditBoost { .. }
        | Action::ToggleBoost { .. }
            if state.private => {}
        Action::ActivateSpace { window, space } => {
            notices::dismiss(state, Some(window), fx);
            enter_space(state, window, space, fx)
        }
        Action::CreateSpace { window, container } => {
            let id = new_space(state, container);
            enter_space(state, window, id, fx);
        }
        Action::AddSpace => _ = new_space(state, ContainerId::default()),
        Action::DeleteSpace { space } => {
            let i = state.saved.spaces.iter().position(|s| s.id == space)?;
            if state.saved.spaces.len() < 2 {
                return None;
            }
            closed::remember_space(state, space);
            let s = &state.saved.spaces[i];
            let nodes = [s.pinned.as_slice(), s.tabs.as_slice()].concat();
            let rows = state.saved.flatten(&nodes);
            let folders = state.saved.folders_under(&nodes);
            let mut closing = Vec::new();
            close_tabs(state, &rows, &mut closing);
            let saved = &mut state.saved;
            rows.iter().for_each(|r| _ = saved.rows.remove(r));
            folders.iter().for_each(|f| _ = saved.folders.remove(f));
            saved.routes.retain(|r| r.space != space);
            saved.spaces.remove(i);
            if saved.last_space == space {
                saved.last_space = saved.spaces[0].id;
            }
            // more windows than spaces is legal, and several windows can show the deleted space:
            // every one of them is re-homed, or it would keep pointing at a space that is gone
            let showing: Vec<WindowId> = state
                .session
                .windows
                .iter()
                .filter(|(_, s)| **s == space)
                .map(|(w, _)| *w)
                .collect();
            let near = state.saved.spaces[i.min(state.saved.spaces.len() - 1)].id;
            for window in showing {
                enter_space(state, window, unshown(state, near), fx);
            }
            fx.extend(closing);
        }
        Action::MoveSpace { space, index } => {
            let spaces = &mut state.saved.spaces;
            let i = spaces.iter().position(|s| s.id == space)?;
            if index >= spaces.len() {
                return None;
            }
            let s = spaces.remove(i);
            spaces.insert(index, s);
        }
        Action::RenameSpace { space, name } => {
            // a blank name keeps the old one (Settings' field lets go of an emptied name)
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            state.saved.space_mut(space)?.name = name.to_string();
        }
        Action::SetSpaceIcon { space, icon } => state.saved.space_mut(space)?.icon = icon,
        Action::SetSpaceTheme { space, mut theme } => {
            // the dyes follow the accent (dye.rs): the shell sends the accent, never a blend of its own
            if let Some(dye) = crate::dye::dye(&theme.accent) {
                theme.dye = dye;
            }
            state.saved.space_mut(space)?.theme = theme.shaded();
        }
        Action::EditSpaceTheme { space, edit } => {
            let theme = &mut state.saved.space_mut(space)?.theme;
            *theme = theme.clone().edited(edit)?;
        }
        Action::SetSpaceContainer { space, container } => {
            let s = state.saved.space_mut(space)?;
            s.container = container.clone();
            let nodes = [s.pinned.as_slice(), s.tabs.as_slice()].concat();
            let rows = state.saved.flatten(&nodes);
            settle(state, &rows, &container, fx);
        }
        Action::SetSpaceSleep { space, sleep } => state.saved.space_mut(space)?.sleep = sleep,
        Action::SetSleep { sleep } => state.saved.sleep = sleep,
        Action::SetBrowse { browse } => {
            let browse = browse.checked();
            if state.saved.browse == browse {
                return None;
            }
            fx.extend(
                browse
                    .history_days
                    .map(|days| Effect::ExpireHistory { days }),
            );
            let media = |b: &crate::prefs::BrowsePrefs| (b.motion, b.contrast);
            if media(&browse) != media(&state.saved.browse) {
                let tabs = state.session.tabs.keys().copied().collect();
                fx.push(Effect::PageTheme { tabs });
            }
            state.saved.browse = browse;
        }
        Action::ShowVideoSite { site } => _ = state.saved.video.hidden.remove(&site),

        // A row of another private window's Space stays there: the window keeps its own Space.
        Action::Activate { window, row } if crate::private::elsewhere(state, window, row) => {}
        Action::Activate { window, row } => {
            notices::dismiss(state, Some(window), fx);
            activate(state, window, row, fx)
        }
        Action::Open {
            window,
            url,
            mode,
            transition,
        } => {
            let space = *state.session.windows.get(&window)?;
            let focused = state.saved.space(space)?.active;
            let tab = focused.and_then(|r| state.session.tab_of(Holder::Row(r)));
            if let (OpenMode::Here, Some(tab)) = (mode, tab) {
                fx.push(Effect::Navigate {
                    tab,
                    url,
                    transition,
                });
                return Some(());
            }
            let index = after(state, space, focused);
            let page = Page {
                url: url.clone(),
                title: String::new(),
            };
            let row = add_row(state, space, index, page)?;
            // Its tab opens as asked (typed, a search); selecting the row then waits for it.
            let container = state.saved.space(space)?.container.clone();
            open(
                state,
                window,
                Holder::Row(row),
                url,
                container,
                true,
                transition,
                fx,
            );
            if mode != OpenMode::Beside || !split_with(state, window, row, fx) {
                activate(state, window, row, fx);
            }
        }
        Action::Close { row } => close_row(state, row, None, fx)?,
        Action::Reopen { window } => {
            let last = state.saved.closed.len().checked_sub(1)?;
            return reopen(state, window, last, fx);
        }
        Action::ReopenClosed { window, row } => {
            let at = state.saved.closed.iter().position(|c| c.row == Some(row))?;
            return reopen(state, window, at, fx);
        }
        Action::ForgetClosed { row } => state
            .saved
            .closed
            .retain(|c| row.is_some_and(|row| c.row != Some(row))),
        Action::Shortcut {
            window,
            shortcut,
            now,
        } => {
            let space = *state.session.windows.get(&window)?;
            let selected = state.saved.space(space)?.active;
            let rows = state.saved.visible(space);
            let at = selected.and_then(|a| rows.iter().position(|r| *r == a));
            let last = rows.len().checked_sub(1);
            let index = match shortcut {
                Shortcut::Close => match selected {
                    Some(row) => return close_row(state, row, None, fx),
                    None => {
                        fx.push(Effect::CloseActiveTab { window });
                        return Some(());
                    }
                },
                Shortcut::Reopen => return apply(state, Action::Reopen { window }, fx),
                Shortcut::Next => at.map_or(Some(0), |i| Some((i + 1) % rows.len())),
                Shortcut::Previous => at.map_or(last, |i| Some((i + rows.len() - 1) % rows.len())),
                Shortcut::Index(n) => Some(n),
                Shortcut::Last => last,
                Shortcut::Sidebar => {
                    let sidebar = &mut state.saved.sidebar.mode;
                    *sidebar = match sidebar {
                        SidebarMode::Hidden => SidebarMode::Extended,
                        _ => SidebarMode::Hidden,
                    };
                    return Some(());
                }
                Shortcut::NewSpace => {
                    let container = ContainerId::default();
                    return apply(state, Action::CreateSpace { window, container }, fx);
                }
                Shortcut::NewFolder => {
                    let create = Action::CreateFolder {
                        to: Place::Pinned(space),
                        index: usize::MAX,
                        name: tabs::NEW_FOLDER.into(),
                    };
                    return apply(state, create, fx);
                }
                Shortcut::Space(n) => {
                    let to = state.saved.spaces.get(n)?.id;
                    return apply(state, Action::ActivateSpace { window, space: to }, fx);
                }
                Shortcut::NextSpace | Shortcut::PreviousSpace => {
                    let n = state.saved.spaces.len();
                    let here = state.saved.spaces.iter().position(|s| s.id == space)?;
                    let step = if shortcut == Shortcut::NextSpace {
                        1
                    } else {
                        n - 1
                    };
                    let to = state.saved.spaces.get((here + step) % n)?.id;
                    return apply(state, Action::ActivateSpace { window, space: to }, fx);
                }
                Shortcut::Split => return apply(state, Action::SplitNext { window }, fx),
                Shortcut::Unsplit => {
                    return apply(
                        state,
                        Action::Unsplit {
                            window,
                            row: selected?,
                        },
                        fx,
                    );
                }
                Shortcut::MoveUp | Shortcut::MoveDown => {
                    let node = Node::Row(selected?);
                    let (place, from) = state.saved.locate(node)?;
                    let to = match shortcut {
                        Shortcut::MoveUp => from.checked_sub(1)?,
                        _ => from + 1,
                    };
                    let mv = Action::Move {
                        node,
                        to: place,
                        index: to,
                    };
                    return apply(state, mv, fx);
                }
                Shortcut::Pin | Shortcut::CopyUrl => {
                    let row = selected?;
                    let run = match shortcut {
                        Shortcut::CopyUrl => Run::Copy(state.page_of(row)?.url.clone()),
                        _ => {
                            let (place, _) = state.saved.locate(Node::Row(row))?;
                            match state.saved.unpinned(&place) {
                                true => Run::Pin(row),
                                false => Run::Unpin(row),
                            }
                        }
                    };
                    return tabs::run_menu(state, window, run, now, fx);
                }
            };
            let row = *rows.get(index?)?;
            activate(state, window, row, fx);
        }
        Action::Move { node, to, index } => {
            let saved = &state.saved;
            let (from, at) = saved.locate(node)?;
            let exists = matches!(to, Place::Essentials(_)) || saved.list(&to).is_some();
            let fits = match (node, &to) {
                (Node::Folder(_), Place::Pinned(_) | Place::Tabs(_)) => {
                    saved.level(&to) + saved.height(&[node]) <= MAX_FOLDER_DEPTH
                }
                (Node::Folder(_), Place::Folder(into)) => {
                    !saved.folders_under(&[node]).contains(into)
                        && saved.level(&to) + saved.height(&[node]) <= MAX_FOLDER_DEPTH
                }
                (Node::Folder(_), _) => false,
                (Node::Row(_), Place::Essentials(_)) => {
                    from == to || saved.list(&to).map_or(0, Vec::len) < MAX_ESSENTIALS
                }
                (Node::Row(_), _) => true,
            };
            if !exists || !fits {
                return None;
            }
            let old_space = saved.space_of(&from);
            let rows = saved.flatten(&[node]);
            let saved = &mut state.saved;
            saved.list_mut(&from)?.remove(at);
            let list = saved.list_mut(&to)?;
            list.insert(index.min(list.len()), node);
            if state.saved.unpinned(&to) {
                for &row in &rows {
                    if let Some(tab) = state.session.tab_of(Holder::Row(row)) {
                        let page = state.session.tabs[&tab].page.clone();
                        state.saved.rows.insert(row, page);
                    }
                }
            }
            let container = state.saved.container_of(&to)?;
            settle(state, &rows, &container, fx);
            if old_space != state.saved.space_of(&to) {
                let old_space = old_space?;
                let old = state.saved.space_mut(old_space)?;
                old.split = old.split.take().and_then(|s| s.without_rows(&rows));
                let moved = old.active.filter(|a| rows.contains(a))?;
                old.active = None;
                // The shown tab keeps showing: its window shows its new space.
                if let Some(window) = window_of(state, old_space) {
                    select(state, window, moved, fx);
                }
            }
        }
        Action::SetPinPage { row, page } => {
            state.saved.locate(Node::Row(row))?;
            if unpinned(state, row) {
                return None;
            }
            state.saved.rows.insert(row, page);
        }
        Action::ResetPin { row } => {
            state.saved.locate(Node::Row(row))?;
            if unpinned(state, row) {
                return None;
            }
            let tab = state.session.tab_of(Holder::Row(row))?;
            let url = state.saved.rows.get(&row)?.url.clone();
            let transition = Transition::Auto;
            fx.push(Effect::Navigate {
                tab,
                url,
                transition,
            });
        }
        Action::CreateFolder { to, index, name } => {
            let fits = matches!(to, Place::Pinned(_) | Place::Tabs(_) | Place::Folder(_))
                && state.saved.list(&to).is_some()
                && state.saved.level(&to) < MAX_FOLDER_DEPTH;
            if !fits {
                return None;
            }
            let folder = ItemId(state.saved.fresh_id());
            let f = Folder {
                name,
                ..Default::default()
            };
            state.saved.folders.insert(folder, f);
            let list = state.saved.list_mut(&to)?;
            list.insert(index.min(list.len()), Node::Folder(folder));
        }
        Action::RenameFolder { folder, name } => {
            state.session.renaming.retain(|_, f| *f != folder);
            state.saved.folders.get_mut(&folder)?.name = name
        }
        Action::ToggleFolder { folder } => {
            let f = state.saved.folders.get_mut(&folder)?;
            f.collapsed = !f.collapsed;
        }
        Action::DeleteFolder { folder } => {
            let node = Node::Folder(folder);
            let (place, at) = state.saved.locate(node)?;
            let space = state.saved.space_of(&place)?;
            closed::remember_folder(state, folder);
            let rows = state.saved.flatten(&[node]);
            let next = heir(state, space, &rows);
            let mut closing = Vec::new();
            close_tabs(state, &rows, &mut closing);
            let saved = &mut state.saved;
            rows.iter().for_each(|r| _ = saved.rows.remove(r));
            saved
                .folders_under(&[node])
                .iter()
                .for_each(|f| _ = saved.folders.remove(f));
            saved.list_mut(&place)?.remove(at);
            reselect(state, space, next, fx);
            fx.extend(closing);
        }

        Action::SplitWith { window, row } => _ = split_with(state, window, row, fx),
        Action::SplitNext { window } => {
            let space = state.saved.space(*state.session.windows.get(&window)?)?;
            let in_split = space.split.as_ref().map_or(&[][..], |s| s.rows.as_slice());
            let rows = state.saved.visible(space.id);
            let at = space.active.and_then(|a| rows.iter().position(|r| *r == a));
            let (before, rest) = rows.split_at(at.map_or(0, |i| i + 1));
            let next = rest
                .iter()
                .chain(before)
                .find(|r| !in_split.contains(r) && Some(**r) != space.active);
            match next.copied() {
                Some(row) => _ = split_with(state, window, row, fx),
                None => {
                    let url = NEW_TAB.into();
                    let open = Action::Open {
                        window,
                        url,
                        mode: OpenMode::Beside,
                        transition: Transition::Auto,
                    };
                    apply(state, open, fx)?
                }
            }
        }
        Action::Unsplit { window, row } => {
            let space = *state.session.windows.get(&window)?;
            let space = state.saved.space_mut(space)?;
            let (split, heir) = space.split.as_ref()?.without(row);
            space.split = split;
            if let (Some(heir), true) = (heir, space.active == Some(row)) {
                activate(state, window, heir, fx);
            }
        }
        Action::SetSplitStops { window, stops } => {
            let space = *state.session.windows.get(&window)?;
            let split = state.saved.space_mut(space)?.split.as_mut()?;
            if !split.fits(&stops) {
                return None;
            }
            split.stops = stops;
        }

        Action::OpenPeek {
            window,
            tab,
            page,
            container,
            now,
        } => {
            if state.session.tabs.contains_key(&tab) {
                return None;
            }
            let shown = state.session.windows.get(&window);
            // A window showing no space (it is closing) has no peek: the tab goes.
            let Some(space) = shown.and_then(|s| state.saved.space(*s)) else {
                fx.push(Effect::CloseTab { tab });
                return None;
            };
            let parent = space.active;
            // One peek at a time: a new one replaces it (and another window's card closes).
            if let Some(old) = state.session.peek.filter(|p| p.window != window) {
                step(state, old.window, Surface::Peek, SurfaceEvent::Close, fx);
            }
            if let Some(old) = state.session.tab_of(Holder::Peek) {
                state.session.tabs.remove(&old);
                fx.push(Effect::CloseTab { tab: old });
            }
            state.session.peek = Some(Peek { window, parent });
            let t = Tab {
                hidden_since: Some(now),
                ..Tab::new(Holder::Peek, window, page, container)
            };
            bind(state, tab, t, fx);
            step(state, window, Surface::Peek, SurfaceEvent::Open, fx);
        }
        Action::ExpandPeek { window, beside } => {
            let tab = state.session.tab_of(Holder::Peek)?;
            let Peek { parent, .. } = state.session.peek.filter(|p| p.window == window)?;
            let space = *state.session.windows.get(&window)?;
            state.session.peek = None;
            let index = after(state, space, parent);
            let page = state.session.tabs[&tab].page.clone();
            let row = add_row(state, space, index, page)?;
            state.session.tabs.get_mut(&tab)?.holder = Holder::Row(row);
            fx.push(Effect::MoveTab { tab, window });
            // Beside its parent, which is still the selection (the peek closes when it changes).
            if !beside || !split_with(state, window, row, fx) {
                activate(state, window, row, fx);
            }
            step(state, window, Surface::Peek, SurfaceEvent::Close, fx);
        }
        Action::OpenLittleWindow { window, url } => {
            let space = *state.session.windows.get(&window)?;
            // A link from another app that a route claims opens in its space, at the top, shown
            // in the window (Arc's Air Traffic Control: links from other apps skip Little Arc).
            if let Some(routed) = state.saved.route(&url) {
                let page = Page {
                    url,
                    title: String::new(),
                };
                let row = add_row(state, routed, 0, page)?;
                activate(state, window, row, fx);
                return Some(());
            }
            let container = state.saved.space(space)?.container.clone();
            let (holder, auto) = (Holder::LittleWindow, Transition::Auto);
            open(state, window, holder, url, container, true, auto, fx);
        }
        Action::LittleToSpace { tab, window, space } => {
            let space = space.or(state.session.windows.get(&window).copied())?;
            let container = state.saved.space(space)?.container.clone();
            let t = state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.holder == Holder::LittleWindow)?;
            let row = add_row(state, space, 0, t.page.clone())?;
            state.session.tabs.get_mut(&tab)?.holder = Holder::Row(row);
            fx.push(Effect::MoveTab { tab, window });
            settle(state, &[row], &container, fx);
            activate(state, window, row, fx);
        }

        Action::VideoSnapshot {
            tab,
            site,
            video,
            now,
        } => {
            state.session.tabs.get(&tab)?;
            if !state.saved.browse.video_controls {
                return None;
            }
            let video = video.as_ref().and_then(VideoState::from_json);
            // a page without a video is not followed until it has one
            if video.is_none() && !state.session.videos.contains_key(&tab) {
                return None;
            }
            let prefs = &state.saved.video;
            let fold = match (prefs.hidden.contains(&site), prefs.tucked) {
                (true, _) => Fold::Hidden,
                (false, true) => Fold::Tucked,
                (false, false) => Fold::Open,
            };
            let site_rate = video::site_rate(&prefs.rates, &site);
            state.session.videos.entry(tab).or_default().site = site;
            let input = VideoInput::Snapshot {
                video,
                site_rate,
                fold,
            };
            video_input(state, tab, input, now, fx)?;
        }
        Action::VideoNavigated { tab } => forget_video(state, tab, fx),
        Action::VideoPointer {
            window,
            tab,
            over,
            now,
        } => {
            state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.window == window)?;
            video_input(state, tab, VideoInput::Pointer { over }, now, fx)?;
        }
        Action::VideoCommand {
            window,
            tab,
            cmd,
            over,
            now,
        } => {
            state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.window == window)?;
            video_input(state, tab, VideoInput::Command { cmd, over }, now, fx)?;
        }

        Action::AutoscrollInput {
            window,
            input,
            at,
            zoom,
        } => autoscroll::apply(state, window, input, at, zoom, fx)?,

        Action::ExtPanel { window, event } => extpanel::apply(state, window, event, fx)?,
        Action::SetExtPanelWidth { window, width } => {
            extpanel::apply(state, window, extpanel::Event::Width(width), fx)?
        }
        Action::CloseExtPanel { window } => {
            extpanel::apply(state, window, extpanel::Event::Close, fx)?
        }

        Action::DevTools { tab, docked } => {
            let rows = &mut state.session.devtools;
            let changed = if docked && state.session.tabs.contains_key(&tab) {
                rows.insert(tab)
            } else {
                rows.remove(&tab)
            };
            changed.then_some(())?
        }
        Action::DockPane { window, event } => devtools::apply(state, window, event, fx)?,
        Action::AutofillInput { window, input } => autofill::apply(state, window, input, fx)?,
        Action::PasswordLogins { tab, on } => autofill::logins(state, tab, on),
        Action::AutofillUse { window, gesture } => autofill::gesture(state, window, gesture, fx)?,

        Action::SetArchive { after } => state.saved.archive.after = after,
        Action::Unarchive { window, row } => tabs::unarchive(state, window, row, fx)?,
        Action::ClearArchive { row } => {
            let archived = &mut state.saved.archived;
            archived.retain(|a| row.is_some_and(|r| r != a.row));
        }
        Action::TidyTabs { window, sites, now } => tabs::tidy(state, window, &sites, now, fx)?,
        Action::UndoTidyTabs { window, now } => tabs::undo_tidy(state, window, now, fx)?,
        Action::CloseDuplicates { window } => tabs::close_duplicates(state, window, fx)?,
        Action::ToggleMute { row } => {
            let tab = state.session.tab_of(Holder::Row(row))?;
            tabs::mute(state, tab, MuteEvent::Toggled, fx);
        }
        Action::ToggleMuteSite { row } => tabs::toggle_site(state, row, fx)?,
        Action::SitesMuted { sites } => tabs::sites_muted(state, sites, fx)?,
        Action::OpenMenu { window, target, at } => tabs::open_menu(state, window, target, at, fx)?,
        Action::DropOnto { window, node, onto } => tabs::drop_onto(state, window, node, onto, fx)?,
        Action::TabDrag { window, input, now } => drag::input(state, window, input, now, fx)?,
        Action::OpenHistory {
            window,
            row,
            at,
            entries,
        } => tabs::open_history(state, window, row, at, entries, fx)?,
        Action::MenuPick { window, index, now } => {
            let entry = state.session.menus.get(&window)?.entries.get(index)?;
            if !entry.choosable() {
                return None;
            }
            let run = entry.run.clone();
            let item = match run {
                Run::Chrome(item) => Some(item),
                _ => None,
            };
            tabs::drop_menu(state, window, item, fx);
            step(state, window, Surface::Menu, SurfaceEvent::Close, fx);
            tabs::run_menu(state, window, run, now, fx)?;
        }
        Action::MenuSub { window, open } => {
            let menu = state.session.menus.get_mut(&window)?;
            if !menu.opens(&open) {
                return None;
            }
            menu.open = open;
        }
        Action::ChromeMenu {
            window,
            menu,
            at,
            entries,
            list,
        } => tabs::chrome_menu(state, window, menu, at, entries, list, fx),
        // ----- page tools: their machines are pagetools.rs'
        Action::PageTool { window, tool, now } => {
            crate::pagetools::use_tool(state, window, tool, now, fx)?
        }
        Action::PageStarted { tab } => {
            // a new document, with no selection tint yet (theme.rs follow gives it its own), and none
            // of the old one's link or tooltip
            state.session.tints.insert(tab, String::new());
            if let Some(window) = state.session.tabs.get(&tab).map(|t| t.window) {
                notices::unlink(state, window, |t| t == tab, fx);
            }
            crate::pagetools::page_started(state, tab, fx)
        }
        Action::PageLoaded { tab } => {
            crate::theme::page_loaded(state, tab, fx);
            crate::pagetools::page_loaded(state, tab, fx)
        }
        Action::PageColour { tab, colour } => crate::theme::page_colour(state, tab, colour)?,
        Action::Reader { tab, event, now } => {
            crate::pagetools::reader_event(state, tab, event, now, fx)?
        }
        Action::Hints { tab, event, now } => {
            let window = crate::pagetools::hint_window(state, tab)?;
            crate::pagetools::hint_event(state, window, event, now, fx)?
        }
        Action::HintTargets {
            tab,
            id,
            targets,
            now,
        } => crate::pagetools::hint_targets(state, tab, id, &targets, now, fx)?,
        Action::HintKey {
            window,
            key,
            shift,
            now,
        } => crate::pagetools::hint_key(state, window, key, shift, now, fx)?,
        Action::ShotPicked {
            window,
            a,
            b,
            size,
            now,
        } => crate::pagetools::shot_picked(state, window, (a, b, size), now, fx)?,
        Action::Shot {
            window,
            tab,
            event,
            now,
        } => {
            // the window's shot of that page answers, or a capture went out from idle
            state.session.tabs.get(&tab)?;
            let shooting = state.session.pagetools.shots.get(&window);
            (shooting.is_none_or(|s| s.tab == tab)).then_some(())?;
            crate::pagetools::shot_event(state, window, tab, event, now, fx)
        }
        Action::PageNotice { tab, notice, now } => {
            let window = crate::pagetools::window_of(state, tab)?;
            notices::toast(state, window, notice.text(), None, false, now, fx);
        }
        // ----- find in page (find.rs)
        Action::FindQuery { window, query } => crate::find::query(state, window, query, fx)?,
        Action::FindStep { window, forward } => crate::find::stepped(state, window, forward, fx)?,
        Action::FindClose { window } => crate::find::close(state, window, fx)?,
        Action::FindResult {
            tab,
            count,
            active,
            done,
        } => crate::find::result(state, tab, count, active, done)?,
        Action::SetPageTools { pagetools } => crate::pagetools::set_prefs(state, pagetools, fx)?,
        Action::MediaSeen { tab, candidate } => downloader::seen(state, tab, candidate, fx),
        Action::MediaResolved { tab, id, result } => {
            downloader::resolved(state, tab, id, result, fx)
        }
        Action::MediaJob { job, input } => downloader::input(state, job, input, fx),
        Action::MediaJoiner { can_join } => state.session.media.can_join = can_join,
        Action::MediaPress { window, tab, now } => {
            state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.window == window)?;
            if downloader::press(state, tab, fx) {
                save_menu(state, tab, now, fx)?;
            }
        }
        Action::MediaSave {
            window,
            tab,
            item,
            choice,
            now,
        } => {
            state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.window == window)?;
            downloader::save(state, tab, item, choice, fx);
            close_save_menu(state, tab, now, fx);
        }
        Action::MediaSaveSubtitle {
            window,
            tab,
            item,
            index,
            now,
        } => {
            state
                .session
                .tabs
                .get(&tab)
                .filter(|t| t.window == window)?;
            downloader::save_subtitle(state, tab, item, index, fx);
            close_save_menu(state, tab, now, fx);
        }
        Action::MediaCommand { job, cmd } => downloader::command(state, job, cmd, fx),
        Action::SetMedia { media } => downloader::set_prefs(state, media, fx),

        Action::Surface {
            window,
            surface,
            event,
        } => {
            state.session.windows.get(&window)?;
            // the hidden sidebar's surfaces open only over a hidden sidebar (`hidden_sidebar`)
            let sidebar = matches!(surface, Surface::SidebarButton | Surface::SidebarPeek);
            if sidebar
                && event == SurfaceEvent::Open
                && state.saved.sidebar.mode != SidebarMode::Hidden
            {
                return None;
            }
            step(state, window, surface, event, fx);
        }
        Action::SetSidebarMode { mode } => {
            notices::dismiss(state, None, fx);
            state.saved.sidebar.mode = mode
        }
        action @ (Action::OpenCommandBar { .. } | Action::StartCapsule { .. }) => {
            crate::startbar::apply(state, action, fx)?
        }
        action @ (Action::Hover { .. }
        | Action::DismissHover { .. }
        | Action::LinkHovered { .. }
        | Action::PageTip { .. }
        | Action::ShowToast { .. }
        | Action::ToastAnswered { .. }
        | Action::SidebarScroll { .. }
        | Action::Pointer { .. }) => {
            // a toast's button or a swipe asks for a store action of its own
            if let Some(then) = notices::apply(state, action, fx) {
                apply(state, then, fx)?;
            }
        }
        Action::Offered {
            window,
            origin,
            id,
            text,
            label,
            alt,
            now,
        } => offers::ask(
            state,
            offers::Offer {
                window,
                origin,
                id,
                text,
                label,
                alt,
            },
            now,
            fx,
        ),
        Action::OfferGone { window, origin, id } => offers::gone(state, window, origin, id, fx),
        Action::OfferAnswered {
            window,
            origin,
            id,
            pick,
        } => offers::answered(state, window, origin, id, pick, fx),
        Action::SetSidebarWidth { width } => {
            state.saved.sidebar.width = width.clamp(SIDEBAR_MIN, SIDEBAR_MAX)
        }
        Action::SetAppearance { appearance } => crate::theme::set_appearance(state, appearance, fx),
        Action::SetAgents { agents } => {
            // Not hosting, no agent app is connected for this profile (Chrome closes them).
            if !agents.host {
                state.session.connections.clear();
            }
            if agents.host != state.saved.agents.host {
                let moment = if agents.host {
                    Moment::TurnOn
                } else {
                    Moment::TurnOff
                };
                mcp_apps(state, moment, None, fx);
            }
            state.saved.agents = agents;
        }
        Action::AgentAppAdd { id } => {
            state.saved.mcp_apps.left_out.remove(&id);
            if state.saved.agents.host {
                mcp_apps(state, Moment::TurnOn, Some(id), fx);
            }
        }
        Action::AgentAppRemove { id } => {
            state.saved.mcp_apps.left_out.insert(id.clone());
            mcp_apps(state, Moment::TurnOff, Some(id), fx);
        }
        Action::AgentAppRecorded { id, entry } => match entry {
            Some(entry) => {
                state.saved.mcp_apps.added.insert(id, entry);
            }
            None => {
                state.saved.mcp_apps.added.remove(&id);
            }
        },
        Action::AgentAsked {
            ask,
            client,
            window,
            asking,
        } => {
            let asks = &state.session.asks;
            if asks.iter().any(|a| a.ask == ask && a.asking.agent()) {
                return None;
            }
            // A fill with no login to pick, or no site to add, has nothing to allow; a page's
            // question is never an agent's.
            let empty = match &asking {
                Asking::Connect => false,
                Asking::Fill { logins, .. } => logins.is_empty(),
                Asking::MoreSites { sites } => sites.is_empty(),
                Asking::Page(_) => true,
            };
            if empty || !state.saved.agents.host || !state.session.windows.contains_key(&window) {
                fx.push(Effect::AnswerAgent {
                    ask,
                    allow: false,
                    login: None,
                });
                return None;
            }
            state.session.asks.push(Ask {
                ask,
                client,
                window,
                asking,
            });
            step(state, window, Surface::Sheet, SurfaceEvent::Open, fx);
        }
        Action::SheetAnswered {
            ask,
            window,
            allow,
            login,
        } => {
            // Only the ask the window shows: its first.
            let asks = &state.session.asks;
            let shown = asks.iter().position(|a| a.window == window)?;
            if asks[shown].ask != ask {
                return None;
            }
            // An allowed fill names one of the logins it listed; nothing else carries a login.
            let answer = match &asks[shown].asking {
                Asking::Page(_) => Effect::AnswerSheet { ask, allow },
                Asking::Fill { logins, .. } if allow => Effect::AnswerAgent {
                    ask,
                    allow,
                    login: (login < logins.len()).then_some(Some(login))?,
                },
                _ => Effect::AnswerAgent {
                    ask,
                    allow,
                    login: None,
                },
            };
            state.session.asks.remove(shown);
            fx.push(answer);
            close_sheet(state, window, fx);
        }
        Action::AgentAskGone { ask } => ask_gone(state, ask, true, fx),
        Action::SheetAsked {
            ask,
            window,
            question,
        } => {
            let asks = &state.session.asks;
            if asks.iter().any(|a| a.ask == ask && !a.asking.agent()) {
                return None;
            }
            if !state.session.windows.contains_key(&window) {
                fx.push(Effect::AnswerSheet { ask, allow: false });
                return None;
            }
            state.session.asks.push(Ask {
                ask,
                client: String::new(),
                window,
                asking: Asking::Page(question),
            });
            step(state, window, Surface::Sheet, SurfaceEvent::Open, fx);
        }
        Action::SheetGone { ask } => ask_gone(state, ask, false, fx),
        Action::AgentConnection { connection, open } => {
            if !open || !state.saved.agents.host {
                state.session.connections.remove(&connection);
                return None;
            }
            state.session.connections.insert(connection);
            // Agent tabs frozen while no agent app was connected wake for it.
            let tabs = state.session.tabs.iter_mut();
            for (&tab, t) in tabs.filter(|(_, t)| t.agent && t.liveness == Liveness::Frozen) {
                t.liveness = Liveness::Awake;
                fx.push(Effect::Unfreeze { tab });
            }
        }
        Action::StopAgents => {
            if !state.session.hosting {
                return None;
            }
            state.session.connections.clear();
            // only the agents' asks: a page's question stays in its sheet
            let (agents, pages): (Vec<Ask>, Vec<Ask>) = std::mem::take(&mut state.session.asks)
                .into_iter()
                .partition(|a| a.asking.agent());
            state.session.asks = pages;
            for Ask { ask, window, .. } in agents {
                fx.push(Effect::AnswerAgent {
                    ask,
                    allow: false,
                    login: None,
                });
                close_sheet(state, window, fx);
            }
            fx.push(Effect::StopAgents);
        }
        Action::DiscardTab { tab } => {
            let shown = state.session.tabs.get(&tab)?;
            if shown.hidden_since.is_none() || shown.liveness == Liveness::Discarded {
                return None;
            }
            state.session.tabs.get_mut(&tab)?.liveness = Liveness::Discarded;
            fx.push(Effect::Discard { tab });
        }
        Action::NewBoost { .. }
        | Action::EditBoost { .. }
        | Action::ToggleBoost { .. }
        | Action::BoostEdit { .. }
        | Action::BoostZapped { .. }
        | Action::SetBoosting { .. }
        | Action::SetSponsor { .. }
        | Action::SponsorFound { .. }
        | Action::SponsorSkipped { .. }
        | Action::SponsorUndo { .. } => boosting::apply(state, action, fx)?,
        Action::PermissionAsked { .. }
        | Action::PermissionGone { .. }
        | Action::AnswerPermission { .. }
        | Action::ShowQuietPermission { .. }
        | Action::Indicators { .. }
        | Action::SiteAct { .. } => crate::prompts::apply(state, action, fx)?,
        action @ (Action::UpdateOpened { .. }
        | Action::SetUpdates { .. }
        | Action::CheckUpdates
        | Action::UpdateManifest { .. }
        | Action::UpdateInstalled { .. }
        | Action::GetUpdate
        | Action::RestartToUpdate) => {
            // "Get it" opens the release page as any page is opened
            if let Some(then) = crate::update::apply(state, action, fx) {
                apply(state, then, fx)?;
            }
        }
        Action::SetRoutes { mut routes } => {
            // What could never match stays out: a blank pattern, a space that is gone.
            let saved = &state.saved;
            routes.retain(|r| !r.pattern.trim().is_empty() && saved.space(r.space).is_some());
            state.saved.routes = routes;
        }
        Action::DownloadNoticed {
            window,
            name,
            done,
            now,
        } => crate::download_notice::noticed(state, window, name, done, now, fx),
        Action::QuitPressed { window, now } => crate::quit::press(state, window, now, fx),
        action @ Action::SetWarnQuit { .. } => crate::quit::set(state, action),
        Action::Import { source, at, arc } => {
            let saved = &mut state.saved;
            saved.imported.insert(source.clone(), at);
            // What the store took from Arc before (a space or the Favorites, by Arc's id) is not
            // taken again, so importing the same Arc profile twice adds only what is new.
            let report = arc.map(|mut arc| {
                let mut report = ImportReport::default();
                let mut taken = |id: &str| {
                    let key = format!("arc:{id}");
                    !id.is_empty() && saved.imported.insert(key, at).is_some()
                };
                if taken(&arc.favorites) {
                    arc.essentials.clear();
                }
                // In Arc's order, so a route's index still names its space; `None` for one taken
                // before.
                let mut spaces: Vec<Option<ImportedSpace>> = arc
                    .spaces
                    .into_iter()
                    .map(|s| (!taken(&s.id)).then_some(s))
                    .collect();
                report.known = spaces.iter().filter(|s| s.is_none()).count();
                // Favorites past the essentials' room stay together, in a folder atop the first new
                // space (one of their own when there is none).
                let essentials = saved.essentials.entry(ContainerId::default()).or_default();
                let room = MAX_ESSENTIALS.saturating_sub(essentials.len());
                let over = arc.essentials.split_off(room.min(arc.essentials.len()));
                (report.essentials, report.overflow) = (arc.essentials.len(), over.len());
                if !over.is_empty() {
                    let folder = Bookmark::Folder {
                        name: "Favorites".into(),
                        children: over.into_iter().map(Bookmark::Page).collect(),
                    };
                    match spaces.iter_mut().flatten().next() {
                        Some(first) => first.pinned.insert(0, folder),
                        None => spaces.push(Some(ImportedSpace {
                            name: "Favorites".into(),
                            pinned: vec![folder],
                            ..ImportedSpace::default()
                        })),
                    }
                }
                let essentials: Vec<Node> = arc
                    .essentials
                    .into_iter()
                    .map(|p| Node::Row(saved.add_page(p)))
                    .collect();
                saved
                    .essentials
                    .entry(ContainerId::default())
                    .or_default()
                    .extend(essentials);
                let ids: Vec<Option<SpaceId>> = spaces
                    .into_iter()
                    .map(|space| {
                        let space = space?;
                        let id = SpaceId(saved.fresh_id());
                        let mut s = default_space(saved.spaces.len(), id);
                        s.name = space.name;
                        if !space.icon.is_empty() {
                            s.icon = space.icon;
                        }
                        if let Some(accent) = space.accent {
                            s.theme.accent = accent;
                        }
                        // One or two gradient colours fill the three dyes in turn.
                        for (n, dye) in s.theme.dye.iter_mut().enumerate() {
                            if let Some(c) = space.dyes.get(n % space.dyes.len().max(1)) {
                                dye.clone_from(c);
                            }
                        }
                        s.theme = s.theme.shaded();
                        s.pinned = saved.plant(space.pinned);
                        s.tabs = space
                            .open
                            .into_iter()
                            .map(|p| Node::Row(saved.add_page(p)))
                            .collect();
                        saved.spaces.push(s);
                        Some(id)
                    })
                    .collect();
                report.spaces = ids.iter().flatten().count();
                report.skipped = arc.skipped;
                for route in arc.routes {
                    if let Some(&Some(space)) = ids.get(route.space) {
                        saved.routes.push(Route {
                            pattern: route.pattern,
                            matching: route.matching,
                            space,
                        });
                    }
                }
                report
            });
            fx.push(Effect::Imported { source, report });
        }
        Action::Private { parent } => crate::private::private(state, &parent),
        Action::OpenedElsewhere { request } => {
            let Holder::Row(row) = state.session.requests.remove(&request)? else {
                return None;
            };
            close_row(state, row, None, fx)?;
            state.saved.closed.retain(|c| c.row != Some(row));
        }
        Action::SystemScheme { dark } => state.session.system_dark = dark,
    }
    Some(())
}

/// Records a tab Chrome reported, in its row's partition.
fn bind(state: &mut State, tab: TabId, t: Tab, fx: &mut Vec<Effect>) {
    let holder = t.holder;
    state.session.tabs.insert(tab, t);
    tabs::site_mute(state, tab, fx);
    let Holder::Row(row) = holder else { return };
    let saved = &state.saved;
    let place = saved.locate(Node::Row(row)).map(|(place, _)| place);
    if let Some(container) = place.and_then(|p| saved.container_of(&p)) {
        settle(state, &[row], &container, fx);
    }
}

/// The window showing `space`, if any.
fn window_of(state: &State, space: SpaceId) -> Option<WindowId> {
    let mut windows = state.session.windows.iter();
    windows.find(|(_, s)| **s == space).map(|(w, _)| *w)
}

/// `prefer`, unless a window shows it: then the first space no window shows (else `prefer`).
fn unshown(state: &State, prefer: SpaceId) -> SpaceId {
    let spaces = state.saved.spaces.iter().map(|s| s.id);
    let mut spaces = std::iter::once(prefer).chain(spaces);
    spaces
        .find(|s| window_of(state, *s).is_none())
        .unwrap_or(prefer)
}

/// `window` shows `space`; a window that showed it takes the window's old space (a space is in
/// one window). New windows show it next.
fn show(state: &mut State, window: WindowId, space: SpaceId) {
    let other = window_of(state, space).filter(|w| *w != window);
    let old = state.session.windows.insert(window, space);
    if let (Some(other), Some(old)) = (other, old.filter(|o| state.saved.space(*o).is_some())) {
        state.session.windows.insert(other, old);
    }
    state.saved.last_space = space;
}

/// Asks Chrome for a tab in `window` for `holder`.
#[allow(clippy::too_many_arguments)]
fn open(
    state: &mut State,
    window: WindowId,
    holder: Holder,
    url: String,
    container: ContainerId,
    active: bool,
    transition: Transition,
    fx: &mut Vec<Effect>,
) {
    let request = RequestId(state.session.next_request);
    state.session.next_request += 1;
    state.session.requests.insert(request, holder);
    // The store opens rows and little windows; a peek is a tab Chrome opened (`OpenPeek`).
    let host = match holder {
        Holder::LittleWindow => Host::LittleWindow,
        Holder::Row(_) | Holder::Peek => Host::Window,
    };
    fx.push(Effect::OpenTab {
        request,
        window,
        url,
        container,
        host,
        active,
        transition,
    });
}

/// Makes `row` its space's selection and the window show its space (an essential's space is the
/// window's). Leaving the row the window's peek was opened over closes the peek.
fn select(state: &mut State, window: WindowId, row: ItemId, fx: &mut Vec<Effect>) -> Option<Place> {
    let (place, _) = state.saved.locate(Node::Row(row))?;
    let shown = *state.session.windows.get(&window)?;
    let space = state.saved.space_of(&place).unwrap_or(shown);
    show(state, window, space);
    state.saved.space_mut(space)?.active = Some(row);
    if state
        .session
        .peek
        .is_some_and(|p| p.window == window && p.parent != Some(row))
    {
        step(state, window, Surface::Peek, SurfaceEvent::Close, fx);
    }
    Some(place)
}

/// Selects `row` in `window` and shows its tab, opening one when it has none. A row of its
/// space's split shows the whole split: the other panes' rows open their tabs too, behind it.
fn activate(state: &mut State, window: WindowId, row: ItemId, fx: &mut Vec<Effect>) {
    let Some(place) = select(state, window, row, fx) else {
        return;
    };
    match state.session.tab_of(Holder::Row(row)) {
        Some(tab) => fx.push(Effect::ActivateTab { tab }),
        None => load(state, window, row, &place, true, fx),
    }
    let space = state
        .saved
        .space_of(&place)
        .or(state.session.windows.get(&window).copied());
    let split = space.and_then(|s| state.saved.space(s)?.split.clone());
    let panes = split.filter(|s| s.rows.contains(&row)).map(|s| s.rows);
    // The other panes show too: one without a tab loads in the background.
    let unloaded: Vec<ItemId> = (panes.into_iter().flatten())
        .filter(|p| *p != row && state.session.tab_of(Holder::Row(*p)).is_none())
        .collect();
    for pane in unloaded {
        if let Some((place, _)) = state.saved.locate(Node::Row(pane)) {
            load(state, window, pane, &place, false, fx);
        }
    }
}

/// Opens `row`'s page in a tab of `window` (in the foreground when `active`), unless one is
/// already on its way.
fn load(
    state: &mut State,
    window: WindowId,
    row: ItemId,
    place: &Place,
    active: bool,
    fx: &mut Vec<Effect>,
) {
    if state
        .session
        .requests
        .values()
        .any(|h| *h == Holder::Row(row))
    {
        return;
    }
    let (Some(page), Some(container)) =
        (state.saved.rows.get(&row), state.saved.container_of(place))
    else {
        return;
    };
    let (url, auto) = (page.url.clone(), Transition::Auto);
    open(
        state,
        window,
        Holder::Row(row),
        url,
        container,
        active,
        auto,
        fx,
    );
}

/// `window` shows `space` with its selected row, else its first row, else a new tab.
/// A new Space, last: "Space n" in the default Spaces' looks in turn (the Spaces popup's New Space,
/// a row dropped on it, a window that needs one).
fn new_space(state: &mut State, container: ContainerId) -> SpaceId {
    let n = state.saved.spaces.len();
    let id = SpaceId(state.saved.fresh_id());
    state.saved.spaces.push(Space {
        name: format!("Space {}", n + 1),
        container,
        ..default_space(n, id)
    });
    id
}

fn enter_space(state: &mut State, window: WindowId, space: SpaceId, fx: &mut Vec<Effect>) {
    let Some(s) = state.saved.space(space) else {
        return;
    };
    if !state.session.windows.contains_key(&window) {
        return;
    }
    let row = s.active.filter(|r| state.saved.rows.contains_key(r));
    let row = row.or_else(|| state.saved.visible(space).first().copied());
    show(state, window, space);
    match row {
        Some(row) => activate(state, window, row, fx),
        None => new_tab(state, window, space, fx),
    }
}

fn new_tab(state: &mut State, window: WindowId, space: SpaceId, fx: &mut Vec<Effect>) {
    let page = Page {
        url: NEW_TAB.into(),
        title: String::new(),
    };
    if let Some(row) = add_row(state, space, 0, page) {
        activate(state, window, row, fx);
    }
}

/// The Agent space, made (`AGENT_SPACE`, after the others) when there is none.
fn agent_space(state: &mut State) -> SpaceId {
    if let Some(s) = state.saved.spaces.iter().find(|s| s.agent) {
        return s.id;
    }
    let (name, icon, colours) = AGENT_SPACE;
    let id = SpaceId(state.saved.fresh_id());
    state.saved.spaces.push(Space {
        name: name.into(),
        icon: icon.into(),
        agent: true,
        ..default_space(colours, id)
    });
    id
}

/// A new unpinned row of `space` at `index` of its tabs.
fn add_row(state: &mut State, space: SpaceId, index: usize, page: Page) -> Option<ItemId> {
    state.saved.space(space)?;
    let row = ItemId(state.saved.fresh_id());
    put_row(state, space, index, row, page)
}

/// Brings back the undo list's entry `at` where it was, in `window`: in its space when that still
/// exists, else in the window's.
fn reopen(state: &mut State, window: WindowId, at: usize, fx: &mut Vec<Effect>) -> Option<()> {
    let shown = *state.session.windows.get(&window)?;
    let closed = state.saved.closed.remove(at);
    if let Some(group) = closed.group.clone() {
        return closed::reopen(state, window, closed, group, fx);
    }
    let space = match state.saved.space(closed.space) {
        Some(_) => closed.space,
        None => shown,
    };
    // The row it was (ids are never handed out twice), so a tab Chrome brings back with that
    // row's stamp finds it.
    let row = match closed.row.filter(|r| !state.saved.rows.contains_key(r)) {
        Some(row) => put_row(state, space, closed.index, row, closed.page)?,
        None => add_row(state, space, closed.index, closed.page)?,
    };
    activate(state, window, row, fx);
    Some(())
}

/// Puts `row`, showing `page`, at `index` of `space`'s unpinned rows.
fn put_row(
    state: &mut State,
    space: SpaceId,
    index: usize,
    row: ItemId,
    page: Page,
) -> Option<ItemId> {
    let tabs = &mut state.saved.space_mut(space)?.tabs;
    tabs.insert(index.min(tabs.len()), Node::Row(row));
    state.saved.rows.insert(row, page);
    Some(row)
}

/// Whether `row` is an unpinned row (under a space's tabs, in a folder or not).
fn unpinned(state: &State, row: ItemId) -> bool {
    let place = state.saved.locate(Node::Row(row));
    place.is_some_and(|(p, _)| state.saved.unpinned(&p))
}

/// The index after `anchor` in `space`'s tabs; the top when it is not among them.
fn after(state: &State, space: SpaceId, anchor: Option<ItemId>) -> usize {
    let tabs = state
        .saved
        .space(space)
        .map_or(&[][..], |s| s.tabs.as_slice());
    let at = anchor.and_then(|a| tabs.iter().position(|n| *n == Node::Row(a)));
    at.map_or(0, |i| i + 1)
}

/// Moves the live tabs of `rows` into `container` where they are elsewhere.
fn settle(state: &mut State, rows: &[ItemId], container: &ContainerId, fx: &mut Vec<Effect>) {
    for (&tab, t) in &mut state.session.tabs {
        let Holder::Row(row) = t.holder else { continue };
        if rows.contains(&row) && t.container != *container {
            t.container = container.clone();
            fx.push(Effect::SetPartition {
                tab,
                container: container.clone(),
            });
        }
    }
}

/// Puts `row` beside the selected row of `window`'s space (a new split, or a third pane) and
/// selects it. False when it cannot: no selected row, the row itself, not in the space, a full
/// split.
fn split_with(state: &mut State, window: WindowId, row: ItemId, fx: &mut Vec<Effect>) -> bool {
    split_into(state, window, row, None, fx)
}

/// Puts `row` into the split of `window`'s selected row (a new split, or a third pane): beside
/// that row (`side` none) or at the group's left or right end (a drop on the page's edge), and
/// selects it. False when it cannot (`split_adding`).
fn split_into(
    state: &mut State,
    window: WindowId,
    row: ItemId,
    side: Option<Side>,
    fx: &mut Vec<Effect>,
) -> bool {
    let split = split_adding(state, window, row, side);
    let space = state.session.windows.get(&window).copied();
    let s = space.and_then(|s| state.saved.space_mut(s));
    let (Some(split), Some(s)) = (split, s) else {
        return false;
    };
    s.split = Some(split);
    activate(state, window, row, fx);
    true
}

/// The split `window`'s space has with `row` put in as `split_into` puts it; none when it
/// cannot: no selected row, the row itself, not in the space, a full split.
fn split_adding(state: &State, window: WindowId, row: ItemId, side: Option<Side>) -> Option<Split> {
    let space = *state.session.windows.get(&window)?;
    let s = state.saved.space(space)?;
    let visible = state.saved.visible(space);
    let focused = s.active.filter(|f| *f != row && visible.contains(&row))?;
    let group = match &s.split {
        Some(split) if split.rows.contains(&focused) => split.clone(),
        _ => Split {
            rows: vec![focused],
            stops: vec![],
        },
    };
    let index = match side {
        None => group.rows.iter().position(|r| *r == focused)? + 1,
        Some(Side::Left) => 0,
        Some(Side::Right) => group.rows.len(),
    };
    group.at(index, row)
}

/// `row` leaves its place for `space`, showing `page`: as a tab Chrome opened there would, an
/// unpinned row after the selection. The space it left passes its selection on, as when it
/// closes.
fn rehome(
    state: &mut State,
    row: ItemId,
    page: Page,
    space: SpaceId,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let (place, at) = state.saved.locate(Node::Row(row))?;
    let left = state.saved.space_of(&place);
    let next = left.map(|s| heir(state, s, &[row]));
    state.saved.list_mut(&place)?.remove(at);
    if let Some(s) = left.and_then(|s| state.saved.space_mut(s)) {
        s.split = s.split.take().and_then(|split| split.without_rows(&[row]));
    }
    let index = after(state, space, state.saved.space(space)?.active);
    put_row(state, space, index, row, page)?;
    let container = state.saved.space(space)?.container.clone();
    settle(state, &[row], &container, fx);
    if let (Some(left), Some(next)) = (left, next) {
        reselect(state, left, next, fx);
    }
    Some(())
}

/// What a space selects once its selected row goes.
enum Next {
    Keep,
    Row(ItemId),
    NewTab,
}

/// The heir of `space`'s selection if `gone` takes it: the next row with a tab below it, else
/// above it, else a new tab.
fn heir(state: &State, space: SpaceId, gone: &[ItemId]) -> Next {
    let active = state.saved.space(space).and_then(|s| s.active);
    let Some(active) = active.filter(|a| gone.contains(a)) else {
        return Next::Keep;
    };
    let rows = state.saved.visible(space);
    let at = rows.iter().position(|r| *r == active).unwrap_or(rows.len());
    let live = |r: &&ItemId| !gone.contains(r) && state.session.tab_of(Holder::Row(**r)).is_some();
    let below = rows[at..].iter().find(live);
    let found = below.or_else(|| rows[..at].iter().rev().find(live));
    found.map_or(Next::NewTab, |r| Next::Row(*r))
}

/// Applies [`heir`]'s answer; only a shown space opens or shows a tab for it.
fn reselect(state: &mut State, space: SpaceId, next: Next, fx: &mut Vec<Effect>) {
    match (next, window_of(state, space)) {
        (Next::Keep, _) => {}
        (Next::Row(row), Some(window)) => activate(state, window, row, fx),
        (Next::NewTab, Some(window)) => new_tab(state, window, space, fx),
        (Next::Row(row), None) => {
            if let Some(s) = state.saved.space_mut(space) {
                s.active = Some(row);
            }
        }
        (Next::NewTab, None) => {
            if let Some(s) = state.saved.space_mut(space) {
                s.active = None;
            }
        }
    }
}

/// Closes the tabs of `rows` (and those still opening), takes them out of splits, and closes a
/// peek opened over one.
fn close_tabs(state: &mut State, rows: &[ItemId], fx: &mut Vec<Effect>) {
    let opening = |h: &Holder| matches!(h, Holder::Row(r) if rows.contains(r));
    state.session.requests.retain(|_, h| !opening(h));
    for row in rows {
        if let Some(tab) = state.session.tab_of(Holder::Row(*row)) {
            state.session.tabs.remove(&tab);
            fx.push(Effect::CloseTab { tab });
        }
    }
    for space in &mut state.saved.spaces {
        space.split = space.split.take().and_then(|s| s.without_rows(rows));
    }
    let peek = state.session.peek;
    if let Some(p) = peek.filter(|p| p.parent.is_some_and(|r| rows.contains(&r))) {
        step(state, p.window, Surface::Peek, SurfaceEvent::Close, fx);
    }
}

/// Closes a row: a pinned row or essential unloads and stays, an unpinned row goes onto the undo
/// list, or (`archived`, at that unix ms) into the archive. The selection passes on first, so
/// Chrome shows the heir before the tab goes (also when Chrome closed the tab itself: the host
/// re-activates the store's heir).
fn close_row(
    state: &mut State,
    row: ItemId,
    archived: Option<u64>,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let (place, index) = state.saved.locate(Node::Row(row))?;
    let shown = state.saved.space_of(&place).or_else(|| {
        let mut showing = state.session.windows.values();
        let selects = |s: &&SpaceId| {
            state
                .saved
                .space(**s)
                .is_some_and(|s| s.active == Some(row))
        };
        showing.find(selects).copied()
    });
    let space = shown.unwrap_or(state.saved.last_space);
    let next = heir(state, space, &[row]);
    let mut closing = Vec::new();
    close_tabs(state, &[row], &mut closing);
    if state.saved.unpinned(&place) {
        state.saved.list_mut(&place)?.remove(index);
        let page = state.saved.rows.remove(&row)?;
        let shelf = &mut state.saved;
        match archived {
            Some(archived_at_ms) => {
                let archived = Archived {
                    url: page.url,
                    title: page.title,
                    archived_at_ms,
                    row,
                    space,
                };
                shelf.archived.insert(0, archived);
                shelf.archived.truncate(MAX_ARCHIVED);
            }
            None => {
                let row = Some(row);
                let group = None;
                closed::push(
                    shelf,
                    Closed {
                        row,
                        page,
                        space,
                        index,
                        group,
                    },
                );
            }
        }
    }
    reselect(state, space, next, fx);
    fx.extend(closing);
    Some(())
}

/// Runs `input` through `tab`'s video controls (`video::transition`) and carries out what it
/// says: page commands, what the store remembers, the window's slot.
fn video_input(
    state: &mut State,
    tab: TabId,
    input: VideoInput,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let window = state.session.tabs.get(&tab)?.window;
    let entry = state.session.videos.get_mut(&tab)?;
    let (overlay, effects) = video::transition(std::mem::take(&mut entry.overlay), input);
    entry.overlay = overlay;
    let site = entry.site.clone();
    let frame = match &entry.overlay {
        video::Overlay::Video { video, .. } => video.rect,
        video::Overlay::NoVideo { .. } => Default::default(),
    };
    for effect in effects {
        let prefs = &mut state.saved.video;
        match effect {
            VideoEffect::Page(cmd) => fx.push(Effect::PlayerCommand { tab, cmd }),
            VideoEffect::Pip => fx.push(Effect::Pip { tab }),
            // the video's box as a region of the view, through the window's screenshot
            VideoEffect::Frame => {
                let rect = crate::shot::RectF {
                    x: frame.x,
                    y: frame.y,
                    w: frame.w,
                    h: frame.h,
                };
                let request = crate::shot::ShotEvent::Request(crate::shot::ShotRequest::Rect(rect));
                crate::pagetools::shot_event(state, window, tab, request, now, fx)
            }
            VideoEffect::RememberRate(rate) => {
                prefs.rates = video::with_rate(std::mem::take(&mut prefs.rates), &site, rate)
            }
            VideoEffect::RememberCollapsed(tucked) => prefs.tucked = tucked,
            VideoEffect::HideSite => _ = prefs.hidden.insert(site.clone()),
            VideoEffect::Hold(cue) => {
                let slot = state.session.strips.get(&window).copied();
                show_strip(state, window, video::cue(slot, tab, cue, now), fx);
            }
        }
    }
    Some(())
}

/// The window's video controls become `slot`: the surface opens as they show and closes as they
/// hide, and the controls of a video that loses them shut their menu.
fn show_strip(state: &mut State, window: WindowId, slot: Option<Slot>, fx: &mut Vec<Effect>) {
    let strips = &mut state.session.strips;
    let before = match slot {
        Some(slot) => strips.insert(window, slot),
        None => strips.remove(&window),
    };
    match (before, slot) {
        (None, Some(_)) => step(state, window, Surface::VideoStrip, SurfaceEvent::Open, fx),
        (Some(_), None) => step(state, window, Surface::VideoStrip, SurfaceEvent::Close, fx),
        _ => {}
    }
    let left = before.filter(|b| slot.is_none_or(|s| s.tab != b.tab));
    if let Some(entry) = left.and_then(|b| state.session.videos.get_mut(&b.tab)) {
        entry.overlay = video::transition(std::mem::take(&mut entry.overlay), VideoInput::Hidden).0;
    }
}

/// Opens or closes the save menu of `tab`'s video controls (the media downloader's).
fn save_menu(state: &mut State, tab: TabId, now: u64, fx: &mut Vec<Effect>) -> Option<()> {
    let input = VideoInput::Command {
        cmd: VideoCmd::SaveMenu,
        over: Over::Strip,
    };
    video_input(state, tab, input, now, fx)
}

/// A save started from the menu closes it.
fn close_save_menu(state: &mut State, tab: TabId, now: u64, fx: &mut Vec<Effect>) {
    let open = Some(Ui::Strip {
        menu: Some(StripMenu::Save),
    });
    if state.session.videos.get(&tab).and_then(|v| v.overlay.ui()) == open {
        save_menu(state, tab, now, fx);
    }
}

/// `tab`'s page is gone (a new document, the tab closed): its controls with it.
fn forget_video(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    state.session.videos.remove(&tab);
    let shown = state.session.strips.iter().find(|(_, s)| s.tab == tab);
    if let Some((&window, _)) = shown {
        show_strip(state, window, None, fx);
    }
}

/// Runs a surface's transition in `window`. Opening one closes the others of its layer there;
/// the peek's tab closes once its window's card is closed, unless it was expanded.
/// Ask `ask` of an agent (`agent`) or a page went unanswered: its window's sheet stops asking it.
fn ask_gone(state: &mut State, ask: u64, agent: bool, fx: &mut Vec<Effect>) {
    let asks = &state.session.asks;
    if let Some(gone) = asks
        .iter()
        .position(|a| a.ask == ask && a.asking.agent() == agent)
    {
        let window = state.session.asks.remove(gone).window;
        close_sheet(state, window, fx);
    }
}

/// `window`'s sheet goes once it has no ask left to show.
fn close_sheet(state: &mut State, window: WindowId, fx: &mut Vec<Effect>) {
    if !state.session.asks.iter().any(|a| a.window == window) {
        step(state, window, Surface::Sheet, SurfaceEvent::Close, fx);
    }
}

pub(crate) fn step(
    state: &mut State,
    window: WindowId,
    surface: Surface,
    event: SurfaceEvent,
    fx: &mut Vec<Effect>,
) {
    // anything else opening takes the pointer's notices away
    if event == SurfaceEvent::Open && surface.layer().exclusive() {
        notices::dismiss(state, Some(window), fx);
    }
    let phases = &mut state.session.surfaces;
    let from = phases.get(&window).and_then(|s| s.get(&surface));
    let Some((to, host)) = transition(from.copied().unwrap_or_default(), event) else {
        return;
    };
    let surfaces = phases.entry(window).or_default();
    match to {
        Phase::Closed => _ = surfaces.remove(&surface),
        _ => _ = surfaces.insert(surface, to),
    }
    if surfaces.is_empty() {
        phases.remove(&window);
    }
    fx.push(Effect::Overlay {
        window,
        surface,
        step: host,
    });
    if event == SurfaceEvent::Open && surface.layer().exclusive() {
        let layer = surface.layer();
        for (other, _) in LAYERS
            .iter()
            .filter(|(s, l)| *s != surface && layer.closes(*l))
        {
            step(state, window, *other, SurfaceEvent::Close, fx);
        }
    }
    // the bar's place goes with it (`startbar.rs`)
    if surface == Surface::CommandBar && to == Phase::Closed {
        state.session.bars.remove(&window);
    }
    // a menu's entries go with it (Chrome's is answered: nothing chosen)
    if surface == Surface::Menu && to == Phase::Closed {
        tabs::drop_menu(state, window, None, fx);
    }
    let here = state.session.peek.is_some_and(|p| p.window == window);
    if surface == Surface::Peek && to == Phase::Closed && here {
        if let Some(tab) = state.session.tab_of(Holder::Peek) {
            state.session.tabs.remove(&tab);
            fx.push(Effect::CloseTab { tab });
        }
        state.session.peek = None;
    }
}
