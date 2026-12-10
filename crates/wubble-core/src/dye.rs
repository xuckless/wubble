//! The three dyes of a Space's backdrop from its one accent. Ported from wubble 0.6.6 (tag v0.6.6,
//! crates/wubble-core/src/space.rs `dye`, with its tests), colours as `#rrggbb` strings; the HSL maths is
//! `palette.rs`'s.

use crate::palette::{Rgb, hsl, hsl_of};
use crate::theme::TABLE;

/// Hue offset of the second and third dye from the accent, degrees.
pub const DYE_HUE_STEP: f64 = 45.0;
/// The lightness band of the design's dyes, so the liquid stays dark under the glass whatever the accent.
pub const DYE_LIGHTNESS: (f64, f64) = (0.38, 0.45);
/// The saturation band the dyes are held to: a grey accent still gets colour, a neon one is calmed.
pub const DYE_SATURATION: (f64, f64) = (0.45, 0.65);

/// `#rrggbb` as unit RGB; `None` for anything else.
pub fn rgb(hex: &str) -> Option<Rgb> {
    let h = hex.strip_prefix('#').filter(|h| h.len() == 6)?;
    let c = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([c(0)?, c(2)?, c(4)?].map(|c| f64::from(c) / 255.0))
}

/// Unit RGB as `#RRGGBB`, each channel rounded.
pub fn hex(rgb: Rgb) -> String {
    let [r, g, b] = rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// An accent's dyes: the table's own three for a Space colour that has them (`theme::TABLE`), else the accent, then
/// its hue turned by +/- `DYE_HUE_STEP`, at the design's lightness and saturation. `None` for text that is no
/// `#rrggbb`.
pub fn dye(accent: &str) -> Option<[String; 3]> {
    let tint = rgb(accent)?;
    if let Some(own) = TABLE.of_accent(accent).and_then(|c| c.dye.clone()) {
        return Some(own);
    }
    let (h, s, l) = hsl_of(tint);
    let s = s.clamp(DYE_SATURATION.0, DYE_SATURATION.1);
    let l = l.clamp(DYE_LIGHTNESS.0, DYE_LIGHTNESS.1);
    Some([0.0, DYE_HUE_STEP, -DYE_HUE_STEP].map(|dh| hex(hsl([h + dh / 360.0, s, l]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dyes(a: &str) -> [String; 3] {
        dye(a).unwrap()
    }

    #[test]
    fn the_design_s_accents_get_their_space_s_dyes() {
        assert_eq!(dyes("#7CC8FF"), ["#2F5FC4", "#7563D8", "#237E69"]);
        assert_eq!(dyes("#b8a6ff"), ["#6A4FD0", "#A84886", "#2F5FC4"]);
        assert_eq!(dyes("#8AF2D0"), ["#1F8A72", "#2F5FC4", "#5E8F3A"]);
        // one step off an accent is a user colour: derived, and the same each time
        let near = "#7CC8FE";
        assert_ne!(dyes(near)[1], "#7563D8");
        assert_eq!(dyes(near), dyes(near));
        for bad in ["#fff", "#ééé", "7CC8FF", "#7CC8FG"] {
            assert_eq!(dye(bad), None, "{bad}");
        }
    }

    #[test]
    fn dye_keeps_the_tint_hue_in_the_design_band() {
        let (h0, ..) = hsl_of(rgb("#6A8FFF").unwrap());
        let close = |x: f64, y: f64| (x - y).abs() < 1.5;
        for (d, dh) in dyes("#6A8FFF")
            .iter()
            .zip([0.0, DYE_HUE_STEP, -DYE_HUE_STEP])
        {
            let (h, s, l) = hsl_of(rgb(d).unwrap());
            let want = (h0 * 360.0 + dh).rem_euclid(360.0);
            assert!(close(h * 360.0, want), "{d}: hue {} vs {want}", h * 360.0);
            assert!(
                (DYE_SATURATION.0 - 0.01..=DYE_SATURATION.1 + 0.01).contains(&s),
                "{d}: s {s}"
            );
            assert!(
                (DYE_LIGHTNESS.0 - 0.01..=DYE_LIGHTNESS.1 + 0.01).contains(&l),
                "{d}: l {l}"
            );
        }
    }

    #[test]
    fn dye_gives_a_grey_tint_colour_and_wraps_hues() {
        let [a, b, c] = dyes("#808080");
        assert!(a != b && b != c && a != c);
        // red: hue 0, the third dye wraps to 315
        let (h, ..) = hsl_of(rgb(&dyes("#FF0000")[2]).unwrap());
        assert!((h * 360.0 - 315.0).abs() < 1.5, "hue {h}");
        // HSL and hex round trips of a mid colour
        let (h, s, l) = hsl_of(rgb("#2F5FC4").unwrap());
        assert_eq!(hex(hsl([h, s, l])), "#2F5FC4");
    }
}
