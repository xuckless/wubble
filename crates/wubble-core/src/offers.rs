//! Chrome's questions that wait for an answer and hang from views wubble hides: the "Restore pages?"
//! bubble after a crash and the infobars (automation, unsupported flags, default browser, ...).
//! Each is an [`Offer`] in the window's queue, said in the window's one toast, sticky and with a
//! button and a close, as wubble 0.6.6 said "Restore pages? Wubble did not quit properly" with
//! "Restore" (tag v0.6.6, `crates/wubble-core/src/startup.rs` `RESTORE_NOTICE`, `host/videos.rs`
//! `toast_restore_pages`), the owner's own. A short toast (zoom, a copied link) may take the
//! toast's place for its moment; the queue's head comes back after it. The host executes the
//! answer (`Effect::AnswerOffer`): Chrome's own accept or dismiss on the delegate that asked.

use serde::{Deserialize, Serialize};

use crate::action::{Action, Effect};
use crate::hovercard;
use crate::notices::{self, ToastButton};
use crate::state::{State, WindowId};

/// Who asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// The crash-restore bubble (`id` 0: one per window).
    Restore,
    /// An infobar of a tab in the window, by the host's id for it.
    InfoBar,
}

/// How a question was answered: its button, its second button, or the close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pick {
    Accept,
    Alt,
    Dismiss,
}

/// A question waiting in `window`'s queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub window: WindowId,
    pub origin: Origin,
    pub id: u64,
    pub text: String,
    /// The button's label (the accepting action's).
    pub label: String,
    /// The second button's label, if it has one.
    pub alt: Option<String>,
}

impl Offer {
    fn is(&self, window: WindowId, origin: Origin, id: u64) -> bool {
        self.window == window && self.origin == origin && self.id == id
    }
}

/// A new question, or the same one asked again (its words replaced): it shows now unless a toast
/// does, and then after it.
pub(crate) fn ask(state: &mut State, offer: Offer, now: u64, fx: &mut Vec<Effect>) {
    if !state.session.windows.contains_key(&offer.window) {
        // No window to show it in. The crash bubble is dismissed (its lock lets go); an infobar
        // stays Chrome's, unanswered: nobody saw it, and it is not ours to dismiss.
        if offer.origin == Origin::Restore {
            fx.push(Effect::AnswerOffer {
                origin: offer.origin,
                id: offer.id,
                pick: Pick::Dismiss,
            });
        }
        return;
    }
    let window = offer.window;
    let queue = &mut state.session.offers;
    match queue
        .iter()
        .position(|o| o.is(window, offer.origin, offer.id))
    {
        Some(at) => queue[at] = offer,
        None => queue.push(offer),
    }
    show(state, window, false, now, fx);
}

/// The question went away by itself (the infobar's tab closed, Chrome removed it): no answer.
pub(crate) fn gone(
    state: &mut State,
    window: WindowId,
    origin: Origin,
    id: u64,
    fx: &mut Vec<Effect>,
) {
    let head = head(state, window).map(|o| (o.origin, o.id));
    state.session.offers.retain(|o| !o.is(window, origin, id));
    // its toast shows no more
    if head == Some((origin, id)) {
        notices::dismiss_offer_toast(state, window, fx);
        show(state, window, true, 0, fx);
    }
}

/// The user answered the head: the button (`accept`) or the close.
pub(crate) fn answered(
    state: &mut State,
    window: WindowId,
    origin: Origin,
    id: u64,
    pick: Pick,
    fx: &mut Vec<Effect>,
) {
    let before = state.session.offers.len();
    state.session.offers.retain(|o| !o.is(window, origin, id));
    if state.session.offers.len() != before {
        fx.push(Effect::AnswerOffer { origin, id, pick });
    }
    show(state, window, true, 0, fx);
}

/// A window closes: its questions are dismissed.
pub(crate) fn window_closed(state: &mut State, window: WindowId, fx: &mut Vec<Effect>) {
    for o in state.session.offers.iter().filter(|o| o.window == window) {
        fx.push(Effect::AnswerOffer {
            origin: o.origin,
            id: o.id,
            pick: Pick::Dismiss,
        });
    }
    state.session.offers.retain(|o| o.window != window);
}

/// Time passed: a window whose toast is free shows its queue's head.
pub(crate) fn tick(state: &mut State, now: u64, fx: &mut Vec<Effect>) {
    let mut windows: Vec<WindowId> = state.session.offers.iter().map(|o| o.window).collect();
    windows.dedup();
    for window in windows {
        show(state, window, false, now, fx);
    }
}

fn head(state: &State, window: WindowId) -> Option<&Offer> {
    state.session.offers.iter().find(|o| o.window == window)
}

/// `window`'s queue head in its toast: where the toast is free, or `force`d (it was just answered).
fn show(state: &mut State, window: WindowId, force: bool, now: u64, fx: &mut Vec<Effect>) {
    let Some(offer) = head(state, window).cloned() else {
        return;
    };
    let busy = state.session.notices.get(&window).is_some_and(|n| {
        hovercard::shown(n.toast.hover).is_some() || hovercard::active(n.toast.hover).is_some()
    });
    if busy && !force {
        return;
    }
    let answer = |pick| {
        Box::new(Action::OfferAnswered {
            window,
            origin: offer.origin,
            id: offer.id,
            pick,
        })
    };
    let button = ToastButton {
        label: offer.label.clone(),
        then: answer(Pick::Accept),
    };
    notices::toast(state, window, offer.text, Some(button), true, now, fx);
    if let Some(n) = state.session.notices.get_mut(&window) {
        n.toast.of.close = Some(answer(Pick::Dismiss));
        n.toast.of.alt = offer.alt.map(|label| ToastButton {
            label,
            then: answer(Pick::Alt),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reduce::reduce;
    use crate::state::SpaceId;

    fn ask_for(origin: Origin, id: u64, text: &str) -> Action {
        Action::Offered {
            window: WindowId(1),
            origin,
            id,
            text: text.into(),
            label: "OK".into(),
            alt: None,
            now: 10,
        }
    }

    fn toast_text(s: &State) -> String {
        s.session.notices[&WindowId(1)].toast.of.text.clone()
    }

    #[test]
    fn questions_queue_in_the_toast_and_answers_reach_chrome() {
        let mut s = State::default();
        s.session.windows.insert(WindowId(1), SpaceId(1));
        reduce(&mut s, ask_for(Origin::Restore, 0, "Restore pages?"));
        reduce(&mut s, ask_for(Origin::InfoBar, 7, "Automated"));
        assert_eq!(
            toast_text(&s),
            "Restore pages?",
            "the first shows, the next waits"
        );
        // the toast's button answers the head, and the next shows
        let toast = s.session.notices[&WindowId(1)].toast.of.clone();
        let fx = reduce(
            &mut s,
            Action::ToastAnswered {
                window: WindowId(1),
                toast: toast.id,
                acted: true,
                alt: false,
            },
        );
        assert!(fx.contains(&Effect::AnswerOffer {
            origin: Origin::Restore,
            id: 0,
            pick: Pick::Accept
        }));
        assert_eq!(toast_text(&s), "Automated");
        // the close dismisses it
        let toast = s.session.notices[&WindowId(1)].toast.of.clone();
        let fx = reduce(
            &mut s,
            Action::ToastAnswered {
                window: WindowId(1),
                toast: toast.id,
                acted: false,
                alt: false,
            },
        );
        assert!(fx.contains(&Effect::AnswerOffer {
            origin: Origin::InfoBar,
            id: 7,
            pick: Pick::Dismiss
        }));
        assert!(s.session.offers.is_empty());
    }

    #[test]
    fn a_second_button_answers_alt() {
        let mut s = State::default();
        s.session.windows.insert(WindowId(1), SpaceId(1));
        reduce(
            &mut s,
            Action::Offered {
                window: WindowId(1),
                origin: Origin::InfoBar,
                id: 5,
                text: "Default?".into(),
                label: "Set as default".into(),
                alt: Some("Do not ask".into()),
                now: 10,
            },
        );
        let toast = s.session.notices[&WindowId(1)].toast.of.clone();
        assert_eq!(toast.alt.as_ref().unwrap().label, "Do not ask");
        let fx = reduce(
            &mut s,
            Action::ToastAnswered {
                window: WindowId(1),
                toast: toast.id,
                acted: false,
                alt: true,
            },
        );
        assert!(fx.contains(&Effect::AnswerOffer {
            origin: Origin::InfoBar,
            id: 5,
            pick: Pick::Alt
        }));
    }

    #[test]
    fn a_short_toast_gives_way_and_the_question_comes_back() {
        let mut s = State::default();
        s.session.windows.insert(WindowId(1), SpaceId(1));
        reduce(&mut s, ask_for(Origin::InfoBar, 1, "Flags"));
        reduce(
            &mut s,
            Action::ShowToast {
                window: WindowId(1),
                text: "110%".into(),
                button: None,
                sticky: false,
                now: 20,
            },
        );
        assert_eq!(toast_text(&s), "110%");
        reduce(
            &mut s,
            Action::Tick {
                now: 5_000,
                wall: 0,
            },
        );
        assert_eq!(toast_text(&s), "Flags");
        assert_eq!(s.session.offers.len(), 1, "unanswered, still asked");
    }

    #[test]
    fn a_question_that_goes_by_itself_leaves_the_queue_unanswered() {
        let mut s = State::default();
        s.session.windows.insert(WindowId(1), SpaceId(1));
        reduce(&mut s, ask_for(Origin::InfoBar, 1, "Flags"));
        let fx = reduce(
            &mut s,
            Action::OfferGone {
                window: WindowId(1),
                origin: Origin::InfoBar,
                id: 1,
            },
        );
        assert!(s.session.offers.is_empty());
        assert!(fx.iter().all(|e| !matches!(e, Effect::AnswerOffer { .. })));
    }

    #[test]
    fn a_window_the_store_does_not_show_is_refused_and_closing_dismisses() {
        let mut s = State::default();
        assert!(reduce(&mut s, ask_for(Origin::InfoBar, 3, "Flags")).is_empty());
        let fx = reduce(&mut s, ask_for(Origin::Restore, 0, "Restore pages?"));
        assert_eq!(
            fx,
            [Effect::AnswerOffer {
                origin: Origin::Restore,
                id: 0,
                pick: Pick::Dismiss
            }]
        );
        s.session.windows.insert(WindowId(1), SpaceId(1));
        reduce(&mut s, ask_for(Origin::Restore, 0, "Restore pages?"));
        let fx = reduce(
            &mut s,
            Action::WindowClosed {
                window: WindowId(1),
            },
        );
        assert!(fx.contains(&Effect::AnswerOffer {
            origin: Origin::Restore,
            id: 0,
            pick: Pick::Dismiss
        }));
    }
}
