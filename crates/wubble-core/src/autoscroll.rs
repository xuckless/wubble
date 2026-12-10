//! Middle-click autoscroll's pointer: a dot while the page holds still, an
//! arrow toward the scroll while it moves, stretched with the speed (the
//! design's stretch spring, `motion::Stretch`).
//!
//! Chromium runs the autoscroll itself and says so through the cursor it
//! asks for (`autoscroll_controller.cc` `MiddleClickAutoscrollCursor`: middle
//! panning while still, a compass panning cursor while scrolling). Those
//! cursor changes drive [`transition`]; the pointer only moves the arrow.
//! The speed is Chromium's own curve ([`speed`]), so the stretch follows the
//! scroll the page actually does.
//!
//! In the store each window with an autoscroll has a [`Pointer`] row (`Session::autoscroll`, and
//! `Surface::Autoscroll` while it shows): the anchor, the pointer, the arrow's heading and the stretch
//! it springs toward. TOP only draws it; the host hides the system pointer while the page asks for a
//! panning cursor (engine/src/wubble/autoscroll.cc).

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::reduce::step;
use crate::state::{State, WindowId};
use crate::surface::{Surface, SurfaceEvent};

/// Pixels (CSS) around the anchor that do not scroll, per axis: Chromium's
/// `kNoMiddleClickAutoscrollRadius`.
pub const DEAD_ZONE: f64 = 15.0;
/// Chromium's curve: speed grows with the distance past the anchor to this
/// power (`kExponent`) ...
const EXPONENT: f64 = 2.2;
/// ... times this (`kMultiplier`, per millisecond; here per second).
const MULTIPLIER: f64 = 0.000_008 * 1000.0;

/// Where the page scrolls: the pointer's side of the anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Direction {
    /// Clockwise degrees from pointing down (south), for an arrow drawn
    /// pointing down.
    pub fn degrees(self) -> f32 {
        match self {
            Direction::S => 0.0,
            Direction::SW => 45.0,
            Direction::W => 90.0,
            Direction::NW => 135.0,
            Direction::N => 180.0,
            Direction::NE => 225.0,
            Direction::E => 270.0,
            Direction::SE => 315.0,
        }
    }
}

/// What the page's cursor says about autoscroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pan {
    /// Not a panning cursor: autoscroll is off.
    None,
    /// Middle panning: autoscroll is on, the page still.
    Still,
    /// A compass panning cursor: scrolling this way.
    Moving(Direction),
}

/// A point in window logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct At {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Autoscroll {
    #[default]
    Off,
    /// On, the page still; `anchor` is where it started.
    Still {
        anchor: At,
    },
    Moving {
        anchor: At,
        direction: Direction,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Input {
    /// The page asked for this cursor.
    Cursor(Pan),
    /// A mouse button or a key went down. Chromium stops autoscroll on either
    /// (`EventHandler`), and asks for the page's cursor again only when the
    /// pointer next moves, so the press itself ends it here.
    Pressed,
    /// The pointer moved (only its place changes).
    Moved,
}

/// `input` arrived with the pointer at `pointer`; the anchor is where the
/// pointer was when autoscroll began. Chromium starts every autoscroll still
/// (`MiddleClickAutoscrollCursor` is middle panning until the pointer leaves
/// the dead zone), so only that cursor starts one: a compass cursor while off
/// is a late answer to a move made before a press ended the last one.
pub fn transition(state: Autoscroll, input: Input, pointer: At) -> Autoscroll {
    let anchor = match state {
        Autoscroll::Off => pointer,
        Autoscroll::Still { anchor } | Autoscroll::Moving { anchor, .. } => anchor,
    };
    match (state, input) {
        (_, Input::Moved) => state,
        (_, Input::Pressed | Input::Cursor(Pan::None)) => Autoscroll::Off,
        (_, Input::Cursor(Pan::Still)) => Autoscroll::Still { anchor },
        (Autoscroll::Off, Input::Cursor(Pan::Moving(_))) => Autoscroll::Off,
        (_, Input::Cursor(Pan::Moving(direction))) => Autoscroll::Moving { anchor, direction },
    }
}

impl Autoscroll {
    pub fn anchor(self) -> Option<At> {
        match self {
            Autoscroll::Off => None,
            Autoscroll::Still { anchor } | Autoscroll::Moving { anchor, .. } => Some(anchor),
        }
    }
}

/// The scroll speed (px/s, per axis, signed like the offset) for the pointer
/// `offset` from the anchor in CSS px: Chromium's curve, zero inside the dead
/// zone.
pub fn speed(offset: At) -> At {
    let axis = |d: f64| {
        if d.abs() <= DEAD_ZONE {
            0.0
        } else {
            d.signum() * d.abs().powf(EXPONENT) * MULTIPLIER
        }
    };
    At {
        x: axis(offset.x),
        y: axis(offset.y),
    }
}

/// The pointer's place from the anchor in CSS px; `zoom` is CSS px per logical px.
fn offset(anchor: At, pointer: At, zoom: f64) -> At {
    At {
        x: (pointer.x - anchor.x) / zoom,
        y: (pointer.y - anchor.y) / zoom,
    }
}

/// How fast the page scrolls (px/s) with the pointer at `pointer`; zero
/// while autoscroll is off or still.
pub fn scroll_speed(state: Autoscroll, pointer: At, zoom: f64) -> f64 {
    let Autoscroll::Moving { anchor, .. } = state else {
        return 0.0;
    };
    let v = speed(offset(anchor, pointer, zoom));
    v.x.hypot(v.y)
}

/// How much longer the arrow gets at full speed: 1 + this (the design's stretch maximum).
pub const STRETCH_MAX: f64 = 0.35;
/// The pointer's distance from the anchor (CSS px) at which the arrow is stretched fully.
pub const STRETCH_FULL_DISTANCE: f64 = 300.0;

/// The arrow's length factor for a scroll `speed` (px/s): 1 at rest, up to
/// `1 + STRETCH_MAX` at the speed the curve reaches [`STRETCH_FULL_DISTANCE`] from
/// the anchor. The curve is inverted (speed to the distance that makes it), so the
/// arrow grows evenly with the pointer's pull, not with the steep speed (the
/// design's own stretch reads 1500 px/s as full, which a slow scroll never shows).
/// It is the target the stretch spring follows.
pub fn stretch_target(speed: f64) -> f64 {
    let full = MULTIPLIER * STRETCH_FULL_DISTANCE.powf(EXPONENT);
    let fraction = (speed.max(0.0) / full).powf(1.0 / EXPONENT).min(1.0);
    1.0 + STRETCH_MAX * fraction
}

/// Clockwise degrees from pointing down toward where the page scrolls, for the
/// pointer `offset` (CSS px) from the anchor: the speed's own direction, so
/// diagonals turn smoothly. None inside the dead zone.
pub fn heading(offset: At) -> Option<f32> {
    let v = speed(offset);
    (v.x != 0.0 || v.y != 0.0).then(|| (-v.x).atan2(v.y).to_degrees() as f32)
}

/// A window's autoscroll as the shell draws it (`Session::autoscroll`, present while it runs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pointer {
    pub state: Autoscroll,
    /// The pointer, window logical px.
    pub at: At,
    /// Clockwise degrees from pointing down: where the arrow points (the pointer's own direction
    /// turns smoothly; the cursor's eight only inside the dead zone).
    pub heading: f32,
    /// The arrow's length factor the shell's stretch spring follows ([`stretch_target`]).
    pub stretch: f64,
}

/// `input` reached `window`'s autoscroll with the pointer at `at` over a page at `zoom`: its row
/// follows ([`transition`]), and `Surface::Autoscroll` shows while there is one.
pub(crate) fn apply(
    state: &mut State,
    window: WindowId,
    input: Input,
    at: At,
    zoom: f64,
    fx: &mut Vec<Effect>,
) -> Option<()> {
    state.session.windows.get(&window)?;
    let was = state.session.autoscroll.get(&window);
    let next = transition(was.map_or(Autoscroll::Off, |p| p.state), input, at);
    let zoom = zoom.clamp(0.25, 5.0);
    let row = match next {
        Autoscroll::Off => None,
        Autoscroll::Still { .. } => Some((0.0, 1.0)),
        Autoscroll::Moving { anchor, direction } => {
            let from = offset(anchor, at, zoom);
            Some((
                heading(from).unwrap_or_else(|| direction.degrees()),
                stretch_target(scroll_speed(next, at, zoom)),
            ))
        }
    };
    let event = match (was.is_some(), row.is_some()) {
        (false, true) => Some(SurfaceEvent::Open),
        (true, false) => Some(SurfaceEvent::Close),
        _ => None,
    };
    match row {
        Some((heading, stretch)) => {
            let pointer = Pointer {
                state: next,
                at,
                heading,
                stretch,
            };
            state.session.autoscroll.insert(window, pointer)
        }
        None => state.session.autoscroll.remove(&window),
    };
    if let Some(event) = event {
        step(state, window, Surface::Autoscroll, event, fx);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::reduce;
    use crate::surface::Step;

    const A: At = At { x: 100.0, y: 100.0 };

    #[test]
    fn the_anchor_is_where_autoscroll_began() {
        let s = transition(Autoscroll::Off, Input::Cursor(Pan::Still), A);
        assert_eq!(s, Autoscroll::Still { anchor: A });
        let below = At { x: 100.0, y: 300.0 };
        let s = transition(s, Input::Cursor(Pan::Moving(Direction::S)), below);
        assert_eq!(
            s,
            Autoscroll::Moving {
                anchor: A,
                direction: Direction::S
            }
        );
        // Back to still keeps the anchor; any other cursor ends it.
        assert_eq!(
            transition(s, Input::Cursor(Pan::Still), below),
            Autoscroll::Still { anchor: A }
        );
        assert_eq!(
            transition(s, Input::Cursor(Pan::None), below),
            Autoscroll::Off
        );
        assert_eq!(
            transition(Autoscroll::Off, Input::Cursor(Pan::None), A),
            Autoscroll::Off
        );
    }

    #[test]
    fn a_press_ends_autoscroll() {
        let s = transition(Autoscroll::Off, Input::Cursor(Pan::Still), A);
        assert_eq!(transition(s, Input::Pressed, A), Autoscroll::Off);
        assert_eq!(
            transition(Autoscroll::Off, Input::Pressed, A),
            Autoscroll::Off
        );
    }

    #[test]
    fn a_compass_cursor_after_the_end_does_not_start_it_again() {
        let s = transition(Autoscroll::Off, Input::Cursor(Pan::Still), A);
        let s = transition(s, Input::Pressed, A);
        let late = transition(s, Input::Cursor(Pan::Moving(Direction::SW)), A);
        assert_eq!(late, Autoscroll::Off);
    }

    #[test]
    fn the_dead_zone_does_not_scroll() {
        assert_eq!(speed(At { x: 15.0, y: -15.0 }), At { x: 0.0, y: 0.0 });
        let v = speed(At { x: 0.0, y: 16.0 });
        assert!(v.y > 0.0 && v.x == 0.0);
    }

    #[test]
    fn speed_follows_chromiums_curve() {
        // 0.008 px/s * d^2.2: about 200 px/s at 100 px, 1500 px/s near 250 px.
        let at = |d: f64| speed(At { x: 0.0, y: d }).y;
        assert!((at(100.0) - 0.008 * 100f64.powf(2.2)).abs() < 1e-9);
        assert!((195.0..210.0).contains(&at(100.0)), "{}", at(100.0));
        assert!((1400.0..1600.0).contains(&at(250.0)), "{}", at(250.0));
        assert_eq!(at(-100.0), -at(100.0));
    }

    #[test]
    fn scroll_speed_is_zero_unless_moving_and_scales_with_zoom() {
        let p = At { x: 100.0, y: 300.0 };
        assert_eq!(scroll_speed(Autoscroll::Off, p, 1.0), 0.0);
        assert_eq!(scroll_speed(Autoscroll::Still { anchor: A }, p, 1.0), 0.0);
        let moving = Autoscroll::Moving {
            anchor: A,
            direction: Direction::S,
        };
        let plain = scroll_speed(moving, p, 1.0);
        assert!((plain - speed(At { x: 0.0, y: 200.0 }).y).abs() < 1e-9);
        // At 200% the same logical distance is half as many CSS px.
        assert!(scroll_speed(moving, p, 2.0) < plain);
    }

    #[test]
    fn arrows_turn_clockwise_from_down() {
        assert_eq!(Direction::S.degrees(), 0.0);
        assert_eq!(Direction::N.degrees(), 180.0);
        assert_eq!(Direction::W.degrees(), 90.0);
        assert_eq!(Direction::E.degrees(), 270.0);
    }

    #[test]
    fn stretch_target_rests_at_one_grows_and_saturates() {
        assert_eq!(stretch_target(0.0), 1.0);
        let at = |d: f64| stretch_target(speed(At { x: 0.0, y: d }).y);
        let mut last = 1.0;
        for d in (20..=300).step_by(20) {
            let t = at(f64::from(d));
            assert!(t > last, "{d}: {t} <= {last}");
            last = t;
        }
        // 100 px from the anchor (about 200 px/s) already shows a third of the stretch;
        // the design's px/s scale would have given 1.03 there.
        assert!(at(100.0) > 1.1, "{}", at(100.0));
        assert!((at(300.0) - (1.0 + STRETCH_MAX)).abs() < 1e-9);
        assert_eq!(at(900.0), 1.0 + STRETCH_MAX);
    }

    #[test]
    fn the_heading_follows_the_pointer_smoothly() {
        let h = |x: f64, y: f64| heading(At { x, y }).unwrap();
        assert!((h(0.0, 100.0) - 0.0).abs() < 1e-4);
        assert!((h(-100.0, 0.0) - 90.0).abs() < 1e-4);
        assert!((h(100.0, 0.0) + 90.0).abs() < 1e-4);
        assert!((h(0.0, -100.0).abs() - 180.0).abs() < 1e-4);
        // a diagonal that is not one of the eight
        let d = h(60.0, 100.0);
        assert!(d < 0.0 && d > -45.0, "{d}");
        assert_eq!(heading(At { x: 5.0, y: -5.0 }), None);
    }

    const W: WindowId = WindowId(1);

    fn input(s: &mut State, input: Input, at: At) -> Vec<Effect> {
        let window = W;
        reduce(
            s,
            A::AutoscrollInput {
                window,
                input,
                at,
                zoom: 1.0,
            },
        )
    }

    fn shown(step: Step) -> Effect {
        Effect::Overlay {
            window: W,
            surface: Surface::Autoscroll,
            step,
        }
    }

    #[test]
    fn the_pointer_shows_while_autoscroll_runs_and_goes_with_it() {
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        let still = Input::Cursor(Pan::Still);
        assert_eq!(input(&mut s, still, A), [shown(Step::Show)]);
        let row = s.session.autoscroll[&W];
        assert_eq!(row.state, Autoscroll::Still { anchor: A });
        assert_eq!((row.heading, row.stretch), (0.0, 1.0));
        // a second cursor of the same kind is nothing new
        assert_eq!(input(&mut s, still, A), []);
        assert_eq!(input(&mut s, Input::Moved, At { x: 100.0, y: 130.0 }), []);
        assert_eq!(s.session.autoscroll[&W].at, At { x: 100.0, y: 130.0 });
        // pressed before TOP presented it: nothing on screen to animate out
        assert_eq!(input(&mut s, Input::Pressed, A), [shown(Step::Hide)]);
        assert!(s.session.autoscroll.is_empty());
        // nothing is moving it now
        assert_eq!(input(&mut s, Input::Moved, A), []);
        assert!(s.session.autoscroll.is_empty());
    }

    #[test]
    fn the_arrow_heads_where_the_pointer_pulls_and_stretches_with_it() {
        let mut s = State::default();
        reduce(&mut s, A::WindowOpened { window: W });
        input(&mut s, Input::Cursor(Pan::Still), A);
        let below = |d: f64| At {
            x: 100.0,
            y: 100.0 + d,
        };
        input(
            &mut s,
            Input::Cursor(Pan::Moving(Direction::S)),
            below(100.0),
        );
        let slow = s.session.autoscroll[&W];
        assert!(slow.heading.abs() < 1e-4, "{}", slow.heading);
        assert!(slow.stretch > 1.1, "{}", slow.stretch);
        input(&mut s, Input::Moved, below(300.0));
        let fast = s.session.autoscroll[&W];
        assert!((fast.stretch - (1.0 + STRETCH_MAX)).abs() < 1e-9);
        // inside the dead zone the cursor's own direction points
        input(&mut s, Input::Moved, below(5.0));
        let near = s.session.autoscroll[&W];
        assert_eq!((near.heading, near.stretch), (Direction::S.degrees(), 1.0));
    }

    #[test]
    fn a_window_gone_takes_its_pointer_with_it() {
        let mut s = State::default();
        assert_eq!(input(&mut s, Input::Cursor(Pan::Still), A), []);
        reduce(&mut s, A::WindowOpened { window: W });
        input(&mut s, Input::Cursor(Pan::Still), A);
        reduce(&mut s, A::WindowClosed { window: W });
        assert!(s.session.autoscroll.is_empty() && s.session.surfaces.is_empty());
    }
}
