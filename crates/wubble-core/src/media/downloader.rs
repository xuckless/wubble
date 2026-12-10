//! The media downloader in the store: each tab's list of streams ([`TabMedia`]), the downloads
//! ([`Run`], each one [`Job`]) and what the video controls show of them ([`TabView`], derived after
//! every action). The host only fetches, decrypts, writes and joins (`//wubble/media.h`, as
//! [`MediaFx`]s) and reports back ([`JobInput`]); every decision is here.
//!
//! Progress shows where 0.6.6 showed it: on the video controls' save button ([`Save`]) and, as
//! 0.6.6's downloads list rows did (Chromium's downloads list cannot hold a download it does not
//! fetch itself), as rows of the save menu with their buttons ([`JobRow`]).
//!
// Ported from wubble 0.6.6 (tag v0.6.6, the owner's own): crates/wubble/src/host/media.rs (the
// host's `Media`: lists, runs, `save_media`, `save_subtitle`, `start_media`, `media_resolve_job`,
// `media_plan_ready`, `job_event`, `job_effect`, `media_restart`, `item_title`),
// crates/wubble/src/menu.rs `media_entries` (the menu's rows), crates/wubble-core/src/video.rs
// `Save` (the button) and crates/wubble-core/src/settings.rs `MEDIA_*` (the settings).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::detect::{Candidate, Detected, Found, Kind, MediaEffect, MediaEvent, TabMedia};
use super::job::{self, Job, JobEffect, JobEvent};
use super::select::{self, Quality, Selection};
use super::{Container, Plan, Refusal, Resolution, Segment, Source, Track, Variant, name, youtube};
use crate::action::Effect;
use crate::state::{ContainerId, State, TabId};

/// A download, as the store numbers them.
pub type JobId = u64;

/// `media.*`: the downloader's settings (saved), 0.6.6's defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaPrefs {
    /// Offer to save videos and audio (the response hook runs only while on).
    pub enabled: bool,
    /// Ask YouTube's player API for a video's formats: a request wubble makes itself, so off.
    pub youtube: bool,
    /// The quality a save takes without the menu (one of [`select::QUALITY_WORDS`]).
    pub quality: String,
    /// Where saved media goes; empty: Chrome's downloads folder.
    pub save_dir: String,
    /// The save button opens the menu (else it saves `quality` at once).
    pub ask_each_time: bool,
    /// Segments one download fetches at once.
    pub concurrency: usize,
    /// Files known to be smaller than this are not offered (sounds, pings).
    pub min_bytes: u64,
}

impl Default for MediaPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            youtube: false,
            quality: "720p".into(),
            save_dir: String::new(),
            ask_each_time: true,
            concurrency: 4,
            min_bytes: 65_536,
        }
    }
}

/// The bounds of the counted settings (0.6.6's `SettingKind::Count`).
const CONCURRENCY: (usize, usize) = (1, 8);
const MAX_MIN_BYTES: u64 = 100_000_000;

impl MediaPrefs {
    /// The settings within their bounds: an unknown quality is the default's, the folder trimmed.
    fn checked(self) -> MediaPrefs {
        let quality = match select::QUALITY_WORDS.contains(&self.quality.as_str()) {
            true => self.quality,
            false => MediaPrefs::default().quality,
        };
        MediaPrefs {
            quality,
            save_dir: self.save_dir.trim().to_owned(),
            concurrency: self.concurrency.clamp(CONCURRENCY.0, CONCURRENCY.1),
            min_bytes: self.min_bytes.min(MAX_MIN_BYTES),
            ..self
        }
    }
}

/// One track of a download: what it is, and its segments once known.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackRun {
    pub variant: Variant,
    pub plan: Option<Plan>,
}

/// A fetch a download waits for before its segments are known.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Wait {
    /// A track's HLS media playlist.
    Playlist(usize),
    /// An AES-128 key, by its URI.
    Key(String),
}

/// One download, from the choice to the saved file.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub job: Job,
    /// The tab it was started from (its page's network partition fetches, while it lives).
    pub tab: TabId,
    pub container: ContainerId,
    /// The page the stream plays on (the fetches' referrer), without its fragment.
    pub page: String,
    pub title: String,
    pub note: String,
    pub tracks: Vec<TrackRun>,
    /// The file name it saves as (the host makes it unique in the folder).
    pub file: String,
    /// What the playlists and keys still owe.
    waiting: BTreeSet<Wait>,
    /// The AES-128 keys the host holds, by URI.
    keys: BTreeSet<String>,
    /// Bytes fetched per segment `(track, index)`.
    fetched: BTreeMap<(usize, usize), u64>,
    /// The known size of the whole download (one file, or a single stream).
    pub size: Option<u64>,
    /// What the join said of the saved files when they are not what was asked for.
    pub said: Option<String>,
}

impl Run {
    /// Subtitles saved beside a video: the save button does not follow them.
    fn is_subtitle(&self) -> bool {
        self.tracks
            .iter()
            .all(|t| t.variant.track == Track::Subtitle)
    }

    fn received(&self) -> u64 {
        self.fetched.values().sum()
    }
}

/// What the host reports of a download.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JobInput {
    /// A track's HLS media playlist, read (`MediaFx::Playlist`).
    Planned {
        track: usize,
        result: Result<Plan, Refusal>,
    },
    /// An AES-128 key, fetched (16 bytes, kept by the host) or not (`MediaFx::Key`).
    Key {
        uri: String,
        result: Result<(), String>,
    },
    /// A segment is fetched and handed to the writer (its bytes), or its fetch failed.
    Segment {
        track: usize,
        index: usize,
        result: Result<u64, String>,
    },
    /// The download cannot go on: its folder cannot be written, or its first bytes name
    /// encryption (a protected stream).
    Refused(String),
    /// The writer failed (a full disk, a segment that does not decrypt).
    Failed(String),
    /// The join ended; `said`: what the saved files are when not what was asked for.
    Joined {
        result: Result<(), String>,
        said: Option<String>,
    },
}

/// A button of a download's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobCmd {
    Pause,
    Resume,
    Cancel,
    /// Resume an interrupted download; start a failed or cancelled one again.
    Retry,
    /// Show the saved file in its folder.
    Reveal,
}

/// What the host does for the downloader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum MediaFx {
    /// Fetch and read a stream's manifest (HLS, then one of its media playlists for DRM keys;
    /// DASH through the sandboxed XML parser), or ask YouTube's player API (only listed so with
    /// `media.youtube` on); answer `Action::MediaResolved`.
    Resolve {
        tab: TabId,
        id: u32,
        url: String,
        kind: Kind,
        page: String,
    },
    /// Make the download's files: `file` in `dir` (empty: Chrome's downloads folder), made
    /// unique there, with a part file per track beside it; fetches go through `tab`'s
    /// partition with `page` as the referrer. Answered with `JobInput::Refused` when it cannot.
    Start {
        job: JobId,
        tab: TabId,
        page: String,
        dir: String,
        file: String,
        tracks: usize,
    },
    /// Fetch a track's HLS media playlist; answer `JobInput::Planned`.
    Playlist {
        job: JobId,
        track: usize,
        url: String,
        headers: Vec<(String, String)>,
    },
    /// Fetch an AES-128 key; answer `JobInput::Key`.
    Key { job: JobId, uri: String },
    /// Fetch one segment into the writer (decrypted with its key's bytes once whole);
    /// answer `JobInput::Segment`. `check`: the stream's first MP4 bytes, looked at for
    /// encryption (`looks_encrypted`), answered `JobInput::Refused`.
    Fetch {
        job: JobId,
        track: usize,
        index: usize,
        segment: Segment,
        headers: Vec<(String, String)>,
        check: bool,
    },
    /// Cancel every fetch of the job.
    Stop { job: JobId },
    /// Cut the track's part file back to its first `keep` segments.
    Rewind {
        job: JobId,
        track: usize,
        keep: usize,
    },
    /// The track's segments are all fetched: the writer closes its file.
    Close { job: JobId, track: usize },
    /// Join the tracks into `file` (made unique in the folder unless it is the reserved name):
    /// stream copy with ffmpeg for a pair, an MPEG-TS remux (`remux`) or several periods; one
    /// track is moved into place, WebVTT segments merged. When joining cannot be done the
    /// tracks are kept as `fallback` names. Answer `JobInput::Joined`.
    Join {
        job: JobId,
        file: String,
        container: Container,
        fallback: Vec<String>,
        remux: bool,
        periods: Vec<Vec<usize>>,
    },
    /// Delete the job's part files and what a cancelled join saved.
    Discard { job: JobId },
    /// Show the saved file in its folder.
    Reveal { job: JobId },
}

/// The video controls' save button: where the downloader stands for the page and how the latest
/// download started from it stands. Whenever the controls show and the downloader is on, the
/// button is there, and pressing it saves or says why it cannot (0.6.6 `video::Save`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Save {
    /// No button: the downloader is off.
    Absent,
    Offered,
    /// A download from the page runs (or is paused): its fraction, to the percent, when known.
    Saving(Option<f32>),
    Saved,
    Failed,
}

impl Save {
    /// The save button's label, what pressing it does (0.6.6 `video::Save::label`).
    pub fn label(self) -> String {
        match self {
            Save::Absent | Save::Offered => "Save video".into(),
            Save::Saving(None) => "Saving video".into(),
            Save::Saving(Some(f)) => format!("Saving video, {:.0}%", f * 100.0),
            Save::Saved => "Saved, show in folder".into(),
            Save::Failed => "Save failed, retry".into(),
        }
    }
}

/// A row of the save menu (0.6.6 `menu::media_entries`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Row {
    Info {
        label: String,
    },
    Separator,
    /// Opens wubble's Settings (the YouTube lookup is off).
    Settings {
        label: String,
    },
    /// Saves choice `choice` of stream `item`.
    Save {
        label: String,
        item: u32,
        choice: usize,
    },
    /// Saves the subtitles of variant `index` of stream `item`.
    Subtitle {
        label: String,
        item: u32,
        index: usize,
    },
}

/// A download from the page, as the menu shows it: its file, how it stands, its buttons.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobRow {
    pub job: JobId,
    pub file: String,
    pub status: String,
    pub cmds: Vec<JobCmd>,
}

/// What the video controls show of the downloader for one tab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabView {
    pub save: Save,
    /// The save button's label (`Save::label`).
    pub label: String,
    pub rows: Vec<Row>,
    /// Downloads started from the page, newest first.
    pub jobs: Vec<JobRow>,
}

/// The downloader's state, one owner. Lists and runs stay out of the shell's state (a DASH
/// manifest's segments would go with every publish): the shell reads [`TabView`]s.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Downloader {
    #[serde(skip)]
    pub tabs: BTreeMap<TabId, TabMedia>,
    #[serde(skip)]
    pub runs: BTreeMap<JobId, Run>,
    #[serde(skip)]
    next: JobId,
    /// The host found an ffmpeg (`Action::MediaJoiner`): pairs join into one file.
    pub can_join: bool,
    /// What the video controls show, for each tab with a video ([`view`]).
    #[serde(skip_deserializing)]
    pub view: BTreeMap<TabId, TabView>,
}

/// The URL without its fragment: a page's key.
fn page_key(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

/// A stream's title for its menu line and file name: its own, else the page's (without the
/// site's suffix), else its URL's.
fn item_title(item: &Detected, page_title: &str) -> String {
    let page_title = name::page_title(page_title);
    match &item.title {
        Some(t) if !t.trim().is_empty() => t.clone(),
        _ if !page_title.is_empty() => page_title.to_owned(),
        _ => name::url_title(&item.url),
    }
}

/// The note a choice's file carries: its height.
fn height_note(height: Option<u32>) -> String {
    height.map(|h| format!("{h}p")).unwrap_or_default()
}

/// The tab's page: its URL and title.
fn page_of(state: &State, tab: TabId) -> Option<(String, String)> {
    let page = &state.session.tabs.get(&tab)?.page;
    Some((page_key(&page.url).to_owned(), page.title.clone()))
}

fn push(fx: &mut Vec<Effect>, media: MediaFx) {
    fx.push(Effect::Media { media });
}

/// Runs `event` through `tab`'s list and asks the host to resolve what it lists.
fn update(state: &mut State, tab: TabId, event: MediaEvent, fx: &mut Vec<Effect>) {
    let Some((page, _)) = page_of(state, tab) else {
        return;
    };
    let lists = &mut state.session.media.tabs;
    let (list, effects) = lists.remove(&tab).unwrap_or_default().update(event);
    lists.insert(tab, list);
    for MediaEffect::Resolve { id, url, kind } in effects {
        let page = page.clone();
        push(
            fx,
            MediaFx::Resolve {
                tab,
                id,
                url,
                kind,
                page,
            },
        );
    }
}

/// The response hook saw a stream in `tab`'s page.
pub fn seen(state: &mut State, tab: TabId, candidate: Candidate, fx: &mut Vec<Effect>) {
    if state.saved.media.enabled {
        update(state, tab, MediaEvent::Seen(candidate), fx);
    }
}

/// A stream's manifest was read (or not).
pub fn resolved(
    state: &mut State,
    tab: TabId,
    id: u32,
    result: Result<Resolution, Refusal>,
    fx: &mut Vec<Effect>,
) {
    update(state, tab, MediaEvent::Resolved { id, result }, fx);
}

/// `tab` shows `url` now (it was at `before`): another page clears its list; a YouTube video's
/// page is listed to be looked up when the setting allows, else listed as off (no request).
pub fn page(state: &mut State, tab: TabId, before: Option<&str>, url: &str, fx: &mut Vec<Effect>) {
    if before.is_some_and(|b| page_key(b) != page_key(url)) {
        update(state, tab, MediaEvent::Navigated, fx);
    }
    let prefs = &state.saved.media;
    if !prefs.enabled || youtube::video_id(url).is_none() {
        return;
    }
    let candidate = Candidate {
        url: page_key(url).to_owned(),
        kind: Kind::YouTube,
        track: Track::Muxed,
        container: Container::Mp4,
        size: None,
        ranges: false,
        lang: None,
        name: String::new(),
    };
    let event = match prefs.youtube {
        true => MediaEvent::Seen(candidate),
        false => MediaEvent::Declined(candidate),
    };
    update(state, tab, event, fx);
}

/// The tab closed: its list goes (its downloads keep running).
pub fn tab_closed(state: &mut State, tab: TabId) {
    state.session.media.tabs.remove(&tab);
}

/// The settings changed: YouTube pages already open are asked about again (or no longer), and
/// a downloader turned off forgets what pages offered.
pub fn set_prefs(state: &mut State, prefs: MediaPrefs, fx: &mut Vec<Effect>) {
    let prefs = prefs.checked();
    let before = std::mem::replace(&mut state.saved.media, prefs);
    let now = &state.saved.media;
    if !now.enabled {
        state.session.media.tabs.clear();
        return;
    }
    if before.youtube == now.youtube && before.enabled {
        return;
    }
    for list in state.session.media.tabs.values_mut() {
        list.items.retain(|i| i.kind != Kind::YouTube);
    }
    let pages: Vec<(TabId, String)> = state
        .session
        .tabs
        .iter()
        .map(|(&tab, t)| (tab, t.page.url.clone()))
        .collect();
    for (tab, url) in pages {
        page(state, tab, None, &url, fx);
    }
}

/// The latest download of a video (not subtitles) started from `tab`'s page.
fn latest(state: &State, tab: TabId) -> Option<JobId> {
    let (page, _) = page_of(state, tab)?;
    let runs = state.session.media.runs.iter().rev();
    runs.filter(|(_, r)| r.tab == tab && r.page == page && !r.is_subtitle())
        .map(|(&id, _)| id)
        .next()
}

/// Whether a stream of the page needs a DRM system: the menu says so, the button never saves.
fn protected(list: &TabMedia) -> bool {
    let protected = Found::Refused(Refusal::Protected);
    list.items.iter().any(|i| i.found == protected)
}

/// The button's fraction of a download: segments fetched of all (whole once joining).
fn fraction(job: &Job) -> Option<f32> {
    match job {
        Job::Fetching(p) | Job::Paused(p) | Job::Interrupted(p, _) if p.total() > 0 => {
            Some((p.fetched() as f32 / p.total() as f32 * 100.0).round() / 100.0)
        }
        Job::Joining { .. } => Some(1.0),
        _ => None,
    }
}

/// The save button of `tab` (0.6.6 `video::Save::of`).
fn save_of(state: &State, tab: TabId, list: &TabMedia) -> Save {
    if !state.saved.media.enabled {
        return Save::Absent;
    }
    if protected(list) {
        return Save::Offered;
    }
    let run = latest(state, tab).and_then(|id| state.session.media.runs.get(&id));
    match run.map(|r| &r.job) {
        Some(Job::Done) => Save::Saved,
        // An interrupted download waits for a resume; the button does not pretend it saves.
        Some(Job::Failed(_) | Job::Interrupted(..)) => Save::Failed,
        Some(job) if job.is_live() || matches!(job, Job::Joining { .. }) => {
            Save::Saving(fraction(job))
        }
        _ => Save::Offered,
    }
}

/// The menu's rows for the tab's streams (0.6.6 `menu::media_entries`).
fn rows_of(list: &TabMedia, page_title: &str, can_join: bool) -> Vec<Row> {
    let info = |label: &str| Row::Info {
        label: label.to_owned(),
    };
    let shown: Vec<&Detected> = list.items.iter().filter(|i| i.is_shown()).collect();
    if shown.is_empty() {
        // The button was pressed and the downloader has nothing for the page.
        return vec![
            info("Nothing to save was found on this page"),
            info("A player that streams in small pieces may not be offered"),
        ];
    }
    let mut out = Vec::new();
    for (n, item) in shown.into_iter().enumerate() {
        if n > 0 {
            out.push(Row::Separator);
        }
        out.push(info(&item_title(item, page_title)));
        out.extend(item.note.as_deref().map(info));
        match &item.found {
            Found::Resolving => out.push(info("Reading the stream\u{2026}")),
            Found::Refused(refusal) => {
                out.push(info(&refusal.message()));
                if *refusal == Refusal::LookupOff {
                    out.push(Row::Settings {
                        label: "Open Settings".into(),
                    });
                }
            }
            Found::Ready(variants) => {
                let choices = select::choices(variants).into_iter().enumerate();
                out.extend(choices.map(|(choice, c)| Row::Save {
                    label: match c.pair && !can_join {
                        true => format!("Save {} \u{b7} video and audio as two files", c.label),
                        false => format!("Save {}", c.label),
                    },
                    item: item.id,
                    choice,
                }));
                let subtitles = select::subtitles(variants).into_iter();
                out.extend(subtitles.map(|(index, label)| Row::Subtitle {
                    label: format!("Save {label}"),
                    item: item.id,
                    index,
                }));
            }
        }
    }
    out
}

/// A download's row: how it stands and its buttons, by its state.
fn job_row(id: JobId, run: &Run) -> JobRow {
    use JobCmd::*;
    let percent = |p: &job::Progress| match p.total() {
        0 => String::new(),
        total => format!("{}%", p.fetched() * 100 / total),
    };
    let bytes = match run.received() {
        0 => String::new(),
        b => select::format_bytes(b),
    };
    let with = |what: String, more: &str| match more {
        "" => what,
        more => format!("{what} \u{b7} {more}"),
    };
    let (status, cmds) = match &run.job {
        Job::Resolving { paused: false } => ("Starting\u{2026}".to_owned(), vec![Pause, Cancel]),
        Job::Resolving { paused: true } => ("Paused".to_owned(), vec![Resume, Cancel]),
        Job::Fetching(p) => (with(percent(p), &bytes), vec![Pause, Cancel]),
        Job::Paused(p) => (with("Paused".into(), &percent(p)), vec![Resume, Cancel]),
        Job::Interrupted(_, why) => (format!("Interrupted: {why}"), vec![Retry, Cancel]),
        Job::Joining { .. } => ("Joining\u{2026}".to_owned(), vec![Cancel]),
        Job::Done => (
            with("Saved".into(), run.said.as_deref().unwrap_or_default()),
            vec![Reveal],
        ),
        Job::Failed(why) => (format!("Failed: {why}"), vec![Retry]),
        Job::Cancelled => ("Cancelled".to_owned(), vec![Retry]),
    };
    JobRow {
        job: id,
        file: run.file.clone(),
        status,
        cmds,
    }
}

/// What the video controls show for each tab with a video: derived after every action, never
/// changed on its own.
pub fn view(state: &State) -> BTreeMap<TabId, TabView> {
    let empty = TabMedia::default();
    let media = &state.session.media;
    state
        .session
        .videos
        .keys()
        .filter_map(|&tab| {
            let (page, title) = page_of(state, tab)?;
            let list = media.tabs.get(&tab).unwrap_or(&empty);
            let save = save_of(state, tab, list);
            if save == Save::Absent {
                return None;
            }
            let runs = media.runs.iter().rev();
            let jobs = runs
                .filter(|(_, r)| r.tab == tab && r.page == page)
                .map(|(&id, r)| job_row(id, r))
                .collect();
            let rows = rows_of(list, &title, media.can_join);
            let label = save.label();
            Some((
                tab,
                TabView {
                    save,
                    label,
                    rows,
                    jobs,
                },
            ))
        })
        .collect()
}

/// What pressing the save button does, by what it shows (0.6.6 `VideoCmd::Save`): start (the
/// default quality at once without asking, or the menu), watch (the menu, with the download's
/// row), find the file, try again. `true`: the save menu opens or closes.
pub fn press(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) -> bool {
    let empty = TabMedia::default();
    let list = state.session.media.tabs.get(&tab).unwrap_or(&empty);
    let latest = latest(state, tab);
    let button = save_of(state, tab, list);
    match button {
        Save::Absent => false,
        Save::Offered => {
            let prefs = &state.saved.media;
            if prefs.ask_each_time || protected(list) {
                return true;
            }
            let quality = Quality::from_word(&prefs.quality);
            let can_join = state.session.media.can_join;
            let first = list.items.iter().find_map(|i| match &i.found {
                Found::Ready(variants) => {
                    let choice = select::choose(&select::choices(variants), quality, can_join)?;
                    Some((i.id, choice))
                }
                _ => None,
            });
            match first {
                Some((item, choice)) => {
                    save(state, tab, item, choice, fx);
                    false
                }
                None => true,
            }
        }
        Save::Saving(_) => true,
        Save::Saved | Save::Failed => {
            let cmd = match button {
                Save::Saved => JobCmd::Reveal,
                _ => JobCmd::Retry,
            };
            if let Some(id) = latest {
                command(state, id, cmd, fx);
            }
            false
        }
    }
}

/// A menu row chose to save choice `choice` of the tab's stream `item`.
pub fn save(state: &mut State, tab: TabId, item: u32, choice: usize, fx: &mut Vec<Effect>) {
    let Some((page, page_title)) = page_of(state, tab) else {
        return;
    };
    let Some(detected) = state.session.media.tabs.get(&tab).and_then(|l| l.get(item)) else {
        return;
    };
    let Found::Ready(variants) = &detected.found else {
        return;
    };
    let Some(chosen) = select::choices(variants).into_iter().nth(choice) else {
        return;
    };
    let title = item_title(detected, &page_title);
    let note = height_note(chosen.height);
    let tracks = chosen
        .selection
        .parts()
        .into_iter()
        .map(|i| variants[i].clone())
        .collect();
    let pair = matches!(chosen.selection, Selection::Pair { .. });
    let file = name::media_file_name(&title, &note, chosen.container);
    let size = if pair { None } else { chosen.size };
    start(state, tab, page, title, note, tracks, file, size, fx);
}

/// A menu row chose to save the subtitles of variant `index` of the tab's stream `item`: beside
/// the latest video saved from the page, under its name (`Title (720p).en.vtt` beside
/// `Title (720p).mp4`), else under the name the default quality's video would take.
pub fn save_subtitle(state: &mut State, tab: TabId, item: u32, index: usize, fx: &mut Vec<Effect>) {
    let Some((page, page_title)) = page_of(state, tab) else {
        return;
    };
    let media = &state.session.media;
    let empty = TabMedia::default();
    let list = media.tabs.get(&tab).unwrap_or(&empty);
    let Some(detected) = list.get(item) else {
        return;
    };
    let Found::Ready(variants) = &detected.found else {
        return;
    };
    let Some(variant) = variants
        .get(index)
        .filter(|v| v.track == Track::Subtitle)
        .cloned()
    else {
        return;
    };
    let title = item_title(detected, &page_title);
    let saved = latest(state, tab)
        .and_then(|id| media.runs.get(&id))
        .map(|r| r.file.clone());
    let video = saved.unwrap_or_else(|| {
        // The first stream the default quality would save, as `save` would name it.
        let quality = Quality::from_word(&state.saved.media.quality);
        let default = list.items.iter().find_map(|i| {
            let Found::Ready(v) = &i.found else {
                return None;
            };
            let choices = select::choices(v);
            let pick = select::choose(&choices, quality, media.can_join)?;
            Some((i, choices[pick].height))
        });
        match default {
            Some((i, height)) => name::media_file_name(
                &item_title(i, &page_title),
                &height_note(height),
                Container::Mp4,
            ),
            None => name::media_file_name(&title, "", Container::Mp4),
        }
    });
    let stem = video
        .rsplit_once('.')
        .map_or(video.as_str(), |(stem, _)| stem);
    let file = name::subtitle_file_name(stem, variant.lang.as_deref(), variant.container);
    let note = variant.lang.clone().unwrap_or_default();
    start(state, tab, page, title, note, vec![variant], file, None, fx);
}

/// A download of `variants` from `tab`'s page into the media folder as `file`.
#[allow(clippy::too_many_arguments)]
fn start(
    state: &mut State,
    tab: TabId,
    page: String,
    title: String,
    note: String,
    variants: Vec<Variant>,
    file: String,
    size: Option<u64>,
    fx: &mut Vec<Effect>,
) {
    let Some(container) = state.session.tabs.get(&tab).map(|t| t.container.clone()) else {
        return;
    };
    let media = &mut state.session.media;
    let id = media.next;
    media.next += 1;
    let tracks: Vec<TrackRun> = variants
        .into_iter()
        .map(|variant| TrackRun {
            plan: variant.source.plan(variant.container),
            variant,
        })
        .collect();
    push(
        fx,
        MediaFx::Start {
            job: id,
            tab,
            page: page.clone(),
            dir: state.saved.media.save_dir.clone(),
            file: file.clone(),
            tracks: tracks.len(),
        },
    );
    // HLS media playlists first, then keys (`plan_ready`).
    let waiting = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.plan.is_none())
        .map(|(i, _)| Wait::Playlist(i))
        .collect();
    for (track, t) in tracks.iter().enumerate() {
        if let (None, Source::HlsPlaylist(url)) = (&t.plan, &t.variant.source) {
            let (url, headers) = (url.clone(), t.variant.headers.clone());
            push(
                fx,
                MediaFx::Playlist {
                    job: id,
                    track,
                    url,
                    headers,
                },
            );
        }
    }
    let run = Run {
        job: Job::Resolving { paused: false },
        tab,
        container,
        page,
        title,
        note,
        tracks,
        file,
        waiting,
        keys: BTreeSet::new(),
        fetched: BTreeMap::new(),
        size,
        said: None,
    };
    state.session.media.runs.insert(id, run);
    plan_ready(state, id, fx);
}

/// The job's playlists may all be read: fetch the keys still missing, or start fetching.
fn plan_ready(state: &mut State, id: JobId, fx: &mut Vec<Effect>) {
    let limit = state.saved.media.concurrency;
    let Some(run) = state.session.media.runs.get_mut(&id) else {
        return;
    };
    if !run.waiting.is_empty() || !matches!(run.job, Job::Resolving { .. }) {
        return;
    }
    let plans: Vec<&Plan> = run.tracks.iter().filter_map(|t| t.plan.as_ref()).collect();
    let keys: BTreeSet<String> = plans
        .iter()
        .flat_map(|p| &p.segments)
        .filter_map(|s| Some(s.key.as_ref()?.uri.clone()))
        .filter(|uri| !run.keys.contains(uri))
        .collect();
    let counts = plans.iter().map(|p| p.segments.len()).collect();
    if keys.is_empty() {
        job_event(state, id, JobEvent::Planned { counts, limit }, fx);
        return;
    }
    for uri in keys {
        run.waiting.insert(Wait::Key(uri.clone()));
        push(fx, MediaFx::Key { job: id, uri });
    }
}

/// What the host reported of download `id`.
pub fn input(state: &mut State, id: JobId, input: JobInput, fx: &mut Vec<Effect>) {
    let Some(run) = state.session.media.runs.get_mut(&id) else {
        return;
    };
    let event = match input {
        JobInput::Planned { track, result } => {
            if !run.waiting.remove(&Wait::Playlist(track)) {
                return;
            }
            match (result, run.tracks.get_mut(track)) {
                (Ok(mut plan), Some(t)) => {
                    // Subtitle segments may be named without an extension: the file is the
                    // rendition's kind, not what the segment names guess.
                    if t.variant.track == Track::Subtitle {
                        plan.container = t.variant.container;
                    }
                    t.plan = Some(plan);
                    return plan_ready(state, id, fx);
                }
                (Err(refusal), _) => JobEvent::Refused(refusal.message()),
                (Ok(_), None) => return,
            }
        }
        JobInput::Key { uri, result } => {
            // A key fetched again (a second plan naming it) is the same key: once is enough.
            run.waiting.remove(&Wait::Key(uri.clone()));
            match result {
                Ok(()) => {
                    run.keys.insert(uri);
                    return plan_ready(state, id, fx);
                }
                Err(e) => JobEvent::Refused(format!("cannot fetch the stream's key: {e}")),
            }
        }
        JobInput::Segment {
            track,
            index,
            result,
        } => match result {
            Ok(bytes) => {
                run.fetched.insert((track, index), bytes);
                JobEvent::SegmentDone { track, index }
            }
            Err(e) => JobEvent::SegmentFailed(e),
        },
        JobInput::Refused(why) => JobEvent::Refused(why),
        JobInput::Failed(why) => JobEvent::SegmentFailed(why),
        JobInput::Joined { result, said } => {
            run.said = said;
            JobEvent::Joined(result)
        }
    };
    job_event(state, id, event, fx);
}

/// A download row's button (or the save button's retry and reveal).
pub fn command(state: &mut State, id: JobId, cmd: JobCmd, fx: &mut Vec<Effect>) {
    let Some(run) = state.session.media.runs.get(&id) else {
        return;
    };
    let event = match (cmd, &run.job) {
        (JobCmd::Pause, _) => JobEvent::Pause,
        (JobCmd::Resume, _) | (JobCmd::Retry, Job::Interrupted(..) | Job::Paused(_)) => {
            JobEvent::Resume
        }
        (JobCmd::Cancel, _) => JobEvent::Cancel,
        (JobCmd::Retry, Job::Failed(_) | Job::Cancelled) => return restart(state, id, fx),
        (JobCmd::Reveal, Job::Done) => return push(fx, MediaFx::Reveal { job: id }),
        (JobCmd::Retry | JobCmd::Reveal, _) => return,
    };
    job_event(state, id, event, fx);
}

/// A failed or cancelled download again: the same tracks as a new download, which replaces it
/// (its files went with its end). Subtitles keep the name beside their video; a video is named
/// again from its title.
fn restart(state: &mut State, id: JobId, fx: &mut Vec<Effect>) {
    let Some(run) = state.session.media.runs.remove(&id) else {
        return;
    };
    let file = match run.is_subtitle() {
        true => run.file.clone(),
        false => {
            let container = run
                .tracks
                .first()
                .map_or(Container::Other, |t| t.variant.container);
            name::media_file_name(&run.title, &run.note, container)
        }
    };
    let variants = run.tracks.into_iter().map(|t| t.variant).collect();
    start(
        state, run.tab, run.page, run.title, run.note, variants, file, run.size, fx,
    );
}

/// Runs `event` through the job's machine and turns its effects into the host's.
fn job_event(state: &mut State, id: JobId, event: JobEvent, fx: &mut Vec<Effect>) {
    let can_join = state.session.media.can_join;
    let Some(run) = state.session.media.runs.get_mut(&id) else {
        return;
    };
    let (next, effects) = job::transition(std::mem::replace(&mut run.job, Job::Cancelled), event);
    run.job = next;
    for effect in effects {
        let media = match effect {
            JobEffect::Fetch { track, index } => {
                let Some(t) = run.tracks.get(track) else {
                    continue;
                };
                let Some(segment) = t.plan.as_ref().and_then(|p| p.segments.get(index)) else {
                    continue;
                };
                run.fetched.remove(&(track, index));
                let container = t.plan.as_ref().map_or(t.variant.container, |p| p.container);
                MediaFx::Fetch {
                    job: id,
                    track,
                    index,
                    segment: segment.clone(),
                    headers: t.variant.headers.clone(),
                    check: index == 0 && matches!(container, Container::Mp4 | Container::M4a),
                }
            }
            JobEffect::StopFetches => MediaFx::Stop { job: id },
            JobEffect::Rewind { track, keep } => {
                run.fetched.retain(|&(t, i), _| t != track || i < keep);
                MediaFx::Rewind {
                    job: id,
                    track,
                    keep,
                }
            }
            JobEffect::CloseTrack(track) => MediaFx::Close { job: id, track },
            JobEffect::Join => join(id, run, can_join),
            JobEffect::Discard => MediaFx::Discard { job: id },
        };
        push(fx, media);
    }
}

/// How the job's tracks become the saved file (0.6.6 `JobEffect::Join`): the file takes the
/// tracks' container; a pair that cannot be joined is kept as `(video)` and `(audio)`; MPEG-TS
/// (HLS) becomes an MP4 when an ffmpeg is there (a `.ts` plays almost nowhere), one that cannot
/// be converted keeps its `.ts` name.
fn join(id: JobId, run: &mut Run, can_join: bool) -> MediaFx {
    let containers: Vec<Container> = run
        .tracks
        .iter()
        .map(|t| t.plan.as_ref().map_or(t.variant.container, |p| p.container))
        .collect();
    let container = containers.first().copied().unwrap_or(Container::Other);
    let named = |note: &str, c: Container| name::media_file_name(&run.title, note, c);
    let file = match run.file.rsplit_once('.') {
        Some((_, ext)) if ext == container.ext() => run.file.clone(),
        _ => named(&run.note, container),
    };
    let fallback = match containers.as_slice() {
        [video, audio] => vec![named("video", *video), named("audio", *audio)],
        _ => vec![],
    };
    let to_mp4 = container == Container::Ts && can_join;
    let remux = to_mp4 && containers.len() == 1;
    let (file, container, fallback) = match (to_mp4, remux) {
        (true, true) => (named(&run.note, Container::Mp4), Container::Mp4, vec![file]),
        (true, false) => (named(&run.note, Container::Mp4), Container::Mp4, fallback),
        (false, _) => (file, container, fallback),
    };
    run.file = file.clone();
    MediaFx::Join {
        job: id,
        file,
        container,
        fallback,
        remux,
        periods: run
            .tracks
            .iter()
            .map(|t| t.plan.as_ref().map_or_else(Vec::new, |p| p.periods.clone()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action as A;
    use crate::media::AesKey;
    use crate::reduce;
    use crate::state::{Holder, ItemId, Page, Tab, WindowId};
    use crate::video::{StripMenu, Ui};

    const T: TabId = TabId(7);
    const W: WindowId = WindowId(1);
    const PAGE: &str = "https://a.test/watch";

    /// Window `W` with tab `T` on `PAGE` ("Clip - Site"), a video playing in it.
    fn world() -> State {
        let mut s = State::default();
        s.session.windows.insert(W, s.saved.last_space);
        let page = Page {
            url: PAGE.into(),
            title: "Clip - Site".into(),
        };
        let tab = Tab::new(Holder::Row(ItemId(999)), W, page, ContainerId::default());
        s.session.tabs.insert(T, tab);
        let video = serde_json::json!({"x": 0, "y": 0, "w": 320, "h": 180, "t": 1, "dur": 10});
        let snap = A::VideoSnapshot {
            tab: T,
            site: "a.test".into(),
            video: Some(video),
            now: 0,
        };
        reduce(&mut s, snap);
        s
    }

    /// The downloader's effects among `fx`.
    fn media(fx: Vec<Effect>) -> Vec<MediaFx> {
        fx.into_iter()
            .filter_map(|e| match e {
                Effect::Media { media } => Some(media),
                _ => None,
            })
            .collect()
    }

    fn act(s: &mut State, action: A) -> Vec<MediaFx> {
        media(reduce(s, action))
    }

    fn candidate(url: &str, kind: Kind, container: Container, size: Option<u64>) -> Candidate {
        Candidate {
            url: url.into(),
            kind,
            track: Track::Muxed,
            container,
            size,
            ranges: false,
            lang: None,
            name: String::new(),
        }
    }

    fn seen(s: &mut State, c: Candidate) -> Vec<MediaFx> {
        act(
            s,
            A::MediaSeen {
                tab: T,
                candidate: c,
            },
        )
    }

    fn file(s: &mut State) {
        let c = candidate(
            "https://cdn.test/v.mp4",
            Kind::File,
            Container::Mp4,
            Some(100),
        );
        assert_eq!(seen(s, c), vec![]);
    }

    fn view(s: &State) -> Option<&TabView> {
        s.session.media.view.get(&T)
    }

    fn labels(s: &State) -> Vec<String> {
        let rows = view(s).map_or(&[][..], |v| v.rows.as_slice());
        rows.iter()
            .map(|r| match r {
                Row::Info { label } | Row::Settings { label } => label.clone(),
                Row::Save { label, .. } | Row::Subtitle { label, .. } => label.clone(),
                Row::Separator => "-".into(),
            })
            .collect()
    }

    fn save_at(s: &mut State, item: u32, choice: usize) -> Vec<MediaFx> {
        act(
            s,
            A::MediaSave {
                window: W,
                tab: T,
                item,
                choice,
                now: 5,
            },
        )
    }

    fn job(s: &mut State, job: JobId, input: JobInput) -> Vec<MediaFx> {
        act(s, A::MediaJob { job, input })
    }

    fn done(track: usize, index: usize, bytes: u64) -> JobInput {
        JobInput::Segment {
            track,
            index,
            result: Ok(bytes),
        }
    }

    fn navigate(s: &mut State, url: &str) -> Vec<MediaFx> {
        let page = Page {
            url: url.into(),
            title: "Clip - Site".into(),
        };
        act(s, A::TabUpdated { tab: T, page })
    }

    fn set(s: &mut State, f: impl FnOnce(&mut MediaPrefs)) -> Vec<MediaFx> {
        let mut media = s.saved.media.clone();
        f(&mut media);
        act(s, A::SetMedia { media })
    }

    #[test]
    fn settings_stay_within_bounds() {
        let rows = [
            (
                "unknown quality",
                MediaPrefs {
                    quality: "4k".into(),
                    ..MediaPrefs::default()
                },
                "720p",
                4,
                65_536,
                "",
            ),
            (
                "known quality",
                MediaPrefs {
                    quality: "best".into(),
                    ..MediaPrefs::default()
                },
                "best",
                4,
                65_536,
                "",
            ),
            (
                "no fetches",
                MediaPrefs {
                    concurrency: 0,
                    ..MediaPrefs::default()
                },
                "720p",
                1,
                65_536,
                "",
            ),
            (
                "too many",
                MediaPrefs {
                    concurrency: 99,
                    ..MediaPrefs::default()
                },
                "720p",
                8,
                65_536,
                "",
            ),
            (
                "floor capped",
                MediaPrefs {
                    min_bytes: u64::MAX,
                    ..MediaPrefs::default()
                },
                "720p",
                4,
                MAX_MIN_BYTES,
                "",
            ),
            (
                "folder trimmed",
                MediaPrefs {
                    save_dir: " /v ".into(),
                    ..MediaPrefs::default()
                },
                "720p",
                4,
                65_536,
                "/v",
            ),
        ];
        for (name, prefs, quality, concurrency, min_bytes, dir) in rows {
            let mut s = world();
            act(&mut s, A::SetMedia { media: prefs });
            let m = &s.saved.media;
            assert_eq!(
                (
                    m.quality.as_str(),
                    m.concurrency,
                    m.min_bytes,
                    m.save_dir.as_str()
                ),
                (quality, concurrency, min_bytes, dir),
                "{name}"
            );
        }
        // The YouTube lookup is a request wubble makes itself: off by default.
        assert!(!MediaPrefs::default().youtube && MediaPrefs::default().enabled);
    }

    #[test]
    fn a_page_lists_what_it_plays_until_another_page() {
        let mut s = world();
        assert_eq!(
            labels(&s),
            [
                "Nothing to save was found on this page",
                "A player that streams in small pieces may not be offered"
            ]
        );
        assert_eq!(view(&s).unwrap().save, Save::Offered);
        file(&mut s);
        assert_eq!(labels(&s), ["Clip", "Save MP4 \u{b7} 100 B"]);
        // the same page with another fragment keeps the list; another page clears it
        navigate(&mut s, "https://a.test/watch#t=3");
        assert_eq!(labels(&s).len(), 2);
        navigate(&mut s, "https://a.test/other");
        assert_eq!(labels(&s)[0], "Nothing to save was found on this page");
        // off: nothing is listed and the button goes
        set(&mut s, |m| m.enabled = false);
        file(&mut s);
        assert!(
            s.session
                .media
                .tabs
                .get(&T)
                .is_none_or(|l| l.items.is_empty())
        );
        assert_eq!(view(&s), None);
        // a closed tab's list goes
        set(&mut s, |m| m.enabled = true);
        file(&mut s);
        reduce(&mut s, A::TabClosed { tab: T });
        assert!(!s.session.media.tabs.contains_key(&T));
    }

    #[test]
    fn youtube_is_asked_only_with_the_setting_on() {
        let mut s = world();
        let watch = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        assert_eq!(navigate(&mut s, watch), vec![]);
        assert_eq!(
            labels(&s),
            ["Clip", "YouTube format lookup is off", "Open Settings"]
        );
        let resolve = MediaFx::Resolve {
            tab: T,
            id: 1,
            url: watch.into(),
            kind: Kind::YouTube,
            page: watch.into(),
        };
        assert_eq!(set(&mut s, |m| m.youtube = true), vec![resolve]);
        assert_eq!(labels(&s)[1], "Reading the stream\u{2026}");
        // off again: listed as off, nothing asked
        assert_eq!(set(&mut s, |m| m.youtube = false), vec![]);
        assert_eq!(labels(&s)[1], "YouTube format lookup is off");
    }

    #[test]
    fn a_manifest_is_resolved_once_and_shows_its_choices_or_why_not() {
        let mut s = world();
        let hls = candidate("https://cdn.test/m.m3u8", Kind::Hls, Container::Other, None);
        let resolve = MediaFx::Resolve {
            tab: T,
            id: 0,
            url: "https://cdn.test/m.m3u8".into(),
            kind: Kind::Hls,
            page: PAGE.into(),
        };
        assert_eq!(seen(&mut s, hls.clone()), vec![resolve]);
        assert_eq!(seen(&mut s, hls), vec![]);
        let variant = |h| Variant {
            height: Some(h),
            ..Variant::file(
                "https://cdn.test/v.mp4",
                Track::Muxed,
                Container::Mp4,
                None,
                false,
            )
        };
        let resolution = Resolution {
            variants: vec![variant(720), variant(1080)],
            title: Some("Own".into()),
            note: None,
        };
        let ok = A::MediaResolved {
            tab: T,
            id: 0,
            result: Ok(resolution),
        };
        act(&mut s, ok);
        assert_eq!(
            labels(&s),
            ["Own", "Save 1080p \u{b7} MP4", "Save 720p \u{b7} MP4"]
        );
        // A protected stream: the menu says so and the button never saves.
        let mut s = world();
        let dash = candidate("https://cdn.test/m.mpd", Kind::Dash, Container::Other, None);
        seen(&mut s, dash);
        let refused = A::MediaResolved {
            tab: T,
            id: 0,
            result: Err(Refusal::Protected),
        };
        act(&mut s, refused);
        assert_eq!(labels(&s), ["Clip", "Protected, cannot be saved"]);
        set(&mut s, |m| m.ask_each_time = false);
        assert_eq!(
            act(
                &mut s,
                A::MediaPress {
                    window: W,
                    tab: T,
                    now: 1
                }
            ),
            vec![]
        );
        assert_eq!(
            s.session.videos[&T].overlay.ui(),
            Some(Ui::Strip {
                menu: Some(StripMenu::Save)
            })
        );
    }

    #[test]
    fn a_file_saves_from_start_to_its_folder() {
        let mut s = world();
        file(&mut s);
        let segment = Segment::whole("https://cdn.test/v.mp4");
        assert_eq!(
            save_at(&mut s, 0, 0),
            vec![
                MediaFx::Start {
                    job: 0,
                    tab: T,
                    page: PAGE.into(),
                    dir: String::new(),
                    file: "Clip.mp4".into(),
                    tracks: 1
                },
                MediaFx::Fetch {
                    job: 0,
                    track: 0,
                    index: 0,
                    segment,
                    headers: vec![],
                    check: true
                },
            ]
        );
        assert_eq!(view(&s).unwrap().save, Save::Saving(Some(0.0)));
        assert_eq!(
            job(&mut s, 0, done(0, 0, 100)),
            vec![
                MediaFx::Close { job: 0, track: 0 },
                MediaFx::Join {
                    job: 0,
                    file: "Clip.mp4".into(),
                    container: Container::Mp4,
                    fallback: vec![],
                    remux: false,
                    periods: vec![vec![]]
                },
            ]
        );
        assert_eq!(view(&s).unwrap().save, Save::Saving(Some(1.0)));
        job(
            &mut s,
            0,
            JobInput::Joined {
                result: Ok(()),
                said: None,
            },
        );
        let v = view(&s).unwrap();
        assert_eq!(v.save, Save::Saved);
        assert_eq!(
            v.jobs,
            vec![JobRow {
                job: 0,
                file: "Clip.mp4".into(),
                status: "Saved".into(),
                cmds: vec![JobCmd::Reveal]
            }]
        );
        // the button now shows the file
        assert_eq!(
            act(
                &mut s,
                A::MediaPress {
                    window: W,
                    tab: T,
                    now: 9
                }
            ),
            vec![MediaFx::Reveal { job: 0 }]
        );
        // a download from another page is not this page's
        navigate(&mut s, "https://a.test/next");
        assert_eq!(view(&s).unwrap().save, Save::Offered);
        assert!(view(&s).unwrap().jobs.is_empty());
    }

    #[test]
    fn an_hls_stream_waits_for_its_playlist_and_keys() {
        let mut s = world();
        let mut variant = Variant::file(
            "https://cdn.test/a.mp4",
            Track::Muxed,
            Container::Ts,
            None,
            false,
        );
        variant.source = Source::HlsPlaylist("https://cdn.test/v.m3u8".into());
        variant.height = Some(720);
        let resolution = Resolution {
            variants: vec![variant],
            title: None,
            note: None,
        };
        seen(
            &mut s,
            candidate("https://cdn.test/m.m3u8", Kind::Hls, Container::Other, None),
        );
        act(
            &mut s,
            A::MediaResolved {
                tab: T,
                id: 0,
                result: Ok(resolution),
            },
        );
        set(&mut s, |m| m.concurrency = 2);
        assert_eq!(
            save_at(&mut s, 0, 0),
            vec![
                MediaFx::Start {
                    job: 0,
                    tab: T,
                    page: PAGE.into(),
                    dir: String::new(),
                    file: "Clip (720p).ts".into(),
                    tracks: 1
                },
                MediaFx::Playlist {
                    job: 0,
                    track: 0,
                    url: "https://cdn.test/v.m3u8".into(),
                    headers: vec![]
                },
            ]
        );
        let key = AesKey {
            uri: "https://cdn.test/k".into(),
            iv: [0; 16],
        };
        let seg = |i: u64| Segment {
            url: format!("https://cdn.test/{i}.ts"),
            range: None,
            key: Some(key.clone()),
        };
        let plan = Plan {
            segments: (0..3).map(seg).collect(),
            container: Container::Ts,
            periods: vec![],
        };
        // a playlist of another track, or a second answer, changes nothing
        assert_eq!(
            job(
                &mut s,
                0,
                JobInput::Planned {
                    track: 1,
                    result: Ok(plan.clone())
                }
            ),
            vec![]
        );
        assert_eq!(
            job(
                &mut s,
                0,
                JobInput::Planned {
                    track: 0,
                    result: Ok(plan)
                }
            ),
            vec![MediaFx::Key {
                job: 0,
                uri: "https://cdn.test/k".into()
            }]
        );
        let fetch = |i: usize| MediaFx::Fetch {
            job: 0,
            track: 0,
            index: i,
            segment: seg(i as u64),
            headers: vec![],
            check: false,
        };
        assert_eq!(
            job(
                &mut s,
                0,
                JobInput::Key {
                    uri: "https://cdn.test/k".into(),
                    result: Ok(())
                }
            ),
            vec![fetch(0), fetch(1)]
        );
        assert_eq!(job(&mut s, 0, done(0, 1, 10)), vec![fetch(2)]);
        assert_eq!(view(&s).unwrap().save, Save::Saving(Some(0.33)));
        assert_eq!(view(&s).unwrap().jobs[0].status, "33% \u{b7} 10 B");
        // A failed key ends a job that was still resolving.
        let mut s2 = s.clone();
        s2.session.media.runs.get_mut(&0).unwrap().job = Job::Resolving { paused: false };
        assert_eq!(
            job(
                &mut s2,
                0,
                JobInput::Key {
                    uri: "u".into(),
                    result: Err("404".into())
                }
            ),
            vec![MediaFx::Stop { job: 0 }]
        );
        assert_eq!(
            s2.session.media.runs[&0].job,
            Job::Failed("cannot fetch the stream's key: 404".into())
        );
    }

    #[test]
    fn a_join_names_its_file_by_what_the_tracks_are() {
        let run = |containers: &[Container]| Run {
            job: Job::Joining { cancelled: false },
            tab: T,
            container: ContainerId::default(),
            page: PAGE.into(),
            title: "T".into(),
            note: "720p".into(),
            tracks: containers
                .iter()
                .map(|&c| TrackRun {
                    variant: Variant::file("u", Track::Video, c, None, false),
                    plan: None,
                })
                .collect(),
            file: "T (720p).mp4".into(),
            waiting: BTreeSet::new(),
            keys: BTreeSet::new(),
            fetched: BTreeMap::new(),
            size: None,
            said: None,
        };
        use Container::*;
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rows = [
            (
                "one MP4",
                vec![Mp4],
                true,
                "T (720p).mp4",
                Mp4,
                names(&[]),
                false,
            ),
            (
                "a pair joins",
                vec![Mp4, M4a],
                true,
                "T (720p).mp4",
                Mp4,
                names(&["T (video).mp4", "T (audio).m4a"]),
                false,
            ),
            (
                "WebM takes its extension",
                vec![Webm, Webm],
                false,
                "T (720p).webm",
                Webm,
                names(&["T (video).webm", "T (audio).webm"]),
                false,
            ),
            (
                "MPEG-TS becomes MP4",
                vec![Ts],
                true,
                "T (720p).mp4",
                Mp4,
                names(&["T (720p).ts"]),
                true,
            ),
            (
                "MPEG-TS stays without ffmpeg",
                vec![Ts],
                false,
                "T (720p).ts",
                Ts,
                names(&[]),
                false,
            ),
            (
                "an MPEG-TS pair joins into MP4",
                vec![Ts, Ts],
                true,
                "T (720p).mp4",
                Mp4,
                names(&["T (video).ts", "T (audio).ts"]),
                false,
            ),
        ];
        for (name, containers, can_join, want, container_want, fallback_want, remux_want) in rows {
            let mut r = run(&containers);
            let MediaFx::Join {
                file,
                container,
                fallback,
                remux,
                ..
            } = join(3, &mut r, can_join)
            else {
                panic!("{name}: not a join");
            };
            assert_eq!(
                (file.as_str(), container, fallback, remux),
                (want, container_want, fallback_want, remux_want),
                "{name}"
            );
            assert_eq!(r.file, want, "{name}");
        }
    }

    #[test]
    fn the_button_does_what_it_shows() {
        let start = MediaFx::Start {
            job: 0,
            tab: T,
            page: PAGE.into(),
            dir: String::new(),
            file: "Clip.mp4".into(),
            tracks: 1,
        };
        let menu_open = |s: &State| {
            s.session.videos[&T].overlay.ui()
                == Some(Ui::Strip {
                    menu: Some(StripMenu::Save),
                })
        };
        let press = |s: &mut State| {
            act(
                s,
                A::MediaPress {
                    window: W,
                    tab: T,
                    now: 3,
                },
            )
        };
        // asking each time: the menu
        let mut s = world();
        file(&mut s);
        assert_eq!(press(&mut s), vec![]);
        assert!(menu_open(&s));
        // a row saves and closes it
        assert_eq!(save_at(&mut s, 0, 0)[0], start);
        assert!(!menu_open(&s));
        // saving: the menu again, with the download's row
        assert_eq!(press(&mut s), vec![]);
        assert!(menu_open(&s) && view(&s).unwrap().jobs.len() == 1);
        // not asking: the default quality at once; nothing ready, the menu
        let mut s = world();
        set(&mut s, |m| m.ask_each_time = false);
        assert_eq!(press(&mut s), vec![]);
        assert!(menu_open(&s));
        let mut s = world();
        set(&mut s, |m| m.ask_each_time = false);
        file(&mut s);
        assert_eq!(press(&mut s)[0], start);
        assert!(!menu_open(&s));
        // failed: again, as a new download
        job(
            &mut s,
            0,
            JobInput::Refused("Protected, cannot be saved".into()),
        );
        assert_eq!(view(&s).unwrap().save, Save::Failed);
        let again = press(&mut s);
        assert_eq!(
            again[0],
            MediaFx::Start {
                job: 1,
                tab: T,
                page: PAGE.into(),
                dir: String::new(),
                file: "Clip.mp4".into(),
                tracks: 1
            }
        );
        assert!(!s.session.media.runs.contains_key(&0));
        // off: no button, a press does nothing
        set(&mut s, |m| m.enabled = false);
        assert_eq!(press(&mut s), vec![]);
        // another window's press is not this tab's
        assert_eq!(
            act(
                &mut s,
                A::MediaPress {
                    window: WindowId(2),
                    tab: T,
                    now: 3
                }
            ),
            vec![]
        );
    }

    #[test]
    fn a_download_rows_buttons() {
        let mut s = world();
        file(&mut s);
        save_at(&mut s, 0, 0);
        let cmd = |s: &mut State, cmd| act(s, A::MediaCommand { job: 0, cmd });
        let fetch = MediaFx::Fetch {
            job: 0,
            track: 0,
            index: 0,
            segment: Segment::whole("https://cdn.test/v.mp4"),
            headers: vec![],
            check: true,
        };
        assert_eq!(cmd(&mut s, JobCmd::Reveal), vec![]);
        assert_eq!(cmd(&mut s, JobCmd::Pause), vec![MediaFx::Stop { job: 0 }]);
        assert_eq!(
            view(&s).unwrap().jobs[0].cmds,
            [JobCmd::Resume, JobCmd::Cancel]
        );
        assert_eq!(
            cmd(&mut s, JobCmd::Resume),
            vec![
                MediaFx::Rewind {
                    job: 0,
                    track: 0,
                    keep: 0
                },
                fetch.clone()
            ]
        );
        assert_eq!(
            job(&mut s, 0, JobInput::Failed("disk full".into())),
            vec![MediaFx::Stop { job: 0 }]
        );
        assert_eq!(view(&s).unwrap().jobs[0].status, "Interrupted: disk full");
        assert_eq!(
            cmd(&mut s, JobCmd::Retry),
            vec![
                MediaFx::Rewind {
                    job: 0,
                    track: 0,
                    keep: 0
                },
                fetch
            ]
        );
        assert_eq!(
            cmd(&mut s, JobCmd::Cancel),
            vec![MediaFx::Stop { job: 0 }, MediaFx::Discard { job: 0 }]
        );
        assert_eq!(view(&s).unwrap().jobs[0].cmds, [JobCmd::Retry]);
        assert_eq!(
            cmd(&mut s, JobCmd::Retry)[0],
            MediaFx::Start {
                job: 1,
                tab: T,
                page: PAGE.into(),
                dir: String::new(),
                file: "Clip.mp4".into(),
                tracks: 1
            }
        );
        // an unknown job: nothing
        assert_eq!(
            act(
                &mut s,
                A::MediaCommand {
                    job: 9,
                    cmd: JobCmd::Cancel
                }
            ),
            vec![]
        );
    }

    #[test]
    fn rows_say_how_each_download_stands() {
        use JobCmd::*;
        let progress = job::Progress {
            counts: vec![4],
            track: 0,
            done: 1,
            ahead: BTreeSet::new(),
            next: 2,
            running: 1,
            limit: 4,
        };
        let rows = [
            (
                Job::Resolving { paused: false },
                "Starting\u{2026}",
                vec![Pause, Cancel],
            ),
            (
                Job::Resolving { paused: true },
                "Paused",
                vec![Resume, Cancel],
            ),
            (Job::Fetching(progress.clone()), "25%", vec![Pause, Cancel]),
            (
                Job::Paused(progress.clone()),
                "Paused \u{b7} 25%",
                vec![Resume, Cancel],
            ),
            (
                Job::Interrupted(progress, "404".into()),
                "Interrupted: 404",
                vec![Retry, Cancel],
            ),
            (
                Job::Joining { cancelled: false },
                "Joining\u{2026}",
                vec![Cancel],
            ),
            (Job::Done, "Saved", vec![Reveal]),
            (Job::Failed("no".into()), "Failed: no", vec![Retry]),
            (Job::Cancelled, "Cancelled", vec![Retry]),
        ];
        let mut s = world();
        file(&mut s);
        save_at(&mut s, 0, 0);
        let mut run = s.session.media.runs[&0].clone();
        run.fetched.clear();
        for (state, status, cmds) in rows {
            run.job = state.clone();
            let row = job_row(0, &run);
            assert_eq!((row.status.as_str(), row.cmds), (status, cmds), "{state:?}");
        }
        run.job = Job::Done;
        run.said = Some("video and audio saved as two files".into());
        assert_eq!(
            job_row(0, &run).status,
            "Saved \u{b7} video and audio saved as two files"
        );
    }

    #[test]
    fn subtitles_are_named_beside_their_video() {
        let mut s = world();
        let subtitle = Variant {
            lang: Some("en".into()),
            ..Variant::file(
                "https://cdn.test/en.vtt",
                Track::Subtitle,
                Container::Vtt,
                None,
                false,
            )
        };
        let video = Variant {
            height: Some(720),
            ..Variant::file(
                "https://cdn.test/v.mp4",
                Track::Muxed,
                Container::Mp4,
                None,
                false,
            )
        };
        let resolution = Resolution {
            variants: vec![video, subtitle],
            title: None,
            note: None,
        };
        seen(
            &mut s,
            candidate("https://cdn.test/m.mpd", Kind::Dash, Container::Other, None),
        );
        act(
            &mut s,
            A::MediaResolved {
                tab: T,
                id: 0,
                result: Ok(resolution),
            },
        );
        assert_eq!(
            labels(&s),
            [
                "Clip",
                "Save 720p \u{b7} MP4",
                "Save Subtitles \u{b7} en \u{b7} VTT"
            ]
        );
        let sub = |s: &mut State| {
            act(
                s,
                A::MediaSaveSubtitle {
                    window: W,
                    tab: T,
                    item: 0,
                    index: 1,
                    now: 1,
                },
            )
        };
        // before any video: the name the default quality's video would take
        let MediaFx::Start { file, .. } = &sub(&mut s)[0] else {
            panic!()
        };
        assert_eq!(file, "Clip (720p).en.vtt");
        // after one: beside it; a subtitle download is not the button's
        save_at(&mut s, 0, 0);
        let MediaFx::Start { file, .. } = &sub(&mut s)[0] else {
            panic!()
        };
        assert_eq!(file, "Clip (720p).en.vtt");
        assert!(matches!(view(&s).unwrap().save, Save::Saving(_)));
        // a variant that is not subtitles: nothing
        assert_eq!(
            act(
                &mut s,
                A::MediaSaveSubtitle {
                    window: W,
                    tab: T,
                    item: 0,
                    index: 0,
                    now: 1
                }
            ),
            vec![]
        );
    }

    #[test]
    fn the_button_says_what_a_press_does() {
        let rows = [
            (Save::Offered, "Save video"),
            (Save::Saving(None), "Saving video"),
            (Save::Saving(Some(0.33)), "Saving video, 33%"),
            (Save::Saved, "Saved, show in folder"),
            (Save::Failed, "Save failed, retry"),
        ];
        for (save, label) in rows {
            assert_eq!(save.label(), label, "{save:?}");
        }
        let mut s = world();
        file(&mut s);
        save_at(&mut s, 0, 0);
        assert_eq!(view(&s).unwrap().label, "Saving video, 0%");
    }

    #[test]
    fn the_shell_sees_views_not_segments() {
        let mut s = world();
        file(&mut s);
        let json = serde_json::to_value(&s.session.media).unwrap();
        assert_eq!(
            json.as_object()
                .map(|o| o.keys().cloned().collect::<Vec<_>>()),
            Some(vec!["can_join".into(), "view".into()])
        );
    }
}
