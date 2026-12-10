//! Reader mode: the page's article, extracted by Mozilla's Readability in the page and shown in
//! the tab as a clean document styled with wubble's tokens. The extraction and the document are
//! the page script's (`reader.js`, Readability beside it); this is the lifecycle ([`Reader`],
//! [`transition`]) and the typography ([`ReaderPrefs`], [`css_vars`]).
//!
//! Why a document in the tab and not a native view: the article has headings, images, block
//! quotes and code blocks, and the page's own network stack already holds its images.
//!
//! Leaving reader mode reloads the page: the reader replaced the page's document in place. The
//! page comes back where it was (QA HIGH-11): the reader answers the page's scroll position as it
//! opens; leaving, a script turns off Chromium's own restore for the reload (it would take the
//! reader's offset, the two sharing one history entry), its answer starts the reload, and once
//! the page has loaded it is scrolled back there.
//!
//! The typography is saved with the store ([`ReaderPrefs`], serde): its words are the variants'
//! names, lowercase. The page script is `engine/src/wubble/scripts/reader.js`.

use serde::{Deserialize, Serialize};

/// Where a page was scrolled, CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollAt {
    pub x: i32,
    pub y: i32,
}

/// Reader mode of one tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reader {
    /// The page as it is; `readerable` when the probe found an article (the pill's glyph).
    Off { readerable: bool },
    /// The probe (Readability's `isProbablyReaderable`) runs as script `id`.
    Probing(u64),
    /// The extraction runs as script `id`.
    Extracting(u64),
    /// The article shows; the page was at `back` when it opened.
    On { back: ScrollAt },
    /// The reader is leaving: the script turning Chromium's scroll restore off runs (as
    /// `script` once sent); its answer reloads the page.
    Leaving { back: ScrollAt, script: Option<u64> },
    /// The page reloads, to be scrolled back to `back` once loaded.
    Reloading { back: ScrollAt },
}

impl Default for Reader {
    fn default() -> Self {
        Self::Off { readerable: false }
    }
}

impl Reader {
    /// Whether the pill offers reader mode (or shows it is on).
    pub fn available(self) -> bool {
        matches!(self, Self::Off { readerable: true } | Self::On { .. })
    }

    pub fn is_on(self) -> bool {
        matches!(self, Self::On { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReaderEvent {
    /// A new page started loading in the tab (a link out of the reader included).
    PageStarted,
    /// The page finished loading: probe it, if probing is on.
    Loaded {
        detect: bool,
    },
    ProbeSent(u64),
    /// The probe's answer: script `id` says whether the page reads as an article.
    Probed(u64, bool),
    /// The action, the pill's glyph.
    Toggle,
    ExtractSent(u64),
    /// Script `id` built the reader, the page having been at the position given, or found no
    /// article (`None`).
    Extracted(u64, Option<ScrollAt>),
    LeaveSent(u64),
    /// Script `id`, the leaving one, answered.
    Left(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderEffect {
    /// Run the probe, then report `ProbeSent`.
    Probe,
    /// Run the extraction, then report `ExtractSent`.
    Extract,
    /// Leaving the reader: run the script turning Chromium's scroll restore off for the reload,
    /// then report `LeaveSent`.
    Leave,
    /// Reload the page.
    Reload,
    /// The page loaded again after the reader: scroll it back to where it was.
    Restore(ScrollAt),
    Toast(&'static str),
}

pub fn transition(state: Reader, event: ReaderEvent) -> (Reader, Vec<ReaderEffect>) {
    use ReaderEffect as E;
    use ReaderEvent::*;
    match (state, event) {
        // the reload that leaves the reader
        (Reader::Leaving { back, script: None }, LeaveSent(id)) => (
            Reader::Leaving {
                back,
                script: Some(id),
            },
            vec![],
        ),
        (
            Reader::Leaving {
                back,
                script: Some(want),
            },
            Left(id),
        ) if id == want => (Reader::Reloading { back }, vec![E::Reload]),
        (Reader::Reloading { .. }, PageStarted) => (state, vec![]),
        (Reader::Reloading { back }, Loaded { detect }) => {
            let mut effects = vec![E::Restore(back)];
            if detect {
                effects.push(E::Probe);
            }
            (Reader::default(), effects)
        }
        (_, PageStarted) => (Reader::default(), vec![]),
        (Reader::Off { .. }, Loaded { detect: true }) => (state, vec![E::Probe]),
        (Reader::Off { .. }, ProbeSent(id)) => (Reader::Probing(id), vec![]),
        (Reader::Probing(want), Probed(id, readerable)) if id == want => {
            (Reader::Off { readerable }, vec![])
        }
        // Toggling with nothing found is allowed: the user knows better than the heuristic.
        (Reader::Off { .. } | Reader::Probing(_), Toggle) => (state, vec![E::Extract]),
        (Reader::Off { .. } | Reader::Probing(_), ExtractSent(id)) => {
            (Reader::Extracting(id), vec![])
        }
        (Reader::Extracting(want), Extracted(id, Some(back))) if id == want => {
            (Reader::On { back }, vec![])
        }
        (Reader::Extracting(want), Extracted(id, None)) if id == want => (
            Reader::Off { readerable: false },
            vec![E::Toast("Nothing to read on this page")],
        ),
        (Reader::On { back }, Toggle) => (Reader::Leaving { back, script: None }, vec![E::Leave]),
        // Stale answers, a second toggle while extracting, loads while the reader shows.
        (state, _) => (state, vec![]),
    }
}

/// The reader's column width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderWidth {
    Narrow,
    Medium,
    Wide,
}

impl ReaderWidth {
    /// The column's maximum width, CSS px.
    pub fn px(self) -> u32 {
        match self {
            Self::Narrow => 560,
            Self::Medium => 680,
            Self::Wide => 820,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderFont {
    Serif,
    Sans,
}

impl ReaderFont {
    /// The CSS font stack. The page cannot use the shell's bundled fonts, so these are the
    /// system's.
    pub fn stack(self) -> &'static str {
        match self {
            Self::Serif => "Charter, 'Iowan Old Style', Georgia, 'Noto Serif', serif",
            Self::Sans => "system-ui, -apple-system, 'Segoe UI', 'Noto Sans', sans-serif",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderTheme {
    /// wubble's own dark tokens (`pagetools::DARK`).
    Dark,
    Light,
    Sepia,
}

/// The reader's colours, `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderColors {
    pub background: String,
    pub ink: String,
    pub muted: String,
    pub rule: String,
    pub link: String,
}

impl ReaderColors {
    /// Background, ink, muted, rule, link.
    pub fn of(c: [&str; 5]) -> Self {
        let [background, ink, muted, rule, link] = c.map(str::to_owned);
        Self {
            background,
            ink,
            muted,
            rule,
            link,
        }
    }

    /// The light and sepia themes: reader-only colours, so they live here, once. (The dark one
    /// is the shell's tokens, passed in.)
    pub fn of_theme(theme: ReaderTheme, dark: &ReaderColors) -> Self {
        match theme {
            ReaderTheme::Dark => dark.clone(),
            ReaderTheme::Light => Self::of(["#fbfbfa", "#1d1d1f", "#6e6e73", "#d9d9de", "#0a5fcc"]),
            ReaderTheme::Sepia => Self::of(["#f4ecd8", "#3b2f22", "#7a6a55", "#dccfb4", "#8a4b12"]),
        }
    }
}

/// The range of the reader's text size, CSS px: the store refuses a size outside it.
pub const SIZE_RANGE: std::ops::RangeInclusive<u32> = 14..=28;

/// Typography of the reader (saved; missing fields are the defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderPrefs {
    /// Body text, CSS px, within [`SIZE_RANGE`].
    pub size: u32,
    pub width: ReaderWidth,
    pub font: ReaderFont,
    pub theme: ReaderTheme,
    /// Probe pages for an article (the pill's glyph).
    pub detect: bool,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            size: 18,
            width: ReaderWidth::Medium,
            font: ReaderFont::Serif,
            theme: ReaderTheme::Dark,
            detect: true,
        }
    }
}

/// The CSS custom properties the reader's stylesheet reads, set on the document element.
/// A size outside [`SIZE_RANGE`] (a hand-edited file) is drawn at its nearest bound.
pub fn css_vars(prefs: &ReaderPrefs, dark: &ReaderColors) -> Vec<(&'static str, String)> {
    let c = ReaderColors::of_theme(prefs.theme, dark);
    let size = prefs.size.clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end());
    vec![
        ("--wb-size", format!("{size}px")),
        ("--wb-width", format!("{}px", prefs.width.px())),
        ("--wb-font", prefs.font.stack().to_owned()),
        ("--wb-bg", c.background),
        ("--wb-ink", c.ink),
        ("--wb-muted", c.muted),
        ("--wb-rule", c.rule),
        ("--wb-link", c.link),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReaderEffect as E;
    use ReaderEvent::*;

    const ON: Reader = Reader::On {
        back: ScrollAt { x: 0, y: 0 },
    };

    fn dark() -> ReaderColors {
        ReaderColors::of(["#08090d", "#f4f5f8", "#a0a4b0", "#2a2d36", "#8ec5ff"])
    }

    #[test]
    fn probe_then_toggle_then_exit() {
        let s = Reader::default();
        assert_eq!(transition(s, Loaded { detect: false }), (s, vec![]));
        let (s, e) = transition(s, Loaded { detect: true });
        assert_eq!(e, vec![E::Probe]);
        let (s, _) = transition(s, ProbeSent(4));
        assert_eq!(s, Reader::Probing(4));
        let (s, e) = transition(s, Probed(4, true));
        assert_eq!((s, e), (Reader::Off { readerable: true }, vec![]));
        assert!(s.available());
        let (s, e) = transition(s, Toggle);
        assert_eq!(e, vec![E::Extract]);
        let (s, _) = transition(s, ExtractSent(5));
        assert_eq!(s, Reader::Extracting(5));
        let back = ScrollAt { x: 0, y: 1800 };
        let (s, e) = transition(s, Extracted(5, Some(back)));
        assert_eq!((s, e), (Reader::On { back }, vec![]));
        let (s, e) = transition(s, Toggle);
        let leaving = Reader::Leaving { back, script: None };
        assert_eq!((s, e), (leaving, vec![E::Leave]));
        let (s, _) = transition(s, LeaveSent(6));
        // another script's answer does not reload
        assert_eq!(transition(s, Left(5)), (s, vec![]));
        let (s, e) = transition(s, Left(6));
        assert_eq!((s, e), (Reader::Reloading { back }, vec![E::Reload]));
        // the reload starts, then loads: the page goes back to where it was, after its layout
        let (s, e) = transition(s, PageStarted);
        assert_eq!((s, e), (Reader::Reloading { back }, vec![]));
        let (s, e) = transition(s, Loaded { detect: true });
        assert_eq!(
            (s, e),
            (Reader::default(), vec![E::Restore(back), E::Probe])
        );
        assert_eq!(
            transition(Reader::Reloading { back }, Loaded { detect: false }),
            (Reader::default(), vec![E::Restore(back)])
        );
        // the reader's pill is not offered while the page reloads; a navigation away while
        // the script runs leaves nothing to restore
        assert!(!leaving.available() && !Reader::Reloading { back }.available());
        assert_eq!(
            transition(leaving, PageStarted),
            (Reader::default(), vec![])
        );
    }

    #[test]
    fn nothing_readable_says_so_and_stale_answers_are_ignored() {
        let (s, e) = transition(Reader::Extracting(2), Extracted(2, None));
        assert_eq!(s, Reader::Off { readerable: false });
        assert_eq!(e, vec![E::Toast("Nothing to read on this page")]);
        for (state, event) in [
            (
                Reader::Extracting(2),
                Extracted(1, Some(ScrollAt::default())),
            ),
            (Reader::Probing(2), Probed(1, true)),
            (Reader::Off { readerable: false }, Probed(1, true)),
            (ON, Extracted(1, Some(ScrollAt::default()))),
            (Reader::Extracting(2), Toggle),
            (ON, Loaded { detect: true }),
            (
                Reader::Leaving {
                    back: ScrollAt::default(),
                    script: None,
                },
                Toggle,
            ),
            (Reader::Extracting(2), Loaded { detect: true }),
        ] {
            assert_eq!(
                transition(state, event),
                (state, vec![]),
                "{state:?} {event:?}"
            );
        }
    }

    #[test]
    fn toggle_works_without_a_probe() {
        for state in [Reader::Off { readerable: false }, Reader::Probing(3)] {
            assert_eq!(transition(state, Toggle), (state, vec![E::Extract]));
            assert_eq!(transition(state, ExtractSent(9)).0, Reader::Extracting(9));
        }
    }

    #[test]
    fn a_new_page_always_starts_off() {
        for state in [
            ON,
            Reader::Extracting(1),
            Reader::Probing(1),
            Reader::Off { readerable: true },
        ] {
            assert_eq!(transition(state, PageStarted), (Reader::default(), vec![]));
        }
        assert!(!Reader::default().available());
        assert!(ON.available());
    }

    #[test]
    fn prefs_are_saved_as_words() {
        let p = ReaderPrefs::default();
        assert_eq!(
            p,
            ReaderPrefs {
                size: 18,
                width: ReaderWidth::Medium,
                font: ReaderFont::Serif,
                theme: ReaderTheme::Dark,
                detect: true,
            }
        );
        let json = r#"{"size":22,"width":"wide","font":"sans","theme":"sepia","detect":false}"#;
        let read: ReaderPrefs = serde_json::from_str(json).unwrap();
        let want = ReaderPrefs {
            size: 22,
            width: ReaderWidth::Wide,
            font: ReaderFont::Sans,
            theme: ReaderTheme::Sepia,
            detect: false,
        };
        assert_eq!(read, want);
        assert_eq!(serde_json::to_string(&want).unwrap(), json);
        // missing fields are the defaults
        let partial: ReaderPrefs = serde_json::from_str(r#"{"font":"sans"}"#).unwrap();
        assert_eq!(
            partial,
            ReaderPrefs {
                font: ReaderFont::Sans,
                ..p
            }
        );
        for bad in [r#"{"theme":"blue"}"#, r#"{"size":"big"}"#] {
            assert!(serde_json::from_str::<ReaderPrefs>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn css_vars_carry_the_typography_and_theme() {
        let p = ReaderPrefs::default();
        let vars = css_vars(&p, &dark());
        let get = |k| vars.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        assert_eq!(get("--wb-size"), "18px");
        assert_eq!(get("--wb-width"), "680px");
        assert!(get("--wb-font").ends_with("serif"));
        assert_eq!(get("--wb-bg"), "#08090d");
        let sepia = css_vars(
            &ReaderPrefs {
                theme: ReaderTheme::Sepia,
                ..p
            },
            &dark(),
        );
        assert!(sepia.contains(&("--wb-bg", "#f4ecd8".into())));
        assert_eq!(vars.len(), 8);
        // a size outside the range is drawn at its nearest bound
        for (size, px) in [(13, "14px"), (29, "28px"), (0, "14px")] {
            let vars = css_vars(&ReaderPrefs { size, ..p }, &dark());
            assert!(vars.contains(&("--wb-size", px.into())), "{size}");
        }
    }
}
