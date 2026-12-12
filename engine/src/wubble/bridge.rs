// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.

//! The store (`wubble-core`, built into //wubble/core by GN) across the C++ line. JSON in, JSON out:
//! actions go in and effects and the state come out as the core's own serde JSON, so C++ never
//! mirrors a Rust type. One `Store` per profile (//wubble/store.h).
//!
//! Everything goes in as bytes (`&[u8]`, C++'s `Bytes()` in store.h), never as `&str`: C++ makes
//! a `rust::Str` only from valid UTF-8 and aborts the browser otherwise, and what comes in may be
//! a damaged state file or another browser's file. Text that is not UTF-8 does not parse.

chromium::import! {
    "//wubble:wubble_core";
}

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use serde_json::{Number, Value};
use wubble_core::media::{self, Resolution, detect, dash, hls, subtitle, youtube};
use wubble_core::state::{ContainerId, TabId};
use wubble_core::{Action, State, arc, click_guard, shot, tabmarks};

#[cxx::bridge(namespace = "wubble::core")]
mod ffi {
    extern "Rust" {
        type Store;

        /// The default state: the design's spaces, nothing open.
        fn new_store() -> Box<Store>;
        /// The default saved document (`saved_json` of a new store): what Settings resets to.
        fn defaults_json() -> String;
        /// The speeds the video controls offer, slowest first (`video::RATES`), as a JSON list.
        fn video_rates_json() -> String;
        /// Each surface's place in TOP's stack (`surface::stack`), as a JSON object by name.
        fn surface_stack_json() -> String;
        /// The attribution SponsorBlock's data licence asks for, beside its setting (`sponsor::ATTRIBUTION`).
        fn sponsor_attribution() -> String;
        /// Wubble's version (`update::current`), for Settings > Updates.
        fn wubble_version() -> String;
        /// Replaces the state with a saved document (`State::load`); false leaves it as it was.
        fn load(self: &mut Store, saved: &[u8]) -> bool;
        /// Runs one action; the effects as a JSON list, or `null` when the action does not parse.
        fn reduce(self: &mut Store, action: &[u8]) -> String;
        /// The state (saved and session) and each row's marks (`marks`), for the shell: the archive's
        /// rows and visits stay out (`saved.archived` is their count; `archived_json` has them).
        fn state_json(self: &Store) -> String;
        /// The archived rows (`Saved::archived`, newest first), for the Archive page.
        fn archived_json(self: &Store) -> String;
        /// The saved document, for the file.
        fn saved_json(self: &Store) -> String;
        /// `State::next_deadline` (ms), or -1 while no tab will sleep.
        fn next_deadline(self: &Store) -> i64;

        /// `arc::profiles`: the Arc profile folders `sidebar` holds spaces of, as a JSON list.
        fn arc_profiles(sidebar: &[u8]) -> String;
        /// What `Action::Import` takes of the Arc profile `profile` of `sidebar` (`arc::parse`,
        /// with the routing file when `routing` is not empty), as JSON; empty when `sidebar` is no
        /// sidebar. Pure, so the host runs it beside the file reads.
        fn arc_import(sidebar: &[u8], routing: &[u8], profile: &[u8]) -> String;

        /// The agent apps' MCP files (`harness::request`): `{"op": "apps" | "peek" | "step", ..}` as JSON, the
        /// answer as JSON (`{"error": ..}` for a request that does not parse or an app's file that does not).
        fn harness_request(request: &[u8]) -> String;

        /// The theme the page at `url` is shown as (`pagetools::theme_of`): `auto`, `dark` or
        /// `light`. Chromium asks as it computes a page's web preferences.
        fn page_theme(self: &Store, url: &[u8]) -> String;
        /// What pages whose theme leaves it are told to prefer (`state::Scheme`, Settings > Appearance): `Light`,
        /// `Dark`, or `System` (the device's).
        fn page_scheme(self: &Store) -> String;
        /// `click_guard::opened` for a `Guard` (JSON): `Unseen` or `NotTheLink` when the window is
        /// held, empty when it opens (or the JSON does not parse).
        fn guard_opened(guard: &[u8]) -> String;
        /// `click_guard::download` for a `Guard` (JSON) and the site's remembered choice
        /// (`Allow`, `Block` or empty) and whether it downloaded before: `Go`, `Ask` or `Refuse`.
        fn guard_download(guard: &[u8], decision: &[u8], before: bool) -> String;
        /// The click guard's numbers for the page's `unclick` (`click_guard::UNSEEN_OPACITY`,
        /// `OVERLAY_COVER`): `{opacity, cover}`.
        fn guard_rule_json() -> String;
        /// `shot::file_name` for a page title and a `shot::Stamp` (JSON); empty when it does not
        /// parse.
        fn shot_file_name(title: &[u8], stamp: &[u8]) -> String;
        // The media downloader's pure parts (wubble-core media/), run by //wubble/media.cc.
        /// `detect::classify` of a response (`length` -1: none): the candidate as JSON, or empty
        /// when it is not worth listing. Called for every response while the downloader is on.
        fn media_classify(
            url: &[u8],
            mime: &[u8],
            status: i32,
            length: i64,
            range: &[u8],
            accepts: bool,
            min_bytes: u64,
        ) -> String;
        /// `detect::worker_tab`: the tab (-1: none) a service worker's response is for, of
        /// `tabs` (JSON `[{tab, container, origin, last_active_ms}]`).
        fn media_worker_tab(initiator: &[u8], container: &[u8], tabs: &[u8]) -> i64;
        /// A manifest read: `kind` Hls (a master's variants), Dash (the MPD's tree as
        /// `data_decoder`'s ParseXml gives it, as JSON), YouTube (the player API's answer) or
        /// HlsMedia (a media playlist's plan), `base` its URL. `{"Ok": ..}` or `{"Err": refusal}`;
        /// `{"need": [[base, reference], ..]}` while it asks for URLs `resolved` (JSON
        /// `[[base, reference, url or null], ..]`, GURL::Resolve's answers) does not hold yet.
        fn media_parse(kind: &[u8], text: &[u8], base: &[u8], resolved: &[u8]) -> String;
        /// A resolved HLS master (`resolution`, JSON) with one of its media playlists (`text`
        /// from `url`): protected when the playlist needs DRM, else its variants in the
        /// playlist's container. Answers as media_parse does.
        fn media_probe(resolution: &[u8], text: &[u8], url: &[u8], resolved: &[u8]) -> String;
        /// YouTube's player request for the video `url` shows: `{url, body, headers}`, or empty.
        fn media_youtube_request(url: &[u8]) -> String;
        /// `media::looks_encrypted`: an MP4 stream's first bytes name encryption.
        fn media_looks_encrypted(bytes: &[u8]) -> bool;
        /// `subtitle::merge_webvtt`: segmented WebVTT as one file.
        fn media_merge_webvtt(text: &[u8]) -> String;
        /// The qualities Settings offers for `media.quality` (`select::QUALITY_WORDS`), as a JSON list.
        fn media_qualities_json() -> String;
        /// `answer::answer` for the command bar's text: `{kind: "Math" | "Unit", title, copy}` as JSON, or empty
        /// when the text asks for no answer (no request: it is computed here).
        fn answer_json(query: &[u8]) -> String;
    }
}

pub struct Store(State);

fn new_store() -> Box<Store> {
    Box::new(Store(State::default()))
}

fn defaults_json() -> String {
    State::default().save()
}

fn video_rates_json() -> String {
    serde_json::to_string(&wubble_core::video::RATES).expect("numbers are plain data")
}

fn surface_stack_json() -> String {
    serde_json::to_string(&wubble_core::surface::stack()).expect("names and numbers are plain data")
}

fn sponsor_attribution() -> String {
    wubble_core::sponsor::ATTRIBUTION.to_owned()
}

fn wubble_version() -> String {
    wubble_core::update::current().to_string()
}

fn arc_profiles(sidebar: &[u8]) -> String {
    serde_json::to_string(&arc::profiles(sidebar)).expect("names are plain data")
}

fn answer_json(query: &[u8]) -> String {
    std::str::from_utf8(query)
        .ok()
        .and_then(wubble_core::answer::answer)
        .map(|a| {
            serde_json::json!({ "kind": format!("{:?}", a.kind), "title": a.title, "copy": a.copy }).to_string()
        })
        .unwrap_or_default()
}

fn harness_request(request: &[u8]) -> String {
    let answer = serde_json::from_slice(request)
        .map_or_else(|_| serde_json::json!({"error": "not JSON"}), |r| wubble_core::harness::request(&r));
    answer.to_string()
}

fn arc_import(sidebar: &[u8], routing: &[u8], profile: &[u8]) -> String {
    let routing = (!routing.is_empty()).then_some(routing);
    let imported = std::str::from_utf8(profile).ok().and_then(|p| arc::parse(sidebar, routing, p));
    imported.map_or_else(String::new, |imported| {
        serde_json::to_string(&imported).expect("the import is plain data")
    })
}

/// What a click led to, as the host saw it: the element the click went down on (`None`: no
/// click measured), how long ago, the page's URL and the URL it opens or downloads, and the
/// registrable site (`net::registry_controlled_domains`) of each URL the rules ask about (the
/// two and the click's link; a URL missing or `null` has none).
#[derive(serde::Deserialize)]
struct Guard {
    click: Option<click_guard::Click>,
    age: u64,
    from: String,
    to: String,
    sites: std::collections::BTreeMap<String, Option<String>>,
}

impl Guard {
    fn parse(json: &[u8]) -> Option<Self> {
        serde_json::from_slice(json).map(integral).ok().and_then(|v| serde_json::from_value(v).ok())
    }

    fn site(&self, url: &str) -> Option<String> {
        self.sites.get(url).cloned().flatten()
    }
}

/// A plain unit variant as its name.
fn word(value: impl serde::Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn guard_opened(guard: &[u8]) -> String {
    let Some(g) = Guard::parse(guard) else {
        return String::new();
    };
    click_guard::opened(|u| g.site(u), g.click.as_ref(), g.age, &g.from, &g.to).map_or_else(String::new, word)
}

fn guard_download(guard: &[u8], decision: &[u8], before: bool) -> String {
    let g = Guard::parse(guard);
    let decision = serde_json::from_slice(&[b"\"", decision, b"\""].concat()).ok();
    let aimed = g.is_some_and(|g| click_guard::aimed(g.click.as_ref(), g.age));
    word(click_guard::download(decision, aimed, before))
}

fn guard_rule_json() -> String {
    serde_json::json!({"opacity": click_guard::UNSEEN_OPACITY, "cover": click_guard::OVERLAY_COVER}).to_string()
}

fn shot_file_name(title: &[u8], stamp: &[u8]) -> String {
    let stamp = serde_json::from_slice(stamp).map(integral).ok().and_then(|v| serde_json::from_value(v).ok());
    stamp.map_or_else(String::new, |at| shot::file_name(&String::from_utf8_lossy(title), at))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn media_classify(
    url: &[u8],
    mime: &[u8],
    status: i32,
    length: i64,
    range: &[u8],
    accepts: bool,
    min_bytes: u64,
) -> String {
    let (Ok(url), Ok(mime), Ok(range)) =
        (std::str::from_utf8(url), std::str::from_utf8(mime), std::str::from_utf8(range))
    else {
        return String::new();
    };
    let response = detect::Response {
        url,
        mime,
        status,
        content_length: u64::try_from(length).ok(),
        content_range: range,
        accepts_ranges: accepts,
    };
    detect::classify(&response, min_bytes).map_or_else(String::new, |c| {
        serde_json::to_string(&c).expect("a candidate is plain data")
    })
}

/// A tab as the host describes it for `media_worker_tab`.
#[derive(serde::Deserialize)]
struct LiveTab {
    tab: u64,
    container: String,
    origin: String,
    last_active_ms: i64,
}

fn media_worker_tab(initiator: &[u8], container: &[u8], tabs: &[u8]) -> i64 {
    // through integral(), as every other typed parse here: the host's last_active_ms is a double
    let tabs: Vec<LiveTab> = serde_json::from_slice(tabs)
        .map(integral)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let live: Vec<detect::LiveTab> = tabs
        .iter()
        .map(|t| detect::LiveTab {
            tab: TabId(t.tab),
            container: ContainerId(t.container.clone()),
            origin: &t.origin,
            last_active_ms: t.last_active_ms,
        })
        .collect();
    let found = detect::worker_tab(&text(initiator), &ContainerId(text(container)), &live);
    found.map_or(-1, |t| i64::try_from(t.0).unwrap_or(-1))
}

/// Runs `parse` with the host's resolver as far as `resolved` (`[[base, reference, url or null]]`)
/// answers it: the result as JSON, or `{"need": [[base, reference], ..]}` for the pairs it asked
/// about that the host has not resolved yet (it resolves them with GURL::Resolve and calls again;
/// a reference resolved against one resolved before needs a round of its own). Parsing is pure,
/// so a second run with more answers is the same run.
fn resolving<T: Serialize>(resolved: &[u8], parse: impl FnOnce(media::Resolve) -> T) -> String {
    let table: Vec<(String, String, Option<String>)> =
        serde_json::from_slice(resolved).unwrap_or_default();
    let table: HashMap<(String, String), Option<String>> =
        table.into_iter().map(|(base, r, url)| ((base, r), url)).collect();
    let need = RefCell::new(BTreeSet::new());
    let resolve = |base: &str, reference: &str| {
        let key = (base.to_owned(), reference.to_owned());
        match table.get(&key) {
            Some(url) => url.clone(),
            None => {
                need.borrow_mut().insert(key);
                None
            }
        }
    };
    let out = parse(&resolve);
    let need = need.into_inner();
    match need.is_empty() {
        true => serde_json::to_string(&out),
        false => serde_json::to_string(&serde_json::json!({ "need": need })),
    }
    .expect("the parse is plain data")
}

fn media_parse(kind: &[u8], text_bytes: &[u8], base: &[u8], resolved: &[u8]) -> String {
    let (body, base) = (text(text_bytes), text(base));
    match kind {
        b"Hls" => resolving(resolved, |r| {
            hls::variants(&body, &base, r).map(|variants| Resolution { variants, title: None, note: None })
        }),
        b"Dash" => resolving(resolved, |r| dash::variants(&body, &base, r)),
        b"HlsMedia" => resolving(resolved, |r| hls::parse_media(&body, &base, r)),
        b"YouTube" => resolving(resolved, |_| youtube::parse_player(&body)),
        _ => String::new(),
    }
}

fn media_probe(resolution: &[u8], text_bytes: &[u8], url: &[u8], resolved: &[u8]) -> String {
    // integral() too: a Resolution round-tripped through base::Value returns whole doubles
    let Some(resolution) = serde_json::from_slice(resolution)
        .map(integral)
        .ok()
        .and_then(|v| serde_json::from_value::<Resolution>(v).ok())
    else {
        return String::new();
    };
    let (body, url) = (text(text_bytes), text(url));
    resolving(resolved, |r| match hls::parse_media(&body, &url, r) {
        Err(media::Refusal::Protected) => Err(media::Refusal::Protected),
        // The playlist shows whether the segments are MPEG-TS or fragmented MP4.
        Ok(plan) => Ok(Resolution {
            variants: hls::with_container(resolution.variants, plan.container),
            ..resolution
        }),
        Err(_) => Ok(resolution),
    })
}

fn media_youtube_request(url: &[u8]) -> String {
    youtube::video_id(&text(url)).map_or_else(String::new, |id| {
        let (body, headers) = youtube::player_request(&id);
        let request = serde_json::json!({ "url": youtube::PLAYER_URL, "body": body, "headers": headers });
        request.to_string()
    })
}

fn media_looks_encrypted(bytes: &[u8]) -> bool {
    media::looks_encrypted(bytes)
}

fn media_merge_webvtt(text_bytes: &[u8]) -> String {
    subtitle::merge_webvtt(&text(text_bytes))
}

fn media_qualities_json() -> String {
    serde_json::to_string(&media::select::QUALITY_WORDS).expect("words are plain data")
}

/// `base::Value` has no 64-bit integers, so C++ sends large ones (times in ms) as doubles: a whole
/// double is an integer again.
fn integral(value: Value) -> Value {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => Value::Number(Number::from(f as i64)),
            _ => Value::Number(n),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(integral).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, integral(v))).collect()),
        other => other,
    }
}

impl Store {
    fn load(&mut self, saved: &[u8]) -> bool {
        State::load(saved).map(|state| self.0 = state).is_ok()
    }

    fn reduce(&mut self, action: &[u8]) -> String {
        let action = serde_json::from_slice(action).map(integral).and_then(serde_json::from_value::<Action>);
        match action {
            Ok(action) => serde_json::to_string(&wubble_core::reduce(&mut self.0, action)),
            Err(_) => Ok("null".into()),
        }
        .expect("effects are plain data")
    }

    fn state_json(&self) -> String {
        let mut state = serde_json::to_value(&self.0).expect("the state is plain data");
        // Each row's marks (`State::marks`), with what a press on its sound badge does.
        let marks = self.0.marks().into_iter().map(|(row, m)| {
            let label = m.sound.map(tabmarks::Sound::press_label);
            (row.0.to_string(), serde_json::json!({ "agent": m.agent, "sound": m.sound, "label": label }))
        });
        state["marks"] = Value::Object(marks.collect());
        // Each tab's Space and whether it never sleeps (`State::sleeps`), for the Task manager's page.
        let sleeps = self.0.sleeps().into_iter().map(|(tab, (space, never))| {
            (tab.0.to_string(), serde_json::json!({ "space": space.0, "never": never }))
        });
        state["sleeps"] = Value::Object(sleeps.collect());
        // Uncapped by time and one stamp per row: not worth every publish. The count still changes
        // the state, so a page showing the list hears it changed.
        state["saved"]["archived"] = self.0.saved.archived.len().into();
        if let Some(archive) = state["saved"]["archive"].as_object_mut() {
            archive.remove("visited");
        }
        state.to_string()
    }

    fn archived_json(&self) -> String {
        serde_json::to_string(&self.0.saved.archived).expect("the archive is plain data")
    }

    fn saved_json(&self) -> String {
        self.0.save()
    }

    fn page_theme(&self, url: &[u8]) -> String {
        let url = String::from_utf8_lossy(url);
        word(wubble_core::pagetools::theme_of(&self.0, &url))
    }

    fn page_scheme(&self) -> String {
        word(self.0.saved.appearance.scheme)
    }

    fn next_deadline(&self) -> i64 {
        self.0.next_deadline().map_or(-1, |at| at.min(i64::MAX as u64) as i64)
    }
}
