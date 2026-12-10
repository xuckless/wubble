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

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::action::Effect;
use crate::dye::{dye, hex, rgb};
use crate::palette::{Harmony, Palette, alpha};
use crate::state::{Appearance, Handle, Holder, Node, Shade, State, TabId, Theme};
use crate::url::is_web;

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

/// A change of a Space's colours (the editor's intents, `Action::EditSpaceTheme`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    /// A Space colour's accent, or any `#rrggbb`: the Space's own colours go.
    Colour(String),
    /// Handle `index` of the field dragged to `x`, `y` (0..1, y down); `snap` (a pointer) centres it near the middle.
    Handle {
        index: usize,
        x: f64,
        y: f64,
        #[serde(default)]
        snap: bool,
    },
    Harmony(Harmony),
    Intensity(f64),
    Grain(f64),
}

impl Theme {
    /// The theme after `edit`, with what the store derives made again; `None` for a colour that is no `#rrggbb`.
    pub fn edited(mut self, edit: Edit) -> Option<Theme> {
        match edit {
            Edit::Colour(accent) => {
                self.dye = dye(&accent)?;
                self.accent = accent;
                self.palette = None;
            }
            Edit::Handle { index, x, y, snap } => {
                self.palette = Some(self.editing().moving(index, [x, y], snap))
            }
            Edit::Harmony(harmony) => {
                self.palette = Some(Palette {
                    harmony,
                    ..self.editing()
                })
            }
            // JSON has no NaN: a number clamps
            Edit::Intensity(v) => self.intensity = v.clamp(0.0, 1.0),
            Edit::Grain(v) => self.grain = v.clamp(0.0, 1.0),
        }
        // a palette's dark colours are its accent and dyes (a harmony of fewer than three fills them in turn)
        if let Some(p) = self.palette {
            self.accent = hex(p.accent(true));
            self.dye = [0, 1, 2].map(|i| hex(p.colour(i % p.count(), true)));
        }
        Some(self.shaded())
    }

    /// The theme with its strength, light shade and the editor's handles derived from what it has: its palette, else its accent
    /// (the table's light accent, or the palette maths') and its dyes (each placed in the dark range and shown in the
    /// light one, Phi's one record for both appearances).
    pub fn shaded(mut self) -> Theme {
        self.strength = alpha(self.intensity) / alpha(Theme::default().intensity);
        let p = self.editing();
        self.handles = (0..p.count())
            .map(|i| {
                let [x, y] = p.handle(i);
                Handle {
                    x,
                    y,
                    colour: hex(p.colour(i, true)),
                }
            })
            .collect();
        let placed = |c: &str| Palette::from_colour(rgb(c).unwrap_or_default(), true);
        self.light = match self.palette {
            Some(p) => Shade {
                accent: hex(p.accent(false)),
                dye: [0, 1, 2].map(|i| hex(p.colour(i % p.count(), false))),
            },
            None => Shade {
                accent: TABLE
                    .of_accent(&self.accent)
                    .and_then(|c| c.light.clone())
                    .unwrap_or_else(|| hex(placed(&self.accent).accent(false))),
                dye: self.dye.each_ref().map(|d| hex(placed(d).colour(0, false))),
            },
        };
        self
    }

    /// The palette the editor starts from: the Space's own, else its first dye placed in the dark range.
    fn editing(&self) -> Palette {
        self.palette
            .unwrap_or_else(|| Palette::from_colour(rgb(&self.dye[0]).unwrap_or_default(), true))
    }
}

/// A page's selected text in its Space's accent (Phi's selection tint, phibrowser-mac
/// `Sources/UserInterface/Preferences/PhiPreferences.swift` `PhiSelectionTintEnabled`: the accent at 35 %). In a cascade
/// layer, so a page's own `::selection` and a Boost's still win: it only replaces the default highlight.
pub fn selection_css(accent: &str) -> String {
    format!(
        "@layer wubble-tint{{::selection{{background:color-mix(in srgb,{accent} 35%,transparent)}}}}"
    )
}

/// After every action: each document Chrome started since the store loaded (`Session::tints`, from
/// `Action::PageStarted`) has its Space's selection tint, or none on a page that is not on the web or while Settings has
/// it off; told again only when that changes. A row's tab takes its row's Space; an essential's, the peek's and a
/// little window's, the Space their window shows. The page colours of tabs gone go.
pub(crate) fn follow(state: &mut State, fx: &mut Vec<Effect>) {
    let (saved, session) = (&state.saved, &state.session);
    let wanted = |tab: &TabId| -> Option<String> {
        let t = session
            .tabs
            .get(tab)
            .filter(|t| saved.appearance.selection_tint && is_web(&t.page.url))?;
        let row = match t.holder {
            Holder::Row(row) => saved
                .locate(Node::Row(row))
                .and_then(|(place, _)| saved.space_of(&place)),
            _ => None,
        };
        let space = row.or_else(|| session.windows.get(&t.window).copied())?;
        Some(selection_css(&saved.space(space)?.theme.accent))
    };
    let tints: BTreeMap<TabId, String> = session
        .tints
        .iter()
        .filter(|(tab, _)| session.tabs.contains_key(tab))
        .map(|(tab, told)| {
            let css = wanted(tab).unwrap_or_default();
            if *told != css {
                fx.push(Effect::SelectionTint {
                    tab: *tab,
                    css: css.clone(),
                });
            }
            (*tab, css)
        })
        .collect();
    state.session.tints = tints;
    let tabs = &state.session.tabs;
    state
        .session
        .page_colours
        .retain(|tab, _| tabs.contains_key(tab));
}

/// `Action::SetAppearance`: a new scheme has every page told it again (`Effect::PageTheme`); the page's colour around
/// the page turned on has every web page's read, turned off forgets them.
pub(crate) fn set_appearance(state: &mut State, appearance: Appearance, fx: &mut Vec<Effect>) {
    let before = std::mem::replace(&mut state.saved.appearance, appearance);
    let tabs = &state.session.tabs;
    if before.scheme != appearance.scheme {
        fx.push(Effect::PageTheme {
            tabs: tabs.keys().copied().collect(),
        });
    }
    match (before.page_colour, appearance.page_colour) {
        (false, true) => {
            let web = tabs.iter().filter(|(_, t)| is_web(&t.page.url));
            fx.extend(web.map(|(tab, _)| Effect::SamplePageColour { tab: *tab }));
        }
        (true, false) => state.session.page_colours.clear(),
        _ => {}
    }
}

/// `Action::PageLoaded`: a web page's colour is read while Settings shows it around the page; a page off the web has
/// none.
pub(crate) fn page_loaded(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    let Some(t) = state.session.tabs.get(&tab) else {
        return;
    };
    if !is_web(&t.page.url) {
        state.session.page_colours.remove(&tab);
    } else if state.saved.appearance.page_colour {
        fx.push(Effect::SamplePageColour { tab });
    }
}

/// `Action::PageColour`: the colour Chrome read, or none (an error page); refused for a tab gone or while Settings has
/// it off.
pub(crate) fn page_colour(state: &mut State, tab: TabId, colour: Option<String>) -> Option<()> {
    let on = state.saved.appearance.page_colour && state.session.tabs.contains_key(&tab);
    on.then_some(())?;
    match colour.as_deref().and_then(rgb) {
        Some(c) => state.session.page_colours.insert(tab, hex(c)),
        None => state.session.page_colours.remove(&tab),
    };
    Some(())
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

    fn lightness(c: &str) -> f64 {
        crate::palette::hsl_of(rgb(c).unwrap()).2
    }

    fn sky() -> Theme {
        crate::state::default_space(0, crate::state::SpaceId(1)).theme
    }

    #[test]
    fn edits_change_the_colours_and_keep_the_rest() {
        type Check = fn(&Theme) -> bool;
        let drag = |x, y| Edit::Handle {
            index: 0,
            x,
            y,
            snap: true,
        };
        let cases: [(&str, Theme, Edit, Check); 10] = [
            (
                "a swatch: the table's dyes",
                sky(),
                Edit::Colour("#B8A6FF".into()),
                |t| {
                    t.accent == "#B8A6FF"
                        && t.dye[0] == "#6A4FD0"
                        && t.palette.is_none()
                        && t.light.accent != t.accent
                },
            ),
            (
                "a swatch with a light accent",
                sky(),
                Edit::Colour("#FFD98A".into()),
                |t| t.light.accent == "#D9B857",
            ),
            (
                "any colour: derived dyes",
                sky(),
                Edit::Colour("#123456".into()),
                |t| t.dye.iter().all(|d| (0.37..0.46).contains(&lightness(d))),
            ),
            (
                "a drag: the Space's own colours",
                sky(),
                drag(0.9, 0.5),
                |t| {
                    let p = t.palette.unwrap();
                    p.hue == 0.0
                        && t.dye[0] == t.dye[1]
                        && t.dye[1] == t.dye[2]
                        && t.handles.len() == 1
                        && t.accent == hex(p.accent(true))
                },
            ),
            (
                "a drag to the middle: grey, the default accent",
                sky(),
                drag(0.5, 0.51),
                |t| {
                    t.palette.unwrap().radius == 0.0
                        && t.accent == "#1E7099"
                        && t.light.accent == "#3AA4D5"
                },
            ),
            (
                "three colours: three dyes, three handles",
                sky(),
                Edit::Harmony(Harmony::Three),
                |t| {
                    t.dye[0] != t.dye[1]
                        && t.dye[1] != t.dye[2]
                        && t.handles.len() == 3
                        && t.light.dye[0] != t.dye[0]
                },
            ),
            (
                "intensity, clamped; the colours stay",
                sky(),
                Edit::Intensity(1.5),
                |t| {
                    t.intensity == 1.0
                        && t.dye == sky().dye
                        && t.palette.is_none()
                        && (t.strength - 0.75 / 0.475).abs() < 1e-9
                },
            ),
            (
                "no intensity: the floor, never gone",
                sky(),
                Edit::Intensity(0.0),
                |t| (t.strength - 0.2 / 0.475).abs() < 1e-9,
            ),
            ("grain, clamped", sky(), Edit::Grain(-1.0), |t| {
                t.grain == 0.0
            }),
            (
                "a swatch after a drag: the palette goes, intensity stays",
                Theme {
                    intensity: 0.2,
                    ..sky()
                }
                .edited(drag(0.1, 0.1))
                .unwrap(),
                Edit::Colour("#7CC8FF".into()),
                |t| t.palette.is_none() && t.intensity == 0.2 && t.dye == sky().dye,
            ),
        ];
        for (name, theme, edit, check) in cases {
            let edited = theme.edited(edit).unwrap();
            assert!(check(&edited), "{name}: {edited:?}");
        }
        assert_eq!(
            sky().edited(Edit::Colour("blue".into())),
            None,
            "no #rrggbb"
        );
    }

    #[test]
    fn a_theme_s_light_shade_is_light_and_follows_its_dark_one() {
        for c in &TABLE.colours {
            let t = sky().edited(Edit::Colour(c.accent.clone())).unwrap();
            assert!(
                t.light.dye.iter().all(|d| lightness(d) >= 0.574),
                "{}: {:?}",
                c.id,
                t.light.dye
            );
            assert_eq!(
                t.light.accent,
                c.light.clone().unwrap_or_else(|| t.light.accent.clone()),
                "{}",
                c.id
            );
            assert_eq!(t.handles.len(), 1, "{}", c.id);
        }
        // an imported theme keeps its dyes; only what derives from them is made
        let arc = Theme {
            accent: "#010203".into(),
            dye: ["#AAAAAA", "#BBBBBB", "#AAAAAA"].map(String::from),
            ..Theme::default()
        };
        let shaded = arc.clone().shaded();
        assert_eq!(
            (shaded.accent.as_str(), &shaded.dye),
            (arc.accent.as_str(), &arc.dye)
        );
        assert_eq!(shaded.clone().shaded(), shaded, "the same twice");
    }

    #[test]
    fn a_document_from_before_gets_its_shades_and_keeps_its_colours() {
        let old = r##"{"spaces":[{"id":1,"name":"S","theme":{"accent":"#B8A6FF","dye":["#111111","#222222","#333333"]}}]}"##;
        let s = crate::State::load(old.as_bytes()).unwrap();
        let t = &s.saved.spaces[0].theme;
        assert_eq!(t.dye[2], "#333333");
        assert_eq!((t.intensity, t.grain, t.palette), (0.5, 0.0, None));
        assert!(!t.light.accent.is_empty() && t.handles.len() == 1);
    }
}
