//! The updater: Settings > Updates and its toasts. Two things tell the store about a newer
//! Wubble, both through one lifecycle ([`Status`], changed only by [`transition`]):
//!
//! - The check: with Settings' switch on (off by default: nothing phones home), when Wubble opens
//!   (at most once per [`EVERY_MS`]) and on "Check now", one GET of the channel's manifest on
//!   GitHub Releases ([`manifest_url`]). A newer release for this platform is offered ("Get it":
//!   its release page). Nothing is downloaded or installed: the manifest only says that a release
//!   exists, so no signature is checked (the archive's own, 0.6.6's minisign, comes with the
//!   package that installs it).
//! - The program on disk: when a package manager has put another `wubble` where this one runs
//!   from, the host says so ([`Event::Installed`]) and the store offers "Restart to update"
//!   (Chrome's relaunch: the session comes back). Local, so no switch.
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble-core/src/update.rs` and `update/manifest.rs`,
//! the owner's own: the channels, the policy, the manifest's schema 1 and its rules, the toast) and,
//! through it, from Zed's `auto_update` (GPL-3.0: poll on start, a status shown in the UI, "restart
//! to update") and Tauri's updater manifest (MIT OR Apache-2.0); the version order is SemVer 2.0.0's
//! precedence (semver.org, CC BY 3.0), as the `semver` crate 0.6.6 used implements it. No code copied
//! from the last three.

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::action::{Action, Effect, OpenMode, Transition};
use crate::notices::{self, ToastButton};
use crate::state::{State, WindowId};

/// The rolling release holding the channel manifests (`<channel>.json`).
pub const MANIFEST_BASE: &str = "https://github.com/xuckless/wubble/releases/download/updates/";
/// A release's page, before its version.
pub const RELEASE_PAGE: &str = "https://github.com/xuckless/wubble/releases/tag/v";
/// The manifest schema this build reads; a manifest of another is unreadable.
pub const SCHEMA: u64 = 1;
/// The largest manifest the host reads, bytes.
pub const MAX_MANIFEST: usize = 64 * 1024;
/// The check on open asks at most this often (ms).
pub const EVERY_MS: u64 = 6 * 3600 * 1000;

/// This build's platform id, as the manifest spells it.
pub const PLATFORM: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x86_64")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("macos-aarch64")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("macos-x86_64")
} else {
    None
};

/// This build's version: the workspace's (`[workspace.package]` in Cargo.toml; GN gets it from
/// `engine/apply.sh`).
pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the workspace version is a version")
}

/// The manifest this build follows: a pre-release follows `preview`, a release `stable`.
pub fn manifest_url(current: &Version) -> String {
    let channel = if current.pre.is_empty() {
        "stable"
    } else {
        "preview"
    };
    format!("{MANIFEST_BASE}{channel}.json")
}

/// Settings > Updates, saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePrefs {
    /// Check when Wubble opens, and let "Check now" ask: off by default.
    pub check: bool,
    /// When the check on open last asked (unix ms; 0: never).
    pub last_check: u64,
}

/// Why a check found nothing to offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// No answer: offline, or not a success.
    Unreachable,
    /// An answer that is not a manifest of [`SCHEMA`].
    Unreadable,
    /// A newer release, but none built for this platform.
    NoBuild,
}

/// The updater in this run (the session's: it starts `Idle` each time Wubble opens).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum Status {
    /// Not checked since Wubble opened.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// A newer release is out.
    Available {
        version: String,
    },
    Failed {
        why: Failure,
    },
    /// Another program is on disk where this one runs from: a restart runs it. Nothing moves on
    /// from here.
    Ready,
}

/// What reaches the lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Wubble opened at `now` (unix ms): `on` is the switch, `last` the last check on open.
    Opened { on: bool, last: u64, now: u64 },
    /// Settings' "Check now", `on` the switch.
    CheckNow { on: bool },
    /// The switch went off: a check on its way is forgotten.
    Off,
    /// The manifest's text, or none when it could not be fetched.
    Answer(Option<String>),
    /// The program on disk is another than the one running.
    Installed,
    /// "Get it" (a toast's or Settings').
    Get,
    /// "Restart" (a toast's or Settings').
    Restart,
}

/// What a transition asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// GET the manifest at this URL (`Effect::FetchUpdates`).
    Fetch(String),
    /// The check on open asked at this time (unix ms): `UpdatePrefs::last_check`.
    Record(u64),
    /// Toast: this version is out ("Get it").
    ToastAvailable(String),
    /// Toast: restart to update ("Restart").
    ToastReady,
    /// Open this release's page.
    Open(String),
    /// Restart into the program on disk (`Effect::Relaunch`).
    Relaunch,
}

/// Every transition is an arm here, in order; a new behaviour is a new arm (or a new state),
/// never a check before the match.
pub fn transition(
    status: Status,
    event: Event,
    current: &Version,
    platform: Option<&str>,
) -> (Status, Vec<Out>) {
    let check = || (Status::Checking, vec![Out::Fetch(manifest_url(current))]);
    match (status, event) {
        (Status::Ready, Event::Restart) => (Status::Ready, vec![Out::Relaunch]),
        // the program on disk wins over anything a check found
        (Status::Ready, _) => (Status::Ready, vec![]),
        (_, Event::Installed) => (Status::Ready, vec![Out::ToastReady]),
        (Status::Idle, Event::Opened { on, last, now }) if on && due(last, now) => {
            let (status, mut out) = check();
            out.push(Out::Record(now));
            (status, out)
        }
        (
            Status::Idle | Status::UpToDate | Status::Available { .. } | Status::Failed { .. },
            Event::CheckNow { on: true },
        ) => check(),
        (Status::Checking, Event::Off) => (Status::Idle, vec![]),
        (Status::Checking, Event::Answer(None)) => (
            Status::Failed {
                why: Failure::Unreachable,
            },
            vec![],
        ),
        (Status::Checking, Event::Answer(Some(body))) => match judge(&body, current, platform) {
            Ok(Some(v)) => {
                let version = v.to_string();
                (
                    Status::Available {
                        version: version.clone(),
                    },
                    vec![Out::ToastAvailable(version)],
                )
            }
            Ok(None) => (Status::UpToDate, vec![]),
            Err(why) => (Status::Failed { why }, vec![]),
        },
        (Status::Available { version }, Event::Get) => {
            let page = format!("{RELEASE_PAGE}{version}");
            (Status::Available { version }, vec![Out::Open(page)])
        }
        // the switch off, a second check while one runs, a late answer, Opened again, "Get it"
        // with nothing found, "Restart" with nothing installed: nothing changes
        (s, _) => (s, vec![]),
    }
}

/// Whether the check on open is due: never asked, the clock went back, or [`EVERY_MS`] passed.
pub fn due(last: u64, now: u64) -> bool {
    last == 0 || now < last || now - last >= EVERY_MS
}

/// What a manifest offers this build: `None` when its version is not newer than `current` or is
/// a pre-release while `current` is not; a newer one without this platform's build is
/// [`Failure::NoBuild`]. Only the schema, the version and the platforms' names are read.
pub fn judge(
    body: &str,
    current: &Version,
    platform: Option<&str>,
) -> Result<Option<Version>, Failure> {
    let v: Value = serde_json::from_str(body).map_err(|_| Failure::Unreadable)?;
    if v.get("schema").and_then(Value::as_u64) != Some(SCHEMA) {
        return Err(Failure::Unreadable);
    }
    let version = v
        .get("version")
        .and_then(Value::as_str)
        .and_then(Version::parse)
        .ok_or(Failure::Unreadable)?;
    let platforms = v
        .get("platforms")
        .and_then(Value::as_object)
        .ok_or(Failure::Unreadable)?;
    let preview = !current.pre.is_empty();
    if version <= *current || (!preview && !version.pre.is_empty()) {
        return Ok(None);
    }
    match platform {
        Some(p) if platforms.contains_key(p) => Ok(Some(version)),
        _ => Err(Failure::NoBuild),
    }
}

/// A SemVer 2.0.0 version (build metadata dropped: it has no precedence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The pre-release identifiers; empty for a release.
    pub pre: Vec<Ident>,
}

/// A pre-release identifier: numeric ones order below alphanumeric ones (the variants' order).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ident {
    Num(u64),
    Alnum(String),
}

impl Version {
    /// `MAJOR.MINOR.PATCH[-PRE][+BUILD]`, or `None`. Identifiers are SemVer's (ASCII letters,
    /// digits and `-`), so a version is safe in a URL.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.split_once('+').map_or(text, |(v, _)| v);
        let (core, pre) = text
            .split_once('-')
            .map_or((text, None), |(c, p)| (c, Some(p)));
        let number = |s: &str| -> Option<u64> {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse().ok())
                .flatten()
        };
        let mut parts = core.split('.');
        let (major, minor, patch) = (
            number(parts.next()?)?,
            number(parts.next()?)?,
            number(parts.next()?)?,
        );
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|id| {
                    let ok = !id.is_empty()
                        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
                    ok.then(|| number(id).map_or_else(|| Ident::Alnum(id.into()), Ident::Num))
                })
                .collect::<Option<_>>()?,
        };
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let core = |v: &Version| (v.major, v.minor, v.patch);
        core(self)
            .cmp(&core(other))
            // a release is above its pre-releases
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (n, id) in self.pre.iter().enumerate() {
            f.write_str(if n == 0 { "-" } else { "." })?;
            match id {
                Ident::Num(n) => write!(f, "{n}")?,
                Ident::Alnum(s) => f.write_str(s)?,
            }
        }
        Ok(())
    }
}

/// The toasts' words and buttons (0.6.6's `ready_text` and `RESTART_ACTION`).
pub fn available_text(version: &str) -> String {
    format!("Wubble {version} is out")
}
pub const READY_TEXT: &str = "A new Wubble is installed: restart to update";
pub const GET_LABEL: &str = "Get it";
pub const RESTART_LABEL: &str = "Restart";

/// The window a toast shows in: the one showing the last focused window's space, else the first.
fn toast_window(state: &State) -> Option<WindowId> {
    let windows = &state.session.windows;
    let last = state.saved.last_space;
    let shown = windows.iter().find(|(_, s)| **s == last).map(|(w, _)| *w);
    shown.or_else(|| windows.keys().next().copied())
}

/// The updater's actions; what follows (the release page's `Open`), if anything.
pub(crate) fn apply(state: &mut State, action: Action, fx: &mut Vec<Effect>) -> Option<Action> {
    let prefs = state.saved.update;
    let (event, now) = match action {
        Action::UpdateOpened { wall } => (
            Event::Opened {
                on: prefs.check,
                last: prefs.last_check,
                now: wall,
            },
            0,
        ),
        Action::SetUpdates { on } => {
            state.saved.update.check = on;
            // turning it on asks nothing until Wubble opens or "Check now"
            if on {
                return None;
            }
            (Event::Off, 0)
        }
        Action::CheckUpdates => (Event::CheckNow { on: prefs.check }, 0),
        Action::UpdateManifest { body, now } => (Event::Answer(body), now),
        Action::UpdateInstalled { now } => (Event::Installed, now),
        Action::GetUpdate => (Event::Get, 0),
        Action::RestartToUpdate => (Event::Restart, 0),
        _ => return None,
    };
    let status = std::mem::take(&mut state.session.update);
    let (status, out) = transition(status, event, &current(), PLATFORM);
    state.session.update = status;
    let mut then = None;
    for out in out {
        match out {
            Out::Fetch(url) => fx.push(Effect::FetchUpdates { url }),
            Out::Record(at) => state.saved.update.last_check = at,
            Out::Relaunch => fx.push(Effect::Relaunch),
            Out::Open(url) => {
                then = toast_window(state).map(|window| Action::Open {
                    window,
                    url,
                    mode: OpenMode::NewTab,
                    transition: Transition::Auto,
                })
            }
            Out::ToastAvailable(version) => {
                if let Some(window) = toast_window(state) {
                    let button = ToastButton {
                        label: GET_LABEL.into(),
                        then: Box::new(Action::GetUpdate),
                    };
                    let text = available_text(&version);
                    notices::toast(state, window, text, Some(button), false, now, fx);
                }
            }
            Out::ToastReady => {
                if let Some(window) = toast_window(state) {
                    let button = ToastButton {
                        label: RESTART_LABEL.into(),
                        then: Box::new(Action::RestartToUpdate),
                    };
                    notices::toast(
                        state,
                        window,
                        READY_TEXT.into(),
                        Some(button),
                        false,
                        now,
                        fx,
                    );
                }
            }
        }
    }
    then
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).expect(text)
    }

    fn manifest(version: &str, platforms: &[&str]) -> String {
        let platforms: serde_json::Map<String, Value> = platforms
            .iter()
            .map(|p| {
                (
                    (*p).to_owned(),
                    serde_json::json!({"url": "https://x", "size": 1}),
                )
            })
            .collect();
        serde_json::json!({"schema": 1, "version": version, "platforms": platforms}).to_string()
    }

    const LINUX: Option<&str> = Some("linux-x86_64");
    const STABLE: &str = "https://github.com/xuckless/wubble/releases/download/updates/stable.json";

    #[test]
    fn versions_parse_print_and_order_as_semver() {
        // SemVer 2.0.0's own precedence example, lowest first
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "2.0.0",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        let cases: [(&str, Option<&str>); 12] = [
            ("0.6.6", Some("0.6.6")),
            ("0.1.0-preview.10", Some("0.1.0-preview.10")),
            ("1.2.3+build.5", Some("1.2.3")),
            ("1.2.3-rc.1+sha", Some("1.2.3-rc.1")),
            ("1.2", None),
            ("1.2.3.4", None),
            ("1.2.x", None),
            ("", None),
            ("1.2.3-", None),
            ("1.2.3-a..b", None),
            ("1.2.3-a/b", None),
            ("-1.2.3", None),
        ];
        for (text, printed) in cases {
            let parsed = Version::parse(text).map(|v| v.to_string());
            assert_eq!(parsed.as_deref(), printed, "{text:?}");
        }
        assert_eq!(
            v("1.2.3+a"),
            v("1.2.3+b"),
            "build metadata has no precedence"
        );
    }

    #[test]
    fn a_build_follows_its_own_channel() {
        assert_eq!(manifest_url(&v("0.6.6")), STABLE);
        assert!(manifest_url(&v("0.7.0-preview.1")).ends_with("/updates/preview.json"));
    }

    #[test]
    fn the_check_on_open_is_due_every_six_hours() {
        let cases = [
            ("never asked", 0, 5, true),
            ("just asked", 1_000, 1_000, false),
            ("almost due", 1_000, 1_000 + EVERY_MS - 1, false),
            ("due", 1_000, 1_000 + EVERY_MS, true),
            ("the clock went back", 1_000, 999, true),
        ];
        for (name, last, now, expected) in cases {
            assert_eq!(due(last, now), expected, "{name}");
        }
    }

    #[test]
    fn a_manifest_is_judged_by_version_channel_and_platform() {
        let all = ["linux-x86_64", "macos-aarch64"];
        type Judged = Result<Option<&'static str>, Failure>;
        let cases: [(&str, String, &str, Option<&str>, Judged); 13] = [
            (
                "newer",
                manifest("0.7.0", &all),
                "0.6.6",
                LINUX,
                Ok(Some("0.7.0")),
            ),
            (
                "the same",
                manifest("0.6.6", &all),
                "0.6.6",
                LINUX,
                Ok(None),
            ),
            ("older", manifest("0.6.5", &all), "0.6.6", LINUX, Ok(None)),
            (
                "a preview on stable",
                manifest("0.7.0-preview.1", &all),
                "0.6.6",
                LINUX,
                Ok(None),
            ),
            (
                "a preview on preview",
                manifest("0.7.0-preview.2", &all),
                "0.7.0-preview.1",
                LINUX,
                Ok(Some("0.7.0-preview.2")),
            ),
            (
                "a release on preview",
                manifest("0.7.0", &all),
                "0.7.0-preview.9",
                LINUX,
                Ok(Some("0.7.0")),
            ),
            (
                "no build here",
                manifest("0.7.0", &["macos-aarch64"]),
                "0.6.6",
                LINUX,
                Err(Failure::NoBuild),
            ),
            (
                "no platform id",
                manifest("0.7.0", &all),
                "0.6.6",
                None,
                Err(Failure::NoBuild),
            ),
            (
                "not newer, no build here",
                manifest("0.6.6", &[]),
                "0.6.6",
                LINUX,
                Ok(None),
            ),
            (
                "not JSON",
                "<html>".into(),
                "0.6.6",
                LINUX,
                Err(Failure::Unreadable),
            ),
            (
                "another schema",
                r#"{"schema":2,"version":"9.0.0","platforms":{}}"#.into(),
                "0.6.6",
                LINUX,
                Err(Failure::Unreadable),
            ),
            (
                "a bad version",
                r#"{"schema":1,"version":"nine","platforms":{}}"#.into(),
                "0.6.6",
                LINUX,
                Err(Failure::Unreadable),
            ),
            (
                "no platforms",
                r#"{"schema":1,"version":"0.7.0"}"#.into(),
                "0.6.6",
                LINUX,
                Err(Failure::Unreadable),
            ),
        ];
        for (name, body, current, platform, expected) in cases {
            let got = judge(&body, &v(current), platform).map(|o| o.map(|v| v.to_string()));
            assert_eq!(got, expected.map(|o| o.map(String::from)), "{name}");
        }
    }

    #[test]
    fn every_transition() {
        use Event as E;
        use Status as S;
        let current = v("0.6.6");
        let available = || S::Available {
            version: "0.7.0".into(),
        };
        let failed = |why| S::Failed { why };
        let fetch = || Out::Fetch(STABLE.into());
        let newer = || E::Answer(Some(manifest("0.7.0", &["linux-x86_64"])));
        let opened = |on, last, now| E::Opened { on, last, now };
        let page = "https://github.com/xuckless/wubble/releases/tag/v0.7.0";
        let cases: Vec<(&str, S, E, S, Vec<Out>)> = vec![
            (
                "open, on and due",
                S::Idle,
                opened(true, 0, 9),
                S::Checking,
                vec![fetch(), Out::Record(9)],
            ),
            ("open, off", S::Idle, opened(false, 0, 9), S::Idle, vec![]),
            (
                "open, not due",
                S::Idle,
                opened(true, 9, 10),
                S::Idle,
                vec![],
            ),
            (
                "open again",
                S::UpToDate,
                opened(true, 0, 9),
                S::UpToDate,
                vec![],
            ),
            (
                "check now",
                S::Idle,
                E::CheckNow { on: true },
                S::Checking,
                vec![fetch()],
            ),
            (
                "check now, off",
                S::Idle,
                E::CheckNow { on: false },
                S::Idle,
                vec![],
            ),
            (
                "check again",
                S::UpToDate,
                E::CheckNow { on: true },
                S::Checking,
                vec![fetch()],
            ),
            (
                "check after a failure",
                failed(Failure::Unreachable),
                E::CheckNow { on: true },
                S::Checking,
                vec![fetch()],
            ),
            (
                "check after one found",
                available(),
                E::CheckNow { on: true },
                S::Checking,
                vec![fetch()],
            ),
            (
                "check while checking",
                S::Checking,
                E::CheckNow { on: true },
                S::Checking,
                vec![],
            ),
            (
                "found",
                S::Checking,
                newer(),
                available(),
                vec![Out::ToastAvailable("0.7.0".into())],
            ),
            (
                "up to date",
                S::Checking,
                E::Answer(Some(manifest("0.6.6", &[]))),
                S::UpToDate,
                vec![],
            ),
            (
                "unreachable",
                S::Checking,
                E::Answer(None),
                failed(Failure::Unreachable),
                vec![],
            ),
            (
                "unreadable",
                S::Checking,
                E::Answer(Some("{}".into())),
                failed(Failure::Unreadable),
                vec![],
            ),
            (
                "no build",
                S::Checking,
                E::Answer(Some(manifest("0.7.0", &[]))),
                failed(Failure::NoBuild),
                vec![],
            ),
            ("a late answer", S::Idle, newer(), S::Idle, vec![]),
            ("off while checking", S::Checking, E::Off, S::Idle, vec![]),
            (
                "off with one found",
                available(),
                E::Off,
                available(),
                vec![],
            ),
            (
                "get it",
                available(),
                E::Get,
                available(),
                vec![Out::Open(page.into())],
            ),
            (
                "get it, nothing found",
                S::UpToDate,
                E::Get,
                S::UpToDate,
                vec![],
            ),
            (
                "installed",
                S::Idle,
                E::Installed,
                S::Ready,
                vec![Out::ToastReady],
            ),
            (
                "installed while checking",
                S::Checking,
                E::Installed,
                S::Ready,
                vec![Out::ToastReady],
            ),
            (
                "installed with one found",
                available(),
                E::Installed,
                S::Ready,
                vec![Out::ToastReady],
            ),
            ("installed again", S::Ready, E::Installed, S::Ready, vec![]),
            (
                "restart",
                S::Ready,
                E::Restart,
                S::Ready,
                vec![Out::Relaunch],
            ),
            (
                "restart, nothing installed",
                available(),
                E::Restart,
                available(),
                vec![],
            ),
            (
                "ready stays: check now",
                S::Ready,
                E::CheckNow { on: true },
                S::Ready,
                vec![],
            ),
            (
                "ready stays: an answer",
                S::Ready,
                newer(),
                S::Ready,
                vec![],
            ),
        ];
        for (name, from, event, to, out) in cases {
            assert_eq!(
                transition(from, event, &current, LINUX),
                (to, out),
                "{name}"
            );
        }
    }
}
