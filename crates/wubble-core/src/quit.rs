//! "Warn before quitting" (`Saved::warn_quit`): the quit key quits only when pressed twice or held,
//! and the first press says so in the toast. One enum with a pure [`transition`]; the store keeps
//! the guard (`Session::quit`) and runs it in [`press`].
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble-core/src/quit.rs`), the owner's own, which
//! took the behaviour from Chrome on macOS (`ConfirmQuitPanelController`,
//! chrome/browser/ui/cocoa/confirm_quit_panel_controller.mm, BSD-3-Clause): "Hold Cmd+Q to Quit"
//! on the first press, quit when the keys are held or pressed again soon after. Holding the key
//! arrives as repeats, each a second press. Only the key is guarded in 0.6.6; here every
//! `IDC_EXIT` is (Chrome has one command for the key and the menu's Exit).

use serde::{Deserialize, Serialize};

use crate::action::{Action, Effect};
use crate::notices;
use crate::state::{State, WindowId};

/// A second press this soon after the first (ms) quits: as long as the plain toast shows.
pub const AGAIN_WITHIN: u64 = 1_500;

/// A press closer than this (ms) to the first is the same press seen twice, not a second one. Key
/// repeats come later than this.
pub const SAME_PRESS: u64 = 100;

/// What the first press says.
pub const WARNING: &str = "Press Ctrl+Q again or hold it to quit";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QuitGuard {
    #[default]
    Idle,
    /// The key was pressed once, at this time (ms): the warning shows.
    Armed(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitStep {
    Quit,
    /// Show [`WARNING`].
    Warn,
    Nothing,
}

/// The quit key was pressed at `now` (ms); `warn` is the setting.
pub fn transition(guard: QuitGuard, now: u64, warn: bool) -> (QuitGuard, QuitStep) {
    match guard {
        _ if !warn => (QuitGuard::Idle, QuitStep::Quit),
        QuitGuard::Armed(at) if now.saturating_sub(at) < SAME_PRESS => (guard, QuitStep::Nothing),
        QuitGuard::Armed(at) if now.saturating_sub(at) <= AGAIN_WITHIN => {
            (QuitGuard::Idle, QuitStep::Quit)
        }
        QuitGuard::Armed(_) | QuitGuard::Idle => (QuitGuard::Armed(now), QuitStep::Warn),
    }
}

/// `Action::QuitPressed`: the guard moves; the browser quits, or `window`'s toast warns.
pub(crate) fn press(state: &mut State, window: WindowId, now: u64, fx: &mut Vec<Effect>) {
    let (guard, step) = transition(state.session.quit, now, state.saved.warn_quit);
    state.session.quit = guard;
    match step {
        QuitStep::Quit => fx.push(Effect::Quit),
        QuitStep::Warn => notices::toast(state, window, WARNING.into(), None, false, now, fx),
        QuitStep::Nothing => {}
    }
}

/// `Action::SetWarnQuit`.
pub(crate) fn set(state: &mut State, action: Action) {
    if let Action::SetWarnQuit { on } = action {
        state.saved.warn_quit = on;
        state.session.quit = QuitGuard::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_quits_at_once_unless_warned_and_then_on_a_second_press() {
        use QuitGuard::{Armed, Idle};
        use QuitStep::{Nothing, Quit, Warn};
        for (guard, now, warn, want) in [
            (Idle, 5_000, false, (Idle, Quit)),
            (Armed(1_000), 1_001, false, (Idle, Quit)),
            (Idle, 5_000, true, (Armed(5_000), Warn)),
            // the same press seen twice
            (Armed(5_000), 5_050, true, (Armed(5_000), Nothing)),
            // a repeat, or a second press, in time
            (Armed(5_000), 5_500, true, (Idle, Quit)),
            (Armed(5_000), 6_500, true, (Idle, Quit)),
            // too late: it warns again
            (Armed(5_000), 6_501, true, (Armed(6_501), Warn)),
        ] {
            assert_eq!(transition(guard, now, warn), want, "{guard:?} {now}");
        }
    }

    #[test]
    fn the_store_warns_then_quits_and_the_setting_turns_the_warning_off() {
        use crate::action::Action as A;
        let mut s = State::default();
        s.session
            .windows
            .insert(WindowId(1), crate::state::SpaceId(1));
        let press = |s: &mut State, now| {
            crate::reduce::reduce(
                s,
                A::QuitPressed {
                    window: WindowId(1),
                    now,
                },
            )
        };
        assert_eq!(press(&mut s, 1_000), [Effect::Quit], "off: at once");
        crate::reduce::reduce(&mut s, A::SetWarnQuit { on: true });
        assert!(press(&mut s, 2_000).iter().all(|e| *e != Effect::Quit));
        assert_eq!(s.session.notices[&WindowId(1)].toast.of.text, WARNING);
        assert_eq!(press(&mut s, 2_400), [Effect::Quit]);
        // and a late second press warns again
        press(&mut s, 5_000);
        assert!(press(&mut s, 9_000).iter().all(|e| *e != Effect::Quit));
    }
}
