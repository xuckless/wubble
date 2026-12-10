//! An extension's side panel, in the window's split: Chrome opens it (the action's click, `sidePanel.open()`, the
//! extension's shortcut: all end in its side panel UI), the host reports that it shows or went (`Shown`, `Hidden`),
//! and the shell draws it as a pane at the right of the pages, headed with the extension's name and icon, its page
//! hosted by the window's host (engine/src/wubble/extpanel.cc). The store holds the one row a window may have; the
//! shell's close button asks for its closing (`Close`), which drops the row and tells Chrome through
//! [`Effect::CloseExtPanel`], so a panel Chrome forgets to report cannot stay on screen.

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::state::{PANEL_MAX, PANEL_MIN, State, WindowId};

/// A window's open extension panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtPanel {
    /// The extension's id.
    pub id: String,
    pub name: String,
    /// Its pane's width, px (`PANEL_MIN`..=`PANEL_MAX`): the shell's seam sets it.
    pub width: u32,
}

/// What reached a window's panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// Chrome shows extension `id`'s side panel (it replaces another's).
    Shown { id: String, name: String },
    /// Chrome hid `id`'s panel (closed, replaced, or its extension went).
    Hidden { id: String },
    /// The pane's seam settled at `width` px.
    Width(u32),
    /// The pane's close button.
    Close,
}

/// `None`: nothing changed.
pub fn apply(
    state: &mut State,
    window: WindowId,
    event: Event,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    if !state.session.windows.contains_key(&window) {
        return None;
    }
    let panels = &mut state.session.panels;
    match event {
        Event::Shown { id, name } => {
            let width = state.saved.panel_width;
            if panels
                .get(&window)
                .is_some_and(|p| p.id == id && p.name == name)
            {
                return None;
            }
            panels.insert(window, ExtPanel { id, name, width });
        }
        Event::Hidden { id } => {
            panels.get(&window).filter(|p| p.id == id)?;
            panels.remove(&window);
        }
        Event::Width(width) => {
            let width = width.clamp(PANEL_MIN, PANEL_MAX);
            let panel = panels.get_mut(&window)?;
            panel.width = width;
            state.saved.panel_width = width;
        }
        Event::Close => {
            let panel = panels.remove(&window)?;
            fx.push(Effect::CloseExtPanel {
                window,
                id: panel.id,
            });
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::reduce::reduce;

    const W: WindowId = WindowId(1);

    fn event(s: &mut State, event: Event) -> Vec<Effect> {
        reduce(s, A::ExtPanel { window: W, event })
    }

    fn shown(id: &str) -> Event {
        Event::Shown {
            id: id.into(),
            name: id.to_uppercase(),
        }
    }

    #[test]
    fn a_panel_shows_replaces_and_hides_with_chrome() {
        let mut s = State::default();
        // no such window: nothing
        assert_eq!(event(&mut s, shown("a")), []);
        assert!(s.session.panels.is_empty());
        reduce(&mut s, A::WindowOpened { window: W });
        assert_eq!(event(&mut s, shown("a")), []);
        assert_eq!(s.session.panels[&W].name, "A");
        // another extension's replaces it; Chrome then says the first one is hidden: not the shown one
        event(&mut s, shown("b"));
        event(&mut s, Event::Hidden { id: "a".into() });
        assert_eq!(s.session.panels[&W].id, "b");
        event(&mut s, Event::Hidden { id: "b".into() });
        assert!(s.session.panels.is_empty());
    }

    #[test]
    fn the_close_button_drops_the_row_and_asks_chrome() {
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        assert_eq!(event(&mut s, Event::Close), []);
        event(&mut s, shown("a"));
        assert_eq!(
            event(&mut s, Event::Close),
            [Effect::CloseExtPanel {
                window: W,
                id: "a".into()
            }]
        );
        assert!(s.session.panels.is_empty());
        // Chrome's report of it going is nothing new
        assert_eq!(event(&mut s, Event::Hidden { id: "a".into() }), []);
    }

    #[test]
    fn the_width_is_clamped_kept_and_given_to_the_next_panel() {
        use crate::state::{PANEL_DEFAULT, PANEL_MAX, PANEL_MIN};
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        assert_eq!(event(&mut s, Event::Width(300)), []);
        event(&mut s, shown("a"));
        assert_eq!(s.session.panels[&W].width, PANEL_DEFAULT);
        let cases = [(300, 300), (10, PANEL_MIN), (5000, PANEL_MAX)];
        for (set, want) in cases {
            reduce(
                &mut s,
                A::SetExtPanelWidth {
                    window: W,
                    width: set,
                },
            );
            assert_eq!(s.session.panels[&W].width, want, "{set}");
            assert_eq!(s.saved.panel_width, want, "{set}");
        }
        // the next panel opens at the last width set
        event(&mut s, Event::Close);
        event(&mut s, shown("b"));
        assert_eq!(s.session.panels[&W].width, PANEL_MAX);
    }

    #[test]
    fn a_window_gone_takes_its_panel_with_it() {
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        event(&mut s, shown("a"));
        reduce(&mut s, A::WindowClosed { window: W });
        assert!(s.session.panels.is_empty());
    }
}
