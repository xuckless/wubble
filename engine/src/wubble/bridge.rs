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

use serde_json::{Number, Value};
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
        /// The attribution SponsorBlock's data licence asks for, beside its setting (`sponsor::ATTRIBUTION`).
        fn sponsor_attribution() -> String;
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

        /// The theme the page at `url` is shown as (`pagetools::theme_of`): `auto`, `dark` or
        /// `light`. Chromium asks as it computes a page's web preferences.
        fn page_theme(self: &Store, url: &[u8]) -> String;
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

fn sponsor_attribution() -> String {
    wubble_core::sponsor::ATTRIBUTION.to_owned()
}

fn arc_profiles(sidebar: &[u8]) -> String {
    serde_json::to_string(&arc::profiles(sidebar)).expect("names are plain data")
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

    fn next_deadline(&self) -> i64 {
        self.0.next_deadline().map_or(-1, |at| at.min(i64::MAX as u64) as i64)
    }
}
