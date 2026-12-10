//! Password autofill drawn as wubble 0.6.6 drew it (tag v0.6.6, `crates/wubble-core/src/autofill.rs`,
//! `crates/wubble-ui/ui/components/autofill-menu.slint`, the owner's own): the dropdown of saved logins
//! under the focused field (`Surface::Autofill`), the key chip over the page while its site has saved
//! logins (`Surface::PasswordChip`), and the save or update prompt that takes the chip's place
//! (`Surface::PasswordPrompt`).
//!
//! Chrome's password manager stays the store, the filler and the judge (docs/decisions.md
//! "Passwords"): it decides what the dropdown offers and when it shows and hides, what a choice
//! fills, and when to offer to save. The host reports it here (`Action::AutofillInput`): the rows
//! of Chrome's autofill popup, its keys, its save bubble, and which tabs' pages have saved logins
//! (`Action::PasswordLogins`). This module owns only what wubble draws: which row is lit, which
//! surface shows, and what a gesture on them asks Chrome for (`Effect::Autofill`,
//! `Effect::PasswordAnswer`, `Effect::ShowLogins`). Nothing here sees a password.
//!
//! The rules 0.6.6 kept stay: the dropdown and the prompt are browser UI (TOP), never the page's;
//! a fill happens only on a user's choice (a click, or Enter or Tab on a lit row: Chrome's
//! controller then applies its own guard against a choice made too soon after it showed); TOP
//! never takes the keys, so nothing typed for the page can answer the prompt.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::reduce::step;
use crate::state::{Holder, State, TabId, WindowId};
use crate::surface::{Phase, Surface, SurfaceEvent};
use crate::video::Rect;

/// What a row of Chrome's dropdown is: one to choose (Chrome's `Suggestion::IsAcceptable`), one
/// that only opens its sub-popup (selectable, not acceptable), one only shown (a title, a notice),
/// or the rule between groups (`SuggestionType::kSeparator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowKind {
    Choice,
    Group,
    Inert,
    Separator,
}

/// A row of the dropdown as the host reads it from Chrome's suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// Chrome's main text (a username, "Manage passwords…").
    pub label: String,
    /// Its label under or beside it (the masked password, the site of an affiliated login).
    #[serde(default)]
    pub detail: String,
    /// The shell's glyph for Chrome's icon (`icons.tsx` names); empty: none.
    #[serde(default)]
    pub icon: String,
    pub kind: RowKind,
    /// The row has a sub-popup (Chrome's `Suggestion::children`: an address's fields).
    #[serde(default)]
    pub sub: bool,
    /// A payment row (a card, an IBAN): its texts must be Chrome's masked ones. The host's mark,
    /// read once as the rows come in ([`Row::scrubbed`]), never sent on.
    #[serde(default, skip_serializing)]
    pub pay: bool,
}

impl Row {
    /// A row the light can rest on (and the keys move over).
    fn lit(&self) -> bool {
        matches!(self.kind, RowKind::Choice | RowKind::Group)
    }

    /// The row with its texts scrubbed ([`scrub`]): no card number, IBAN or CVC reaches the state,
    /// whatever the host reads from Chrome. Chrome's own texts are masked already; this is the net.
    fn scrubbed(mut self) -> Row {
        self.label = scrub(&self.label, self.pay);
        self.detail = scrub(&self.detail, self.pay);
        self.pay = false;
        self
    }
}

/// `text`, or nothing if it shows a payment secret: a card number (13 to 19 digits that pass the
/// Luhn check, spaces and hyphens between them allowed), a whole IBAN (two letters, two digits and
/// more, no mask), and in a payment row any digit run over four (the last four are Chrome's mask's
/// visible part) or a bare 3 or 4 digits (a CVC).
fn scrub(text: &str, pay: bool) -> String {
    let (mut run, mut longest, mut cards) = (0, 0, false);
    let mut joined = String::new();
    // the sentinel ends the last group
    for c in text.chars().chain(['\0']) {
        match c {
            '0'..='9' => {
                run += 1;
                longest = longest.max(run);
                joined.push(c);
            }
            ' ' | '-' if run > 0 => run = 0,
            _ => {
                run = 0;
                cards |= (13..=19).contains(&joined.len()) && luhn(&joined);
                joined.clear();
            }
        }
    }
    let compact: String = text.chars().filter(|c| *c != ' ').collect();
    let iban = (15..=34).contains(&compact.len())
        && compact.chars().all(|c| c.is_ascii_alphanumeric())
        && compact[..2].chars().all(|c| c.is_ascii_uppercase())
        && compact[2..4].chars().all(|c| c.is_ascii_digit())
        && compact[4..].chars().any(|c| c.is_ascii_digit());
    let bare = text.trim();
    let cvc = pay && (3..=4).contains(&bare.len()) && bare.chars().all(|c| c.is_ascii_digit());
    if cards || iban || cvc || (pay && longest > 4) {
        String::new()
    } else {
        text.to_string()
    }
}

/// The Luhn check of a card number (ISO/IEC 7812): a string of digits.
fn luhn(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = u32::from(b - b'0');
            if i % 2 == 1 {
                let d = d * 2;
                d - if d > 9 { 9 } else { 0 }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Chrome's dropdown in a window: the field it hangs from and its rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dropdown {
    /// The host's id of the Chrome popup the rows are of: a gesture names it back.
    pub popup: u64,
    /// The field, in the window (TOP's px).
    pub field: Rect,
    pub rows: Vec<Row>,
    /// The lit row (keys, the pointer): Chrome previews it in the form. Always a choice or a group.
    pub selected: Option<usize>,
    /// The row whose sub-popup (`Autofill::sub`) is open or opening.
    #[serde(default)]
    pub open_sub: Option<usize>,
}

/// Chrome's offer to save (or update) a login: its save bubble, drawn as 0.6.6's prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    /// The host's id of the offer: the answer names it back.
    pub prompt: u64,
    /// Chrome's title ("Save password?", "Update password?").
    pub title: String,
    /// The login's username (its password stays Chrome's).
    pub username: String,
    /// An update of a saved login rather than a new one: the button says "Update".
    pub update: bool,
}

/// One window's autofill surfaces.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Autofill {
    pub dropdown: Option<Dropdown>,
    /// The sub-popup of `dropdown`'s row `open_sub` (an address's fields), its own Chrome popup:
    /// one level, as Chrome's address popups go. Its `field` is the dropdown's.
    #[serde(default)]
    pub sub: Option<Dropdown>,
    /// The keys go to the sub-popup (entered with Right, or the pointer in it).
    #[serde(default)]
    pub in_sub: bool,
    pub prompt: Option<Prompt>,
}

/// The keys Chrome hands its popup while the page's field has them (`PopupViewViews::
/// HandleKeyPressEvent`): the host passes these on, every other key stays the page's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Enter,
    Tab,
    Escape,
    /// Into the sub-popup of the lit row (right), and out of it (left).
    Right,
    Left,
    /// With Shift: forget the lit entry (Chrome's autocomplete history).
    Delete,
}

/// What Chrome reports (the host's actions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Input {
    /// Chrome's popup `popup` shows, or shows new rows, under `field`; `first`: Chrome selects its
    /// first row as it shows (`AutoselectFirstSuggestion`).
    Shown {
        popup: u64,
        field: Rect,
        rows: Vec<Row>,
        first: bool,
        /// The popup this is the sub-popup of; none for the dropdown itself.
        #[serde(default)]
        parent: Option<u64>,
    },
    /// Chrome hid it (a choice made, the field left, the page scrolled or gone).
    Hidden { popup: u64 },
    /// One of [`Key`] reached it.
    Key { popup: u64, key: Key },
    /// Chrome offers to save a login (its save bubble would show).
    Prompt(Prompt),
    /// Chrome took its offer back (the page went on, another offer came).
    PromptGone { prompt: u64 },
}

/// The prompt's buttons (0.6.6's `AutofillAnswer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Save,
    /// Never save for this site.
    Never,
    NotNow,
}

/// What the user does in TOP (the shell's actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gesture {
    /// The pointer is on row `i` of the dropdown, or left it.
    Point(Option<usize>),
    /// Row `i` was clicked.
    Pick(usize),
    /// The pointer is on row `i` of the sub-popup, or left it.
    PointSub(Option<usize>),
    /// Row `i` of the sub-popup was clicked.
    PickSub(usize),
    /// A button of the prompt.
    Answer(Answer),
    /// The key chip was clicked: Chrome's dropdown for the page's login form.
    Chip,
}

/// What a gesture or a key asks of Chrome's popup (the host's `AutofillPopupController`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Light (and preview) this row, or none (`SelectSuggestion`, `UnselectSuggestion`).
    Select(Option<usize>),
    /// Fill this row (`AcceptSuggestion`).
    Accept(usize),
    /// Close the popup (`Hide`, the user aborted).
    Dismiss,
    /// Open row `i`'s sub-popup (`OpenSubPopup`), unlit; `EnterSub`: with its first row lit.
    OpenSub(usize),
    EnterSub(usize),
    /// Close the open sub-popup (`HideSubPopup`).
    CloseSub,
    /// Forget row `i` (`RemoveSuggestion`).
    Remove(usize),
}

/// The choice `key` moves the light to from `from`, as Chrome's popup does: Up and Down step
/// through the choices and wrap, from none to the first or the last; Page Up and Page Down go to
/// the first and the last. The other keys do not move it.
fn moved(rows: &[Row], from: Option<usize>, key: Key) -> Option<usize> {
    let picks: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].lit()).collect();
    let (first, last) = (picks.first().copied(), picks.last().copied());
    let at = from.and_then(|s| picks.iter().position(|&i| i == s));
    match (key, at) {
        (Key::Down, Some(p)) => Some(picks[(p + 1) % picks.len()]),
        (Key::Up, Some(p)) => Some(picks[(p + picks.len() - 1) % picks.len()]),
        (Key::Down | Key::PageUp, _) => first,
        (Key::Up | Key::PageDown, _) => last,
        (Key::Enter | Key::Tab | Key::Escape | Key::Right | Key::Left | Key::Delete, _) => from,
    }
}

/// What the store asks of Chrome's popups: a command for the popup (the dropdown, or its sub-popup) it names.
type Calls = Vec<(u64, Command)>;

/// Lights `to` (a choice or a group, or none): Chrome hears only a change.
fn light(d: &mut Dropdown, to: Option<usize>, calls: &mut Calls) {
    let to = to.filter(|&i| d.rows.get(i).is_some_and(Row::lit));
    if d.selected != to {
        d.selected = to;
        calls.push((d.popup, Command::Select(to)));
    }
}

/// Fills row `row` of `d` if it is a choice.
fn accept(d: &Dropdown, row: usize, calls: &mut Calls) {
    if d.rows.get(row).is_some_and(|r| r.kind == RowKind::Choice) {
        calls.push((d.popup, Command::Accept(row)));
    }
}

/// The popup the keys go to: the sub-popup once they entered it, else the dropdown.
fn target(a: &mut Autofill) -> Option<&mut Dropdown> {
    if a.in_sub && a.sub.is_some() {
        a.sub.as_mut()
    } else {
        a.dropdown.as_mut()
    }
}

/// Closes the sub-popup, if one is open or opening: the store forgets it with the command.
fn close_sub(a: &mut Autofill, calls: &mut Calls) {
    let Some(d) = a.dropdown.as_mut() else { return };
    if d.open_sub.take().is_some() || a.sub.is_some() {
        calls.push((d.popup, Command::CloseSub));
    }
    a.sub = None;
    a.in_sub = false;
}

/// Opens row `row`'s sub-popup (`enter`: with the keys in it, its first row lit), after closing another.
fn open_sub(a: &mut Autofill, row: usize, enter: bool, calls: &mut Calls) {
    close_sub(a, calls);
    if let Some(d) = a.dropdown.as_mut() {
        d.open_sub = Some(row);
        calls.push((
            d.popup,
            if enter {
                Command::EnterSub(row)
            } else {
                Command::OpenSub(row)
            },
        ));
    }
}

/// The pointer on row `row` of the dropdown: it lights, and a row with a sub-popup opens it (the one
/// before closes); the pointer leaving the list leaves the sub-popup open for the pointer to reach.
fn point(a: &mut Autofill, row: Option<usize>, calls: &mut Calls) {
    let Some(d) = a.dropdown.as_mut() else { return };
    light(d, row, calls);
    let Some(i) = row.filter(|&i| d.rows.get(i).is_some_and(Row::lit)) else {
        return;
    };
    let want = d.rows[i].sub.then_some(i);
    let open = d.open_sub;
    a.in_sub = false;
    if want != open {
        close_sub(a, calls);
        if let Some(i) = want {
            open_sub(a, i, false, calls);
        }
    }
}

/// What `key` does: Escape closes the sub-popup, else the dropdown; Right enters the lit row's
/// sub-popup, Left leaves it; Enter and Tab fill the lit row (Chrome's row and popup views); Shift+Delete
/// forgets it; the rest move the light, and the light leaving a row closes that row's sub-popup.
fn press(a: &mut Autofill, key: Key, calls: &mut Calls) {
    match key {
        Key::Escape if a.sub.is_some() => close_sub(a, calls),
        Key::Escape => calls.extend(a.dropdown.as_ref().map(|d| (d.popup, Command::Dismiss))),
        Key::Left => close_sub(a, calls),
        Key::Right if !a.in_sub => {
            let Some(d) = a.dropdown.as_ref() else { return };
            let Some(i) = d.selected.filter(|&i| d.rows[i].sub) else {
                return;
            };
            if d.open_sub == Some(i) && a.sub.is_some() {
                a.in_sub = true;
                if let Some(sub) = a.sub.as_mut() {
                    let to = moved(&sub.rows, None, Key::Down);
                    light(sub, to, calls);
                }
            } else {
                open_sub(a, i, true, calls);
            }
        }
        Key::Right => {}
        Key::Enter | Key::Tab => {
            if let Some(d) = target(a).as_ref() {
                d.selected.inspect(|&i| accept(d, i, calls));
            }
        }
        Key::Delete => {
            if let Some(d) = target(a).as_ref() {
                calls.extend(d.selected.map(|i| (d.popup, Command::Remove(i))));
            }
        }
        Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
            let in_sub = a.in_sub && a.sub.is_some();
            if let Some(d) = target(a) {
                let to = moved(&d.rows, d.selected, key);
                light(d, to, calls);
            }
            let (lit, open) = a
                .dropdown
                .as_ref()
                .map_or((None, None), |d| (d.selected, d.open_sub));
            if !in_sub && open.is_some() && lit != open {
                close_sub(a, calls);
            }
        }
    }
}

/// `calls` for `window`, as effects.
fn effects(window: WindowId, calls: Calls) -> impl Iterator<Item = Effect> {
    calls
        .into_iter()
        .map(move |(popup, command)| Effect::Autofill {
            window,
            popup,
            command,
        })
}

/// The tab whose page the key chip in `window` offers to fill: the window's selected row's, while
/// its site has saved logins and no prompt takes the chip's place.
fn chip_tab(state: &State, window: WindowId) -> Option<TabId> {
    let prompting = state
        .session
        .autofill
        .get(&window)
        .is_some_and(|a| a.prompt.is_some());
    let space = state.session.windows.get(&window)?;
    let row = state.saved.space(*space)?.active?;
    let tab = state.session.tab_of(Holder::Row(row))?;
    (!prompting && state.session.logins.contains(&tab)).then_some(tab)
}

/// Chrome's report `input` for `window`: the rows and the surfaces follow it.
pub(crate) fn apply(
    state: &mut State,
    window: WindowId,
    input: Input,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    state.session.windows.get(&window)?;
    let a = state.session.autofill.entry(window).or_default();
    let mut surface = None;
    match input {
        Input::Shown {
            popup,
            field,
            rows,
            first,
            parent,
        } => {
            let rows: Vec<Row> = rows.into_iter().map(Row::scrubbed).collect();
            let mut calls = Calls::new();
            if let Some(parent) = parent {
                // a sub-popup of the dropdown showing
                let root = a.dropdown.as_ref().filter(|d| d.popup == parent)?;
                let was = a.sub.take().filter(|d| d.popup == popup);
                let lit = was.and_then(|d| d.selected);
                let mut d = Dropdown {
                    popup,
                    field: root.field,
                    rows,
                    selected: None,
                    open_sub: None,
                };
                let to = if first {
                    moved(&d.rows, None, Key::Down)
                } else {
                    lit
                };
                light(&mut d, to, &mut calls);
                a.in_sub = first;
                a.sub = Some(d);
                fx.extend(effects(window, calls));
                return Some(());
            }
            let was = a.dropdown.take();
            if was.is_none() {
                surface = Some((Surface::Autofill, SurfaceEvent::Open));
            }
            // the lit row (and its sub-popup) stay while the new rows still have them
            let same = was.filter(|d| d.popup == popup);
            if same.is_none() {
                a.sub = None;
                a.in_sub = false;
            }
            let lit = same.as_ref().and_then(|d| d.selected);
            let mut d = Dropdown {
                popup,
                field,
                rows,
                selected: lit,
                open_sub: same.and_then(|d| d.open_sub),
            };
            let to = if first {
                moved(&d.rows, None, Key::Down)
            } else {
                lit
            };
            light(&mut d, to, &mut calls);
            a.dropdown = Some(d);
            fx.extend(effects(window, calls));
        }
        Input::Hidden { popup } => {
            if a.sub.as_ref().is_some_and(|d| d.popup == popup) {
                a.sub = None;
                a.in_sub = false;
                if let Some(d) = a.dropdown.as_mut() {
                    d.open_sub = None;
                }
            } else if a.dropdown.as_ref().is_some_and(|d| d.popup == popup) {
                a.dropdown = None;
                a.sub = None;
                a.in_sub = false;
                surface = Some((Surface::Autofill, SurfaceEvent::Close));
            }
        }
        Input::Key { popup, key } => {
            a.dropdown.as_ref().filter(|d| d.popup == popup)?;
            let mut calls = Calls::new();
            press(a, key, &mut calls);
            fx.extend(effects(window, calls));
        }
        Input::Prompt(prompt) => {
            a.prompt = Some(prompt);
            surface = Some((Surface::PasswordPrompt, SurfaceEvent::Open));
        }
        Input::PromptGone { prompt } => {
            if a.prompt.as_ref().is_some_and(|p| p.prompt == prompt) {
                a.prompt = None;
                surface = Some((Surface::PasswordPrompt, SurfaceEvent::Close));
            }
        }
    }
    if let Some((which, event)) = surface {
        step(state, window, which, event, fx);
    }
    Some(())
}

/// The user's `gesture` in `window`'s autofill surfaces.
pub(crate) fn gesture(
    state: &mut State,
    window: WindowId,
    gesture: Gesture,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    if gesture == Gesture::Chip {
        let tab = chip_tab(state, window)?;
        fx.push(Effect::ShowLogins { tab });
        return Some(());
    }
    let a = state.session.autofill.get_mut(&window)?;
    if let Gesture::Answer(answer) = gesture {
        let prompt = a.prompt.take()?;
        fx.push(Effect::PasswordAnswer {
            window,
            prompt: prompt.prompt,
            answer,
        });
        step(
            state,
            window,
            Surface::PasswordPrompt,
            SurfaceEvent::Close,
            fx,
        );
        return Some(());
    }
    a.dropdown.as_ref()?;
    let mut calls = Calls::new();
    match gesture {
        Gesture::Point(row) => point(a, row, &mut calls),
        Gesture::Pick(row) => accept(a.dropdown.as_ref()?, row, &mut calls),
        Gesture::PointSub(row) => {
            if let Some(d) = a.sub.as_mut() {
                light(d, row, &mut calls);
                a.in_sub = d.selected.is_some();
            }
        }
        Gesture::PickSub(row) => {
            if let Some(d) = a.sub.as_ref() {
                accept(d, row, &mut calls);
            }
        }
        Gesture::Answer(_) | Gesture::Chip => {}
    }
    fx.extend(effects(window, calls));
    Some(())
}

/// After every action: rows of windows and tabs gone go, and the key chip shows in each window
/// exactly while [`chip_tab`] has a tab (a tab switch, a page with logins, a prompt come and gone).
pub(crate) fn settle(state: &mut State, fx: &mut Vec<Effect>) {
    let windows = &state.session.windows;
    state
        .session
        .autofill
        .retain(|w, a| windows.contains_key(w) && (a.dropdown.is_some() || a.prompt.is_some()));
    let tabs = &state.session.tabs;
    state.session.logins.retain(|t| tabs.contains_key(t));
    let all: Vec<WindowId> = state.session.windows.keys().copied().collect();
    for window in all {
        let want = chip_tab(state, window).is_some();
        let phase = state
            .session
            .surfaces
            .get(&window)
            .and_then(|s| s.get(&Surface::PasswordChip))
            .copied()
            .unwrap_or_default();
        let shown = matches!(phase, Phase::Opening | Phase::Open);
        if want != shown {
            let event = if want {
                SurfaceEvent::Open
            } else {
                SurfaceEvent::Close
            };
            step(state, window, Surface::PasswordChip, event, fx);
        }
    }
}

/// The tabs whose page has saved logins Chrome would fill, as the host reports them.
pub(crate) fn logins(state: &mut State, tab: TabId, on: bool) {
    let logins: &mut BTreeSet<TabId> = &mut state.session.logins;
    if on {
        logins.insert(tab);
    } else {
        logins.remove(&tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::reduce;
    use crate::state::{Holder, ItemId, Node, Page, Place, SpaceId, Tab};
    use crate::surface::Step;

    const W: WindowId = WindowId(1);
    const S1: SpaceId = SpaceId(1);
    const FIELD: Rect = Rect {
        x: 40.0,
        y: 120.0,
        w: 240.0,
        h: 30.0,
    };

    fn row(kind: RowKind) -> Row {
        Row {
            label: "ann".into(),
            detail: "••••••".into(),
            icon: "key".into(),
            kind,
            sub: false,
            pay: false,
        }
    }

    /// Choices at 0, 2 and 4: two logins, a rule, a title, then "Manage passwords…".
    fn rows() -> Vec<Row> {
        use RowKind::*;
        [Choice, Separator, Choice, Inert, Choice].map(row).to_vec()
    }

    /// `W` shows space 1 with rows a and b, with live tabs 7 and 8 (a selected).
    fn world() -> (State, [TabId; 2], [ItemId; 2]) {
        let mut s = State::default();
        let mut add = |n: u64| {
            let page = Page {
                url: format!("https://{n}.test/"),
                title: String::new(),
            };
            let r = s.saved.add_page(page.clone());
            s.saved
                .list_mut(&Place::Tabs(S1))
                .unwrap()
                .push(Node::Row(r));
            let t = Tab::new(Holder::Row(r), W, page, Default::default());
            s.session.tabs.insert(TabId(n), t);
            r
        };
        let (a, b) = (add(7), add(8));
        s.saved.space_mut(S1).unwrap().active = Some(a);
        s.session.windows.insert(W, S1);
        (s, [TabId(7), TabId(8)], [a, b])
    }

    fn input(s: &mut State, input: Input) -> Vec<Effect> {
        reduce(s, A::AutofillInput { window: W, input })
    }

    fn gesture(s: &mut State, gesture: Gesture) -> Vec<Effect> {
        reduce(s, A::AutofillUse { window: W, gesture })
    }

    fn shown(popup: u64, rows: Vec<Row>, first: bool) -> Input {
        Input::Shown {
            popup,
            field: FIELD,
            rows,
            first,
            parent: None,
        }
    }

    fn overlay(surface: Surface, step: Step) -> Effect {
        Effect::Overlay {
            window: W,
            surface,
            step,
        }
    }

    fn command(popup: u64, command: Command) -> Effect {
        Effect::Autofill {
            window: W,
            popup,
            command,
        }
    }

    fn lit(s: &State) -> Option<usize> {
        s.session.autofill[&W].dropdown.as_ref().unwrap().selected
    }

    #[test]
    fn keys_move_the_light_as_chromes_popup_does() {
        use Key::*;
        let cases = [
            ("down from none: the first", None, Down, Some(0)),
            ("up from none: the last", None, Up, Some(4)),
            ("down skips the rule", Some(0), Down, Some(2)),
            ("down skips the title", Some(2), Down, Some(4)),
            ("down wraps", Some(4), Down, Some(0)),
            ("up wraps", Some(0), Up, Some(4)),
            ("up skips the rule", Some(2), Up, Some(0)),
            ("page up: the first", Some(4), PageUp, Some(0)),
            ("page down: the last", Some(0), PageDown, Some(4)),
            ("page up from none", None, PageUp, Some(0)),
            ("page down from none", None, PageDown, Some(4)),
            ("enter does not move it", Some(2), Enter, Some(2)),
            ("tab does not move it", Some(2), Tab, Some(2)),
            ("escape does not move it", None, Escape, None),
        ];
        for (name, from, key, want) in cases {
            assert_eq!(moved(&rows(), from, key), want, "{name}");
        }
        let none = [row(RowKind::Inert), row(RowKind::Separator)];
        assert_eq!(moved(&none, None, Down), None, "no choice to light");
        assert_eq!(moved(&[], None, Up), None, "no rows");
    }

    #[test]
    fn the_dropdown_shows_and_hides_with_chromes_popup() {
        let (mut s, ..) = world();
        assert_eq!(
            input(&mut s, shown(3, rows(), false)),
            [overlay(Surface::Autofill, Step::Show)]
        );
        let d = s.session.autofill[&W].dropdown.clone().unwrap();
        assert_eq!(
            (d.popup, d.field, d.rows.len(), d.selected),
            (3, FIELD, 5, None)
        );
        // new rows (the user typed) are no new surface
        assert_eq!(input(&mut s, shown(3, rows()[..3].to_vec(), false)), []);
        assert_eq!(
            s.session.autofill[&W].dropdown.as_ref().unwrap().rows.len(),
            3
        );
        // another popup's end is not this one's
        assert_eq!(input(&mut s, Input::Hidden { popup: 9 }), []);
        // hidden before TOP presented it: nothing to animate out
        assert_eq!(
            input(&mut s, Input::Hidden { popup: 3 }),
            [overlay(Surface::Autofill, Step::Hide)]
        );
        assert!(s.session.autofill.is_empty());
        assert_eq!(input(&mut s, Input::Hidden { popup: 3 }), [], "twice");
    }

    #[test]
    fn a_popup_chrome_autoselects_lights_its_first_choice() {
        let (mut s, ..) = world();
        let mut first = rows();
        first[0].kind = RowKind::Inert;
        let fx = input(&mut s, shown(3, first, true));
        assert_eq!(
            fx,
            [
                command(3, Command::Select(Some(2))),
                overlay(Surface::Autofill, Step::Show)
            ]
        );
        assert_eq!(lit(&s), Some(2));
    }

    #[test]
    fn new_rows_keep_the_light_while_they_still_have_it() {
        let (mut s, ..) = world();
        input(&mut s, shown(3, rows(), false));
        input(
            &mut s,
            Input::Key {
                popup: 3,
                key: Key::PageDown,
            },
        );
        assert_eq!(lit(&s), Some(4));
        assert_eq!(input(&mut s, shown(3, rows(), false)), [], "the same rows");
        assert_eq!(lit(&s), Some(4));
        assert_eq!(
            input(&mut s, shown(3, rows()[..3].to_vec(), false)),
            [command(3, Command::Select(None))],
            "row 4 is gone"
        );
        assert_eq!(lit(&s), None);
        input(
            &mut s,
            Input::Key {
                popup: 3,
                key: Key::Down,
            },
        );
        // another popup in its place starts dark, as Chrome's new popup does
        assert_eq!(input(&mut s, shown(4, rows(), false)), []);
        assert_eq!(lit(&s), None);
    }

    #[test]
    fn keys_light_fill_and_dismiss() {
        let (mut s, ..) = world();
        input(&mut s, shown(3, rows(), false));
        let mut key = |key| input(&mut s, Input::Key { popup: 3, key });
        assert_eq!(key(Key::Enter), [], "enter with no row lit is the page's");
        assert_eq!(key(Key::Tab), [], "so is tab");
        assert_eq!(key(Key::Down), [command(3, Command::Select(Some(0)))]);
        assert_eq!(key(Key::Down), [command(3, Command::Select(Some(2)))]);
        assert_eq!(key(Key::PageUp), [command(3, Command::Select(Some(0)))]);
        assert_eq!(key(Key::PageUp), [], "already there");
        assert_eq!(key(Key::Enter), [command(3, Command::Accept(0))]);
        assert_eq!(key(Key::Tab), [command(3, Command::Accept(0))]);
        assert_eq!(key(Key::Escape), [command(3, Command::Dismiss)]);
        // Chrome hides it on a choice or Escape; until then it stays
        assert!(s.session.autofill[&W].dropdown.is_some());
        assert_eq!(
            input(
                &mut s,
                Input::Key {
                    popup: 9,
                    key: Key::Down
                }
            ),
            [],
            "another popup's key"
        );
    }

    #[test]
    fn the_pointer_lights_choices_and_a_click_fills_one() {
        let (mut s, ..) = world();
        assert_eq!(gesture(&mut s, Gesture::Point(Some(0))), [], "no dropdown");
        input(&mut s, shown(3, rows(), false));
        let cases = [
            (
                "a choice lights",
                Gesture::Point(Some(2)),
                vec![command(3, Command::Select(Some(2)))],
            ),
            ("the same again", Gesture::Point(Some(2)), vec![]),
            (
                "the rule darkens it",
                Gesture::Point(Some(1)),
                vec![command(3, Command::Select(None))],
            ),
            ("a title stays dark", Gesture::Point(Some(3)), vec![]),
            ("past the rows", Gesture::Point(Some(9)), vec![]),
            (
                "on a choice",
                Gesture::Point(Some(4)),
                vec![command(3, Command::Select(Some(4)))],
            ),
            (
                "left the list",
                Gesture::Point(None),
                vec![command(3, Command::Select(None))],
            ),
            (
                "a click on a choice fills it",
                Gesture::Pick(2),
                vec![command(3, Command::Accept(2))],
            ),
            ("a click on the rule", Gesture::Pick(1), vec![]),
            ("a click on a title", Gesture::Pick(3), vec![]),
            ("a click past the rows", Gesture::Pick(5), vec![]),
        ];
        for (name, g, want) in cases {
            assert_eq!(gesture(&mut s, g), want, "{name}");
        }
    }

    fn prompt(id: u64) -> Prompt {
        Prompt {
            prompt: id,
            title: "Save password?".into(),
            username: "ann".into(),
            update: false,
        }
    }

    #[test]
    fn the_prompt_shows_until_answered_or_taken_back() {
        let (mut s, ..) = world();
        assert_eq!(
            input(&mut s, Input::Prompt(prompt(5))),
            [overlay(Surface::PasswordPrompt, Step::Show)]
        );
        assert_eq!(s.session.autofill[&W].prompt, Some(prompt(5)));
        assert_eq!(
            gesture(&mut s, Gesture::Pick(0)),
            [],
            "no dropdown to pick in"
        );
        assert_eq!(
            gesture(&mut s, Gesture::Answer(Answer::Never)),
            [
                Effect::PasswordAnswer {
                    window: W,
                    prompt: 5,
                    answer: Answer::Never
                },
                overlay(Surface::PasswordPrompt, Step::Hide)
            ]
        );
        assert!(s.session.autofill.is_empty());
        assert_eq!(
            gesture(&mut s, Gesture::Answer(Answer::Save)),
            [],
            "answered"
        );
        assert_eq!(
            input(&mut s, Input::PromptGone { prompt: 5 }),
            [],
            "gone already"
        );
        input(&mut s, Input::Prompt(prompt(6)));
        assert_eq!(
            input(&mut s, Input::PromptGone { prompt: 5 }),
            [],
            "not this one"
        );
        assert_eq!(
            input(&mut s, Input::PromptGone { prompt: 6 }),
            [overlay(Surface::PasswordPrompt, Step::Hide)]
        );
    }

    #[test]
    fn the_chip_shows_while_the_selected_page_has_logins() {
        let (mut s, [t7, t8], _) = world();
        let chip = |step| overlay(Surface::PasswordChip, step);
        assert_eq!(gesture(&mut s, Gesture::Chip), [], "no logins");
        assert_eq!(
            reduce(&mut s, A::PasswordLogins { tab: t8, on: true }),
            [],
            "not selected"
        );
        assert_eq!(
            reduce(&mut s, A::PasswordLogins { tab: t7, on: true }),
            [chip(Step::Show)]
        );
        assert_eq!(
            reduce(&mut s, A::PasswordLogins { tab: t7, on: true }),
            [],
            "twice"
        );
        assert_eq!(
            gesture(&mut s, Gesture::Chip),
            [Effect::ShowLogins { tab: t7 }]
        );
        // the prompt takes its place, and gives it back
        assert_eq!(
            input(&mut s, Input::Prompt(prompt(5))),
            [
                overlay(Surface::PasswordPrompt, Step::Show),
                chip(Step::Hide)
            ]
        );
        assert_eq!(gesture(&mut s, Gesture::Chip), [], "hidden by the prompt");
        let fx = gesture(&mut s, Gesture::Answer(Answer::NotNow));
        assert_eq!(
            fx[1..],
            [
                overlay(Surface::PasswordPrompt, Step::Hide),
                chip(Step::Show)
            ]
        );
        // the page lost its logins
        assert_eq!(
            reduce(&mut s, A::PasswordLogins { tab: t7, on: false }),
            [chip(Step::Hide)]
        );
    }

    #[test]
    fn the_chip_follows_the_selected_row_and_its_tab() {
        let (mut s, [t7, t8], [_, b]) = world();
        let chip = |step| overlay(Surface::PasswordChip, step);
        reduce(&mut s, A::PasswordLogins { tab: t7, on: true });
        let fx = reduce(&mut s, A::Activate { window: W, row: b });
        assert!(fx.contains(&chip(Step::Hide)), "{fx:?}");
        reduce(&mut s, A::PasswordLogins { tab: t8, on: true });
        assert_eq!(
            s.session.surfaces[&W].get(&Surface::PasswordChip),
            Some(&Phase::Opening)
        );
        reduce(&mut s, A::TabClosed { tab: t8 });
        assert!(!s.session.logins.contains(&t8), "a closed tab's logins go");
    }

    #[test]
    fn a_window_gone_takes_its_rows() {
        let (mut s, [t7, _], _) = world();
        input(&mut s, shown(3, rows(), false));
        input(&mut s, Input::Prompt(prompt(5)));
        reduce(&mut s, A::PasswordLogins { tab: t7, on: true });
        reduce(&mut s, A::WindowClosed { window: W });
        assert!(s.session.autofill.is_empty() && s.session.surfaces.is_empty());
        assert_eq!(input(&mut s, shown(3, rows(), false)), [], "no window");
        assert!(s.session.autofill.is_empty());
    }

    /// The store's autofill rows reach BOTTOM, TOP and every page that hears the state: they hold
    /// Chrome's labels (the username, the masked password) and nothing more. A field the host
    /// might send besides (a password, a payload) never lands in the state.
    #[test]
    fn the_state_never_holds_a_password() {
        let (mut s, _, _) = world();
        let secret = "hunter2";
        let row = serde_json::json!({"label": "ann", "detail": "•••••••", "icon": "key", "kind": "Choice",
            "password": secret, "payload": {"password": secret}});
        let shown = serde_json::json!({"Shown": {"popup": 3, "field": FIELD, "rows": [row], "first": false,
            "password": secret}});
        let offer = serde_json::json!({"Prompt": {"prompt": 5, "title": "Save password?", "username": "ann",
            "update": false, "password": secret, "password_value": secret}});
        for input in [shown, offer] {
            input_json(&mut s, input);
        }
        let saved = serde_json::to_value(&s.session.autofill).unwrap();
        let mut keys = BTreeSet::new();
        let mut texts = BTreeSet::new();
        walk(&saved, &mut keys, &mut texts);
        let want_keys = [
            "dropdown", "prompt", "popup", "field", "x", "y", "w", "h", "rows", "label", "detail",
            "icon", "kind", "sub", "selected", "open_sub", "in_sub", "title", "username", "update",
        ];
        assert_eq!(
            keys,
            want_keys.into_iter().map(String::from).collect(),
            "{saved}"
        );
        let want_texts = ["ann", "•••••••", "key", "Choice", "Save password?"];
        assert_eq!(
            texts,
            want_texts.into_iter().map(String::from).collect(),
            "{saved}"
        );
        assert!(!saved.to_string().contains(secret));
    }

    /// Rows 0 and 2 are choices with a sub-popup, row 1 a choice without one: an address, a phone, an address.
    fn address_rows() -> Vec<Row> {
        let mut rows: Vec<Row> = [RowKind::Choice; 3].map(row).to_vec();
        rows[0].sub = true;
        rows[2].sub = true;
        rows
    }

    fn sub_shown(popup: u64, parent: u64, first: bool) -> Input {
        Input::Shown {
            popup,
            field: FIELD,
            rows: [RowKind::Choice; 2].map(row).to_vec(),
            first,
            parent: Some(parent),
        }
    }

    fn key(s: &mut State, key: Key) -> Vec<Effect> {
        input(s, Input::Key { popup: 3, key })
    }

    fn sub_of(s: &State) -> Option<(u64, Option<usize>, bool)> {
        let a = &s.session.autofill[&W];
        a.sub.as_ref().map(|d| (d.popup, d.selected, a.in_sub))
    }

    #[test]
    fn the_pointer_opens_a_rows_sub_popup_and_the_next_row_closes_it() {
        let (mut s, ..) = world();
        input(&mut s, shown(3, address_rows(), false));
        assert_eq!(
            gesture(&mut s, Gesture::Point(Some(0))),
            [
                command(3, Command::Select(Some(0))),
                command(3, Command::OpenSub(0))
            ]
        );
        assert_eq!(input(&mut s, sub_shown(4, 3, false)), []);
        assert_eq!(sub_of(&s), Some((4, None, false)));
        assert_eq!(gesture(&mut s, Gesture::Point(Some(0))), [], "the same row");
        assert_eq!(
            gesture(&mut s, Gesture::Point(None)),
            [command(3, Command::Select(None))],
            "leaving the list for the sub-popup leaves it open"
        );
        assert!(sub_of(&s).is_some());
        // the pointer in the sub-popup lights and fills its rows there
        assert_eq!(
            gesture(&mut s, Gesture::PointSub(Some(1))),
            [command(4, Command::Select(Some(1)))]
        );
        assert_eq!(sub_of(&s), Some((4, Some(1), true)));
        assert_eq!(
            gesture(&mut s, Gesture::PickSub(1)),
            [command(4, Command::Accept(1))]
        );
        assert_eq!(gesture(&mut s, Gesture::PickSub(5)), []);
        // a row with none closes it
        assert_eq!(
            gesture(&mut s, Gesture::Point(Some(1))),
            [
                command(3, Command::Select(Some(1))),
                command(3, Command::CloseSub)
            ]
        );
        assert_eq!(sub_of(&s), None);
        // Chrome's later word on the closed sub-popup changes nothing
        assert_eq!(input(&mut s, Input::Hidden { popup: 4 }), []);
        // one sub-popup at a time: row 2 after row 0
        gesture(&mut s, Gesture::Point(Some(0)));
        assert_eq!(
            gesture(&mut s, Gesture::Point(Some(2))),
            [
                command(3, Command::Select(Some(2))),
                command(3, Command::CloseSub),
                command(3, Command::OpenSub(2))
            ]
        );
    }

    #[test]
    fn the_keys_enter_and_leave_a_sub_popup() {
        let (mut s, ..) = world();
        input(&mut s, shown(3, address_rows(), false));
        assert_eq!(key(&mut s, Key::Right), [], "no row lit");
        key(&mut s, Key::Down);
        key(&mut s, Key::Down);
        assert_eq!(key(&mut s, Key::Right), [], "a row with no sub-popup");
        key(&mut s, Key::Up);
        assert_eq!(key(&mut s, Key::Right), [command(3, Command::EnterSub(0))]);
        // Chrome lights its first row as it shows
        assert_eq!(
            input(&mut s, sub_shown(4, 3, true)),
            [command(4, Command::Select(Some(0)))]
        );
        assert_eq!(sub_of(&s), Some((4, Some(0), true)));
        assert_eq!(
            key(&mut s, Key::Down),
            [command(4, Command::Select(Some(1)))]
        );
        assert_eq!(key(&mut s, Key::Enter), [command(4, Command::Accept(1))]);
        assert_eq!(key(&mut s, Key::Left), [command(3, Command::CloseSub)]);
        assert_eq!(sub_of(&s), None);
        assert_eq!(key(&mut s, Key::Left), [], "nothing to leave");
        // Escape closes the sub-popup first, then the dropdown
        key(&mut s, Key::Right);
        input(&mut s, sub_shown(5, 3, true));
        assert_eq!(key(&mut s, Key::Escape), [command(3, Command::CloseSub)]);
        assert_eq!(key(&mut s, Key::Escape), [command(3, Command::Dismiss)]);
        // the dropdown's light moving off the row closes its sub-popup
        key(&mut s, Key::Right);
        input(&mut s, sub_shown(6, 3, false));
        assert_eq!(
            key(&mut s, Key::Down),
            [
                command(3, Command::Select(Some(1))),
                command(3, Command::CloseSub)
            ]
        );
        // Right again on an open one enters it
        key(&mut s, Key::Up);
        key(&mut s, Key::Right);
        input(&mut s, sub_shown(7, 3, false));
        assert_eq!(sub_of(&s), Some((7, None, false)));
        assert_eq!(
            key(&mut s, Key::Right),
            [command(7, Command::Select(Some(0)))]
        );
        assert_eq!(sub_of(&s), Some((7, Some(0), true)));
        // Chrome hiding the dropdown takes the sub-popup
        input(&mut s, Input::Hidden { popup: 3 });
        assert!(s.session.autofill.is_empty());
        // a sub-popup of a popup that is not showing is nothing
        assert_eq!(input(&mut s, sub_shown(8, 3, false)), []);
        assert!(s.session.autofill.is_empty());
    }

    #[test]
    fn shift_delete_forgets_the_lit_entry() {
        let (mut s, ..) = world();
        input(&mut s, shown(3, rows(), false));
        assert_eq!(key(&mut s, Key::Delete), [], "nothing lit");
        key(&mut s, Key::Down);
        assert_eq!(key(&mut s, Key::Delete), [command(3, Command::Remove(0))]);
    }

    #[test]
    fn a_group_row_lights_but_does_not_fill() {
        let (mut s, ..) = world();
        let mut group = address_rows();
        group[0].kind = RowKind::Group;
        input(&mut s, shown(3, group, false));
        assert_eq!(
            key(&mut s, Key::Down),
            [command(3, Command::Select(Some(0)))]
        );
        assert_eq!(key(&mut s, Key::Enter), []);
        assert_eq!(gesture(&mut s, Gesture::Pick(0)), []);
        assert_eq!(key(&mut s, Key::Right), [command(3, Command::EnterSub(0))]);
    }

    #[test]
    fn payment_secrets_never_reach_the_state() {
        let cases = [
            ("a card number", "4111 1111 1111 1111", false, ""),
            ("with hyphens", "4111-1111-1111-1111", false, ""),
            ("without gaps", "5500000000000004", false, ""),
            ("a masked card", "Visa ••••1234", true, "Visa ••••1234"),
            (
                "a masked card, split",
                "•••• •••• •••• 1234",
                true,
                "•••• •••• •••• 1234",
            ),
            ("its expiry", "Expires 12/2030", true, "Expires 12/2030"),
            (
                "a phone number is not a card",
                "+1 650 555 1234",
                false,
                "+1 650 555 1234",
            ),
            (
                "a number failing Luhn",
                "1234 5678 9012 3456",
                false,
                "1234 5678 9012 3456",
            ),
            ("a whole IBAN", "CH93 0076 2011 6238 5295 7", false, ""),
            (
                "a masked IBAN",
                "CH93 •••• •••• •••• 5295 7",
                false,
                "CH93 •••• •••• •••• 5295 7",
            ),
            ("a CVC in a payment row", "123", true, ""),
            ("a number in plain text", "2024", false, "2024"),
            ("long digits in a payment row", "123456", true, ""),
            ("a street", "12 Main Street", false, "12 Main Street"),
        ];
        for (name, text, pay, want) in cases {
            assert_eq!(scrub(text, pay), want, "{name}");
        }
        // through the host's input, rows and sub-popup rows alike
        let (mut s, ..) = world();
        let card = |label: &str, detail: &str| {
            let mut r = row(RowKind::Choice);
            (r.label, r.detail, r.pay) = (label.into(), detail.into(), true);
            r
        };
        let rows = vec![
            card("Visa 4111 1111 1111 1111", "123"),
            card("CH9300762011623852957", "Visa ••••1111"),
        ];
        input(&mut s, shown(3, rows.clone(), false));
        input(&mut s, sub_shown(4, 3, false));
        let json = serde_json::to_string(&s.session.autofill).unwrap();
        for secret in ["4111 1111", "CH93", "\"123\""] {
            assert!(!json.contains(secret), "{secret} in {json}");
        }
        assert!(json.contains("Visa ••••1111"), "{json}");
        assert!(
            !json.contains("pay"),
            "the host's mark is not state: {json}"
        );
    }

    fn input_json(s: &mut State, json: serde_json::Value) {
        input(s, serde_json::from_value(json).unwrap());
    }

    /// Every object key (but the windows' ids) and every string in `v`.
    fn walk(v: &serde_json::Value, keys: &mut BTreeSet<String>, texts: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(o) => o.iter().for_each(|(k, v)| {
                if k.parse::<u64>().is_err() {
                    keys.insert(k.clone());
                }
                walk(v, keys, texts);
            }),
            serde_json::Value::Array(a) => a.iter().for_each(|v| walk(v, keys, texts)),
            serde_json::Value::String(t) => {
                texts.insert(t.clone());
            }
            _ => {}
        }
    }
}
