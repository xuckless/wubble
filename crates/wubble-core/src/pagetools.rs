//! The page tools in the store: reader mode, link hints, screenshots, per-site dark mode; they
//! speak through the window's toast (`notices::toast`). Each tool's machine is its own module (`reader`, `hints`, `shot`,
//! `pagetheme`); this is where they meet the store: which tab and window each runs on, the
//! settings they read ([`PageToolPrefs`]), the effects the host runs for them, and the surfaces
//! that show them (the reader's dock, the screenshot picker).
//!
//! The host runs every page script and capture and reports both that it went out (its id) and
//! its answer; a machine takes only the answer it waits for. [`settle`] runs after every action:
//! a tool whose page is no longer its window's selected one lets go of it, and the reader's dock
//! follows the selected page's reader.
//!
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/host/builtins.rs: reader_event,
// hint_event, shot_event, cycle_page_theme), the owner's own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::find::{self, Ask, Finding};
use crate::hints::{self, HintEffect, HintEvent, HintKey, Hints, Target};
use crate::notices;
use crate::pagetheme::{self, PageTheme};
use crate::reader::{self, Reader, ReaderColors, ReaderEffect, ReaderEvent, ReaderPrefs, ScrollAt};
use crate::reduce::step;
use crate::shot::{self, RectF, Shot, ShotEffect, ShotEvent, ShotOutput, ShotRequest};
use crate::state::{Holder, State, TabId, WindowId};
use crate::surface::{Phase, Surface, SurfaceEvent};
use crate::url::host_of;

/// The shell's tokens the page tools draw with in a page, which cannot read the shell's CSS
/// (`shell/src/core/tokens.ts` `color`): the reader's dark theme (web, ink, mist, rim, sky) and
/// the hint labels (amber on web, in the shell's mono face), as 0.6.6 took them from its palette.
const WEB: &str = "#0e1016";
const DARK: [&str; 5] = [WEB, "#f2f4fa", "#a3a9b8", "#2a2f3b", "#7cc8ff"];
const HINT_LOOK: [&str; 3] = ["#ffd98a", WEB, "ui-monospace, monospace"];

/// The page tools' settings (Settings; the reader's dock writes the reader's).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageToolPrefs {
    pub reader: ReaderPrefs,
    /// The link hints' letters: a word of `hints::ALPHABET_WORDS`.
    pub hints: String,
    /// Where screenshots go.
    pub shot: ShotOutput,
    /// Dark mode for pages: sites without a choice of their own (`Saved::page_themes`).
    pub theme: PageTheme,
}

impl Default for PageToolPrefs {
    fn default() -> Self {
        Self {
            reader: ReaderPrefs::default(),
            hints: hints::ALPHABET_WORDS[0].to_owned(),
            shot: ShotOutput::default(),
            theme: PageTheme::default(),
        }
    }
}

/// A tool asked for on a window's selected page (a key, the command bar, the address bar, the
/// screenshot picker).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Tool {
    /// Reader mode on or off.
    Reader,
    /// Link hints on or off.
    Hints,
    /// The site's theme one step on (Auto, Dark, Light).
    CycleTheme,
    /// The site's theme set (the site menu's rows).
    Theme(PageTheme),
    Shot(ShotRequest),
    /// The picker's Escape and cancel button.
    CancelShot,
    /// Find in page: the bar (Ctrl+F), or its field again.
    Find,
    /// The next match (Ctrl+G, F3), the bar opening if it was shut.
    FindNext,
    /// The previous match (Ctrl+Shift+G, Shift+F3).
    FindPrevious,
}

/// A window's link hints and the page they are on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hinting {
    pub tab: TabId,
    pub hints: Hints,
}

/// A window's screenshot and the page it is of.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Shooting {
    pub tab: TabId,
    pub shot: Shot,
}

/// The page tools while Chrome runs (`Session::pagetools`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Tools {
    /// Each tab's reader mode; a tab without a row is `Reader::default()`.
    pub readers: BTreeMap<TabId, Reader>,
    pub hints: BTreeMap<WindowId, Hinting>,
    /// A window's screenshot while it is not idle.
    pub shots: BTreeMap<WindowId, Shooting>,
    /// A window's find bar while it shows (`find.rs`).
    #[serde(default)]
    pub finds: BTreeMap<WindowId, Finding>,
    /// What each page was last searched for, to open the bar on again.
    #[serde(default)]
    pub find_last: BTreeMap<TabId, String>,
}

/// A reader script the host runs in a tab's page (`engine/src/wubble/scripts/reader.js`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ReaderCall {
    /// Whether the page reads as an article; answered as `Probed`.
    Probe,
    /// Build the reader with these CSS custom properties; answered as `Extracted`.
    Extract(BTreeMap<String, String>),
    /// Turn Chromium's scroll restore off for the reload; answered as `Left`.
    Leave,
    /// Scroll the page that came back to where it was (no answer).
    Restore(ScrollAt),
    /// New typography for the reader on screen (no answer).
    Set(BTreeMap<String, String>),
}

/// A hint label to draw: at its target's corner, viewport CSS px.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

/// A link hints script the host runs in a tab's page (`engine/src/wubble/scripts/hints.js`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HintCall {
    /// Measure the clickable elements; answered as `Action::HintTargets`.
    Collect,
    /// Draw these labels, the first `typed` letters marked, with the label colour, ink and font.
    Draw {
        labels: Vec<Label>,
        typed: String,
        look: [String; 3],
    },
    Clear,
}

/// What the click guard held, for the toast (`click_guard`): the site it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notice {
    PopupHeld(String),
    DownloadRefused(String),
}

impl Notice {
    /// The toast's text (0.6.6 said it in the address pill's blocked pop-ups and the permission
    /// prompt; the toast says it here).
    pub fn text(&self) -> String {
        match self {
            Notice::PopupHeld(site) => format!("Blocked a pop-up from {site}"),
            Notice::DownloadRefused(site) => format!("Blocked a download from {site}"),
        }
    }
}

/// The tab a window shows: its space's selected row's.
pub(crate) fn selected(state: &State, window: WindowId) -> Option<TabId> {
    let space = state.session.windows.get(&window)?;
    let row = state.saved.space(*space)?.active?;
    state.session.tab_of(Holder::Row(row))
}

fn dark() -> ReaderColors {
    ReaderColors::of(DARK)
}

/// The reader's CSS custom properties now.
fn vars(state: &State) -> BTreeMap<String, String> {
    let prefs = &state.saved.pagetools.reader;
    let vars = reader::css_vars(prefs, &dark()).into_iter();
    vars.map(|(k, v)| (k.to_owned(), v)).collect()
}

/// The window `tab` is in.
pub(crate) fn window_of(state: &State, tab: TabId) -> Option<WindowId> {
    state.session.tabs.get(&tab).map(|t| t.window)
}

/// Runs `event` through `tab`'s reader and carries out what it says.
pub(crate) fn reader_event(
    state: &mut State,
    tab: TabId,
    event: ReaderEvent,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let window = window_of(state, tab)?;
    let readers = &mut state.session.pagetools.readers;
    let (next, effects) = reader::transition(readers.get(&tab).copied().unwrap_or_default(), event);
    readers.insert(tab, next);
    for effect in effects {
        let call = |call| Effect::ReaderScript { tab, call };
        match effect {
            ReaderEffect::Probe => fx.push(call(ReaderCall::Probe)),
            ReaderEffect::Extract => fx.push(call(ReaderCall::Extract(vars(state)))),
            ReaderEffect::Leave => fx.push(call(ReaderCall::Leave)),
            ReaderEffect::Restore(at) => fx.push(call(ReaderCall::Restore(at))),
            ReaderEffect::Reload => fx.push(Effect::Reload { tab }),
            ReaderEffect::Toast(text) => {
                notices::toast(state, window, text.into(), None, false, now, fx)
            }
        }
    }
    Some(())
}

/// Runs `event` through `window`'s link hints and carries out what it says.
pub(crate) fn hint_event(
    state: &mut State,
    window: WindowId,
    event: HintEvent,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let alphabet = hints::alphabet(&state.saved.pagetools.hints);
    let entry = state.session.pagetools.hints.get_mut(&window)?;
    let tab = entry.tab;
    let (next, effects) = hints::transition(std::mem::take(&mut entry.hints), event, alphabet);
    entry.hints = next;
    for effect in effects {
        let call = |call| Effect::HintScript { tab, call };
        match effect {
            HintEffect::Collect => fx.push(call(HintCall::Collect)),
            HintEffect::Draw { items, typed } => {
                let labels = items.into_iter().map(|(t, label)| Label {
                    x: t.x,
                    y: t.y,
                    label,
                });
                fx.push(call(HintCall::Draw {
                    labels: labels.collect(),
                    typed,
                    look: HINT_LOOK.map(str::to_owned),
                }))
            }
            HintEffect::Clear => fx.push(call(HintCall::Clear)),
            HintEffect::Click(target) => {
                let (x, y) = target.centre();
                fx.push(Effect::HintClick { tab, x, y })
            }
            HintEffect::OpenInNewTab(url) => fx.push(Effect::OpenLink { tab, url }),
            HintEffect::Toast(text) => {
                notices::toast(state, window, text.into(), None, false, now, fx)
            }
        }
    }
    Some(())
}

/// Runs `event` through `window`'s screenshot and carries out what it says.
pub(crate) fn shot_event(
    state: &mut State,
    window: WindowId,
    tab: TabId,
    event: ShotEvent,
    now: u64,
    fx: &mut Vec<Effect>,
) {
    let shots = &mut state.session.pagetools.shots;
    let (next, effects) =
        shot::transition(shots.get(&window).map_or(Shot::Idle, |s| s.shot), event);
    match next {
        Shot::Idle => _ = shots.remove(&window),
        shot => _ = shots.insert(window, Shooting { tab, shot }),
    }
    for effect in effects {
        match effect {
            ShotEffect::ShowOverlay => {
                step(state, window, Surface::ShotPicker, SurfaceEvent::Open, fx)
            }
            ShotEffect::HideOverlay => {
                step(state, window, Surface::ShotPicker, SurfaceEvent::Close, fx)
            }
            ShotEffect::Capture(capture) => fx.push(Effect::Capture {
                window,
                tab,
                capture,
            }),
            ShotEffect::Save => {
                let output = state.saved.pagetools.shot;
                fx.push(Effect::SaveShot {
                    window,
                    tab,
                    output,
                })
            }
            ShotEffect::Toast(text) => {
                notices::toast(state, window, text.into(), None, false, now, fx)
            }
        }
    }
}

/// The window whose screenshot is of `tab`.
fn shot_window(state: &State, tab: TabId) -> Option<WindowId> {
    let mut shots = state.session.pagetools.shots.iter();
    shots.find(|(_, s)| s.tab == tab).map(|(w, _)| *w)
}

/// The window whose link hints are on `tab`.
pub(crate) fn hint_window(state: &State, tab: TabId) -> Option<WindowId> {
    let mut hints = state.session.pagetools.hints.iter();
    hints.find(|(_, h)| h.tab == tab).map(|(w, _)| *w)
}

/// `tool` on `window`'s selected page (a picker up stays on its page: its own buttons capture
/// that page).
pub(crate) fn use_tool(
    state: &mut State,
    window: WindowId,
    tool: Tool,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let shooting = state.session.pagetools.shots.get(&window).map(|s| s.tab);
    match tool {
        Tool::CancelShot => shot_event(state, window, shooting?, ShotEvent::Cancel, now, fx),
        Tool::Shot(request) => {
            let tab = shooting.or_else(|| selected(state, window))?;
            shot_event(state, window, tab, ShotEvent::Request(request), now, fx);
        }
        Tool::Reader => {
            let tab = selected(state, window)?;
            reader_event(state, tab, ReaderEvent::Toggle, now, fx)?;
        }
        Tool::Hints => {
            let tab = selected(state, window)?;
            let hints = &mut state.session.pagetools.hints;
            let entry = hints.entry(window).or_insert(Hinting {
                tab,
                hints: Hints::Off,
            });
            if entry.hints == Hints::Off {
                entry.tab = tab;
            }
            hint_event(state, window, HintEvent::Toggle, now, fx)?;
        }
        Tool::Find => find::ask(state, window, Ask::Open, fx)?,
        Tool::FindNext => find::ask(state, window, Ask::Step { forward: true }, fx)?,
        Tool::FindPrevious => find::ask(state, window, Ask::Step { forward: false }, fx)?,
        Tool::CycleTheme | Tool::Theme(_) => {
            let tab = selected(state, window)?;
            let url = state.session.tabs.get(&tab)?.page.url.clone();
            let Some(host) = host_of(&url) else {
                let text = "This page has no site to set a theme for".to_owned();
                notices::toast(state, window, text, None, false, now, fx);
                return Some(());
            };
            let default = state.saved.pagetools.theme;
            let table = std::mem::take(&mut state.saved.page_themes);
            let theme = match tool {
                Tool::Theme(theme) => theme,
                _ => pagetheme::wanted(&table, &url, default).next(),
            };
            state.saved.page_themes = pagetheme::next_table(table, &host, theme, default);
            let tabs = state.session.tabs.iter();
            let same = tabs.filter(|(_, t)| host_of(&t.page.url).as_deref() == Some(&host));
            let tabs = same.map(|(id, _)| *id).collect();
            fx.push(Effect::PageTheme { tabs });
            notices::toast(
                state,
                window,
                format!("Page theme: {}", theme.label()),
                None,
                false,
                now,
                fx,
            );
        }
    }
    Some(())
}

/// Letting go of a page and a load never toast: their machines are told this time.
const NO_TOAST: u64 = 0;

/// A new document started loading in `tab`: its reader starts off, and the hints and the picker
/// over it go.
pub(crate) fn page_started(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    find::page_started(state, tab, fx);
    reader_event(state, tab, ReaderEvent::PageStarted, NO_TOAST, fx);
    if let Some(window) = hint_window(state, tab) {
        hint_event(state, window, HintEvent::Cancel, NO_TOAST, fx);
    }
    if let Some(window) = shot_window(state, tab) {
        shot_event(state, window, tab, ShotEvent::Cancel, NO_TOAST, fx);
    }
}

/// `tab`'s page loaded: the reader probes it, if probing is on.
pub(crate) fn page_loaded(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    let detect = state.saved.pagetools.reader.detect;
    reader_event(state, tab, ReaderEvent::Loaded { detect }, NO_TOAST, fx);
}

/// The answer of hint script `id` in `tab`: the page's targets (`hints::targets_from_json`).
pub(crate) fn hint_targets(
    state: &mut State,
    tab: TabId,
    id: u64,
    targets: &serde_json::Value,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let window = hint_window(state, tab)?;
    let targets: Vec<Target> = hints::targets_from_json(&targets.to_string());
    hint_event(state, window, HintEvent::Targets(id, targets), now, fx)
}

/// A key while `window`'s link hints show (the host takes them from the page, chords left to
/// the keymap).
pub(crate) fn hint_key(
    state: &mut State,
    window: WindowId,
    key: HintKey,
    shift: bool,
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let event = hints::key_event(key, false, shift)?;
    hint_event(state, window, event, now, fx)
}

/// The picker's drag in `window`: corners and the view's size, the view's logical px.
pub(crate) fn shot_picked(
    state: &mut State,
    window: WindowId,
    (a, b, size): ((f64, f64), (f64, f64), (f64, f64)),
    now: u64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    let tab = state.session.pagetools.shots.get(&window)?.tab;
    // a click is not a region: the picker stays
    let rect: RectF = shot::RectF::from_drag(a, b, size)?;
    shot_event(state, window, tab, ShotEvent::Picked(rect), now, fx);
    Some(())
}

/// The page tools' settings changed: a size outside the reader's range is refused; the reader
/// on screen takes the typography, and every page its theme.
pub(crate) fn set_prefs(
    state: &mut State,
    prefs: PageToolPrefs,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    if !reader::SIZE_RANGE.contains(&prefs.reader.size) {
        return None;
    }
    let before = std::mem::replace(&mut state.saved.pagetools, prefs);
    if before.reader != state.saved.pagetools.reader {
        let readers = state.session.pagetools.readers.iter();
        let on: Vec<TabId> = readers
            .filter(|(_, r)| r.is_on())
            .map(|(t, _)| *t)
            .collect();
        let vars = vars(state);
        let calls = on.into_iter().map(|tab| Effect::ReaderScript {
            tab,
            call: ReaderCall::Set(vars.clone()),
        });
        fx.extend(calls);
    }
    if before.theme != state.saved.pagetools.theme {
        let tabs = state.session.tabs.keys().copied().collect();
        fx.push(Effect::PageTheme { tabs });
    }
    Some(())
}

/// The theme a page at `url` is shown as (`pagetheme::wanted` with the saved table and default):
/// the host asks as Chromium computes a page's web preferences.
pub fn theme_of(state: &State, url: &str) -> PageTheme {
    pagetheme::wanted(&state.saved.page_themes, url, state.saved.pagetools.theme)
}

/// After every action: tools on a page that is gone, or no longer its window's selected one, let
/// go of it (the labels are cleared, the picker closes); a window gone takes its tools; each
/// window's reader dock shows while its selected page's reader is on.
pub(crate) fn settle(state: &mut State, fx: &mut Vec<Effect>) {
    let now = NO_TOAST;
    let tools = &mut state.session.pagetools;
    let (tabs, windows) = (&state.session.tabs, &state.session.windows);
    tools.readers.retain(|tab, _| tabs.contains_key(tab));
    tools
        .hints
        .retain(|w, h| windows.contains_key(w) && tabs.contains_key(&h.tab));
    tools.shots.retain(|w, _| windows.contains_key(w));
    let shots: Vec<(WindowId, TabId)> = tools.shots.iter().map(|(w, s)| (*w, s.tab)).collect();
    for (window, tab) in shots {
        let event = match (
            state.session.tabs.contains_key(&tab),
            selected(state, window),
        ) {
            (false, _) => ShotEvent::PageGone,
            (true, shown) if shown != Some(tab) => ShotEvent::Cancel,
            _ => continue,
        };
        shot_event(state, window, tab, event, now, fx);
    }
    let hinted: Vec<(WindowId, TabId)> = (state.session.pagetools.hints.iter())
        .map(|(w, h)| (*w, h.tab))
        .collect();
    for (window, tab) in hinted {
        if selected(state, window) != Some(tab) {
            hint_event(state, window, HintEvent::Cancel, now, fx);
        }
    }
    let windows: Vec<WindowId> = state.session.windows.keys().copied().collect();
    for window in windows {
        let tab = selected(state, window);
        let readers = &state.session.pagetools.readers;
        let on = tab.and_then(|t| readers.get(&t)).is_some_and(|r| r.is_on());
        let phase = state
            .session
            .surfaces
            .get(&window)
            .and_then(|s| s.get(&Surface::ReaderDock));
        let shown = matches!(phase, Some(Phase::Opening | Phase::Open));
        let event = match (shown, on) {
            (false, true) => SurfaceEvent::Open,
            (true, false) => SurfaceEvent::Close,
            _ => continue,
        };
        step(state, window, Surface::ReaderDock, event, fx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action as A, Effect as E};
    use crate::reduce;
    use crate::shot::Capture;
    use crate::state::{ItemId, Node, Page, Place, SpaceId, Tab};
    use crate::surface::Step;

    /// A named case: the action it dispatches.
    type Gone = (&'static str, fn(&mut State) -> A);

    const W: WindowId = WindowId(1);
    const S1: SpaceId = SpaceId(1);
    const T1: TabId = TabId(101);
    const T2: TabId = TabId(102);

    /// Window `W` shows space 1 with live rows on a.test (selected) and b.test.
    fn world() -> State {
        let mut s = State::default();
        for (n, url) in [(1, "https://a.test/x"), (2, "https://b.test/")] {
            let page = Page {
                url: url.into(),
                title: String::new(),
            };
            let row = s.saved.add_page(page.clone());
            s.saved
                .list_mut(&Place::Tabs(S1))
                .unwrap()
                .push(Node::Row(row));
            let t = Tab::new(Holder::Row(row), W, page, Default::default());
            s.session.tabs.insert(TabId(100 + n), t);
        }
        let first = row_of(&s, T1);
        s.saved.space_mut(S1).unwrap().active = Some(first);
        s.session.windows.insert(W, S1);
        s
    }

    fn row_of(s: &State, tab: TabId) -> ItemId {
        match s.session.tabs[&tab].holder {
            Holder::Row(r) => r,
            _ => unreachable!(),
        }
    }

    fn tool(tool: Tool) -> A {
        A::PageTool {
            window: W,
            tool,
            now: 1_000,
        }
    }

    fn overlay(surface: Surface, step: Step) -> E {
        E::Overlay {
            window: W,
            surface,
            step,
        }
    }

    fn reader(event: ReaderEvent) -> A {
        A::Reader {
            tab: T1,
            event,
            now: 1_000,
        }
    }

    /// The text of the toast `W` shows, if one shows.
    fn toast_text(s: &State) -> Option<&str> {
        let t = &s.session.notices.get(&W)?.toast;
        crate::hovercard::shown(t.hover).map(|_| t.of.text.as_str())
    }

    /// How long a plain toast shows.
    const TOAST_MS: u64 = crate::notices::TOAST_TIMES[0][0].unwrap();

    #[test]
    fn the_reader_opens_shows_its_dock_and_leaves() {
        let mut s = world();
        let fx = reduce(&mut s, A::PageLoaded { tab: T1 });
        assert_eq!(
            fx,
            [E::ReaderScript {
                tab: T1,
                call: ReaderCall::Probe
            }]
        );
        let fx = reduce(&mut s, tool(Tool::Reader));
        let extract = E::ReaderScript {
            tab: T1,
            call: ReaderCall::Extract(vars(&s)),
        };
        assert_eq!(fx, [extract]);
        reduce(&mut s, reader(ReaderEvent::ExtractSent(7)));
        let at = ScrollAt { x: 0, y: 900 };
        let fx = reduce(&mut s, reader(ReaderEvent::Extracted(7, Some(at))));
        assert_eq!(
            fx,
            [overlay(Surface::ReaderDock, Step::Show)],
            "the dock shows"
        );
        // another page selected: the dock goes; back: it comes again
        let activate = |s: &mut State, tab| {
            let row = row_of(s, tab);
            reduce(s, A::Activate { window: W, row })
        };
        let fx = activate(&mut s, T2);
        assert!(
            fx.contains(&overlay(Surface::ReaderDock, Step::Hide)),
            "{fx:?}"
        );
        let fx = activate(&mut s, T1);
        assert!(
            fx.contains(&overlay(Surface::ReaderDock, Step::Show)),
            "{fx:?}"
        );
        // the dock's close button: the reader leaves and the page reloads where it was
        let fx = reduce(&mut s, tool(Tool::Reader));
        assert_eq!(
            fx,
            [
                E::ReaderScript {
                    tab: T1,
                    call: ReaderCall::Leave
                },
                overlay(Surface::ReaderDock, Step::Hide),
            ]
        );
        reduce(&mut s, reader(ReaderEvent::LeaveSent(8)));
        assert_eq!(
            reduce(&mut s, reader(ReaderEvent::Left(8))),
            [E::Reload { tab: T1 }]
        );
        reduce(&mut s, A::PageStarted { tab: T1 });
        let fx = reduce(&mut s, A::PageLoaded { tab: T1 });
        let restore = E::ReaderScript {
            tab: T1,
            call: ReaderCall::Restore(at),
        };
        assert_eq!(
            fx,
            [
                restore,
                E::ReaderScript {
                    tab: T1,
                    call: ReaderCall::Probe
                }
            ]
        );
    }

    #[test]
    fn nothing_to_read_says_so_in_a_toast_that_times_out() {
        let mut s = world();
        reduce(&mut s, tool(Tool::Reader));
        reduce(&mut s, reader(ReaderEvent::ExtractSent(3)));
        let fx = reduce(&mut s, reader(ReaderEvent::Extracted(3, None)));
        assert_eq!(fx, [overlay(Surface::Toast, Step::Show)]);
        assert_eq!(toast_text(&s), Some("Nothing to read on this page"));
        assert_eq!(s.next_deadline(), Some(1_000 + TOAST_MS));
        // a second toast before the first goes: the new text, the time again, no new step
        let fx = reduce(&mut s, tool(Tool::CycleTheme));
        assert!(!fx.iter().any(|e| matches!(e, E::Overlay { .. })), "{fx:?}");
        assert_eq!(toast_text(&s), Some("Page theme: Dark"));
        assert!(
            reduce(
                &mut s,
                A::Tick {
                    now: 2_000,
                    wall: 0
                }
            )
            .is_empty(),
            "not yet"
        );
        let fx = reduce(
            &mut s,
            A::Tick {
                now: 1_000 + TOAST_MS,
                wall: 0,
            },
        );
        assert_eq!(
            fx,
            [overlay(Surface::Toast, Step::Hide)],
            "closed before presented"
        );
        assert_eq!(toast_text(&s), None);
    }

    #[test]
    fn reader_settings_apply_live_and_a_size_out_of_range_is_refused() {
        let mut s = world();
        s.session.pagetools.readers.insert(
            T1,
            Reader::On {
                back: ScrollAt::default(),
            },
        );
        let mut prefs = PageToolPrefs::default();
        prefs.reader.size = 20;
        let fx = reduce(
            &mut s,
            A::SetPageTools {
                pagetools: prefs.clone(),
            },
        );
        let set = E::ReaderScript {
            tab: T1,
            call: ReaderCall::Set(vars(&s)),
        };
        assert_eq!(fx[0], set);
        assert!(vars(&s).get("--wb-size").is_some_and(|v| v == "20px"));
        for size in [13, 29] {
            let mut bad = prefs.clone();
            bad.reader.size = size;
            assert_eq!(
                reduce(&mut s, A::SetPageTools { pagetools: bad }),
                [],
                "{size}"
            );
            assert_eq!(s.saved.pagetools.reader.size, 20);
        }
        // the default theme: every page is told again
        let dark = PageToolPrefs {
            theme: PageTheme::Dark,
            ..prefs
        };
        let fx = reduce(&mut s, A::SetPageTools { pagetools: dark });
        assert_eq!(fx, [E::PageTheme { tabs: vec![T1, T2] }, E::Persist]);
    }

    #[test]
    fn a_site_theme_cycles_auto_dark_light() {
        let mut s = world();
        let url = "https://a.test/x";
        for (theme, label) in [
            (PageTheme::Dark, "Page theme: Dark"),
            (PageTheme::Light, "Page theme: Light"),
            (PageTheme::Auto, "Page theme: As the site shows it"),
        ] {
            let fx = reduce(&mut s, tool(Tool::CycleTheme));
            assert_eq!(
                fx[0],
                E::PageTheme { tabs: vec![T1] },
                "only a.test's pages"
            );
            assert_eq!(theme_of(&s, url), theme);
            assert_eq!(toast_text(&s), Some(label));
        }
        assert!(s.saved.page_themes.is_empty(), "the default is no row");
        assert_eq!(theme_of(&s, "https://b.test/"), PageTheme::Auto);
        // the site menu sets one directly
        for theme in [PageTheme::Light, PageTheme::Light, PageTheme::Auto] {
            let fx = reduce(&mut s, tool(Tool::Theme(theme)));
            assert_eq!(fx[0], E::PageTheme { tabs: vec![T1] }, "{theme:?}");
            assert_eq!(theme_of(&s, url), theme);
        }
        assert!(s.saved.page_themes.is_empty(), "the default again: no row");
        // a page without a site
        s.session.tabs.get_mut(&T1).unwrap().page.url = "about:blank".into();
        let fx = reduce(&mut s, tool(Tool::CycleTheme));
        assert!(!fx.iter().any(|e| matches!(e, E::PageTheme { .. })));
        assert_eq!(
            toast_text(&s),
            Some("This page has no site to set a theme for")
        );
        // the saved words
        for (theme, word) in PageTheme::ALL.iter().zip(pagetheme::THEME_WORDS) {
            assert_eq!(serde_json::to_string(theme).unwrap(), format!("\"{word}\""));
        }
    }

    #[test]
    fn hints_label_type_and_follow() {
        let mut s = world();
        let hint = |event| A::Hints {
            tab: T1,
            event,
            now: 1_000,
        };
        let key = |c| A::HintKey {
            window: W,
            key: HintKey::Char(c),
            shift: false,
            now: 1_000,
        };
        assert_eq!(
            reduce(&mut s, tool(Tool::Hints)),
            [E::HintScript {
                tab: T1,
                call: HintCall::Collect
            }]
        );
        reduce(&mut s, hint(HintEvent::Sent(4)));
        let targets = serde_json::json!([
            {"x": 10, "y": 20, "w": 30, "h": 10, "href": "https://c.test/"},
            {"x": 50, "y": 60, "w": 10, "h": 10, "href": "javascript:void 0"},
        ]);
        let answer = A::HintTargets {
            tab: T1,
            id: 4,
            targets,
            now: 1_000,
        };
        let fx = reduce(&mut s, answer);
        let E::HintScript {
            call: HintCall::Draw { labels, typed, .. },
            ..
        } = &fx[0]
        else {
            panic!("{fx:?}");
        };
        assert_eq!((labels.len(), typed.as_str()), (2, ""));
        assert_eq!((labels[0].x, labels[0].y), (10.0, 20.0));
        let second = labels[1].label.chars().next().unwrap();
        // a letter no label has is ignored; the second label clicks its centre
        assert_eq!(reduce(&mut s, key('z')), []);
        let fx = reduce(&mut s, key(second));
        assert_eq!(
            fx,
            [
                E::HintScript {
                    tab: T1,
                    call: HintCall::Clear
                },
                E::HintClick {
                    tab: T1,
                    x: 55.0,
                    y: 65.0
                },
            ]
        );
        // Shift on a link: a new tab
        reduce(&mut s, tool(Tool::Hints));
        reduce(&mut s, hint(HintEvent::Sent(5)));
        let targets =
            serde_json::json!([{"x": 0, "y": 0, "w": 4, "h": 4, "href": "https://c.test/"}]);
        reduce(
            &mut s,
            A::HintTargets {
                tab: T1,
                id: 5,
                targets,
                now: 1_000,
            },
        );
        let first = A::HintKey {
            window: W,
            key: HintKey::Char('A'),
            shift: true,
            now: 1_000,
        };
        let fx = reduce(&mut s, first);
        assert_eq!(
            fx[1],
            E::OpenLink {
                tab: T1,
                url: "https://c.test/".into()
            }
        );
    }

    #[test]
    fn hints_go_with_their_page() {
        let cases: [Gone; 3] = [
            ("another page selected", |s| A::Activate {
                window: W,
                row: row_of(s, T2),
            }),
            ("a new document", |_| A::PageStarted { tab: T1 }),
            ("escape", |_| A::HintKey {
                window: W,
                key: HintKey::Escape,
                shift: false,
                now: 0,
            }),
        ];
        for (name, action) in cases {
            let mut s = world();
            reduce(&mut s, tool(Tool::Hints));
            reduce(
                &mut s,
                A::Hints {
                    tab: T1,
                    event: HintEvent::Sent(1),
                    now: 0,
                },
            );
            let action = action(&mut s);
            let fx = reduce(&mut s, action);
            let clear = E::HintScript {
                tab: T1,
                call: HintCall::Clear,
            };
            assert!(fx.contains(&clear), "{name}: {fx:?}");
            assert_eq!(s.session.pagetools.hints[&W].hints, Hints::Off, "{name}");
        }
        // nothing to click
        let mut s = world();
        reduce(&mut s, tool(Tool::Hints));
        reduce(
            &mut s,
            A::Hints {
                tab: T1,
                event: HintEvent::Sent(1),
                now: 0,
            },
        );
        let none = A::HintTargets {
            tab: T1,
            id: 1,
            targets: serde_json::json!("nope"),
            now: 0,
        };
        reduce(&mut s, none);
        assert_eq!(toast_text(&s), Some("Nothing to click on this page"));
    }

    #[test]
    fn a_region_screenshot_from_picker_to_toast() {
        let mut s = world();
        let fx = reduce(&mut s, tool(Tool::Shot(ShotRequest::Region)));
        assert_eq!(fx, [overlay(Surface::ShotPicker, Step::Show)]);
        // a click is not a region: the picker stays
        let click = A::ShotPicked {
            window: W,
            a: (5.0, 5.0),
            b: (6.0, 6.0),
            size: (800.0, 600.0),
            now: 0,
        };
        assert_eq!(reduce(&mut s, click), []);
        let drag = A::ShotPicked {
            window: W,
            a: (300.0, 200.0),
            b: (100.0, 50.0),
            size: (800.0, 600.0),
            now: 0,
        };
        let fx = reduce(&mut s, drag);
        let region = RectF {
            x: 100.0,
            y: 50.0,
            w: 200.0,
            h: 150.0,
        };
        assert_eq!(
            fx,
            [
                overlay(Surface::ShotPicker, Step::Hide),
                E::Capture {
                    window: W,
                    tab: T1,
                    capture: Capture::Region(region)
                },
            ]
        );
        let shot = |event| A::Shot {
            window: W,
            tab: T1,
            event,
            now: 1_000,
        };
        reduce(&mut s, shot(ShotEvent::CaptureSent(2)));
        let fx = reduce(&mut s, shot(ShotEvent::Captured(2, true)));
        assert_eq!(
            fx,
            [E::SaveShot {
                window: W,
                tab: T1,
                output: ShotOutput::Both
            }]
        );
        reduce(
            &mut s,
            shot(ShotEvent::Saved {
                file: Some(true),
                clipboard: Some(true),
            }),
        );
        assert_eq!(
            toast_text(&s),
            Some("Screenshot saved to Downloads and copied")
        );
        assert!(s.session.pagetools.shots.is_empty(), "idle is no row");
    }

    #[test]
    fn the_picker_goes_with_its_page_and_on_cancel() {
        let cases: [Gone; 3] = [
            ("cancel", |_| tool(Tool::CancelShot)),
            ("another page selected", |s| A::Activate {
                window: W,
                row: row_of(s, T2),
            }),
            ("a new document", |_| A::PageStarted { tab: T1 }),
        ];
        for (name, action) in cases {
            let mut s = world();
            reduce(&mut s, tool(Tool::Shot(ShotRequest::Region)));
            let action = action(&mut s);
            let fx = reduce(&mut s, action);
            assert!(
                fx.contains(&overlay(Surface::ShotPicker, Step::Hide)),
                "{name}: {fx:?}"
            );
            assert!(s.session.pagetools.shots.is_empty(), "{name}");
        }
        // the page closed mid-capture: the next one is taken
        let mut s = world();
        reduce(&mut s, tool(Tool::Shot(ShotRequest::Visible)));
        reduce(
            &mut s,
            A::Shot {
                window: W,
                tab: T1,
                event: ShotEvent::CaptureSent(1),
                now: 0,
            },
        );
        reduce(&mut s, A::TabClosed { tab: T1 });
        assert!(s.session.pagetools.shots.is_empty());
    }

    #[test]
    fn the_click_guard_says_what_it_held() {
        let cases = [
            (
                Notice::PopupHeld("ads.test".into()),
                "Blocked a pop-up from ads.test",
            ),
            (
                Notice::DownloadRefused("a.test".into()),
                "Blocked a download from a.test",
            ),
        ];
        for (notice, text) in cases {
            let mut s = world();
            let fx = reduce(
                &mut s,
                A::PageNotice {
                    tab: T1,
                    notice,
                    now: 0,
                },
            );
            assert_eq!(fx, [overlay(Surface::Toast, Step::Show)]);
            assert_eq!(toast_text(&s), Some(text));
        }
        let mut s = world();
        let gone = A::PageNotice {
            tab: TabId(9),
            notice: Notice::PopupHeld("x".into()),
            now: 0,
        };
        assert_eq!(reduce(&mut s, gone), [], "a tab the store does not have");
    }

    #[test]
    fn prefs_load_from_words_and_default() {
        let prefs: PageToolPrefs =
            serde_json::from_str(r#"{"hints":"vimium","shot":"file","theme":"dark"}"#).unwrap();
        assert_eq!(
            (prefs.hints.as_str(), prefs.shot, prefs.theme, prefs.reader),
            (
                "vimium",
                ShotOutput::File,
                PageTheme::Dark,
                ReaderPrefs::default()
            )
        );
        assert_eq!(PageToolPrefs::default().hints, "home-row");
    }
}
