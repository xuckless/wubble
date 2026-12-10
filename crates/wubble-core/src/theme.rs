//! A Space's colours: the one table of Space colours and default Spaces (`spaces.json`, which the shell reads too:
//! `shell/src/core/tokens.ts`), and what the store derives from a Space's choice.
//!
//! `spaces.json` `colours`: the design's film colours in the design's order (xuckless/the-wallpaper-project,
//! `src/wubble/core/tokens.ts` `color` and `spaces`, the owner's own; the dyes of its three Spaces), then the presets
//! ported from Phi Browser (Apache-2.0, Copyright 2026 Phinomenon Inc.: phibrowser-win `client/phi_theme.cc`
//! `PhiBuiltInThemes`, transcribed there from phibrowser-mac `Sources/Utilities/Theme/ThemedColors.swift`). Changed:
//! a preset's light overlay is its `accent` (the vivid colour wubble's dark shell shows, as the design's are) and its
//! light accent is `light`; its light background (always white) and dark overlay and accent are not kept, but for
//! Pure, whose dark overlay is its dyes (a grey liquid). Phi's `mint`, `coral` and `amber` clash with the design's
//! names: its coral and amber fold into the design's (theirs give the light accent), its mint is `lime`.

use std::sync::LazyLock;

use serde::Deserialize;

/// A Space colour: a swatch of the editor.
#[derive(Debug, Deserialize)]
pub struct Colour {
    pub id: String,
    pub name: String,
    /// `#rrggbb`: the Space's accent on wubble's dark shell.
    pub accent: String,
    /// The liquid's three dyes where the table gives them, else `dye::dye` derives them.
    pub dye: Option<[String; 3]>,
    /// The accent of the light appearance where the table gives it, else derived (`palette::Palette::accent`).
    pub light: Option<String>,
}

/// A Space the store makes: a new profile's, in turn.
#[derive(Debug, Deserialize)]
pub struct DefaultSpace {
    pub name: String,
    /// The design's icon id.
    pub icon: String,
    /// A `Colour::id`.
    pub colour: String,
}

#[derive(Debug, Deserialize)]
pub struct Table {
    pub colours: Vec<Colour>,
    pub spaces: Vec<DefaultSpace>,
}

/// `spaces.json`, read once.
pub static TABLE: LazyLock<Table> = LazyLock::new(|| {
    serde_json::from_str(include_str!("spaces.json")).expect("spaces.json is the crate's own table")
});

impl Table {
    /// The colour `id` names; the first for an id the table has not.
    pub fn colour(&self, id: &str) -> &Colour {
        self.colours
            .iter()
            .find(|c| c.id == id)
            .unwrap_or(&self.colours[0])
    }

    /// The colour whose accent is `accent` (any case), if one is.
    pub fn of_accent(&self, accent: &str) -> Option<&Colour> {
        self.colours
            .iter()
            .find(|c| c.accent.eq_ignore_ascii_case(accent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_names_each_colour_once() {
        let t = &*TABLE;
        assert_eq!(t.colours.len(), 12);
        for (i, c) in t.colours.iter().enumerate() {
            assert!(
                crate::dye::dye(&c.accent).is_some(),
                "{}: an accent #rrggbb",
                c.id
            );
            let later = &t.colours[i + 1..];
            assert!(
                later.iter().all(|o| o.id != c.id && o.name != c.name),
                "{}: once",
                c.id
            );
        }
        for s in &t.spaces {
            assert!(
                t.colours.iter().any(|c| c.id == s.colour),
                "{}'s colour",
                s.name
            );
            assert!(
                t.colour(&s.colour).dye.is_some(),
                "{}: the design's own dyes",
                s.name
            );
        }
        assert_eq!(t.colour("nope").id, "sky", "an unknown id: the first");
        assert_eq!(t.of_accent("#b8a6ff").map(|c| c.id.as_str()), Some("lilac"));
        assert!(t.of_accent("#123456").is_none());
    }
}
