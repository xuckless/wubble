//! Hover timing as one pure state machine, for every hover or timed surface of the shell. The
//! store owns one [`Hover`] per surface (the shell never decides `shown`: it sends
//! [`Event`]s, the store runs [`transition`] and turns the [`Effect`] into the surface's
//! open or close): when a hovered thing shows its card or tooltip,
//! when that moves to the next thing, when it hides. A surface its owner shows at once (the
//! peek's edge, the picture-in-picture strip, a notice) is [`Event::Show`]; one shown for a time
//! (a toast, the video strip after a move) is [`Event::ShowFor`].
//!
//! The shape is Firefox's tab hover preview (`tab-hover-preview.mjs`, MPL-2.0; no code copied):
//! the card shows after a delay; once one has shown and hidden, the next thing shows at once for a
//! while (the "warm" window); and the card hides a little after the pointer leaves (sticky), so
//! crossing from row to row does not flicker. Two timings use it:
//!
//! - [`TAB_CARD`]: Firefox's numbers, `ui.tooltip.delay_ms` (500 ms), `ZERO_DELAY_ACTIVATION_TIME`
//!   (300 ms) and `HOVER_PANEL_STICKY_TIME` (100 ms).
//! - [`TOOLTIP`]: the owner's design (`src/wubble/pages/touch.tsx`, `DOCK`): 280 ms of hover
//!   intent before the first tooltip, 520 ms after one hid during which the next shows at once,
//!   and no sticky time.
//!
//! Times are milliseconds on any monotonic clock the host chooses. The machine never reads a
//! clock; the host arms one timer for [`deadline`] only while it is `Some`, and sends
//! [`Event::Tick`] when it fires. The key `K` is anything `Copy + PartialEq` (a row id).

use serde::{Deserialize, Serialize};

/// The three durations of one use, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// How long the pointer rests on a thing before its card shows.
    pub show_ms: u64,
    /// After a card hid, a thing hovered within this time shows its card at once.
    pub warm_ms: u64,
    /// How long a card stays after the pointer left its thing.
    pub sticky_ms: u64,
}

/// The tab preview card (Firefox's numbers).
pub const TAB_CARD: Timing = Timing {
    show_ms: 500,
    warm_ms: 300,
    sticky_ms: 100,
};

/// The tab peek (the design's `browser/peek.tsx` `PEEK`, the owner's own): 420 ms of rest before
/// the first card, 600 ms after leaving during which the next shows at once, and no sticky time (the
/// card leaves as the pointer does; its 176 ms exit is the shell's).
pub const TAB_PEEK: Timing = Timing {
    show_ms: 420,
    warm_ms: 600,
    sticky_ms: 0,
};

/// The link status bubble (Chromium `status_bubble_views.cc`, BSD-3-Clause; numbers only):
/// it shows 80 ms after a link is hovered (`kShowDelay`) and hides 250 ms after the pointer
/// left the link (`kHideDelay`), so moving between links swaps its text without a flicker.
pub const STATUS_BUBBLE: Timing = Timing {
    show_ms: 80,
    warm_ms: 0,
    sticky_ms: 250,
};

/// Tooltips: page `title`s and the shell's icon buttons (the design's dock tooltip,
/// `pages/touch.tsx` `DOCK`: intent 280, warm 520).
pub const TOOLTIP: Timing = Timing {
    show_ms: 280,
    warm_ms: 520,
    sticky_ms: 0,
};

/// A surface with no delay of its own: shown at once ([`Event::Show`]) or for a time its owner
/// gives ([`Event::ShowFor`]), gone the moment it is left.
pub const AT_ONCE: Timing = Timing {
    show_ms: 0,
    warm_ms: 0,
    sticky_ms: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Hover<K> {
    #[default]
    Idle,
    /// The pointer is on `key`; its card shows at `due`.
    Pending { key: K, due: u64 },
    /// The card is up, for `key`.
    Shown { key: K },
    /// The pointer left a shown card's thing; the card hides at `at` unless one is entered.
    Leaving { key: K, at: u64 },
    /// The card just hid; until `until` the next thing shows at once.
    Cooling { until: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event<K> {
    Enter {
        key: K,
        now: u64,
    },
    /// The pointer left the thing it was on, onto nothing the host knows. On a card already
    /// on its way out it can only bring the hide closer (the video strip's 250 ms after the
    /// pointer left cuts its 1200 ms after the last move).
    Leave {
        now: u64,
    },
    /// Shown now, from any state, and held until left or dismissed.
    Show {
        key: K,
    },
    /// Shown now, from any state, and hidden `ms` later (a later one moves the time, either way).
    ShowFor {
        key: K,
        now: u64,
        ms: u64,
    },
    /// The pointer is back on a card on its way out: it stays (from rest it starts nothing).
    Keep,
    /// The armed timer fired.
    Tick {
        now: u64,
    },
    /// A press, drag, scroll, tab switch, menu or window blur: no card, no instant re-show.
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect<K> {
    /// Show the card for this key (moving it if it is up for another).
    Show(K),
    Hide,
}

pub fn transition<K: Copy + PartialEq>(
    state: Hover<K>,
    event: Event<K>,
    timing: &Timing,
) -> (Hover<K>, Option<Effect<K>>) {
    use Event::*;
    use Hover::*;
    let pending = |key, now: u64| Pending {
        key,
        due: now + timing.show_ms,
    };
    match (state, event) {
        (Idle, Enter { key, now }) => (pending(key, now), None),
        // the same thing again keeps its time; another starts over
        (Pending { key: on, .. }, Enter { key, .. }) if on == key => (state, None),
        (Pending { .. }, Enter { key, now }) => (pending(key, now), None),
        (Pending { key, due }, Tick { now }) if now >= due => {
            (Shown { key }, Some(Effect::Show(key)))
        }
        (Pending { .. }, Leave { .. } | Dismiss) => (Idle, None),

        (Shown { key: on }, Enter { key, .. }) | (Leaving { key: on, .. }, Enter { key, .. }) => {
            let effect = (on != key).then_some(Effect::Show(key));
            (Shown { key }, effect)
        }
        (Shown { key }, Leave { now }) => (
            Leaving {
                key,
                at: now + timing.sticky_ms,
            },
            None,
        ),
        (Leaving { at, .. }, Tick { now }) if now >= at => (
            Cooling {
                until: at + timing.warm_ms,
            },
            Some(Effect::Hide),
        ),
        (Shown { .. } | Leaving { .. }, Dismiss) => (Idle, Some(Effect::Hide)),

        (Cooling { until }, Enter { key, now }) => {
            if now < until {
                (Shown { key }, Some(Effect::Show(key)))
            } else {
                (pending(key, now), None)
            }
        }
        (Cooling { until }, Tick { now }) if now >= until => (Idle, None),
        (Cooling { .. }, Dismiss) => (Idle, None),

        (Leaving { key, at }, Leave { now }) => (
            Leaving {
                key,
                at: at.min(now + timing.sticky_ms),
            },
            None,
        ),
        (Leaving { key, .. }, Keep) => (Shown { key }, None),
        // shown at once: an effect only for a key not shown already
        (state, Show { key }) => (
            Shown { key },
            (shown(state) != Some(key)).then_some(Effect::Show(key)),
        ),
        (state, ShowFor { key, now, ms }) => (
            Leaving { key, at: now + ms },
            (shown(state) != Some(key)).then_some(Effect::Show(key)),
        ),

        // nothing happens: a tick before its time, a leave with no card, a dismiss at rest
        (state, _) => (state, None),
    }
}

/// When the host's timer must fire next; `None` at rest (no timer armed).
pub fn deadline<K>(state: Hover<K>) -> Option<u64> {
    match state {
        Hover::Pending { due, .. } => Some(due),
        Hover::Leaving { at, .. } => Some(at),
        Hover::Cooling { until } => Some(until),
        Hover::Idle | Hover::Shown { .. } => None,
    }
}

/// The key a card is up for, or showing on its way out.
pub fn shown<K: Copy>(state: Hover<K>) -> Option<K> {
    match state {
        Hover::Shown { key } | Hover::Leaving { key, .. } => Some(key),
        _ => None,
    }
}

/// The key the pointer is on now (waiting to show, or shown): the one a leave applies to.
pub fn active<K: Copy>(state: Hover<K>) -> Option<K> {
    match state {
        Hover::Pending { key, .. } | Hover::Shown { key } => Some(key),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_key_is_the_one_waiting_or_shown() {
        let k = 1;
        assert_eq!(active(Hover::Pending { key: k, due: 5 }), Some(k));
        assert_eq!(active(Hover::Shown { key: k }), Some(k));
        assert_eq!(active(Hover::Leaving { key: k, at: 5 }), None);
        assert_eq!(active::<u32>(Hover::Cooling { until: 5 }), None);
        assert_eq!(active::<u32>(Hover::Idle), None);
    }

    type Hover = super::Hover<u32>;
    type Event = super::Event<u32>;
    type Effect = super::Effect<u32>;

    fn transition(s: Hover, e: Event) -> (Hover, Option<Effect>) {
        super::transition(s, e, &TAB_CARD)
    }

    const A: u32 = 1;
    const B: u32 = 2;

    fn run(mut s: Hover, events: &[Event]) -> (Hover, Vec<Effect>) {
        let mut fx = vec![];
        for &e in events {
            let (next, effect) = transition(s, e);
            s = next;
            fx.extend(effect);
        }
        (s, fx)
    }

    fn enter(tab: u32, now: u64) -> Event {
        Event::Enter { key: tab, now }
    }

    #[test]
    fn the_card_shows_exactly_at_the_delay() {
        let (s, fx) = run(Hover::Idle, &[enter(A, 1_000), Event::Tick { now: 1_499 }]);
        assert_eq!(
            (s, fx.as_slice()),
            (Hover::Pending { key: A, due: 1_500 }, &[][..])
        );
        assert_eq!(deadline(s), Some(1_500));
        let (s, fx) = run(s, &[Event::Tick { now: 1_500 }]);
        assert_eq!((s, fx), (Hover::Shown { key: A }, vec![Effect::Show(A)]));
        assert_eq!(deadline(s), None);
    }

    #[test]
    fn moving_to_another_row_restarts_the_delay_and_leaving_cancels_it() {
        let (s, fx) = run(Hover::Idle, &[enter(A, 0), enter(B, 300)]);
        assert_eq!((s, fx.len()), (Hover::Pending { key: B, due: 800 }, 0));
        // the same row again does not push the card back
        let (s, _) = run(s, &[enter(B, 400)]);
        assert_eq!(s, Hover::Pending { key: B, due: 800 });
        let (s, fx) = run(s, &[Event::Leave { now: 500 }, Event::Tick { now: 900 }]);
        assert_eq!((s, fx.len()), (Hover::Idle, 0));
    }

    #[test]
    fn crossing_from_row_to_row_moves_the_card_without_a_delay_or_a_hide() {
        let shown = Hover::Shown { key: A };
        let (s, fx) = run(shown, &[Event::Leave { now: 10 }, enter(B, 60)]);
        assert_eq!((s, fx), (Hover::Shown { key: B }, vec![Effect::Show(B)]));
        // back onto the same row inside the sticky time: nothing changes
        let (s, fx) = run(shown, &[Event::Leave { now: 10 }, enter(A, 50)]);
        assert_eq!((s, fx.len()), (Hover::Shown { key: A }, 0));
    }

    #[test]
    fn the_card_hides_after_the_sticky_time_then_the_next_row_shows_at_once() {
        let (s, fx) = run(
            Hover::Shown { key: A },
            &[Event::Leave { now: 1_000 }, Event::Tick { now: 1_099 }],
        );
        assert_eq!((s, fx.len()), (Hover::Leaving { key: A, at: 1_100 }, 0));
        let (s, fx) = run(s, &[Event::Tick { now: 1_100 }]);
        assert_eq!(
            (s, fx),
            (Hover::Cooling { until: 1_400 }, vec![Effect::Hide])
        );
        // inside the window: at once
        let (s2, fx) = run(s, &[enter(B, 1_399)]);
        assert_eq!((s2, fx), (Hover::Shown { key: B }, vec![Effect::Show(B)]));
        // at the edge: the delay again
        let (s3, fx) = run(s, &[enter(B, 1_400)]);
        assert_eq!((s3, fx.len()), (Hover::Pending { key: B, due: 1_900 }, 0));
        // left alone, the window closes and the machine rests
        let (s4, _) = run(s, &[Event::Tick { now: 1_400 }]);
        assert_eq!((s4, deadline(s4)), (Hover::Idle, None));
    }

    #[test]
    fn dismiss_hides_a_card_and_skips_the_instant_window() {
        for s in [Hover::Shown { key: A }, Hover::Leaving { key: A, at: 5 }] {
            assert_eq!(
                transition(s, Event::Dismiss),
                (Hover::Idle, Some(Effect::Hide))
            );
        }
        for s in [
            Hover::Pending { key: A, due: 5 },
            Hover::Cooling { until: 5 },
        ] {
            assert_eq!(transition(s, Event::Dismiss), (Hover::Idle, None));
        }
    }

    #[test]
    fn nothing_happens_at_rest() {
        for e in [
            Event::Leave { now: 5 },
            Event::Tick { now: 5 },
            Event::Dismiss,
        ] {
            assert_eq!(transition(Hover::Idle, e), (Hover::Idle, None));
        }
        assert_eq!(deadline(Hover::Idle), None);
    }

    fn tip(s: Hover, e: Event) -> (Hover, Option<Effect>) {
        super::transition(s, e, &TOOLTIP)
    }

    fn run_tip(mut s: Hover, events: &[Event]) -> (Hover, Vec<Effect>) {
        let mut fx = vec![];
        for &e in events {
            let (next, effect) = tip(s, e);
            s = next;
            fx.extend(effect);
        }
        (s, fx)
    }

    #[test]
    fn the_status_bubble_shows_after_80_hides_after_250_and_swaps_between() {
        let st = |s, e| super::transition(s, e, &STATUS_BUBBLE);
        let (s, _) = st(Hover::Idle, enter(A, 0));
        assert_eq!(s, Hover::Pending { key: A, due: 80 });
        let (s, fx) = st(s, Event::Tick { now: 80 });
        assert_eq!((s, fx), (Hover::Shown { key: A }, Some(Effect::Show(A))));
        // off the link, onto another within 250 ms: shown throughout
        let (s, _) = st(s, Event::Leave { now: 100 });
        assert_eq!(s, Hover::Leaving { key: A, at: 350 });
        let (s2, fx) = st(s, enter(A, 200));
        assert_eq!((s2, fx), (Hover::Shown { key: A }, None));
        // left alone, it hides, and with no warm window the next waits again
        let (s, fx) = st(s, Event::Tick { now: 350 });
        assert_eq!((s, fx), (Hover::Cooling { until: 350 }, Some(Effect::Hide)));
        let (s, _) = st(s, enter(A, 350));
        assert_eq!(s, Hover::Pending { key: A, due: 430 });
    }

    #[test]
    fn a_tooltip_waits_for_intent_then_shows() {
        let (s, fx) = run_tip(Hover::Idle, &[enter(A, 100), Event::Tick { now: 379 }]);
        assert_eq!((s, fx.len()), (Hover::Pending { key: A, due: 380 }, 0));
        let (s, fx) = run_tip(s, &[Event::Tick { now: 380 }]);
        assert_eq!((s, fx), (Hover::Shown { key: A }, vec![Effect::Show(A)]));
        assert_eq!(shown(s), Some(A));
    }

    #[test]
    fn a_tooltip_hides_at_once_and_the_next_is_warm_for_520() {
        // no sticky time: the hide is due the moment the pointer leaves
        let (s, fx) = run_tip(Hover::Shown { key: A }, &[Event::Leave { now: 1_000 }]);
        assert_eq!((s, fx.len()), (Hover::Leaving { key: A, at: 1_000 }, 0));
        assert_eq!(deadline(s), Some(1_000));
        let (s, fx) = run_tip(s, &[Event::Tick { now: 1_000 }]);
        assert_eq!(
            (s, fx),
            (Hover::Cooling { until: 1_520 }, vec![Effect::Hide])
        );
        let (warm, fx) = run_tip(s, &[enter(B, 1_519)]);
        assert_eq!((warm, fx), (Hover::Shown { key: B }, vec![Effect::Show(B)]));
        let (cold, fx) = run_tip(s, &[enter(B, 1_520)]);
        assert_eq!((cold, fx.len()), (Hover::Pending { key: B, due: 1_800 }, 0));
    }

    #[test]
    fn a_shown_tooltip_glides_to_the_next_key_and_dismiss_drops_it() {
        let (s, fx) = run_tip(Hover::Shown { key: A }, &[enter(B, 5)]);
        assert_eq!((s, fx), (Hover::Shown { key: B }, vec![Effect::Show(B)]));
        assert_eq!(tip(s, Event::Dismiss), (Hover::Idle, Some(Effect::Hide)));
        // leaving before the intent ran out: never shown
        let (s, fx) = run_tip(Hover::Idle, &[enter(A, 0), Event::Leave { now: 100 }]);
        assert_eq!((s, fx.len(), shown(s)), (Hover::Idle, 0, None));
    }

    /// Every state against the events a surface shown at once, for a time, or held sends
    /// (`Show`, `ShowFor`, `Keep`, and `Leave` on a card on its way out), with the video strip's
    /// sticky 250 ms. One row per (state, event).
    #[test]
    fn show_show_for_keep_and_a_shortening_leave_in_every_state() {
        let strip = Timing {
            sticky_ms: 250,
            ..AT_ONCE
        };
        let show = |key| Event::Show { key };
        let for_ = |key, now, ms| Event::ShowFor { key, now, ms };
        let idle = Hover::Idle;
        let pending = Hover::Pending { key: A, due: 50 };
        let shown = Hover::Shown { key: A };
        let leaving = Hover::Leaving { key: A, at: 1_200 };
        let cooling = Hover::Cooling { until: 50 };
        let on = |key| Hover::Shown { key };
        let off = |key, at| Hover::Leaving { key, at };
        #[rustfmt::skip]
        let rows: &[(&str, Hover, Event, Hover, Option<Effect>)] = &[
            ("idle show", idle, show(A), on(A), Some(Effect::Show(A))),
            ("pending show", pending, show(A), on(A), Some(Effect::Show(A))),
            ("shown show same", shown, show(A), on(A), None),
            ("shown show other", shown, show(B), on(B), Some(Effect::Show(B))),
            ("leaving show same", leaving, show(A), on(A), None),
            ("leaving show other", leaving, show(B), on(B), Some(Effect::Show(B))),
            ("cooling show", cooling, show(A), on(A), Some(Effect::Show(A))),
            ("idle show for", idle, for_(A, 10, 1_500), off(A, 1_510), Some(Effect::Show(A))),
            ("pending show for", pending, for_(A, 10, 1_500), off(A, 1_510), Some(Effect::Show(A))),
            ("shown show for same", shown, for_(A, 10, 1_500), off(A, 1_510), None),
            ("shown show for other", shown, for_(B, 10, 1_500), off(B, 1_510), Some(Effect::Show(B))),
            ("leaving show for later", leaving, for_(A, 1_000, 1_200), off(A, 2_200), None),
            ("leaving show for sooner", leaving, for_(A, 10, 250), off(A, 260), None),
            ("leaving show for other", leaving, for_(B, 10, 100), off(B, 110), Some(Effect::Show(B))),
            ("cooling show for", cooling, for_(A, 10, 100), off(A, 110), Some(Effect::Show(A))),
            ("idle keep", idle, Event::Keep, idle, None),
            ("pending keep", pending, Event::Keep, pending, None),
            ("shown keep", shown, Event::Keep, shown, None),
            ("leaving keep", leaving, Event::Keep, on(A), None),
            ("cooling keep", cooling, Event::Keep, cooling, None),
            ("leaving leave shortens", leaving, Event::Leave { now: 100 }, off(A, 350), None),
            ("leaving leave never lengthens", leaving, Event::Leave { now: 1_100 }, leaving, None),
            ("shown leave", shown, Event::Leave { now: 100 }, off(A, 350), None),
            ("idle leave", idle, Event::Leave { now: 100 }, idle, None),
        ];
        for &(name, state, event, want, effect) in rows {
            assert_eq!(
                super::transition(state, event, &strip),
                (want, effect),
                "{name}"
            );
        }
    }

    #[test]
    fn the_tooltip_times_are_the_designs() {
        assert_eq!(
            (TOOLTIP.show_ms, TOOLTIP.warm_ms, TOOLTIP.sticky_ms),
            (280, 520, 0)
        );
    }
}
