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
use wubble_core::{Action, State, arc};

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
        /// Replaces the state with a saved document (`State::load`); false leaves it as it was.
        fn load(self: &mut Store, saved: &[u8]) -> bool;
        /// Runs one action; the effects as a JSON list, or `null` when the action does not parse.
        fn reduce(self: &mut Store, action: &[u8]) -> String;
        /// The whole state (saved and session), for the shell.
        fn state_json(self: &Store) -> String;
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
        serde_json::to_string(&self.0).expect("the state is plain data")
    }

    fn saved_json(&self) -> String {
        self.0.save()
    }

    fn next_deadline(&self) -> i64 {
        self.0.next_deadline().map_or(-1, |at| at.min(i64::MAX as u64) as i64)
    }
}
