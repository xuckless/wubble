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
/// only shown (a title, a notice), or the rule between groups (`SuggestionType::kSeparator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowKind {
    Choice,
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
}

impl Row {
    fn choice(&self) -> bool {
        self.kind == RowKind::Choice
    }
}

/// Chrome's dropdown in a window: the field it hangs from and its rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dropdown {
    /// The host's id of the Chrome popup the rows are of: a gesture names it back.
    pub popup: u64,
    /// The field, in the window (TOP's px).
    pub field: Rect,
    pub rows: Vec<Row>,
    /// The lit row (keys, the pointer): Chrome previews it in the form. Always a choice.
    pub selected: Option<usize>,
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
}

/// The choice `key` moves the light to from `from`, as Chrome's popup does: Up and Down step
/// through the choices and wrap, from none to the first or the last; Page Up and Page Down go to
/// the first and the last. Enter, Tab and Escape do not move it.
fn moved(rows: &[Row], from: Option<usize>, key: Key) -> Option<usize> {
    let picks: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].choice()).collect();
    let (first, last) = (picks.first().copied(), picks.last().copied());
    let at = from.and_then(|s| picks.iter().position(|&i| i == s));
    match (key, at) {
        (Key::Down, Some(p)) => Some(picks[(p + 1) % picks.len()]),
        (Key::Up, Some(p)) => Some(picks[(p + picks.len() - 1) % picks.len()]),
        (Key::Down | Key::PageUp, _) => first,
        (Key::Up | Key::PageDown, _) => last,
        (Key::Enter | Key::Tab | Key::Escape, _) => from,
    }
}

/// Lights `to` (a choice, or none): Chrome hears only a change.
fn light(d: &mut Dropdown, to: Option<usize>) -> Vec<Command> {
    let to = to.filter(|&i| d.rows.get(i).is_some_and(Row::choice));
    if d.selected == to {
        return vec![];
    }
    d.selected = to;
    vec![Command::Select(to)]
}

/// What `key` does to the dropdown: Escape closes it, Enter and Tab fill the lit row (Chrome's
/// row and popup views), the rest move the light.
fn key(d: &mut Dropdown, key: Key) -> Vec<Command> {
    match key {
        Key::Escape => vec![Command::Dismiss],
        Key::Enter | Key::Tab => d.selected.map(Command::Accept).into_iter().collect(),
        _ => light(d, moved(&d.rows, d.selected, key)),
    }
}

/// `commands` for `window`'s popup `popup`, as effects.
fn effects(window: WindowId, popup: u64, commands: Vec<Command>) -> impl Iterator<Item = Effect> {
    commands.into_iter().map(move |command| Effect::Autofill {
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
        } => {
            let was = a.dropdown.take();
            if was.is_none() {
                surface = Some((Surface::Autofill, SurfaceEvent::Open));
            }
            // the lit row stays lit while the new rows still have it as a choice
            let lit = was.filter(|d| d.popup == popup).and_then(|d| d.selected);
            let mut d = Dropdown {
                popup,
                field,
                rows,
                selected: lit,
            };
            let to = if first {
                moved(&d.rows, None, Key::Down)
            } else {
                lit
            };
            let commands = light(&mut d, to);
            a.dropdown = Some(d);
            fx.extend(effects(window, popup, commands));
        }
        Input::Hidden { popup } => {
            if a.dropdown.as_ref().is_some_and(|d| d.popup == popup) {
                a.dropdown = None;
                surface = Some((Surface::Autofill, SurfaceEvent::Close));
            }
        }
        Input::Key { popup, key: k } => {
            let d = a.dropdown.as_mut().filter(|d| d.popup == popup)?;
            let commands = key(d, k);
            fx.extend(effects(window, popup, commands));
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
    let d = a.dropdown.as_mut()?;
    let commands = match gesture {
        Gesture::Point(row) => light(d, row),
        Gesture::Pick(row) if d.rows.get(row).is_some_and(Row::choice) => {
            vec![Command::Accept(row)]
        }
        _ => vec![],
    };
    let popup = d.popup;
    fx.extend(effects(window, popup, commands));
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
            "icon", "kind", "selected", "title", "username", "update",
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
