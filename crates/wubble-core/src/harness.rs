//! The agent apps ("harnesses") on this computer and wubble's entry in their MCP configuration.
//! No MCP revision defines a way for an app to find a local server it was not configured with
//! (docs/research/mcp-server.md, "Being findable"): each app reads its own file. So turning
//! hosting on adds wubble's stdio entry (the `wubble-mcp` relay) to every app found here whose format was
//! verified from its documentation or source, and turning it off removes exactly the entries
//! wubble added; an app the owner took wubble out of stays out. An app whose format could not
//! be verified is never written: Settings offers its entry to copy.
//!
//! Pure: the host says which paths exist and hands the files' text in and out (a backup beside
//! each file before the first write, the file replaced whole and atomically). Edits keep the
//! rest of the text byte for byte (`jsonc`) and refuse a file that does not
//! parse.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::jsonc;

/// The name of wubble's entry in every app's server table.
pub const NAME: &str = "wubble";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// How an app's file holds its servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// A JSON or JSONC object at `path` holds the servers by name.
    Json {
        path: &'static [&'static str],
        entry: Entry,
    },
}

/// The shape of one server entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// `{"command": .., "args": [..]}`
    Plain,
    /// `{"type": "stdio", "command": .., "args": [..]}`
    Stdio,
    /// `{"command": .., "args": [..], "timeout": ms}`: Gemini CLI cuts a call at 10 minutes
    /// by default; an approval can take longer.
    PlainTimeout,
    /// opencode: `{"type": "local", "command": [command, args..]}`.
    OpenCode,
}

/// One app: where its user-level file is per OS (relative to the home directory; the first
/// that exists, else the first), what shows it is installed, and how its file is written
/// (`None`: not verified, never written).
#[derive(Debug)]
pub struct Harness {
    pub id: &'static str,
    pub name: &'static str,
    files: &'static [(Os, &'static str)],
    detect: &'static [(Os, &'static str)],
    pub format: Option<Format>,
}

/// One path, the same under the home directory on every OS (Windows: `%USERPROFILE%`).
macro_rules! both {
    ($p:expr) => {
        &[(Os::Linux, $p), (Os::Mac, $p), (Os::Windows, $p)]
    };
}

/// Windows' roaming application data (`%APPDATA%`), relative to the home directory: where Windows apps put what Linux
/// puts in `~/.config` and macOS in `Library/Application Support`. Redirected `%APPDATA%` folders are not followed.
macro_rules! roaming {
    ($p:literal) => {
        concat!("AppData/Roaming/", $p)
    };
}

/// Every app wubble knows, in the order Settings lists them. Sources: docs/research/mcp-server.md
/// "Being findable".
pub static HARNESSES: &[Harness] = &[
    Harness {
        id: "claude-code",
        name: "Claude Code",
        files: both!(".claude.json"),
        detect: both!(".claude.json"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Stdio,
        }),
    },
    Harness {
        id: "claude-desktop",
        name: "Claude (desktop app)",
        files: &[
            (Os::Linux, ".config/Claude/claude_desktop_config.json"),
            (
                Os::Mac,
                "Library/Application Support/Claude/claude_desktop_config.json",
            ),
            (Os::Windows, roaming!("Claude/claude_desktop_config.json")),
        ],
        detect: &[
            (Os::Linux, ".config/Claude"),
            (Os::Mac, "Library/Application Support/Claude"),
            (Os::Windows, roaming!("Claude")),
        ],
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "codex",
        name: "Codex",
        files: both!(".codex/config.toml"),
        detect: both!(".codex"),
        // Chromium vendors no TOML editor, so Codex is found and its entry offered, never written
        format: None,
    },
    Harness {
        id: "gemini-cli",
        name: "Gemini CLI",
        files: both!(".gemini/settings.json"),
        detect: both!(".gemini/settings.json"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::PlainTimeout,
        }),
    },
    Harness {
        id: "antigravity",
        name: "Antigravity",
        files: both!(".gemini/config/mcp_config.json"),
        detect: both!(".gemini/config"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "cursor",
        name: "Cursor",
        files: both!(".cursor/mcp.json"),
        detect: both!(".cursor"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Stdio,
        }),
    },
    Harness {
        id: "opencode",
        name: "opencode",
        files: &[
            (Os::Linux, ".config/opencode/opencode.jsonc"),
            (Os::Linux, ".config/opencode/opencode.json"),
            (Os::Mac, ".config/opencode/opencode.jsonc"),
            (Os::Mac, ".config/opencode/opencode.json"),
            // opencode keeps its XDG layout under the home directory on Windows too [u]
            (Os::Windows, ".config/opencode/opencode.jsonc"),
            (Os::Windows, ".config/opencode/opencode.json"),
        ],
        detect: both!(".config/opencode"),
        // `mcp.<name>`: what opencode 1.17 reads (tried: `mcp.servers.<name>`, which its newer
        // published schema shows, is refused there as a server named "servers")
        format: Some(Format::Json {
            path: &["mcp"],
            entry: Entry::OpenCode,
        }),
    },
    Harness {
        id: "zed",
        name: "Zed",
        files: &[
            (Os::Linux, ".config/zed/settings.json"),
            (Os::Mac, ".config/zed/settings.json"),
            (Os::Windows, roaming!("Zed/settings.json")),
        ],
        detect: &[
            (Os::Linux, ".config/zed"),
            (Os::Mac, ".config/zed"),
            (Os::Windows, roaming!("Zed")),
        ],
        format: Some(Format::Json {
            path: &["context_servers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "windsurf",
        name: "Windsurf (Devin Local)",
        files: &[(Os::Linux, ".config/devin/mcp_config.json")],
        detect: &[(Os::Linux, ".config/devin")],
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "kiro",
        name: "Kiro",
        files: both!(".kiro/settings/mcp.json"),
        detect: both!(".kiro"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "amp",
        name: "Amp",
        files: both!(".config/amp/settings.json"),
        detect: both!(".config/amp"),
        format: Some(Format::Json {
            path: &["amp.mcpServers"],
            entry: Entry::Plain,
        }),
    },
    Harness {
        id: "cline",
        name: "Cline (CLI)",
        files: both!(".cline/data/settings/cline_mcp_settings.json"),
        detect: both!(".cline"),
        format: Some(Format::Json {
            path: &["mcpServers"],
            entry: Entry::Plain,
        }),
    },
    // found, never written: the file's name or its entry's shape is not verified
    Harness {
        id: "vscode",
        name: "VS Code",
        files: &[
            (Os::Linux, ".config/Code/User/mcp.json"),
            (Os::Mac, "Library/Application Support/Code/User/mcp.json"),
            (Os::Windows, roaming!("Code/User/mcp.json")),
        ],
        detect: &[
            (Os::Linux, ".config/Code/User"),
            (Os::Mac, "Library/Application Support/Code/User"),
            (Os::Windows, roaming!("Code/User")),
        ],
        format: None,
    },
    Harness {
        id: "copilot-cli",
        name: "Copilot CLI",
        files: both!(".copilot/mcp-config.json"),
        detect: both!(".copilot"),
        format: None,
    },
    Harness {
        id: "goose",
        name: "Goose",
        files: &[
            (Os::Linux, ".config/goose/config.yaml"),
            (Os::Mac, ".config/goose/config.yaml"),
            (Os::Windows, roaming!("Block/goose/config/config.yaml")),
        ],
        detect: &[
            (Os::Linux, ".config/goose"),
            (Os::Mac, ".config/goose"),
            (Os::Windows, roaming!("Block/goose")),
        ],
        format: None,
    },
];

pub fn find(id: &str) -> Option<&'static Harness> {
    HARNESSES.iter().find(|h| h.id == id)
}

impl Harness {
    /// Whether it is installed, by a file or directory of its own (nothing is run).
    pub fn detected(&self, os: Os, home: &Path, exists: &dyn Fn(&Path) -> bool) -> bool {
        self.detect
            .iter()
            .any(|(o, p)| *o == os && exists(&home.join(p)))
    }

    /// Its user-level file: the first that exists, else the first it would make.
    pub fn file(&self, os: Os, home: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
        let mine: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|(o, _)| *o == os)
            .map(|(_, p)| home.join(p))
            .collect();
        mine.iter().find(|p| exists(p)).or(mine.first()).cloned()
    }

    /// Whether wubble writes to it.
    pub fn writable(&self) -> bool {
        self.format.is_some()
    }

    /// Its entry for `command` (`[wubble-mcp, ..]`), as it would be written ; for an app wubble does not write, the generic `mcpServers` entry to
    /// copy.
    pub fn entry(&self, command: &[String]) -> Value {
        let (exe, args) = command.split_first().map_or(("", &[][..]), |(e, a)| (e, a));
        match self.format {
            Some(Format::Json {
                entry: Entry::Stdio,
                ..
            }) => json!({"type": "stdio", "command": exe, "args": args}),
            Some(Format::Json {
                entry: Entry::PlainTimeout,
                ..
            }) => json!({"command": exe, "args": args, "timeout": APPROVAL_MS}),
            Some(Format::Json {
                entry: Entry::OpenCode,
                ..
            }) => json!({"type": "local", "command": command}),
            _ => json!({"command": exe, "args": args}),
        }
    }

    /// The text with wubble's entry added (unchanged when one is there); refused when the file
    /// does not parse or the app is not written.
    pub fn add(&self, text: &str, command: &[String]) -> Result<String, EditError> {
        let entry = self.entry(command);
        match self.format.ok_or(EditError::NotVerified)? {
            Format::Json { path, .. } => {
                jsonc::add(text, path, NAME, &entry).map_err(EditError::Parse)
            }
        }
    }

    /// The text with wubble's entry set to `command`'s, whatever was there before.
    pub fn put(&self, text: &str, command: &[String]) -> Result<String, EditError> {
        self.add(&self.remove(text)?, command)
    }

    /// The entry named wubble in the file, as JSON, if it has one.
    pub fn existing(&self, text: &str) -> Result<Option<Value>, EditError> {
        match self.format.ok_or(EditError::NotVerified)? {
            Format::Json { path, .. } => jsonc::get(text, path, NAME).map_err(EditError::Parse),
        }
    }

    /// The text without wubble's entry (unchanged when it has none).
    pub fn remove(&self, text: &str) -> Result<String, EditError> {
        match self.format.ok_or(EditError::NotVerified)? {
            Format::Json { path, .. } => jsonc::remove(text, path, NAME).map_err(EditError::Parse),
        }
    }

    /// Whether the file has an entry named wubble.
    pub fn has(&self, text: &str) -> Result<bool, EditError> {
        match self.format.ok_or(EditError::NotVerified)? {
            Format::Json { path, .. } => jsonc::has(text, path, NAME).map_err(EditError::Parse),
        }
    }
}

/// When wubble looks at an app's entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Moment {
    /// The owner turned hosting on, or pressed Add on the app: wubble may add itself.
    TurnOn,
    /// A start with hosting already on: wubble only keeps its own entries current.
    Resume,
    /// Hosting turned off, or Remove pressed: wubble's own entry goes.
    TurnOff,
}

/// What to do with one app's entry, and whether wubble owns it afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Plan {
    /// No entry: write wubble's.
    Write,
    /// An entry equal to wubble's: take it as wubble's, unchanged.
    Adopt,
    /// wubble's own entry, out of date (the binary or profile moved): write the current one.
    Refresh,
    /// An entry wubble did not write (or the owner changed): never touched.
    NotManaged,
    /// No entry and wubble may not add one now (the owner deleted it): left so.
    Absent,
    /// wubble's own entry: taken out.
    Remove,
}

impl Plan {
    /// Whether wubble owns the entry after the plan ran (records it as written).
    pub fn owned(self) -> bool {
        matches!(self, Plan::Write | Plan::Adopt | Plan::Refresh)
    }
}

/// Whether `entry` is the pre-reset (0.6.6) entry: the browser binary itself run with its `mcp`
/// subcommand, in either entry shape (`{"command": .., "args": ..}` or opencode's
/// `{"command": [..]}`). That subcommand no longer exists (the relay is its own binary), so such
/// an entry can only be one the old wubble wrote; migrating it is the only way those apps heal.
fn legacy(entry: &Value) -> bool {
    let (exe, args): (Option<&str>, Vec<&str>) = match entry.get("command") {
        Some(Value::String(exe)) => (
            Some(exe),
            entry
                .get("args")
                .and_then(Value::as_array)
                .map_or(vec![], |a| a.iter().filter_map(Value::as_str).collect()),
        ),
        Some(Value::Array(cmd)) => (
            cmd.first().and_then(Value::as_str),
            cmd.iter().skip(1).filter_map(Value::as_str).collect(),
        ),
        _ => (None, vec![]),
    };
    let name = exe.map_or("", |e| e.rsplit(['/', '\\']).next().unwrap_or(e));
    matches!(name, "wubble" | "Wubble" | "wubble.exe" | "chrome.exe")
        && args == ["mcp"]
        && entry.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "command" | "args" | "type" | "timeout" | "enabled"
                )
            })
        })
}

/// The ownership rule: wubble owns an entry only if it wrote it (`recorded`, what it wrote last)
/// or found exactly what it would write — plus the pre-reset entry ([`legacy`]), which the old
/// wubble wrote and this build never recorded; it rewrites only entries it owns, removes only one
/// that is still what it wrote, and never adds one back on a start after the owner deleted it.
pub fn plan(
    moment: Moment,
    existing: Option<&Value>,
    recorded: Option<&Value>,
    wanted: &Value,
) -> Plan {
    match (moment, existing) {
        (Moment::TurnOff, Some(e)) if recorded == Some(e) => Plan::Remove,
        (Moment::TurnOff, Some(_)) => Plan::NotManaged,
        (Moment::TurnOff | Moment::Resume, None) => Plan::Absent,
        (Moment::TurnOn, None) => Plan::Write,
        (_, Some(e)) if e == wanted => Plan::Adopt,
        (_, Some(e)) if recorded == Some(e) => Plan::Refresh,
        (Moment::TurnOn | Moment::Resume, Some(e)) if legacy(e) => Plan::Refresh,
        (_, Some(_)) => Plan::NotManaged,
    }
}

/// A tool-call timeout long enough for the owner to answer the approval sheet: an hour.
const APPROVAL_MS: u64 = 3_600_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The file does not parse: left alone, with why.
    Parse(jsonc::ParseError),
    /// The app's format is not verified: wubble never writes it.
    NotVerified,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::Parse(e) => write!(f, "its file does not parse ({e}): left as it is"),
            EditError::NotVerified => f.write_str("its configuration format is not verified"),
        }
    }
}

/// Where a backup of `file` goes before wubble's first write to it.
pub fn backup_of(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".wubble-backup");
    file.with_file_name(name)
}

/// The generic entry, as JSON a person pastes into any app's `mcpServers`.
pub fn generic_entry(command: &[String]) -> String {
    let (exe, args) = command.split_first().map_or(("", &[][..]), |(e, a)| (e, a));
    let v = json!({ NAME: {"command": exe, "args": args} });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// The command line as a shell would take it.
pub fn shell_line(command: &[String]) -> String {
    command
        .iter()
        .map(|a| {
            if !a.is_empty()
                && a.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/._-+=:@".contains(c))
            {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Which apps hosting adds wubble to: found here, written by wubble, not opted out.
pub fn targets(found: &[&'static Harness], opted_out: &[String]) -> Vec<&'static Harness> {
    found
        .iter()
        .copied()
        .filter(|h| h.writable() && !opted_out.iter().any(|o| o == h.id))
        .collect()
}

/// What one app's file needs at `moment`, and the text it becomes.
#[derive(Debug, PartialEq, Serialize)]
pub struct Step {
    pub plan: Plan,
    /// Whether wubble owns the entry afterwards (the host records `wanted`, or forgets the app).
    pub owned: bool,
    /// The entry wubble would write.
    pub wanted: Value,
    /// The file's new text; `None`: nothing to write.
    pub after: Option<String>,
    /// The file as read had no entry of wubble's: the host saves it beside the file before it
    /// writes (never over an older backup).
    pub backup: bool,
}

/// `text` (`None`: no file) of `h` at `moment`, by the ownership rule (`plan`); `recorded` is
/// what wubble last wrote there.
pub fn step(
    h: &Harness,
    moment: Moment,
    text: Option<&str>,
    command: &[String],
    recorded: Option<&Value>,
) -> Result<Step, EditError> {
    let body = text.unwrap_or("");
    let existing = h.existing(body)?;
    let wanted = h.entry(command);
    let plan = plan(moment, existing.as_ref(), recorded, &wanted);
    let after = match plan {
        Plan::Write => Some(h.add(body, command)?),
        Plan::Refresh => Some(h.put(body, command)?),
        Plan::Remove => Some(h.remove(body)?),
        Plan::Adopt | Plan::NotManaged | Plan::Absent => None,
    }
    .filter(|after| after != body);
    Ok(Step {
        plan,
        owned: plan.owned(),
        wanted,
        backup: after.is_some() && existing.is_none(),
        after,
    })
}

/// The host's questions about agent apps, JSON in and out (the bridge): `{"op": "apps"}` lists
/// the table for this OS (`id`, `name`, `writable`, `detect` and `files`, relative to the home
/// directory); `{"op": "peek", "id", "text"}` reads wubble's entry out of a file (`entry`, or
/// `error`); `{"op": "step", "id", "moment", "text", "command", "recorded"}` is [`step`]
/// (`step`, or `error`). `text` is `null` for no file.
pub fn request(req: &Value) -> Value {
    let os = Os::current();
    let at = |list: &[(Os, &'static str)]| -> Vec<&'static str> {
        list.iter()
            .filter(|(o, _)| *o == os)
            .map(|(_, p)| *p)
            .collect()
    };
    let text = req.get("text").and_then(Value::as_str);
    let command: Vec<String> = req
        .get("command")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    let app = req.get("id").and_then(Value::as_str).and_then(find);
    let fail = |e: String| json!({"error": e});
    match (req.get("op").and_then(Value::as_str), app) {
        (Some("apps"), _) => Value::Array(
            HARNESSES
                .iter()
                .map(|h| {
                    json!({"id": h.id, "name": h.name, "writable": h.writable(),
                        "detect": at(h.detect), "files": at(h.files)})
                })
                .collect(),
        ),
        (Some("peek"), Some(h)) => match h.existing(text.unwrap_or("")) {
            Ok(entry) => json!({"entry": entry}),
            Err(e) => fail(e.to_string()),
        },
        (Some("step"), Some(h)) => {
            let Ok(moment) = serde_json::from_value(req["moment"].clone()) else {
                return fail("no such moment".into());
            };
            let recorded = req.get("recorded").filter(|v| !v.is_null());
            match step(h, moment, text, &command, recorded) {
                Ok(step) => json!({"step": step}),
                Err(e) => fail(e.to_string()),
            }
        }
        _ => fail("no such request".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> Vec<String> {
        vec!["/opt/wubble/wubble-mcp".into()]
    }

    /// Fixture files as each app writes them, with keys and comments wubble must keep.
    fn fixture(id: &str) -> &'static str {
        match id {
            "claude-code" => {
                "{\n  \"numStartups\": 12,\n  \"projects\": {\n    \"/home/u/x\": {\n      \"mcpServers\": {}\n    }\n  },\n  \"mcpServers\": {\n    \"git\": {\n      \"type\": \"stdio\",\n      \"command\": \"git-mcp\",\n      \"args\": []\n    }\n  }\n}\n"
            }
            "claude-desktop" => "{\n  \"mcpServers\": {}\n}\n",
            "gemini-cli" => {
                "{\n  // theme\n  \"theme\": \"GitHub\",\n  \"mcpServers\": {\n    \"x\": {\"command\": \"x\"},\n  },\n}\n"
            }
            "zed" => {
                "// Zed settings\n{\n  \"vim_mode\": true,\n  \"context_servers\": {\n    // mine\n    \"a\": {\"command\": \"a\", \"args\": []}\n  }\n}\n"
            }
            "opencode" => {
                "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  // plugins\n  \"plugin\": [\"x\"]\n}\n"
            }
            "amp" => "{\n  \"amp.notifications.enabled\": false\n}\n",
            _ => "",
        }
    }

    #[test]
    fn every_written_app_adds_once_removes_back_and_keeps_the_rest() {
        for h in HARNESSES.iter().filter(|h| h.writable()) {
            let file = fixture(h.id);
            let added = h.add(file, &cmd()).unwrap();
            assert!(h.has(&added).unwrap(), "{}", h.id);
            assert_eq!(h.add(&added, &cmd()).unwrap(), added, "{}: twice", h.id);
            let removed = h.remove(&added).unwrap();
            let Some(Format::Json { path, .. }) = h.format else {
                unreachable!()
            };
            if file.is_empty() || !file.contains(&format!("\"{}\"", path[0])) {
                // the objects wubble made stay, empty; everything else as it was
                assert!(!h.has(&removed).unwrap(), "{}", h.id);
                let kept = file.trim_end().trim_end_matches('}').trim_end();
                assert!(removed.starts_with(kept), "{}: {removed}", h.id);
            } else {
                assert_eq!(removed, file, "{}: removed back to the same bytes", h.id);
            }
            assert_eq!(h.remove(file).unwrap(), file, "{}: nothing to remove", h.id);
        }
    }

    #[test]
    fn the_entries_are_each_app_s_shape() {
        assert_eq!(
            find("claude-code").unwrap().entry(&cmd()),
            json!({"type": "stdio", "command": "/opt/wubble/wubble-mcp", "args": []})
        );
        assert_eq!(
            find("opencode").unwrap().entry(&cmd()),
            json!({"type": "local", "command": ["/opt/wubble/wubble-mcp"]})
        );
        assert_eq!(
            find("gemini-cli").unwrap().entry(&cmd())["timeout"],
            APPROVAL_MS
        );
        assert_eq!(
            find("zed").unwrap().entry(&cmd()),
            json!({"command": "/opt/wubble/wubble-mcp", "args": []})
        );
        // the Claude Code project's own mcpServers is not touched
        let cc = find("claude-code")
            .unwrap()
            .add(fixture("claude-code"), &cmd())
            .unwrap();
        assert!(cc.contains("\"/home/u/x\": {\n      \"mcpServers\": {}\n    }"));
    }

    #[test]
    fn a_file_that_does_not_parse_is_left_alone() {
        for h in HARNESSES.iter().filter(|h| h.writable()) {
            let bad = "{\"mcpServers\": {";
            assert!(h.add(bad, &cmd()).is_err(), "{}", h.id);
            assert!(h.remove(bad).is_err(), "{}", h.id);
        }
        for id in ["vscode", "codex"] {
            assert_eq!(
                find(id).unwrap().add("{}", &cmd()),
                Err(EditError::NotVerified)
            );
        }
    }

    #[test]
    fn found_by_their_own_paths_and_opted_out_ones_left_alone() {
        let home = Path::new("/home/u");
        let have = [
            "/home/u/.codex",
            "/home/u/.config/opencode",
            "/home/u/.config/opencode/opencode.json",
            "/home/u/.config/Code/User",
        ];
        let exists = |p: &Path| have.iter().any(|h| Path::new(h) == p);
        let found: Vec<&Harness> = HARNESSES
            .iter()
            .filter(|h| h.detected(Os::Linux, home, &exists))
            .collect();
        let ids: Vec<&str> = found.iter().map(|h| h.id).collect();
        assert_eq!(ids, ["codex", "opencode", "vscode"]);
        assert_eq!(
            find("opencode").unwrap().file(Os::Linux, home, &exists),
            Some(PathBuf::from("/home/u/.config/opencode/opencode.json"))
        );
        let to = targets(&found, &["opencode".into()]);
        assert!(to.is_empty(), "VS Code and Codex are never written");
        assert_eq!(
            backup_of(Path::new("/a/mcp.json")),
            PathBuf::from("/a/mcp.json.wubble-backup")
        );
        assert_eq!(
            shell_line(&[
                "/opt/my apps/wubble-mcp".into(),
                "--profile".into(),
                "/p".into()
            ]),
            "'/opt/my apps/wubble-mcp' --profile /p"
        );
        assert!(generic_entry(&cmd()).contains("\"command\": \"/opt/wubble/wubble-mcp\""));
    }

    #[test]
    fn wubble_owns_only_what_it_wrote() {
        use Moment::*;
        let ours = json!({"command": "/opt/wubble-mcp", "args": []});
        let old = json!({"command": "/old/wubble-mcp", "args": []});
        let hand = json!({"command": "/home/u/bin/wubble", "args": ["mcp", "extra"]});
        // the pre-reset entry (`wubble mcp`), in both shapes: only the old wubble could write it
        let legacy_plain =
            json!({"type": "stdio", "command": "/home/u/.local/bin/wubble", "args": ["mcp"]});
        let legacy_array =
            json!({"type": "local", "command": ["/home/u/.local/bin/wubble", "mcp"]});
        // turned on: written, adopted when equal, refreshed only when it is still what wubble wrote
        assert_eq!(plan(TurnOn, None, None, &ours), Plan::Write);
        assert_eq!(plan(TurnOn, Some(&ours), None, &ours), Plan::Adopt);
        assert_eq!(plan(TurnOn, Some(&old), Some(&old), &ours), Plan::Refresh);
        assert_eq!(plan(TurnOn, Some(&hand), None, &ours), Plan::NotManaged);
        assert_eq!(
            plan(TurnOn, Some(&hand), Some(&old), &ours),
            Plan::NotManaged
        );
        // a pre-reset entry is migrated even though this build never recorded writing it
        for e in [&legacy_plain, &legacy_array] {
            assert_eq!(plan(TurnOn, Some(e), None, &ours), Plan::Refresh, "{e}");
            assert_eq!(plan(Resume, Some(e), None, &ours), Plan::Refresh, "{e}");
            // ...but turning off removes only what this build wrote
            assert_eq!(plan(TurnOff, Some(e), None, &ours), Plan::NotManaged, "{e}");
        }
        // a start: never added back after the owner deleted it
        assert_eq!(plan(Resume, None, Some(&ours), &ours), Plan::Absent);
        assert_eq!(plan(Resume, Some(&old), Some(&old), &ours), Plan::Refresh);
        assert_eq!(plan(Resume, Some(&hand), None, &ours), Plan::NotManaged);
        // turned off: only what wubble wrote, unchanged since, goes
        assert_eq!(plan(TurnOff, Some(&ours), Some(&ours), &ours), Plan::Remove);
        assert_eq!(
            plan(TurnOff, Some(&hand), Some(&ours), &ours),
            Plan::NotManaged
        );
        assert_eq!(plan(TurnOff, Some(&ours), None, &ours), Plan::NotManaged);
        assert_eq!(plan(TurnOff, None, Some(&ours), &ours), Plan::Absent);
        assert!(Plan::Write.owned() && Plan::Refresh.owned() && !Plan::NotManaged.owned());
    }

    #[test]
    fn every_app_reads_back_and_rewrites_its_entry() {
        for h in HARNESSES.iter().filter(|h| h.writable()) {
            let old = vec!["/old/wubble-mcp".to_owned()];
            let added = h.add(fixture(h.id), &old).unwrap();
            assert_eq!(h.existing(&added).unwrap(), Some(h.entry(&old)), "{}", h.id);
            let put = h.put(&added, &cmd()).unwrap();
            assert_eq!(h.existing(&put).unwrap(), Some(h.entry(&cmd())), "{}", h.id);
            assert_eq!(h.existing(fixture(h.id)).unwrap(), None, "{}", h.id);
        }
    }

    #[test]
    fn a_step_writes_what_the_plan_says_and_backs_up_once() {
        let h = find("cursor").unwrap();
        let first = step(h, Moment::TurnOn, Some("{}"), &cmd(), None).unwrap();
        assert_eq!(first.plan, Plan::Write);
        assert!(first.owned && first.backup);
        let text = first.after.unwrap();
        // what it wrote is adopted, nothing to write
        let again = step(h, Moment::TurnOn, Some(&text), &cmd(), Some(&first.wanted)).unwrap();
        assert_eq!((again.plan, again.after.is_some()), (Plan::Adopt, false));
        // turned off: out, and no new backup (the entry was there)
        let off = step(h, Moment::TurnOff, Some(&text), &cmd(), Some(&first.wanted)).unwrap();
        assert_eq!(off.plan, Plan::Remove);
        assert!(!off.backup && !off.owned);
        // a file that is not there is made
        let new = step(h, Moment::TurnOn, None, &cmd(), None).unwrap();
        assert!(new.after.is_some());
    }

    #[test]
    fn each_os_rows_sit_under_the_home_directory() {
        let home = Path::new("/h");
        let none = |_: &Path| false;
        let claude = "Library/Application Support/Claude/claude_desktop_config.json";
        let code = "Library/Application Support/Code/User/mcp.json";
        // (os, app, its file under the home directory; None: not on that OS)
        let cases: &[(Os, &str, Option<&str>)] = &[
            (
                Os::Windows,
                "claude-desktop",
                Some("AppData/Roaming/Claude/claude_desktop_config.json"),
            ),
            (
                Os::Windows,
                "zed",
                Some("AppData/Roaming/Zed/settings.json"),
            ),
            (Os::Windows, "cursor", Some(".cursor/mcp.json")),
            (Os::Windows, "windsurf", None),
            (Os::Mac, "claude-desktop", Some(claude)),
            (Os::Mac, "vscode", Some(code)),
            (Os::Mac, "zed", Some(".config/zed/settings.json")),
            (Os::Mac, "goose", Some(".config/goose/config.yaml")),
            (Os::Mac, "opencode", Some(".config/opencode/opencode.jsonc")),
            (Os::Mac, "claude-code", Some(".claude.json")),
            (Os::Mac, "windsurf", None),
        ];
        for (os, id, want) in cases {
            assert_eq!(
                find(id).unwrap().file(*os, home, &none),
                want.map(|rel| home.join(rel)),
                "{os:?} {id}"
            );
        }
    }

    #[test]
    fn the_host_asks_in_json() {
        let apps = request(&json!({"op": "apps"}));
        assert_eq!(apps.as_array().unwrap().len(), HARNESSES.len());
        let got = request(&json!({"op": "step", "id": "zed", "moment": "TurnOn",
            "text": "{}", "command": ["/w", "mcp"], "recorded": null}));
        assert_eq!(got["step"]["plan"], "Write");
        let peek = request(&json!({"op": "peek", "id": "zed", "text": got["step"]["after"]}));
        assert_eq!(peek["entry"], got["step"]["wanted"]);
        assert!(request(&json!({"op": "peek", "id": "zed", "text": "{"}))["error"].is_string());
        assert!(request(&json!({"op": "step", "id": "nope"}))["error"].is_string());
    }
}
