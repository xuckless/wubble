//! A Space's custom colours: Arc's Space style editor as Phi Browser recovered it ("ThemePalette v7"). One record
//! resolves both appearances: an anchor hue, the handles' distance from the field's centre (`radius`, which maps onto
//! HSL lightness: light 0.575–0.97, dark 0.02–0.425; a preset keeps its own seed ± 0.25), the colours' HSL saturation
//! and a harmony, from which the other one or two colours derive (analogous +40°, complementary +180°, three colours
//! ±40°). Intensity (`alpha`) and grain are the Space theme's own (`state::Theme`).
//!
//! Ported from Phi Browser (Apache-2.0, Copyright 2026 Phinomenon Inc.): phibrowser-win `client/phi_theme_palette.h`
//! and `.cc` (`PhiThemePalette`: Make, FromPresetColor, FromColor, HueAt, SelectedLightness, SelectionColor, Accent,
//! HandlePosition, MovingHandle, SettingRadialPosition; `PhiColorFromHsb`; the colour-layer alpha of ResolvedOpacity),
//! itself a port of phibrowser-mac `Sources/Utilities/Theme/Theme.swift` `ThemePalette`; the tests from phibrowser-mac
//! `Tests/PhiBrowserTests/ThemePaletteTests.swift`. Changed: Rust, colours as unit RGB triples; Phi's legacy records
//! (brightness, versions ≤ 3, split complementary, which its editor no longer offers) and its flattened backdrop
//! colour are left out: wubble's liquid takes the selected colours and the alpha as they are.

use serde::{Deserialize, Serialize};

/// Unit sRGB, each channel 0..1.
pub type Rgb = [f64; 3];

/// How the colours after the first derive from the anchor hue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Harmony {
    #[default]
    Single,
    /// A second colour 40° on.
    Analogous,
    /// A second colour opposite.
    Complementary,
    /// Two more, 40° either side.
    Three,
}

impl Harmony {
    pub const ALL: [Harmony; 4] = [
        Self::Single,
        Self::Analogous,
        Self::Complementary,
        Self::Three,
    ];

    /// Each colour's hue offset from the anchor, turns: the harmony's colours.
    fn offsets(self) -> &'static [f64] {
        match self {
            Self::Single => &[0.0],
            Self::Analogous => &[0.0, 40.0 / 360.0],
            Self::Complementary => &[0.0, 0.5],
            Self::Three => &[0.0, 40.0 / 360.0, -40.0 / 360.0],
        }
    }
}

/// The field's radius as a fraction of its side: the handles never leave it (Arc's pad reaches 99 % of its half).
pub const FIELD_RADIUS: f64 = 0.495;
/// Within this distance of the centre a pointer edit snaps to neutral (≈ 6 pt of 244).
pub const CENTER_SNAP: f64 = 0.025;
/// At or below this saturation the accent is the default one.
const ACCENT_FLOOR: f64 = 0.01;
/// The default accent (`Accent` of a centred or grey palette): dark, light.
const DEFAULT_ACCENT: [Rgb; 2] = [
    [
        0x1E as f64 / 255.0,
        0x70 as f64 / 255.0,
        0x99 as f64 / 255.0,
    ],
    [
        0x3A as f64 / 255.0,
        0xA4 as f64 / 255.0,
        0xD5 as f64 / 255.0,
    ],
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    /// The anchor hue, turns 0..1.
    pub hue: f64,
    /// The handles' distance from the field's centre, 0..1: the lightness in the appearance's range.
    pub radius: f64,
    /// The colours' HSL saturation, 0..1.
    pub saturation: f64,
    pub harmony: Harmony,
    /// A preset's seed lightness: drags keep its ± 0.25 range in both appearances.
    pub preset: Option<f64>,
    /// White, black and very pale presets hold their own colour until the first radial edit.
    pub holds_preset: bool,
}

impl Default for Palette {
    fn default() -> Self {
        Palette::new(0.0, 0.0, 1.0, Harmony::Single)
    }
}

fn wrapped(v: f64) -> f64 {
    if v.is_finite() { v - v.floor() } else { 0.0 }
}

fn unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The lightness range of an appearance (Arc 1.173.1's, recovered from SpaceStyleEditor).
fn range(dark: bool) -> (f64, f64) {
    if dark { (0.02, 0.425) } else { (0.575, 0.97) }
}

fn preset_range(lightness: f64) -> (f64, f64) {
    ((lightness - 0.25).max(0.01), (lightness + 0.25).min(0.97))
}

/// Hue (turns), saturation and lightness of unit RGB; an achromatic colour's hue is 0. The CSS formula.
pub fn hsl_of([r, g, b]: Rgb) -> (f64, f64, f64) {
    let (upper, lower) = (r.max(g).max(b), r.min(g).min(b));
    let l = (upper + lower) / 2.0;
    let chroma = upper - lower;
    if chroma == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = chroma / (1.0 - (2.0 * l - 1.0).abs());
    let h = if upper == r {
        (g - b) / chroma
    } else if upper == g {
        2.0 + (b - r) / chroma
    } else {
        4.0 + (r - g) / chroma
    };
    (wrapped(h / 6.0), s, l)
}

/// Unit RGB of hue (turns), saturation and lightness.
pub fn hsl([h, s, l]: [f64; 3]) -> Rgb {
    let upper = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let lower = 2.0 * l - upper;
    let channel = |offset: f64| {
        let h = wrapped(h + offset);
        if h < 1.0 / 6.0 {
            lower + (upper - lower) * 6.0 * h
        } else if h < 0.5 {
            upper
        } else if h < 2.0 / 3.0 {
            lower + (upper - lower) * (2.0 / 3.0 - h) * 6.0
        } else {
            lower
        }
    };
    [channel(1.0 / 3.0), channel(0.0), channel(-1.0 / 3.0)]
}

/// Unit RGB of hue (turns), saturation and brightness (HSB, as NSColor takes them).
fn hsb(h: f64, s: f64, v: f64) -> Rgb {
    let h = wrapped(h) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let [r, g, b] = match h as u32 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// The colour layer's alpha of an intensity 0..1 (Arc's `0.2 + 0.55 × intensity`): never gone, never solid.
pub fn alpha(intensity: f64) -> f64 {
    0.2 + 0.55 * unit(intensity)
}

impl Palette {
    /// A record, normalised: the hue wrapped, the rest clamped.
    pub fn new(hue: f64, radius: f64, saturation: f64, harmony: Harmony) -> Palette {
        Palette {
            hue: wrapped(hue),
            radius: unit(radius),
            saturation: unit(saturation),
            harmony,
            preset: None,
            holds_preset: false,
        }
    }

    /// A swatch's colour, with its own lightness range.
    pub fn from_preset(colour: Rgb) -> Palette {
        let (h, s, l) = hsl_of(colour);
        let (lo, hi) = preset_range(l);
        Palette {
            preset: Some(l),
            holds_preset: !(lo..=hi).contains(&l),
            ..Palette::new(h, (l - lo) / (hi - lo), s, Harmony::Single)
        }
    }

    /// A colour's hue and saturation, its lightness placed in the appearance's range.
    pub fn from_colour(colour: Rgb, dark: bool) -> Palette {
        let (h, s, l) = hsl_of(colour.map(unit));
        let (lo, hi) = range(dark);
        Palette::new(h, (l - lo) / (hi - lo), s, Harmony::Single)
    }

    /// How many colours the harmony has.
    pub fn count(&self) -> usize {
        self.harmony.offsets().len()
    }

    /// The hue of colour `index` (0 is the anchor; one past the harmony's is the anchor's), turns.
    pub fn hue_at(&self, index: usize) -> f64 {
        wrapped(self.hue + self.harmony.offsets().get(index).copied().unwrap_or(0.0))
    }

    /// The HSL lightness the handles select in an appearance.
    pub fn lightness(&self, dark: bool) -> f64 {
        match (self.preset, self.holds_preset) {
            (Some(l), true) => l,
            (preset, _) => {
                let (lo, hi) = preset.map_or_else(|| range(dark), preset_range);
                lo + self.radius * (hi - lo)
            }
        }
    }

    /// Colour `index` as its handle shows it in an appearance.
    pub fn colour(&self, index: usize, dark: bool) -> Rgb {
        hsl([self.hue_at(index), self.saturation, self.lightness(dark)])
    }

    /// The accent the anchor hue carries: S .50 / B .85 in dark, S .65 / B .60 in light; the default accent for a grey
    /// or centred palette.
    pub fn accent(&self, dark: bool) -> Rgb {
        if self.saturation <= ACCENT_FLOOR || self.radius <= 0.0 {
            return DEFAULT_ACCENT[usize::from(!dark)];
        }
        if dark {
            hsb(self.hue, 0.50, 0.85)
        } else {
            hsb(self.hue, 0.65, 0.60)
        }
    }

    /// Where handle `index` sits on the unit field (y down): the hue is the angle, the radius the distance.
    pub fn handle(&self, index: usize) -> [f64; 2] {
        let angle = self.hue_at(index) * std::f64::consts::TAU;
        let r = self.radius * FIELD_RADIUS;
        [0.5 + angle.cos() * r, 0.5 + angle.sin() * r]
    }

    /// The record after handle `index` is dragged to `[x, y]`: the whole harmony follows, across the hue's wrap.
    /// `snap` (pointer edits) sends every handle to the centre within `CENTER_SNAP` of it, keeping the hue.
    pub fn moving(&self, index: usize, [x, y]: [f64; 2], snap: bool) -> Palette {
        let (dx, dy) = (x - 0.5, y - 0.5);
        let distance = dx.hypot(dy);
        if snap && distance <= CENTER_SNAP {
            return self.with_radius(0.0);
        }
        // the centre has no angle: the handle keeps its hue there
        let moved = if distance < 0.0001 {
            self.hue_at(index)
        } else {
            wrapped(dy.atan2(dx) / std::f64::consts::TAU)
        };
        let offset = self.harmony.offsets().get(index).copied().unwrap_or(0.0);
        Palette {
            hue: wrapped(moved - offset),
            ..self.with_radius(distance / FIELD_RADIUS)
        }
    }

    /// The record with the handles at `radius`; it leaves a held preset's own colour.
    pub fn with_radius(&self, radius: f64) -> Palette {
        Palette {
            radius: unit(radius),
            holds_preset: false,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-6;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < EPS
    }

    fn at(p: &Palette, i: usize) -> [f64; 2] {
        p.handle(i)
    }

    #[test]
    fn the_centre_snap_centres_every_linked_handle_and_keeps_the_rest() {
        for harmony in Harmony::ALL {
            let original = Palette::new(0.73, 0.8, 1.0, harmony);
            for dragged in 0..original.count() {
                for point in [[0.5, 0.5], [0.524, 0.5], [0.49, 0.51]] {
                    let snapped = original.moving(dragged, point, true);
                    assert_eq!(snapped.hue, original.hue, "{harmony:?}");
                    assert_eq!(snapped.harmony, harmony);
                    assert_eq!(snapped.radius, 0.0);
                    for i in 0..snapped.count() {
                        assert_eq!(at(&snapped, i), [0.5, 0.5], "{harmony:?} {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_centred_or_grey_palette_has_the_default_accent_whatever_its_hue() {
        let tinted = Palette::new(0.3, 0.5, 1.0, Harmony::Single);
        assert_ne!(tinted.accent(true), DEFAULT_ACCENT[0]);
        for hue in [0.0, 0.3, 0.73] {
            let centred = Palette::new(hue, 0.0, 1.0, Harmony::Single);
            let grey = Palette::new(hue, 0.5, 0.0, Harmony::Single);
            for p in [centred, grey] {
                assert_eq!(p.accent(true), DEFAULT_ACCENT[0]);
                assert_eq!(p.accent(false), DEFAULT_ACCENT[1]);
            }
        }
        // S .50 / B .85 and S .65 / B .60 at the anchor hue: hue 0 is red
        let red = Palette::new(0.0, 0.5, 1.0, Harmony::Single);
        let want = |v: f64, s: f64| [v, v * (1.0 - s), v * (1.0 - s)];
        for (got, want) in [
            (red.accent(true), want(0.85, 0.5)),
            (red.accent(false), want(0.6, 0.65)),
        ] {
            assert!(
                got.iter().zip(want).all(|(g, w)| close(*g, w)),
                "{got:?} {want:?}"
            );
        }
    }

    #[test]
    fn the_centre_snap_is_small_and_round_and_leaves_sampling_continuous() {
        let original = Palette::new(0.4, 0.7, 1.0, Harmony::Three);
        for point in [[0.526, 0.5], [0.524, 0.524]] {
            let moved = original.moving(1, point, true);
            assert!(moved.radius > 0.0);
            assert_eq!(moved, original.moving(1, point, false));
            let [x, y] = at(&moved, 1);
            assert!(close(x, point[0]) && close(y, point[1]));
        }
        let near = [0.51, 0.5];
        assert_eq!(original.moving(0, near, true).radius, 0.0);
        let sampled = original.moving(0, near, false);
        assert!(sampled.radius > 0.0);
        assert!(
            hsl_of(sampled.colour(0, false)).1 > 0.0,
            "the field stays continuous inside the snap"
        );
        let centred = original.moving(2, near, true);
        let to = [0.7, 0.4];
        assert_eq!(
            centred.moving(2, to, true),
            original.moving(2, to, false),
            "past the snap, the drag tracks again"
        );
    }

    #[test]
    fn each_harmony_has_its_colours_at_its_hues() {
        let cases: [(&str, f64, Harmony, &[f64]); 6] = [
            ("single", 0.9, Harmony::Single, &[0.9]),
            ("complementary", 0.9, Harmony::Complementary, &[0.9, 0.4]),
            (
                "analogous",
                0.3,
                Harmony::Analogous,
                &[0.3, 0.3 + 40.0 / 360.0],
            ),
            (
                "analogous across the wrap",
                0.96,
                Harmony::Analogous,
                &[0.96, 0.96 + 40.0 / 360.0 - 1.0],
            ),
            (
                "three",
                0.5,
                Harmony::Three,
                &[0.5, 0.5 + 40.0 / 360.0, 0.5 - 40.0 / 360.0],
            ),
            (
                "three across the wrap",
                0.02,
                Harmony::Three,
                &[0.02, 0.02 + 40.0 / 360.0, 0.02 - 40.0 / 360.0 + 1.0],
            ),
        ];
        for (name, hue, harmony, hues) in cases {
            let p = Palette::new(hue, 0.6, 1.0, harmony);
            assert_eq!(p.count(), hues.len(), "{name}");
            for (i, want) in hues.iter().enumerate() {
                assert!(close(p.hue_at(i), *want), "{name} {i}: {}", p.hue_at(i));
            }
        }
    }

    #[test]
    fn a_new_harmony_keeps_the_hue_and_radius() {
        let p = Palette::new(0.96, 0.65, 0.8, Harmony::Analogous);
        for harmony in Harmony::ALL {
            let switched = Palette { harmony, ..p };
            assert_eq!(
                (switched.hue, switched.radius, switched.saturation),
                (p.hue, p.radius, p.saturation)
            );
        }
    }

    #[test]
    fn dragging_any_handle_moves_the_whole_harmony_to_the_pointer() {
        for harmony in Harmony::ALL {
            let original = Palette::new(0.93, 0.5, 1.0, harmony);
            let destination = Palette::new(0.08, 0.8, 1.0, harmony);
            for index in 0..original.count() {
                let moved = original.moving(index, at(&destination, index), false);
                assert!(
                    close(moved.hue, destination.hue),
                    "{harmony:?} {index}: {}",
                    moved.hue
                );
                assert!(close(moved.radius, destination.radius));
                assert_eq!(moved.harmony, harmony);
                for other in 0..original.count() {
                    let ([x, y], [wx, wy]) = (at(&moved, other), at(&destination, other));
                    assert!(close(moved.hue_at(other), destination.hue_at(other)));
                    assert!(close(x, wx) && close(y, wy), "{harmony:?} {index} {other}");
                }
            }
        }
    }

    #[test]
    fn the_field_s_centre_and_outside_drags_are_stable() {
        let p = Palette::new(0.7, 0.5, 1.0, Harmony::Three);
        let centre = p.moving(2, [0.5, 0.5], false);
        assert!(close(centre.hue, p.hue));
        assert_eq!(centre.radius, 0.0);
        let outside = p.moving(1, [-10.0, 20.0], false);
        assert_eq!(outside.radius, 1.0);
        for i in 0..3 {
            let [x, y] = at(&outside, i);
            assert!(
                (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y),
                "{i}: {x} {y}"
            );
        }
    }

    #[test]
    fn the_radius_maps_onto_each_appearance_s_lightness_range_and_saturation_is_its_own() {
        for dark in [false, true] {
            for radius in [0.0, 0.25, 0.5, 1.0] {
                for hue in [0.0, 0.3, 0.6, 0.9] {
                    let p = Palette::new(hue, radius, 0.6, Harmony::Single);
                    let (_, s, l) = hsl_of(p.colour(0, dark));
                    let want = if dark {
                        0.02 + 0.405 * radius
                    } else {
                        0.575 + 0.395 * radius
                    };
                    assert!(close(l, want), "dark {dark} r {radius} h {hue}: {l}");
                    assert!(
                        close(s, 0.6),
                        "dark {dark} r {radius} h {hue}: saturation {s}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_preset_keeps_its_range_through_drags_and_a_round_trip() {
        for (seed, lower, upper) in [(0.16_f64, 0.01, 0.41), (0.88, 0.63, 0.97)] {
            let half = seed.min(1.0 - seed) / 2.0;
            let preset = Palette::from_preset([seed + half, seed - half, seed - half]);
            let centre = preset.moving(0, [0.5, 0.5], false);
            let edited = Palette {
                harmony: Harmony::Analogous,
                ..centre.moving(0, [1.0, 0.5], false)
            };
            let reloaded: Palette =
                serde_json::from_str(&serde_json::to_string(&edited).unwrap()).unwrap();
            assert_eq!(
                (reloaded.harmony, reloaded.preset),
                (edited.harmony, edited.preset)
            );
            assert!(
                close(reloaded.saturation, edited.saturation)
                    && close(reloaded.radius, edited.radius)
            );
            for dark in [false, true] {
                for (p, want) in [(preset, seed), (centre, lower), (reloaded, upper)] {
                    let [r, _, b] = p.colour(0, dark);
                    assert!(
                        close((r + b) / 2.0, want),
                        "{seed} {dark}: {}",
                        (r + b) / 2.0
                    );
                    assert!(
                        close(r - b, want.min(1.0 - want)),
                        "{seed} {dark}: chroma {}",
                        r - b
                    );
                }
            }
        }
    }

    #[test]
    fn a_white_or_black_preset_holds_its_colour_until_the_radius_moves() {
        for (colour, l) in [([1.0; 3], 1.0), ([0.0; 3], 0.0)] {
            let p = Palette::from_preset(colour);
            assert!(p.holds_preset);
            assert_eq!(p.colour(0, true), colour);
            assert_eq!(p.colour(0, false), colour);
            let moved = p.with_radius(0.5);
            assert!(!moved.holds_preset);
            assert_ne!(hsl_of(moved.colour(0, true)).2, l);
        }
    }

    #[test]
    fn intensity_sets_the_colour_layer_s_alpha() {
        for (intensity, want) in [
            (0.0, 0.2),
            (0.5, 0.475),
            (1.0, 0.75),
            (-1.0, 0.2),
            (2.0, 0.75),
            (f64::NAN, 0.2),
        ] {
            assert!(close(alpha(intensity), want), "{intensity}");
        }
    }

    #[test]
    fn the_field_under_each_handle_is_that_handle_s_colour() {
        // off the centre, where the handles meet and only the anchor's hue is kept
        for radius in [0.02, 0.5, 1.0] {
            for step in 0..24 {
                let p = Palette::new(f64::from(step) / 24.0, radius, 1.0, Harmony::Three);
                for dark in [false, true] {
                    for i in 0..p.count() {
                        let sample = p.moving(0, at(&p, i), false);
                        let (got, want) = (sample.colour(0, dark), p.colour(i, dark));
                        assert!(
                            got.iter().zip(want).all(|(g, w)| close(*g, w)),
                            "{step} {i}: {got:?} {want:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_colour_placed_in_an_appearance_comes_back_out_of_it() {
        for dark in [false, true] {
            let (lo, hi) = range(dark);
            let colour = hsl([0.6, 0.5, (lo + hi) / 2.0]);
            let p = Palette::from_colour(colour, dark);
            assert!(close(p.radius, 0.5));
            assert!(
                p.colour(0, dark)
                    .iter()
                    .zip(colour)
                    .all(|(g, w)| close(*g, w))
            );
        }
        // past the range: the nearest end
        assert_eq!(Palette::from_colour([1.0; 3], true).radius, 1.0);
        assert_eq!(Palette::from_colour([0.0; 3], false).radius, 0.0);
    }
}
