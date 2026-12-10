//! Video controls over a page's main video: one [`Overlay`] per tab and one pure [`transition`].
//! The host reports the page's main `<video>` as a [`VideoState`] (an isolated world's snapshot,
//! asked only while Chrome says the page has a video player and the pointer is over it); the
//! controls show over it while the pointer is there or just after a control was used, and become
//! [`VideoEffect`]s (page commands, the per-site speed, picture-in-picture).
//!
//! What the controls show is [`Ui`]: the strip, its tab, or dismissed. Whether and how long they
//! show is the window's [`Slot`] (`Session::strips`, `Surface::VideoStrip`), fed the cue of
//! [`hold`] for where the pointer is ([`VideoEffect::Hold`]). Collapsed is a state of its own, so
//! a collapse outlives the pointer leaving and coming back: only a click on the tab
//! ([`VideoCmd::Expand`]) opens the strip again, never a hover. The pointer on the strip, its tab
//! or its menu ([`Over::Strip`]) holds the slot.
//!
//! Nothing here reads a clock or keeps a time: `now` comes in.
//!
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-core/src/video.rs and the video slot of
// overlay.rs / overlay/store.rs: `Cue`, `Life::Hover(VIDEO)`), the owner's own. Changed: the
// media downloader's save control is the strip's own (media/downloader.rs); the frame is a screenshot of the video's
// box (shot.rs ShotRequest::Rect), not the element's pixels; play and pause are separate page commands (Chrome's media session runs them); the
// slot is a value here instead of a row of 0.6.6's overlay store.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::state::TabId;

/// The speeds offered, slowest first (0.25 to 4, as Chromium's own player menu tops out at 2).
pub const RATES: [f64; 10] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];

/// How long the controls stay after the pointer stops moving over the video.
pub const STILL_MS: u64 = 1_200;
/// How long they stay after the pointer leaves the video.
pub const LEAVE_MS: u64 = 250;

/// A site's remembered speed: host to rate in hundredths; sites at normal speed are absent.
pub type RateTable = BTreeMap<String, u32>;

/// What the store remembers of the video controls (saved).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoPrefs {
    /// Each site's speed (`RememberRate`).
    pub rates: RateTable,
    /// Sites whose controls the user hid (`HideSite`).
    pub hidden: BTreeSet<String>,
    /// A new video's strip starts tucked into its tab (`RememberCollapsed`).
    pub tucked: bool,
}

/// A rectangle in CSS px of the page's viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The page's main video, as its last snapshot reported it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoState {
    pub rect: Rect,
    /// Seconds; `duration` is infinite for a live stream (written as null).
    pub time: f64,
    pub duration: f64,
    pub paused: bool,
    pub rate: f64,
    pub looped: bool,
    pub muted: bool,
    /// The document that answered (its `performance.timeOrigin`): an answer of the document a
    /// navigation replaces can still arrive after the navigation began.
    pub doc: f64,
}

impl VideoState {
    /// A snapshot's object (`engine/src/wubble/video.cc` kSnapshot), its numbers checked: the page
    /// owns the element and could hand anything back.
    pub fn from_json(v: &serde_json::Value) -> Option<VideoState> {
        let num = |k: &str| v.get(k).and_then(serde_json::Value::as_f64);
        let flag = |k: &str| {
            v.get(k)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        let finite = |x: f64| x.is_finite().then_some(x);
        let rect = Rect {
            x: finite(num("x")?)?,
            y: finite(num("y")?)?,
            w: finite(num("w")?)?.max(0.0),
            h: finite(num("h")?)?.max(0.0),
        };
        // `duration` may be NaN (no metadata yet) or infinite (live); both read as live.
        let duration = num("dur").filter(|d| *d >= 0.0).unwrap_or(f64::INFINITY);
        Some(VideoState {
            rect,
            time: finite(num("t").unwrap_or(0.0)).unwrap_or(0.0).max(0.0),
            duration,
            paused: flag("paused"),
            rate: num("rate")
                .filter(|r| r.is_finite() && *r > 0.0)
                .unwrap_or(1.0),
            looped: flag("loop"),
            muted: flag("muted"),
            doc: finite(num("doc").unwrap_or(0.0)).unwrap_or(0.0),
        })
    }
}

/// Where the pointer is: off the video, on it, or on the controls (which hold them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Over {
    // the order of [`HOLD`]'s rows
    Away,
    Video,
    Strip,
}

/// What a new video's strip starts as: the strip, its tab (the user collapsed it), or dismissed
/// (the user hid the controls on its site).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fold {
    #[default]
    Open,
    Tucked,
    Hidden,
}

/// What the controls show when they show; whether and how long they show is the window's
/// [`Slot`], which this machine feeds with [`VideoEffect::Hold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ui {
    /// The strip, with one of its menus open or none.
    Strip { menu: Option<StripMenu> },
    /// Tucked into a tab at the page's right edge; only a click on it opens the strip.
    Tab,
    /// Closed by the user: hidden until the next navigation.
    Dismissed,
}

/// A menu under the strip: the speeds, or the media downloader's save menu
/// (`media::downloader`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StripMenu {
    Speeds,
    Save,
}

impl Ui {
    /// The strip with no menu open.
    const STRIP: Ui = Ui::Strip { menu: None };

    fn of(fold: Fold) -> Ui {
        match fold {
            Fold::Open => Ui::STRIP,
            Fold::Tucked => Ui::Tab,
            Fold::Hidden => Ui::Dismissed,
        }
    }

    /// `menu` opened, or closed when it is the one open; a tucked or dismissed strip has none.
    fn toggle(self, menu: StripMenu) -> Ui {
        match self {
            Ui::Strip { menu: open } if open == Some(menu) => Ui::STRIP,
            Ui::Strip { .. } => Ui::Strip { menu: Some(menu) },
            ui => ui,
        }
    }

    /// A menu of the strip is open (it holds the strip).
    pub fn has_menu(self) -> bool {
        matches!(self, Ui::Strip { menu: Some(_) })
    }
}

/// What the slot is told: shown at once (held), for a while, left (it goes [`LEAVE_MS`] later
/// if shown), or gone now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    Show,
    ShowFor(u64),
    Leave,
    Dismiss,
}

/// How the strip's slot holds, by where the pointer is (`[over]`) and a menu open or not
/// (`[menu]`): on the strip, its tab or with the menu open it is held; after a move over the
/// video it goes [`STILL_MS`] later; the pointer gone, [`LEAVE_MS`] later.
const HOLD: [[Cue; 2]; 3] = [
    [Cue::Leave, Cue::Show],
    [Cue::ShowFor(STILL_MS), Cue::Show],
    [Cue::Show, Cue::Show],
];

/// The slot's cue for the pointer `over`, a menu open or not.
pub fn hold(over: Over, menu: bool) -> Cue {
    HOLD[over as usize][usize::from(menu)]
}

/// A window's video controls while they show: for `tab`'s video, until `until` (ms; `None`:
/// held). Hidden is no slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub tab: TabId,
    pub until: Option<u64>,
}

/// The slot after `cue` for `tab` at `now`. Leaving and dismissing are about the tab shown: a
/// cue of another tab's video changes nothing until it shows its own.
pub fn cue(slot: Option<Slot>, tab: TabId, cue: Cue, now: u64) -> Option<Slot> {
    let mine = slot.is_some_and(|s| s.tab == tab);
    match cue {
        Cue::Show => Some(Slot { tab, until: None }),
        Cue::ShowFor(ms) => Some(Slot {
            tab,
            until: Some(now.saturating_add(ms)),
        }),
        Cue::Leave if mine => Some(Slot {
            tab,
            until: Some(now.saturating_add(LEAVE_MS)),
        }),
        Cue::Dismiss if mine => None,
        Cue::Leave | Cue::Dismiss => slot,
    }
}

/// The slot at `now`: gone once its time is up.
pub fn expire(slot: Option<Slot>, now: u64) -> Option<Slot> {
    slot.filter(|s| s.until.is_none_or(|until| now < until))
}

/// The video controls of one page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Overlay {
    /// No video on the page yet. `rate_set`: the site's speed was given to this document.
    NoVideo { rate_set: bool },
    Video {
        video: VideoState,
        rate_set: bool,
        ui: Ui,
    },
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay::NoVideo { rate_set: false }
    }
}

impl Overlay {
    pub fn video(&self) -> Option<&VideoState> {
        match self {
            Overlay::Video { video, .. } => Some(video),
            Overlay::NoVideo { .. } => None,
        }
    }

    pub fn ui(&self) -> Option<Ui> {
        match self {
            Overlay::Video { ui, .. } => Some(*ui),
            Overlay::NoVideo { .. } => None,
        }
    }

    fn rate_set(&self) -> bool {
        match self {
            Overlay::NoVideo { rate_set } | Overlay::Video { rate_set, .. } => *rate_set,
        }
    }
}

/// A control of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum VideoCmd {
    PlayPause,
    /// Opens or closes the speed menu.
    Speeds,
    /// Opens or closes the save menu (the media downloader's: `media::downloader`).
    SaveMenu,
    Rate(f64),
    Loop,
    Mute,
    /// Seek to this fraction of the video.
    Seek(f64),
    /// Seek by this many seconds.
    SeekBy(f64),
    Pip,
    /// Save the frame shown now (a screenshot of the video's box).
    Frame,
    /// Tuck the strip into its tab (remembered).
    Collapse,
    /// Open the strip from its tab, by a click (a hover never does).
    Expand,
    /// Hide the strip until the next navigation.
    Dismiss,
    /// Hide it on this site (remembered), and until the next navigation.
    HideSite,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VideoInput {
    /// The page's snapshot: its main video, if any. `site_rate`: the site's remembered speed
    /// (1 when none); `fold`: the remembered fold a new video's strip starts in.
    Snapshot {
        video: Option<VideoState>,
        site_rate: f64,
        fold: Fold,
    },
    /// The pointer moved (or left).
    Pointer { over: Over },
    /// A control was used, the pointer `over`.
    Command { cmd: VideoCmd, over: Over },
    /// The slot hid the controls: the menu closes with them.
    Hidden,
    /// A new document: nothing of the old one's video is left.
    PageChanged,
}

/// A command for the page's main video.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PageCmd {
    Play,
    Pause,
    SetRate(f64),
    SetLoop(bool),
    SetMuted(bool),
    Seek(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum VideoEffect {
    Page(PageCmd),
    /// Remember this speed for the site (1 forgets it).
    RememberRate(f64),
    Pip,
    /// Screenshot the video's box.
    Frame,
    /// Remember the strip folded (true) or open (false).
    RememberCollapsed(bool),
    /// Hide the controls on this tab's site from now on.
    HideSite,
    /// The window's slot for this tab: shown at once, for a while, left or gone.
    Hold(Cue),
}

/// The nearest offered speed to `rate`, so a page's odd value still marks a menu row.
pub fn nearest_rate(rate: f64) -> f64 {
    RATES
        .into_iter()
        .min_by(|a, b| (a - rate).abs().total_cmp(&(b - rate).abs()))
        .unwrap_or(1.0)
}

/// `rate` within the offered range.
pub fn clamp_rate(rate: f64) -> f64 {
    if rate.is_finite() {
        rate.clamp(RATES[0], RATES[RATES.len() - 1])
    } else {
        1.0
    }
}

/// The remembered speed of `site` (1 when none).
pub fn site_rate(table: &RateTable, site: &str) -> f64 {
    table
        .get(site)
        .map_or(1.0, |hundredths| clamp_rate(f64::from(*hundredths) / 100.0))
}

/// The table after the user chose `rate` on `site`: normal speed removes the row.
pub fn with_rate(mut table: RateTable, site: &str, rate: f64) -> RateTable {
    let hundredths = (clamp_rate(rate) * 100.0).round() as u32;
    if hundredths == 100 {
        table.remove(site);
    } else {
        table.insert(site.to_string(), hundredths);
    }
    table
}

pub fn transition(state: Overlay, input: VideoInput) -> (Overlay, Vec<VideoEffect>) {
    use VideoEffect::Hold;
    let rate_set = state.rate_set();
    match (state, input) {
        (_, VideoInput::PageChanged) => (Overlay::default(), vec![Hold(Cue::Dismiss)]),
        (state, VideoInput::Snapshot { video: None, .. }) => {
            let fx = match state {
                Overlay::Video { .. } => vec![Hold(Cue::Dismiss)],
                Overlay::NoVideo { .. } => vec![],
            };
            (Overlay::NoVideo { rate_set }, fx)
        }
        (
            state,
            VideoInput::Snapshot {
                video: Some(video),
                site_rate,
                fold,
            },
        ) => {
            let mut effects = vec![];
            // The site's speed, once per document. Another document answering (the one a
            // reload replaced, late) does not count for this one.
            let rate_set = rate_set && state.video().is_none_or(|v| v.doc == video.doc);
            let rate_set = if rate_set {
                true
            } else if (site_rate - 1.0).abs() > f64::EPSILON && video.duration > 0.0 {
                effects.push(VideoEffect::Page(PageCmd::SetRate(site_rate)));
                true
            } else {
                video.duration > 0.0
            };
            // the remembered fold counts only for a new video
            let ui = state.ui().unwrap_or(Ui::of(fold));
            (
                Overlay::Video {
                    video,
                    rate_set,
                    ui,
                },
                effects,
            )
        }
        (state @ Overlay::Video { ui, .. }, VideoInput::Pointer { over }) => {
            // a hover shows the controls as they were left: collapsed stays collapsed
            let fx = match ui {
                Ui::Dismissed => vec![],
                _ => vec![Hold(hold(over, ui.has_menu()))],
            };
            (state, fx)
        }
        (
            Overlay::Video {
                video,
                rate_set,
                ui: Ui::Strip { .. },
            },
            VideoInput::Hidden,
        ) => (
            Overlay::Video {
                video,
                rate_set,
                ui: Ui::STRIP,
            },
            vec![],
        ),
        (state @ Overlay::Video { .. }, VideoInput::Hidden) => (state, vec![]),
        (
            Overlay::Video {
                mut video,
                rate_set,
                mut ui,
            },
            VideoInput::Command { cmd, over },
        ) => {
            let mut effects = vec![];
            match cmd {
                VideoCmd::PlayPause => {
                    effects.push(VideoEffect::Page(if video.paused {
                        PageCmd::Play
                    } else {
                        PageCmd::Pause
                    }));
                    video.paused = !video.paused;
                }
                VideoCmd::Speeds => ui = ui.toggle(StripMenu::Speeds),
                VideoCmd::SaveMenu => ui = ui.toggle(StripMenu::Save),
                VideoCmd::Collapse => {
                    if let Ui::Strip { .. } = ui {
                        ui = Ui::Tab;
                        effects.push(VideoEffect::RememberCollapsed(true));
                    }
                }
                VideoCmd::Expand => {
                    if ui == Ui::Tab {
                        ui = Ui::STRIP;
                        effects.push(VideoEffect::RememberCollapsed(false));
                    }
                }
                VideoCmd::Dismiss => ui = Ui::Dismissed,
                VideoCmd::HideSite => {
                    ui = Ui::Dismissed;
                    effects.push(VideoEffect::HideSite);
                }
                VideoCmd::Rate(rate) => {
                    let rate = clamp_rate(rate);
                    video.rate = rate;
                    if let Ui::Strip { .. } = ui {
                        ui = Ui::STRIP;
                    }
                    effects.push(VideoEffect::Page(PageCmd::SetRate(rate)));
                    effects.push(VideoEffect::RememberRate(rate));
                }
                VideoCmd::Loop => {
                    video.looped = !video.looped;
                    effects.push(VideoEffect::Page(PageCmd::SetLoop(video.looped)));
                }
                VideoCmd::Mute => {
                    video.muted = !video.muted;
                    effects.push(VideoEffect::Page(PageCmd::SetMuted(video.muted)));
                }
                VideoCmd::Seek(fraction) if video.duration.is_finite() => {
                    let to = fraction.clamp(0.0, 1.0) * video.duration;
                    video.time = to;
                    effects.push(VideoEffect::Page(PageCmd::Seek(to)));
                }
                VideoCmd::SeekBy(delta) if video.duration.is_finite() => {
                    let to = (video.time + delta).clamp(0.0, video.duration);
                    video.time = to;
                    effects.push(VideoEffect::Page(PageCmd::Seek(to)));
                }
                VideoCmd::Seek(_) | VideoCmd::SeekBy(_) => {}
                VideoCmd::Pip => effects.push(VideoEffect::Pip),
                VideoCmd::Frame => effects.push(VideoEffect::Frame),
            }
            // A control used shows the controls for a while (a key, with nothing shown); the
            // menu opening holds them, closing it starts the clock again; a dismissal ends them.
            effects.push(Hold(match (ui, hold(over, ui.has_menu())) {
                (Ui::Dismissed, _) => Cue::Dismiss,
                (_, Cue::Leave) => Cue::ShowFor(LEAVE_MS),
                (_, cue) => cue,
            }));
            (
                Overlay::Video {
                    video,
                    rate_set,
                    ui,
                },
                effects,
            )
        }
        // Pointer, controls and hides with no video: nothing to show.
        (state @ Overlay::NoVideo { .. }, _) => (state, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video() -> VideoState {
        VideoState {
            rect: Rect {
                x: 10.0,
                y: 20.0,
                w: 320.0,
                h: 180.0,
            },
            time: 1.0,
            duration: 10.0,
            paused: false,
            rate: 1.0,
            looped: false,
            muted: false,
            doc: 1.0,
        }
    }

    const TAB: TabId = TabId(1);

    /// The machine with its window's slot, as the store runs them: each `Hold` a cue for the
    /// slot, each hide of the slot `VideoInput::Hidden`; `over`, the host's pointer.
    #[derive(Clone, Debug, PartialEq)]
    struct Run {
        s: Overlay,
        slot: Option<Slot>,
        over: Over,
    }

    impl Run {
        fn up(&self) -> bool {
            self.slot.is_some()
        }
        fn shown(&self) -> bool {
            self.up() && matches!(self.s.ui(), Some(Ui::Strip { .. }))
        }
        fn collapsed(&self) -> bool {
            self.up() && self.s.ui() == Some(Ui::Tab)
        }
        fn speeds_open(&self) -> bool {
            self.up()
                && self.s.ui()
                    == Some(Ui::Strip {
                        menu: Some(StripMenu::Speeds),
                    })
        }
    }

    /// The slot changed to `slot`: a hide closes the menu.
    fn settle(mut r: Run, slot: Option<Slot>) -> Run {
        if r.slot.is_some() && slot.is_none() {
            r.s = transition(r.s, VideoInput::Hidden).0;
        }
        r.slot = slot;
        r
    }

    fn step(mut r: Run, input: VideoInput, now: u64) -> (Run, Vec<VideoEffect>) {
        let (s, fx) = transition(r.s, input);
        r.s = s;
        for f in &fx {
            if let VideoEffect::Hold(c) = *f {
                let slot = cue(r.slot, TAB, c, now);
                r = settle(r, slot);
            }
        }
        (r, fx)
    }

    fn start() -> Run {
        Run {
            s: Overlay::default(),
            slot: None,
            over: Over::Away,
        }
    }

    fn snap(r: Run, rate: f64, now: u64) -> (Run, Vec<VideoEffect>) {
        snap_with(r, Some(video()), rate, Fold::Open, now)
    }

    fn snap_with(
        r: Run,
        video: Option<VideoState>,
        site_rate: f64,
        fold: Fold,
        now: u64,
    ) -> (Run, Vec<VideoEffect>) {
        let input = VideoInput::Snapshot {
            video,
            site_rate,
            fold,
        };
        step(r, input, now)
    }

    fn cmd(r: Run, cmd: VideoCmd, now: u64) -> (Run, Vec<VideoEffect>) {
        let over = r.over;
        step(r, VideoInput::Command { cmd, over }, now)
    }

    fn point(mut r: Run, over: Over, now: u64) -> (Run, Vec<VideoEffect>) {
        r.over = over;
        step(r, VideoInput::Pointer { over }, now)
    }

    fn tick(r: Run, now: u64) -> Run {
        let slot = expire(r.slot, now);
        settle(r, slot)
    }

    fn page_changed(r: Run) -> Run {
        step(r, VideoInput::PageChanged, 0).0
    }

    /// A video with the pointer over it at time 1000.
    fn hovered() -> Run {
        let (s, _) = snap(start(), 1.0, 0);
        point(s, Over::Video, 1_000).0
    }

    #[test]
    fn the_slot_holds_by_where_the_pointer_is_and_the_menu() {
        #[rustfmt::skip]
        let rows = [
            (Over::Away, false, Cue::Leave), (Over::Video, false, Cue::ShowFor(STILL_MS)), (Over::Strip, false, Cue::Show),
            (Over::Away, true, Cue::Show), (Over::Video, true, Cue::Show), (Over::Strip, true, Cue::Show),
        ];
        for (over, speeds, want) in rows {
            assert_eq!(hold(over, speeds), want, "{over:?} {speeds}");
        }
    }

    #[test]
    fn the_slot_follows_its_cues() {
        const B: TabId = TabId(2);
        let held = Some(Slot {
            tab: TAB,
            until: None,
        });
        let timed = Some(Slot {
            tab: TAB,
            until: Some(500),
        });
        #[rustfmt::skip]
        let rows = [
            ("show from hidden", None, TAB, Cue::Show, held),
            ("show for a while", None, TAB, Cue::ShowFor(400), timed),
            ("a while again restarts it", timed, TAB, Cue::ShowFor(400), timed),
            ("leave from hidden", None, TAB, Cue::Leave, None),
            ("leave starts the short wait", held, TAB, Cue::Leave, Some(Slot { tab: TAB, until: Some(100 + LEAVE_MS) })),
            ("dismiss", timed, TAB, Cue::Dismiss, None),
            ("another tab's leave", held, B, Cue::Leave, held),
            ("another tab's dismiss", held, B, Cue::Dismiss, held),
            ("another tab's video shows", held, B, Cue::Show, Some(Slot { tab: B, until: None })),
        ];
        for (name, slot, tab, c, want) in rows {
            assert_eq!(cue(slot, tab, c, 100), want, "{name}");
        }
        assert_eq!(expire(timed, 499), timed);
        assert_eq!(expire(timed, 500), None);
        assert_eq!(expire(held, u64::MAX), held);
        assert_eq!(expire(None, 0), None);
    }

    #[test]
    fn a_playing_video_shows_no_controls_without_the_pointer() {
        let (s, e) = snap(start(), 1.0, 0);
        assert!(!s.shown());
        assert_eq!(e, vec![]);
        // The same snapshot again changes nothing; time passing neither.
        let (s, e) = snap(s, 1.0, 100);
        assert!(e.is_empty());
        assert!(!tick(s.clone(), 100_000).shown());
        // The pointer off a hidden overlay does nothing.
        let (s2, _) = point(s.clone(), Over::Away, 9);
        assert_eq!((s2.s, s2.slot), (s.s, s.slot));
    }

    #[test]
    fn hover_shows_and_stillness_hides_after_the_delay() {
        let s = hovered();
        assert!(s.shown());
        assert!(tick(s.clone(), 1_000 + STILL_MS - 1).shown());
        assert!(!tick(s.clone(), 1_000 + STILL_MS).shown());
        // Moving again over the video starts the wait over.
        let (s, e) = point(s, Over::Video, 2_000);
        assert_eq!(e, [VideoEffect::Hold(Cue::ShowFor(STILL_MS))]);
        let s = tick(s, 1_000 + STILL_MS);
        assert!(tick(s.clone(), 2_000 + STILL_MS - 1).shown());
        assert!(!tick(s, 2_000 + STILL_MS).shown());
    }

    #[test]
    fn leaving_the_video_hides_fast() {
        let (s, _) = point(hovered(), Over::Away, 1_500);
        assert!(tick(s.clone(), 1_500 + LEAVE_MS - 1).shown());
        assert!(!tick(s, 1_500 + LEAVE_MS).shown());
        const { assert!(LEAVE_MS < STILL_MS) };
    }

    #[test]
    fn the_pointer_on_the_strip_or_an_open_menu_holds_it() {
        let (s, _) = point(hovered(), Over::Strip, 1_100);
        assert!(tick(s.clone(), 1_000_000).shown());
        // Snapshots and controls used meanwhile set no hide time either.
        let (s, _) = snap(s, 1.0, 2_000_000);
        let (s, _) = cmd(s, VideoCmd::PlayPause, 2_000_001);
        assert!(tick(s.clone(), 9_000_000).shown());
        // Leaving the strip for the video starts the still clock.
        let (left, _) = point(s.clone(), Over::Video, 9_000_000);
        assert!(!tick(left, 9_000_000 + STILL_MS).shown());
        // The menu holds it even with the pointer gone.
        let (s, _) = cmd(s, VideoCmd::Speeds, 1_200);
        let (s, _) = point(s, Over::Away, 1_300);
        assert!(s.speeds_open() && tick(s.clone(), 1_000_000).shown());
        // Closing the menu starts the clock.
        let (s, _) = cmd(s, VideoCmd::Speeds, 2_000);
        assert!(!tick(s, 2_000 + LEAVE_MS).shown());
    }

    #[test]
    fn one_menu_of_the_strip_opens_at_a_time() {
        use StripMenu::{Save, Speeds};
        let strip = |menu| Ui::Strip { menu };
        let rows = [
            (
                "speeds open",
                strip(None),
                VideoCmd::Speeds,
                strip(Some(Speeds)),
            ),
            (
                "speeds close",
                strip(Some(Speeds)),
                VideoCmd::Speeds,
                strip(None),
            ),
            (
                "save open",
                strip(None),
                VideoCmd::SaveMenu,
                strip(Some(Save)),
            ),
            (
                "save close",
                strip(Some(Save)),
                VideoCmd::SaveMenu,
                strip(None),
            ),
            (
                "save replaces speeds",
                strip(Some(Speeds)),
                VideoCmd::SaveMenu,
                strip(Some(Save)),
            ),
            (
                "speeds replace save",
                strip(Some(Save)),
                VideoCmd::Speeds,
                strip(Some(Speeds)),
            ),
            (
                "a rate closes save too",
                strip(Some(Save)),
                VideoCmd::Rate(2.0),
                strip(None),
            ),
            ("tucked has no menu", Ui::Tab, VideoCmd::SaveMenu, Ui::Tab),
            (
                "dismissed has no menu",
                Ui::Dismissed,
                VideoCmd::SaveMenu,
                Ui::Dismissed,
            ),
        ];
        for (name, ui, c, want) in rows {
            let s = Overlay::Video {
                video: video(),
                rate_set: true,
                ui,
            };
            let input = VideoInput::Command {
                cmd: c,
                over: Over::Strip,
            };
            assert_eq!(transition(s, input).0.ui(), Some(want), "{name}");
        }
        // an open save menu holds the strip with the pointer gone, and hiding shuts it
        let s = Overlay::Video {
            video: video(),
            rate_set: true,
            ui: strip(Some(Save)),
        };
        let (s, e) = transition(s, VideoInput::Pointer { over: Over::Away });
        assert_eq!(e, vec![VideoEffect::Hold(Cue::Show)]);
        assert_eq!(transition(s, VideoInput::Hidden).0.ui(), Some(Ui::STRIP));
    }

    #[test]
    fn the_menu_closes_when_the_controls_hide() {
        let (s, _) = point(hovered(), Over::Strip, 1_100);
        let (s, _) = cmd(s, VideoCmd::Speeds, 1_200);
        let (s, _) = cmd(s, VideoCmd::Speeds, 1_300);
        let (s, _) = cmd(s, VideoCmd::Speeds, 1_400);
        // off the strip with the menu open: held; the menu closed by a pick, the clock runs
        let (s, _) = point(s, Over::Away, 1_500);
        assert!(s.speeds_open());
        let (s, _) = cmd(s, VideoCmd::Rate(2.0), 1_600);
        let s = tick(s, 1_600 + LEAVE_MS);
        assert!(!s.up() && s.s.ui() == Some(Ui::STRIP));
        // shown again, the menu is shut
        let (s, _) = point(s, Over::Video, 3_000);
        assert!(s.shown() && !s.speeds_open());
        // the slot hiding the strip shuts an open menu
        let (s, _) = cmd(s, VideoCmd::Speeds, 3_100);
        let s = settle(s, None);
        assert_eq!(s.s.ui(), Some(Ui::STRIP));
    }

    #[test]
    fn dismissed_stays_hidden_until_navigation() {
        let (s, e) = cmd(hovered(), VideoCmd::Dismiss, 1_100);
        assert!(!s.shown() && !s.collapsed() && !s.up());
        assert_eq!(e, [VideoEffect::Hold(Cue::Dismiss)]);
        let (s, _) = point(s, Over::Video, 1_200);
        let (s, _) = snap(s, 1.0, 1_300);
        assert!(!s.shown() && !s.collapsed());
        let s = page_changed(s);
        let (s, _) = snap(s, 1.0, 2_000);
        let (s, _) = point(s, Over::Video, 2_100);
        assert!(s.shown());
    }

    #[test]
    fn a_navigation_hides_the_strip() {
        let s = page_changed(hovered());
        assert!(!s.up());
        assert_eq!(s.s, Overlay::default());
    }

    #[test]
    fn hiding_on_the_site_dismisses_and_says_so() {
        let (s, e) = cmd(hovered(), VideoCmd::HideSite, 1_100);
        assert!(!s.shown());
        assert!(e.contains(&VideoEffect::HideSite));
    }

    /// The strip collapsed into its tab at 1100, the pointer on the collapse button.
    fn collapsed() -> Run {
        let (s, _) = point(hovered(), Over::Strip, 1_050);
        let (s, e) = cmd(s, VideoCmd::Collapse, 1_100);
        assert!(s.collapsed() && !s.shown());
        assert!(e.contains(&VideoEffect::RememberCollapsed(true)));
        s
    }

    #[test]
    fn collapsed_then_hovered_stays_collapsed() {
        let s = collapsed();
        // On the tab, on the video, anywhere: a hover never opens the strip.
        for (i, over) in [Over::Strip, Over::Video, Over::Strip, Over::Video]
            .into_iter()
            .enumerate()
        {
            let at = 1_200 + 1_000 * i as u64;
            let (next, e) = point(s.clone(), over, at);
            assert!(next.collapsed() && !next.shown(), "{over:?}");
            assert!(!e.contains(&VideoEffect::RememberCollapsed(false)));
        }
    }

    #[test]
    fn only_a_click_expands() {
        let (open, e) = cmd(collapsed(), VideoCmd::Expand, 1_200);
        assert!(open.shown() && !open.collapsed());
        assert!(e.contains(&VideoEffect::RememberCollapsed(false)));
        // An expand with nothing collapsed changes nothing.
        let (s, e) = cmd(hovered(), VideoCmd::Expand, 1_200);
        assert!(s.shown() && !e.contains(&VideoEffect::RememberCollapsed(false)));
    }

    #[test]
    fn the_collapse_outlives_the_pointer_leaving_and_coming_back() {
        // The tab goes like the strip: leaving hides it fast ...
        let (s, _) = point(collapsed(), Over::Away, 3_000);
        assert!(tick(s.clone(), 3_000 + LEAVE_MS - 1).collapsed());
        let s = tick(s, 3_000 + LEAVE_MS);
        assert!(!s.collapsed() && !s.shown());
        // ... and coming back shows the tab again, not the strip, as often as it happens.
        let (s, _) = point(s, Over::Video, 4_000);
        assert!(s.collapsed() && !s.shown());
        let s = tick(s, 4_000 + STILL_MS);
        let (s, _) = snap(s, 1.0, 6_000);
        let (s, _) = point(s, Over::Video, 7_000);
        assert!(s.collapsed());
        // A control used while it is hidden (a media key) shows the tab, not the strip.
        let s = tick(s, 7_000 + STILL_MS);
        let (s, _) = point(s, Over::Away, 8_500);
        let (s, _) = cmd(s, VideoCmd::Mute, 9_000);
        assert!(s.collapsed());
        assert!(!tick(s.clone(), 9_000 + LEAVE_MS).up(), "for a while");
        // Until the page navigates: the next document's strip opens.
        let s = page_changed(s);
        let (s, _) = snap(s, 1.0, 10_000);
        let (s, _) = point(s, Over::Video, 10_100);
        assert!(s.shown());
    }

    #[test]
    fn the_pointer_on_the_tab_holds_it() {
        let (s, _) = point(collapsed(), Over::Strip, 1_200);
        assert!(tick(s.clone(), 1_000_000).collapsed());
        // Leaving it starts the clock.
        let (s, _) = point(s, Over::Video, 2_000);
        assert!(tick(s.clone(), 2_000 + STILL_MS - 1).collapsed());
        assert!(!tick(s, 2_000 + STILL_MS).collapsed());
    }

    #[test]
    fn a_remembered_collapse_opens_the_next_hover_as_the_tab() {
        let (s, _) = snap_with(start(), Some(video()), 1.0, Fold::Tucked, 0);
        let (s, e) = point(s, Over::Video, 10);
        assert!(s.collapsed() && !s.shown());
        assert_eq!(e, vec![VideoEffect::Hold(Cue::ShowFor(STILL_MS))]);
        // The remembered fold counts only for a new video: a snapshot does not refold it.
        let (open, _) = cmd(s, VideoCmd::Expand, 20);
        let (open, _) = snap_with(open, Some(video()), 1.0, Fold::Tucked, 30);
        assert!(open.shown());
    }

    #[test]
    fn a_hidden_site_s_new_video_starts_dismissed() {
        let (s, _) = snap_with(start(), Some(video()), 1.0, Fold::Hidden, 0);
        let (s, e) = point(s, Over::Video, 10);
        assert!(!s.up() && e.is_empty());
        // only a new video: one already shown keeps its controls
        let (s, _) = point(hovered(), Over::Video, 1_100);
        let (s, _) = snap_with(s, Some(video()), 1.0, Fold::Hidden, 1_200);
        assert!(s.shown());
    }

    #[test]
    fn the_video_going_away_hides_everything() {
        let (s, _) = snap(start(), 1.0, 0);
        let (s, _) = point(s, Over::Video, 0);
        let (s, e) = snap_with(s, None, 1.0, Fold::Open, 1);
        assert_eq!(s.s, Overlay::NoVideo { rate_set: true });
        assert_eq!(e, vec![VideoEffect::Hold(Cue::Dismiss)]);
        assert!(!s.up());
        // Without a video, input is ignored.
        for input in [
            VideoInput::Pointer { over: Over::Video },
            VideoInput::Hidden,
            VideoInput::Command {
                cmd: VideoCmd::Mute,
                over: Over::Strip,
            },
        ] {
            let (next, e) = transition(s.s.clone(), input);
            assert_eq!(next, s.s);
            assert!(e.is_empty());
        }
    }

    #[test]
    fn a_rate_is_set_remembered_and_closes_the_menu() {
        let (s, _) = snap(start(), 1.0, 0);
        let (s, _) = cmd(s, VideoCmd::Speeds, 10);
        assert!(s.speeds_open() && s.shown());
        let (s, e) = cmd(s, VideoCmd::Rate(2.0), 20);
        assert!(!s.speeds_open());
        assert_eq!(
            e,
            vec![
                VideoEffect::Page(PageCmd::SetRate(2.0)),
                VideoEffect::RememberRate(2.0),
                VideoEffect::Hold(Cue::ShowFor(LEAVE_MS)),
            ]
        );
        assert_eq!(s.s.video().map(|v| v.rate), Some(2.0));
        // Out of range: clamped to the table's ends.
        let (_, e) = cmd(s, VideoCmd::Rate(9.0), 30);
        assert_eq!(e[0], VideoEffect::Page(PageCmd::SetRate(4.0)));
        // A control shows the controls for a while, as a hover would.
        let (s, _) = snap(start(), 1.0, 0);
        let (s, _) = cmd(s, VideoCmd::Loop, 100);
        assert!(s.shown());
        assert!(!tick(s, 100 + LEAVE_MS).shown());
    }

    #[test]
    fn a_new_document_gets_the_site_rate_again() {
        let (s, _) = snap(start(), 1.5, 0);
        // A reload's late answer from the old document took the reset state's turn ...
        let s = page_changed(s);
        let (s, _) = snap(s, 1.5, 10);
        // ... so the new document, answering next, still gets the speed.
        let new = VideoState {
            doc: 2.0,
            ..video()
        };
        let (s, e) = snap_with(s, Some(new.clone()), 1.5, Fold::Open, 20);
        assert_eq!(e[0], VideoEffect::Page(PageCmd::SetRate(1.5)));
        let (_, e) = snap_with(s, Some(new), 1.5, Fold::Open, 30);
        assert!(!e.contains(&VideoEffect::Page(PageCmd::SetRate(1.5))));
    }

    #[test]
    fn the_site_rate_is_applied_once_per_document() {
        let (s, e) = snap(start(), 1.5, 0);
        assert_eq!(e[0], VideoEffect::Page(PageCmd::SetRate(1.5)));
        // The page set its own speed afterwards: it is not fought.
        let (s, e) = snap(s, 1.5, 10);
        assert!(!e.contains(&VideoEffect::Page(PageCmd::SetRate(1.5))));
        let s = page_changed(s);
        assert_eq!(s.s, Overlay::default());
        let (_, e) = snap(s, 1.5, 20);
        assert_eq!(e[0], VideoEffect::Page(PageCmd::SetRate(1.5)));
        // A video without metadata yet (duration 0) waits for it.
        let early = VideoState {
            duration: 0.0,
            ..video()
        };
        let (s, e) = snap_with(start(), Some(early), 2.0, Fold::Open, 0);
        assert!(!e.contains(&VideoEffect::Page(PageCmd::SetRate(2.0))));
        let (_, e) = snap(s, 2.0, 1);
        assert_eq!(e[0], VideoEffect::Page(PageCmd::SetRate(2.0)));
    }

    #[test]
    fn controls_become_page_commands() {
        let held = VideoEffect::Hold(Cue::ShowFor(LEAVE_MS));
        let (s, _) = snap(start(), 1.0, 0);
        #[rustfmt::skip]
        let rows = [
            (VideoCmd::Mute, Some(PageCmd::SetMuted(true))),
            (VideoCmd::Loop, Some(PageCmd::SetLoop(true))),
            (VideoCmd::PlayPause, Some(PageCmd::Pause)),
            (VideoCmd::PlayPause, Some(PageCmd::Play)),
            (VideoCmd::Mute, Some(PageCmd::SetMuted(false))),
            (VideoCmd::Seek(0.5), Some(PageCmd::Seek(5.0))),
            // by seconds from there, kept inside the video
            (VideoCmd::SeekBy(-10.0), Some(PageCmd::Seek(0.0))),
            (VideoCmd::SeekBy(3.0), Some(PageCmd::Seek(3.0))),
            (VideoCmd::SeekBy(30.0), Some(PageCmd::Seek(10.0))),
            (VideoCmd::Seek(2.0), Some(PageCmd::Seek(10.0))),
            (VideoCmd::Speeds, None),
        ];
        let mut s = s;
        for (c, want) in rows {
            let (next, e) = cmd(s, c, 4);
            assert_eq!(
                e[0],
                want.map_or(VideoEffect::Hold(Cue::Show), VideoEffect::Page),
                "{c:?}"
            );
            s = next;
        }
        let (s, e) = cmd(s, VideoCmd::Pip, 6);
        assert_eq!(e[0], VideoEffect::Pip);
        let (_, e) = cmd(s, VideoCmd::Frame, 6);
        assert_eq!(e[0], VideoEffect::Frame);
        // A live stream cannot be sought.
        let live = VideoState {
            duration: f64::INFINITY,
            ..video()
        };
        let s = Run {
            s: Overlay::Video {
                video: live,
                rate_set: true,
                ui: Ui::STRIP,
            },
            ..start()
        };
        for c in [VideoCmd::Seek(0.5), VideoCmd::SeekBy(5.0)] {
            assert_eq!(cmd(s.clone(), c, 9).1, vec![held.clone()], "{c:?}");
        }
    }

    #[test]
    fn rates_span_a_quarter_to_four_and_are_remembered_per_site() {
        assert_eq!(RATES[0], 0.25);
        assert_eq!(RATES[RATES.len() - 1], 4.0);
        assert!(RATES.windows(2).all(|w| w[0] < w[1]));
        assert!(RATES.contains(&1.0));
        assert_eq!(nearest_rate(1.1), 1.0);
        assert_eq!(nearest_rate(2.6), 3.0);
        assert_eq!(clamp_rate(f64::NAN), 1.0);
        let t = with_rate(RateTable::new(), "a.test", 1.5);
        assert_eq!(t.get("a.test"), Some(&150));
        assert_eq!(site_rate(&t, "a.test"), 1.5);
        assert_eq!(site_rate(&t, "b.test"), 1.0);
        assert!(with_rate(t, "a.test", 1.0).is_empty());
        // A stored value out of range is read within it.
        let odd = RateTable::from([("a.test".to_string(), 1_000)]);
        assert_eq!(site_rate(&odd, "a.test"), 4.0);
    }

    #[test]
    fn snapshots_are_read_defensively() {
        let v = serde_json::json!({
            "x": 1, "y": 2, "w": 3, "h": 4, "t": 5, "dur": 60,
            "paused": true, "rate": 2, "loop": true, "muted": false, "doc": 7.5
        });
        let s = VideoState::from_json(&v).unwrap();
        assert_eq!(s.doc, 7.5);
        assert_eq!(s.rect.w, 3.0);
        assert!(s.paused && s.looped && !s.muted);
        assert_eq!((s.time, s.duration, s.rate), (5.0, 60.0, 2.0));
        let live = serde_json::json!({"x": 0, "y": 0, "w": -5, "h": 1, "dur": null, "rate": -1});
        let s = VideoState::from_json(&live).unwrap();
        assert_eq!((s.rect.w, s.rate), (0.0, 1.0));
        assert!(s.duration.is_infinite());
        assert_eq!(VideoState::from_json(&serde_json::json!({"x": "a"})), None);
        assert_eq!(VideoState::from_json(&serde_json::json!(null)), None);
    }
}
