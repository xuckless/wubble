//! The shell's notices, as the store keeps them: the tab peek beside a hovered sidebar row, the
//! tooltip (of a hovered shell element, or a page's `title`), the status bubble of a hovered link and
//! the toast. Each is one
//! [`Hover`] per window (`hovercard.rs`) and decides its surface (`surface.rs`, layer `Notice`):
//! the machine's `Show` opens it, its `Hide` closes it; the shell only reports where the pointer is
//! and draws what is shown. The host's one timer is `State::next_deadline`, which counts these.
//! Also here, the sidebar's touch input: the two-finger Space swipe and the pointer kind that sizes
//! the chrome (`touch.rs`).
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble/src/host/{preview,tooltip,status,swipe}.rs`
//! and `host/surfaces.rs` `toast`, `crates/wubble-core/src/overlay.rs` `toast_ms`), the owner's own;
//! the tab peek's timing and rule (no card for the selected row, unless the sidebar is the icon
//! rail) are the design's (`src/wubble/browser/peek.tsx`, `chrome.tsx` `peekTarget`).

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::hovercard::{self, AT_ONCE, Event, Hover, STATUS_BUBBLE, TAB_PEEK, TOOLTIP, Timing};
use crate::reduce::step;
use crate::state::{ItemId, SidebarMode, State, TabId, WindowId};
use crate::surface::{Surface, SurfaceEvent};
use crate::touch;
use crate::video::Rect;

/// What the pointer in the shell is on that has a notice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Hovered {
    /// A row: its tab peek hangs beside `at`, its box (window px) out to the sidebar's edge.
    Row { row: ItemId, at: Rect },
    /// An element with a hint (the shell's `tipOf`): its tooltip says `text`, then `keys` (its
    /// shortcut, or empty), under `at`, its box.
    Button {
        text: String,
        #[serde(default)]
        keys: String,
        at: Rect,
    },
}

/// What the tooltip is up for: a shell element, by its box (window px: one element to a box), or a
/// tab's page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TipOn {
    Button(Rect),
    Page(TabId),
}

/// Where the tooltip hangs (window px).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TipAt {
    /// Centred under a shell element's box (above it without room below).
    Under(Rect),
    /// By the pointer on a page, inside the page's box.
    Pointer { x: f64, y: f64, page: Rect },
}

impl Default for TipAt {
    fn default() -> Self {
        Self::Under(Rect::default())
    }
}

/// What the tooltip says, and where.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tip {
    pub text: String,
    /// A shell element's shortcut, after the text; empty for a page's.
    pub keys: String,
    pub at: TipAt,
}

/// A toast's button: its label, and the action it runs when pressed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToastButton {
    pub label: String,
    pub then: Box<Action>,
}

/// What a toast says. `id` is its key: a new toast has the next one, so an answer to one already
/// replaced is no answer.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub button: Option<ToastButton>,
    pub sticky: bool,
    /// What its close button asks for (a sticky toast with a button has one).
    pub close: Option<Box<Action>>,
    /// A second button beside the first (a two-button infobar's Cancel).
    pub alt: Option<ToastButton>,
}

/// The hovered link of `tab`'s page: its address as Chrome formats it, cut after the host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    pub tab: TabId,
    pub host: String,
    pub rest: String,
}

/// A hovered thing of the sidebar (`key`) and its box (window px).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Anchored<K> {
    pub key: K,
    pub at: Rect,
}

/// One notice: its machine, and what it shows, its key with it (kept while it fades out: the shell
/// and the host read this, with the surface's phase, never the machine).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notice<K, D> {
    pub hover: Hover<K>,
    pub of: D,
}

// by hand: an idle notice needs no default key
impl<K, D: Default> Default for Notice<K, D> {
    fn default() -> Self {
        Self {
            hover: Hover::Idle,
            of: D::default(),
        }
    }
}

/// A window's notices.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
    /// The tab peek, by row, and the hovered row's box.
    pub card: Notice<ItemId, Anchored<ItemId>>,
    /// The tooltip, by what it is up for, and what it says.
    pub tip: Notice<TipOn, Tip>,
    /// The page tooltip a press, a key or a scroll took away (its tab and text): that page's tip shows
    /// again only once its text changes or the pointer leaves it, as Chromium's `TooltipController`
    /// keeps a tooltip hidden after a press.
    pub hushed: Option<(TabId, String)>,
    /// The status bubble, by the tab whose page hovers the link, and the link.
    pub status: Notice<TabId, Link>,
    /// The toast, by its id.
    pub toast: Notice<u64, Toast>,
}

/// How long a toast shows, by `[button][sticky]`: a plain one 1.5 s, one with a button long
/// enough to reach it (the sponsor skip's undo window), a sticky one until answered (`None`). A new
/// toast time is a cell here.
pub const TOAST_TIMES: [[Option<u64>; 2]; 2] =
    [[Some(1_500), None], [Some(crate::sponsor::TOAST_MS), None]];

/// Each notice surface's timing.
const TIMINGS: [(Surface, Timing); 4] = [
    (Surface::TabCard, TAB_PEEK),
    (Surface::Tooltip, TOOLTIP),
    (Surface::StatusBubble, STATUS_BUBBLE),
    (Surface::Toast, AT_ONCE),
];

impl<K: Copy + PartialEq, D> Notice<K, D> {
    /// Runs `event` through the machine with `surface`'s timing; the surface event it asks for.
    fn feed(&mut self, surface: Surface, event: Event<K>) -> Option<SurfaceEvent> {
        let timing = TIMINGS.iter().find(|(s, _)| *s == surface).map(|(_, t)| t);
        let (hover, effect) = hovercard::transition(self.hover, event, timing?);
        self.hover = hover;
        Some(match effect? {
            hovercard::Effect::Show(_) => SurfaceEvent::Open,
            hovercard::Effect::Hide => SurfaceEvent::Close,
        })
    }

    /// The pointer is on `key` (`of` its data) or, with `None`, left whatever it was on.
    fn point(&mut self, surface: Surface, on: Option<(K, D)>, now: u64) -> Option<SurfaceEvent> {
        match on {
            Some((key, of)) => {
                self.of = of;
                self.feed(surface, Event::Enter { key, now })
            }
            None => self.feed(surface, Event::Leave { now }),
        }
    }
}

impl Notices {
    /// When this window's notices need a `Tick`.
    pub fn deadlines(&self) -> impl Iterator<Item = u64> {
        let at = [
            hovercard::deadline(self.card.hover),
            hovercard::deadline(self.tip.hover),
            hovercard::deadline(self.status.hover),
            hovercard::deadline(self.toast.hover),
        ];
        at.into_iter().flatten()
    }
}

/// Runs a notice's surface event in `window`, if it asked for one.
fn run(
    state: &mut State,
    window: WindowId,
    surface: Surface,
    event: Option<SurfaceEvent>,
    fx: &mut Vec<crate::Effect>,
) {
    if let Some(event) = event {
        step(state, window, surface, event, fx);
    }
}

/// `window`'s notices, while the window is the store's.
fn of(state: &mut State, window: WindowId) -> Option<&mut Notices> {
    state.session.windows.get(&window)?;
    Some(state.session.notices.entry(window).or_default())
}

/// The notices' and touch input's actions; what follows (the action a toast's button or a swipe
/// asks for), if anything.
pub(crate) fn apply(
    state: &mut State,
    action: Action,
    fx: &mut Vec<crate::Effect>,
) -> Option<Action> {
    match action {
        Action::Hover { window, on, now } => {
            let space = *state.session.windows.get(&window)?;
            // the design's: the selected row says nothing it does not show already, except in the
            // icon rail, where the card is how a row says its name
            let selected = state.saved.space(space).and_then(|s| s.active);
            let rail = state.saved.sidebar.mode == SidebarMode::Rail;
            let (row, tip) = match on {
                Some(Hovered::Row { row, at }) if rail || selected != Some(row) => {
                    (Some((row, Anchored { key: row, at })), None)
                }
                Some(Hovered::Button { text, keys, at }) => {
                    let tip = Tip {
                        text,
                        keys,
                        at: TipAt::Under(at),
                    };
                    (None, Some((TipOn::Button(at), tip)))
                }
                _ => (None, None),
            };
            let n = of(state, window)?;
            let card = n.card.point(Surface::TabCard, row, now);
            // leaving: only the shell's own tip (a page's goes with its page's word)
            let shell = matches!(hovercard::active(n.tip.hover), Some(TipOn::Button(_)));
            let tip = match tip {
                Some(_) => n.tip.point(Surface::Tooltip, tip, now),
                None if shell => n.tip.point(Surface::Tooltip, None, now),
                None => None,
            };
            run(state, window, Surface::TabCard, card, fx);
            run(state, window, Surface::Tooltip, tip, fx);
        }
        Action::DismissHover { window } => dismiss(state, Some(window), fx),
        Action::LinkHovered {
            tab,
            host,
            rest,
            now,
        } => {
            let window = state.session.tabs.get(&tab)?.window;
            let n = of(state, window)?;
            let hovered = !(host.is_empty() && rest.is_empty());
            // a link left in another page than the one the bubble follows is none of its business
            if !hovered && hovercard::active(n.status.hover) != Some(tab) {
                return None;
            }
            let on = hovered.then_some((tab, Link { tab, host, rest }));
            let event = n.status.point(Surface::StatusBubble, on, now);
            run(state, window, Surface::StatusBubble, event, fx);
        }
        Action::PageTip {
            tab,
            text,
            x,
            y,
            page,
            now,
        } => {
            let window = state.session.tabs.get(&tab)?.window;
            let n = of(state, window)?;
            let key = TipOn::Page(tab);
            let event = if text.is_empty() {
                // off the text: its hush is over, and a page the tip is not for says nothing
                n.hushed.take_if(|(t, _)| *t == tab);
                let ours = hovercard::active(n.tip.hover) == Some(key);
                ours.then(|| n.tip.point(Surface::Tooltip, None, now))
                    .flatten()
            } else if n
                .hushed
                .as_ref()
                .is_some_and(|(t, said)| *t == tab && *said == text)
            {
                None
            } else if hovercard::shown(n.tip.hover) == Some(key) && n.tip.of.text == text {
                // shown with these words: it stays where it showed, as Chromium's does
                n.tip.feed(Surface::Tooltip, Event::Enter { key, now })
            } else {
                let at = TipAt::Pointer { x, y, page };
                let tip = Tip {
                    text,
                    keys: String::new(),
                    at,
                };
                n.tip.point(Surface::Tooltip, Some((key, tip)), now)
            };
            run(state, window, Surface::Tooltip, event, fx);
        }
        Action::ShowToast {
            window,
            text,
            button,
            sticky,
            now,
        } => toast(state, window, text, button, sticky, now, fx),
        Action::ToastAnswered {
            window,
            toast,
            acted,
            alt,
        } => {
            let n = state.session.notices.get_mut(&window)?;
            if hovercard::shown(n.toast.hover) != Some(toast) || n.toast.of.id != toast {
                return None;
            }
            let then = if alt {
                n.toast.of.alt.as_ref().map(|b| *b.then.clone())
            } else if acted {
                n.toast.of.button.as_ref().map(|b| *b.then.clone())
            } else {
                n.toast.of.close.as_deref().cloned()
            };
            let event = n.toast.feed(Surface::Toast, Event::Dismiss);
            run(state, window, Surface::Toast, event, fx);
            return then;
        }
        Action::SidebarScroll {
            window,
            dx,
            dy,
            now,
        } => {
            let space = *state.session.windows.get(&window)?;
            let spaces: Vec<_> = state.saved.spaces.iter().map(|s| s.id).collect();
            let active = spaces.iter().position(|s| *s == space)?;
            let swipe = state.session.swipes.entry(window).or_default();
            let to = swipe.scroll(dx, dy, now as f64, active, spaces.len())?;
            let space = spaces[to];
            return Some(Action::ActivateSpace { window, space });
        }
        Action::Pointer { input } => state.session.input = touch::next(state.session.input, input),
        _ => {}
    }
    None
}

/// Shows a toast in `window` at `now` (ms, the store's clock), replacing the one there: `text`, with
/// a `button` that runs its action when pressed; for its `TOAST_TIMES` cell, or until answered when
/// `sticky`. The one toast mechanism: a reducer calls this, the host sends `Action::ShowToast`.
pub fn toast(
    state: &mut State,
    window: WindowId,
    text: String,
    button: Option<ToastButton>,
    sticky: bool,
    now: u64,
    fx: &mut Vec<crate::Effect>,
) {
    let Some(n) = of(state, window) else {
        return;
    };
    let id = n.toast.of.id + 1;
    let ms = TOAST_TIMES[usize::from(button.is_some())][usize::from(sticky)];
    n.toast.of = Toast {
        id,
        text,
        button,
        sticky,
        close: None,
        alt: None,
    };
    let event = match ms {
        Some(ms) => Event::ShowFor { key: id, now, ms },
        None => Event::Show { key: id },
    };
    let event = n.toast.feed(Surface::Toast, event);
    run(state, window, Surface::Toast, event, fx);
}

/// `window`'s toast goes if it is one that waits for an answer (`offers.rs`: it has a close).
pub(crate) fn dismiss_offer_toast(
    state: &mut State,
    window: WindowId,
    fx: &mut Vec<crate::Effect>,
) {
    let Some(n) = state.session.notices.get_mut(&window) else {
        return;
    };
    if n.toast.of.close.is_some() {
        let event = n.toast.feed(Surface::Toast, Event::Dismiss);
        run(state, window, Surface::Toast, event, fx);
    }
}

/// A press, a menu, a gesture or another surface in `window` (every window: `None`): no tab peek or
/// tooltip, and no instant next one. A page's tip it took stays away while its text is the same.
pub(crate) fn dismiss(state: &mut State, window: Option<WindowId>, fx: &mut Vec<crate::Effect>) {
    let windows: Vec<WindowId> = state.session.notices.keys().copied().collect();
    for w in windows
        .into_iter()
        .filter(|w| window.is_none_or(|x| x == *w))
    {
        let Some(n) = state.session.notices.get_mut(&w) else {
            continue;
        };
        if let Some(TipOn::Page(tab)) = hovercard::active(n.tip.hover) {
            n.hushed = Some((tab, n.tip.of.text.clone()));
        }
        let card = n.card.feed(Surface::TabCard, Event::Dismiss);
        let tip = n.tip.feed(Surface::Tooltip, Event::Dismiss);
        run(state, w, Surface::TabCard, card, fx);
        run(state, w, Surface::Tooltip, tip, fx);
    }
}

/// `window`'s status bubble and page tooltip go when the tab they follow is `gone` (closed, no
/// longer the page in front, or on a new document).
pub(crate) fn unlink(
    state: &mut State,
    window: WindowId,
    gone: impl Fn(TabId) -> bool,
    fx: &mut Vec<crate::Effect>,
) {
    let Some(n) = state.session.notices.get_mut(&window) else {
        return;
    };
    let hover = n.status.hover;
    let status = hovercard::shown(hover)
        .or(hovercard::active(hover))
        .is_some_and(&gone)
        .then(|| n.status.feed(Surface::StatusBubble, Event::Dismiss))
        .flatten();
    let hover = n.tip.hover;
    let tip = match hovercard::shown(hover).or(hovercard::active(hover)) {
        Some(TipOn::Page(tab)) if gone(tab) => n.tip.feed(Surface::Tooltip, Event::Dismiss),
        _ => None,
    };
    run(state, window, Surface::StatusBubble, status, fx);
    run(state, window, Surface::Tooltip, tip, fx);
}

/// Time passed: every notice whose time came moves on.
pub(crate) fn tick(state: &mut State, now: u64, fx: &mut Vec<crate::Effect>) {
    let windows: Vec<WindowId> = state.session.notices.keys().copied().collect();
    for window in windows {
        let Some(n) = state.session.notices.get_mut(&window) else {
            continue;
        };
        let events = [
            (
                Surface::TabCard,
                n.card.feed(Surface::TabCard, Event::Tick { now }),
            ),
            (
                Surface::Tooltip,
                n.tip.feed(Surface::Tooltip, Event::Tick { now }),
            ),
            (
                Surface::StatusBubble,
                n.status.feed(Surface::StatusBubble, Event::Tick { now }),
            ),
            (
                Surface::Toast,
                n.toast.feed(Surface::Toast, Event::Tick { now }),
            ),
        ];
        for (surface, event) in events {
            run(state, window, surface, event, fx);
        }
    }
}
