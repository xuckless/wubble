//! The three dyes of a Space's backdrop from its one accent. Ported from wubble 0.6.6 (tag v0.6.6,
//! crates/wubble-core/src/space.rs `dye`, `hsl`, `from_hsl`, with its tests), colours as `#rrggbb` strings.

use crate::state::DEFAULT_SPACES;

/// Hue offset of the second and third dye from the accent, degrees.
pub const DYE_HUE_STEP: f64 = 45.0;
/// The lightness band of the design's dyes, so the liquid stays dark under the glass whatever the accent.
pub const DYE_LIGHTNESS: (f64, f64) = (0.38, 0.45);
/// The saturation band the dyes are held to: a grey accent still gets colour, a neon one is calmed.
pub const DYE_SATURATION: (f64, f64) = (0.45, 0.65);

type Rgb = [u8; 3];

fn parse(hex: &str) -> Option<Rgb> {
    let h = hex.strip_prefix('#').filter(|h| h.len() == 6)?;
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([c(0)?, c(2)?, c(4)?])
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// An accent's dyes: the design's own three for one of the design's accents (`DEFAULT_SPACES`), else the accent, then
/// its hue turned by +/- `DYE_HUE_STEP`, at the design's lightness and saturation. `None` for text that is no
/// `#rrggbb`.
pub fn dye(accent: &str) -> Option<[String; 3]> {
    let tint = parse(accent)?;
    if let Some((.., own)) = DEFAULT_SPACES.iter().find(|s| parse(s.2) == Some(tint)) {
        return Some(own.map(str::to_string));
    }
    let (h, s, l) = hsl(tint);
    let s = s.clamp(DYE_SATURATION.0, DYE_SATURATION.1);
    let l = l.clamp(DYE_LIGHTNESS.0, DYE_LIGHTNESS.1);
    Some(
        [0.0, DYE_HUE_STEP, -DYE_HUE_STEP]
            .map(|dh| hex(from_hsl((h + dh).rem_euclid(360.0), s, l))),
    )
}

/// RGB to hue (degrees), saturation and lightness (0..1). The CSS formula.
fn hsl([r, g, b]: Rgb) -> (f64, f64, f64) {
    let [r, g, b] = [r, g, b].map(|c| f64::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

/// Hue (degrees), saturation and lightness to RGB. The CSS formula.
fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let byte = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(r), byte(g), byte(b)]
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
        assert_eq!(dye("#fff"), None);
    }

    #[test]
    fn dye_keeps_the_tint_hue_in_the_design_band() {
        let tint = [0x6a, 0x8f, 0xff];
        let all = dyes("#6A8FFF").map(|d| parse(&d).unwrap());
        let (h0, ..) = hsl(tint);
        let close = |x: f64, y: f64| (x - y).abs() < 1.5;
        for (d, want) in all
            .into_iter()
            .zip([h0, h0 + DYE_HUE_STEP, h0 - DYE_HUE_STEP])
        {
            let (h, s, l) = hsl(d);
            assert!(close(h, want.rem_euclid(360.0)), "{d:?}: hue {h} vs {want}");
            assert!(
                (DYE_SATURATION.0 - 0.01..=DYE_SATURATION.1 + 0.01).contains(&s),
                "{d:?}: s {s}"
            );
            assert!(
                (DYE_LIGHTNESS.0 - 0.01..=DYE_LIGHTNESS.1 + 0.01).contains(&l),
                "{d:?}: l {l}"
            );
        }
    }

    #[test]
    fn dye_gives_a_grey_tint_colour_and_wraps_hues() {
        let [a, b, c] = dyes("#808080");
        assert!(a != b && b != c && a != c);
        // red: hue 0, the third dye wraps to 315
        let (h, ..) = hsl(parse(&dyes("#FF0000")[2]).unwrap());
        assert!((h - 315.0).abs() < 1.5, "hue {h}");
        // HSL round trip of a mid colour
        let (h, s, l) = hsl([47, 95, 196]);
        assert_eq!(from_hsl(h, s, l), [47, 95, 196]);
    }
}
