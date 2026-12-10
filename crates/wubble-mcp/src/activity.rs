//! The activity log: one line per call an agent app made through a relay, for Agent activity in the browser
//! (wubble 0.6.6's `agent::log`, there kept in the browser; the relay is what sees the calls now, so it appends
//! them to a file beside the socket and the browser reads it). An entry names the tool, the client and the site the
//! call touched, never an argument's value, so a typed or filled secret cannot land here. Pure: lines in, lines out;
//! the relay does the appending.

use serde_json::{Value, json};

use crate::call::AgentCall;
use crate::server::ToolResult;

/// The log's name in the browser's user-data directory, beside the socket.
pub const FILE: &str = "mcp-activity.jsonl";
/// Lines the file keeps; the relay trims older ones as it starts.
pub const KEEP: usize = 1000;

/// One call, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Unix ms.
    pub at_ms: u64,
    /// The agent app's name, as it said it in `initialize`; empty when it did not.
    pub client: String,
    /// The MCP tool, e.g. `click`.
    pub tool: String,
    /// The site the call went to, if it named one.
    pub target: String,
    /// The call ended in a tool error (a refusal, a stale ref, a page that would not load).
    pub failed: bool,
}

/// The site (`scheme://host[:port]`) of `url`; a bare host or anything that is no URL is kept as the host it
/// looks like, cut at the first `/`, `?` or `#`.
fn site(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").map_or(("", url), |(s, r)| (s, r));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // no credentials
    let host = host.rsplit('@').next().unwrap_or_default();
    if scheme.is_empty() || host.is_empty() {
        host.to_owned()
    } else {
        format!("{scheme}://{host}")
    }
}

impl Entry {
    /// `call` as the client `client` made it, and how `result` ended.
    pub fn of(call: &AgentCall, client: Option<&str>, at_ms: u64, result: &ToolResult) -> Entry {
        let target = match call {
            AgentCall::Navigate {
                target: crate::call::NavTarget::Url(url),
                ..
            } => site(url),
            AgentCall::OpenTab { url: Some(url), .. } => site(url),
            AgentCall::StartSession { sites, .. } | AgentCall::RequestMore { sites, .. } => {
                sites.join(", ")
            }
            _ => String::new(),
        };
        Entry {
            at_ms,
            client: client.unwrap_or_default().to_owned(),
            tool: call.tool().to_owned(),
            target,
            failed: result.is_error,
        }
    }

    /// The file's line for it, newline included.
    pub fn line(&self) -> String {
        let v = json!({"at": self.at_ms, "client": self.client, "tool": self.tool,
            "target": self.target, "failed": self.failed});
        format!("{v}\n")
    }

    /// An entry out of a file's line; none for a line that is not one.
    pub fn parse(line: &str) -> Option<Entry> {
        let v: Value = serde_json::from_str(line).ok()?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Some(Entry {
            at_ms: v.get("at")?.as_u64()?,
            client: text("client")?,
            tool: text("tool")?,
            target: text("target")?,
            failed: v.get("failed")?.as_bool()?,
        })
    }
}

/// The last `KEEP` lines of `text`, when it has more; none when it needs no trimming.
pub fn trimmed(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    (lines.len() > KEEP).then(|| {
        lines[lines.len() - KEEP..]
            .iter()
            .map(|l| format!("{l}\n"))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::{NavTarget, SessionId, TabId};

    fn nav(url: &str) -> AgentCall {
        AgentCall::Navigate {
            session: SessionId("s1".into()),
            tab: TabId("t1".into()),
            target: NavTarget::Url(url.into()),
        }
    }

    #[test]
    fn an_entry_names_the_site_never_the_page_or_a_value() {
        let e = Entry::of(
            &nav("https://user:pw@example.com:8443/a/b?token=secret#x"),
            Some("Claude Code"),
            7,
            &ToolResult::text("ok"),
        );
        assert_eq!(e.target, "https://example.com:8443");
        assert_eq!(
            (e.tool.as_str(), e.client.as_str(), e.failed),
            ("navigate", "Claude Code", false)
        );
        let line = e.line();
        assert!(!line.contains("secret") && !line.contains("pw"), "{line}");
        assert_eq!(Entry::parse(&line), Some(e));
    }

    #[test]
    fn a_tool_error_is_a_failed_call_and_a_back_is_no_site() {
        let call = AgentCall::Navigate {
            session: SessionId("s1".into()),
            tab: TabId("t1".into()),
            target: NavTarget::Back,
        };
        let e = Entry::of(&call, None, 1, &ToolResult::error("stale ref"));
        assert!(e.failed && e.target.is_empty() && e.client.is_empty());
        assert_eq!(Entry::parse("not json"), None);
    }

    #[test]
    fn the_file_keeps_its_last_lines() {
        let text: String = (0..KEEP + 3).map(|n| format!("{n}\n")).collect();
        let kept = trimmed(&text).unwrap();
        assert_eq!(kept.lines().count(), KEEP);
        assert_eq!(kept.lines().next(), Some("3"));
        assert_eq!(trimmed("a\nb\n"), None);
    }
}
