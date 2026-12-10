//! A download Chrome would have shown its bubble for (`g_wubble_download_bubble`, a partial one: a download started or
//! ended): the sidebar's downloads button pulses; a hidden sidebar has no button, so the window's toast says it, with
//! a Show button that opens the downloads popover. The store decides; the host only reports and pulses.

use crate::action::{Action, Effect};
use crate::notices::{self, ToastButton};
use crate::state::{SidebarMode, State, WindowId};
use crate::surface::{Surface, SurfaceEvent};

/// `Action::DownloadNoticed`: `name` started (or, `done`, finished) downloading in `window`.
pub(crate) fn noticed(
    state: &mut State,
    window: WindowId,
    name: String,
    done: bool,
    now: u64,
    fx: &mut Vec<Effect>,
) {
    if state.saved.sidebar.mode != SidebarMode::Hidden {
        fx.push(Effect::DownloadsPulse { window });
        return;
    }
    let text = if done {
        format!("{name} downloaded")
    } else {
        format!("Downloading {name}")
    };
    let show = ToastButton {
        label: "Show".into(),
        then: Box::new(Action::Surface {
            window,
            surface: Surface::Downloads,
            event: SurfaceEvent::Open,
        }),
    };
    notices::toast(state, window, text, Some(show), false, now, fx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SpaceId;

    #[test]
    fn a_hidden_sidebar_says_it_in_the_toast_and_a_shown_one_pulses() {
        let rows = [
            (SidebarMode::Hidden, false, "Downloading a.bin"),
            (SidebarMode::Hidden, true, "a.bin downloaded"),
            (SidebarMode::Extended, false, ""),
            (SidebarMode::Rail, true, ""),
        ];
        for (mode, done, text) in rows {
            let mut s = State::default();
            let window = WindowId(1);
            s.session.windows.insert(window, SpaceId(1));
            s.saved.sidebar.mode = mode;
            let mut fx = vec![];
            noticed(&mut s, window, "a.bin".into(), done, 1_000, &mut fx);
            if text.is_empty() {
                assert_eq!(fx, [Effect::DownloadsPulse { window }], "{mode:?}");
                assert!(s.session.notices.is_empty(), "{mode:?}: no toast");
            } else {
                let toast = &s.session.notices[&window].toast.of;
                assert_eq!(toast.text, text);
                let show = toast.button.as_ref().expect("a Show button");
                assert_eq!(show.label, "Show");
                assert_eq!(
                    *show.then,
                    Action::Surface {
                        window,
                        surface: Surface::Downloads,
                        event: SurfaceEvent::Open
                    }
                );
                assert!(!fx.contains(&Effect::DownloadsPulse { window }), "{mode:?}");
            }
        }
    }
}
