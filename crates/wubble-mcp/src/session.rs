//! The relay's sessions: which DevTools targets (tabs) each session owns, under the handles the
//! agent sees. The one owner of what an agent may touch: a tab is reachable only through its
//! session's handle, and a tab a session's page opens joins that session. Also where the browser
//! listens, the session's sites, and where its filled logins could be read back.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::call::{SessionId, TabId};

/// The socket's name in the browser's user-data directory (//wubble/agents.h kSocketName).
pub const SOCKET: &str = "mcp.sock";

/// One tab of a session: its DevTools target, the flat session the relay drives it on, and the
/// generation of its document (a ref of an older one is stale).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    pub target: String,
    pub cdp: String,
    pub generation: u32,
    pub loader: String,
}

#[derive(Clone, Debug, Default)]
struct Session {
    tabs: BTreeMap<String, Tab>,
    sites: Vec<String>,
}

/// Why a script may not run where a login was filled. The browser holds the same rule for the
/// relay's connection (//wubble/agents.cc kTainted, which refuses the commands); this copy gives
/// the agent the reason as a tool's error first.
pub const FILLED: &str = "not in this tab: a saved login was filled on its site during this \
    connection, and a script there could read it back (evaluate and wait_for with in_values stay \
    off while the tab is on that site)";

/// Every session of one relay. Handles count up and are never reused: `s1`, `t1`.
#[derive(Debug, Default)]
pub struct Sessions {
    sessions: BTreeMap<String, Session>,
    /// The hosts a `fill_secret` was asked on, in any session of the relay (one connection): a tab
    /// showing one runs no script, since the value filled could be read back. Nothing lifts it but
    /// the connection's end. Ported from wubble 0.6.6 `agent::Tainted` (hosts where 0.6.6 kept
    /// origins, and without its tabs: a tab is free once it leaves the site, as the browser's rule).
    filled: BTreeSet<String>,
    next_session: u32,
    next_tab: u32,
}

impl Sessions {
    pub fn start(&mut self, sites: Vec<String>) -> SessionId {
        self.next_session += 1;
        let id = format!("s{}", self.next_session);
        let session = Session {
            sites,
            ..Default::default()
        };
        self.sessions.insert(id.clone(), session);
        SessionId(id)
    }

    /// The session's tabs and sites, gone.
    pub fn stop(&mut self, session: &SessionId) -> Result<Vec<Tab>, String> {
        let s = self
            .sessions
            .remove(&session.0)
            .ok_or_else(|| unknown(session))?;
        Ok(s.tabs.into_values().collect())
    }

    /// Every session, gone (the browser closed the connection).
    pub fn clear(&mut self) -> Vec<Tab> {
        let all = std::mem::take(&mut self.sessions);
        all.into_values()
            .flat_map(|s| s.tabs.into_values())
            .collect()
    }

    pub fn sites(&self, session: &SessionId) -> Result<&[String], String> {
        let s = self
            .sessions
            .get(&session.0)
            .ok_or_else(|| unknown(session))?;
        Ok(&s.sites)
    }

    /// `request_more`: of `more`, the sites the session has not (none when it may load any).
    pub fn new_sites(&self, session: &SessionId, more: Vec<String>) -> Result<Vec<String>, String> {
        let s = self
            .sessions
            .get(&session.0)
            .ok_or_else(|| unknown(session))?;
        if s.sites.is_empty() {
            return Ok(Vec::new());
        }
        let mut new: Vec<String> = Vec::new();
        for site in more {
            let site = site.trim().to_ascii_lowercase();
            let had = s
                .sites
                .iter()
                .chain(&new)
                .any(|h| h.trim().eq_ignore_ascii_case(&site));
            if !site.is_empty() && !had {
                new.push(site);
            }
        }
        Ok(new)
    }

    /// The user allowed `sites` (from [`Sessions::new_sites`]): the session may load them.
    pub fn add_sites(&mut self, session: &SessionId, sites: Vec<String>) -> Result<(), String> {
        let s = self
            .sessions
            .get_mut(&session.0)
            .ok_or_else(|| unknown(session))?;
        s.sites.extend(sites);
        Ok(())
    }

    /// A login is filled on the page at `url`.
    pub fn filled(&mut self, url: &str) {
        self.filled.extend(host(url));
    }

    /// Whether a script may run in a tab showing `url` ([`FILLED`]).
    pub fn scripts(&self, url: &str) -> Result<(), String> {
        match host(url).is_some_and(|h| self.filled.contains(&h)) {
            true => Err(FILLED.into()),
            false => Ok(()),
        }
    }

    pub fn add(&mut self, session: &SessionId, tab: Tab) -> Result<TabId, String> {
        let s = self
            .sessions
            .get_mut(&session.0)
            .ok_or_else(|| unknown(session))?;
        self.next_tab += 1;
        let id = format!("t{}", self.next_tab);
        s.tabs.insert(id.clone(), tab);
        Ok(TabId(id))
    }

    /// The session's tab `tab`; another session's tab, or the user's, is not found.
    pub fn tab(&self, session: &SessionId, tab: &TabId) -> Result<&Tab, String> {
        let s = self
            .sessions
            .get(&session.0)
            .ok_or_else(|| unknown(session))?;
        s.tabs
            .get(&tab.0)
            .ok_or_else(|| format!("no tab {:?} in session {:?} (list_tabs)", tab.0, session.0))
    }

    pub fn tabs(&self, session: &SessionId) -> Result<Vec<(TabId, &Tab)>, String> {
        let s = self
            .sessions
            .get(&session.0)
            .ok_or_else(|| unknown(session))?;
        Ok(s.tabs
            .iter()
            .map(|(id, t)| (TabId(id.clone()), t))
            .collect())
    }

    pub fn remove(&mut self, session: &SessionId, tab: &TabId) -> Result<Tab, String> {
        self.tab(session, tab)?;
        Ok(self
            .sessions
            .get_mut(&session.0)
            .and_then(|s| s.tabs.remove(&tab.0))
            .unwrap_or_default())
    }

    /// The session owning DevTools target `target`.
    pub fn owner(&self, target: &str) -> Option<SessionId> {
        self.sessions
            .iter()
            .find(|(_, s)| s.tabs.values().any(|t| t.target == target))
            .map(|(id, _)| SessionId(id.clone()))
    }

    /// A target is gone (closed by the page, the user or the relay).
    pub fn forget(&mut self, target: &str) {
        for s in self.sessions.values_mut() {
            s.tabs.retain(|_, t| t.target != target);
        }
    }

    /// The tab on flat session `cdp` committed document `loader`: refs read before are stale.
    pub fn committed(&mut self, cdp: &str, loader: &str) {
        let tab = self
            .sessions
            .values_mut()
            .flat_map(|s| s.tabs.values_mut())
            .find(|t| t.cdp == cdp);
        if let Some(t) = tab
            && t.loader != loader
        {
            t.loader = loader.to_owned();
            t.generation += 1;
        }
    }
}

fn unknown(session: &SessionId) -> String {
    format!("no session {:?}: start_session first", session.0)
}

/// The host of an http(s) URL, lowercased, without its port.
fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Whether the session may send a tab to `url`: an http(s) URL on one of `sites` (a host, which
/// also takes its subdomains; `*.host` takes only them), any http(s) URL when `sites` is empty.
pub fn allowed(sites: &[String], url: &str) -> Result<(), String> {
    let host = host(url).ok_or_else(|| format!("{url:?} is not an http(s) URL"))?;
    let on = |site: &String| {
        let site = site.trim().to_ascii_lowercase();
        match site.strip_prefix("*.") {
            Some(base) => host.ends_with(&format!(".{base}")),
            None => host == site || host.ends_with(&format!(".{site}")),
        }
    };
    if sites.is_empty() || sites.iter().any(on) {
        return Ok(());
    }
    Err(format!(
        "{host} is not one of the session's sites ({})",
        sites.join(", ")
    ))
}

/// Where Chrome keeps wubble's default user-data directory, by platform: its own layout with
/// the names wubble's branding patches give it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// `$WUBBLE_CONFIG_HOME/wubble`, `$XDG_CONFIG_HOME/wubble`, `~/.config/wubble`:
    /// chrome_paths_linux.cc as engine/patches/branding.patch makes it.
    Linux,
    /// `~/Library/Application Support/Wubble`: chrome_paths_mac.mm as
    /// engine/patches/mac-branding.patch makes it.
    Mac,
    /// `%LOCALAPPDATA%\Wubble\User Data`: chrome_paths_win.cc as engine/patches/win-branding.patch
    /// makes it.
    Windows,
}

impl Layout {
    fn current() -> Layout {
        if cfg!(windows) {
            Layout::Windows
        } else if cfg!(target_os = "macos") {
            Layout::Mac
        } else {
            Layout::Linux
        }
    }
}

/// Where the browser listens: in `profile` (the user-data directory) when given, else in
/// wubble's default one ([`Layout`]).
pub fn socket_path(
    profile: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    socket_path_on(Layout::current(), profile, env)
}

/// [`socket_path`] in `layout`.
fn socket_path_on(
    layout: Layout,
    profile: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    if let Some(p) = profile {
        return Some(p.join(SOCKET));
    }
    let set = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = match layout {
        Layout::Linux => set("WUBBLE_CONFIG_HOME")
            .or_else(|| set("XDG_CONFIG_HOME"))
            .or_else(|| set("HOME").map(|h| h.join(".config")))?
            .join("wubble"),
        Layout::Mac => set("HOME")?.join("Library/Application Support/Wubble"),
        Layout::Windows => set("LOCALAPPDATA")?.join("Wubble").join("User Data"),
    };
    Some(dir.join(SOCKET))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(target: &str) -> Tab {
        Tab {
            target: target.into(),
            cdp: format!("cdp-{target}"),
            ..Default::default()
        }
    }

    #[test]
    fn a_session_reaches_only_its_own_tabs() {
        let mut s = Sessions::default();
        let one = s.start(vec![]);
        let two = s.start(vec![]);
        let a = s.add(&one, tab("A")).unwrap();
        let b = s.add(&two, tab("B")).unwrap();
        assert_eq!(
            (one.0.as_str(), a.0.as_str(), b.0.as_str()),
            ("s1", "t1", "t2")
        );
        assert_eq!(s.tab(&one, &a).unwrap().target, "A");
        assert!(s.tab(&one, &b).is_err(), "another session's tab");
        assert!(
            s.tab(&one, &TabId("t9".into())).is_err(),
            "a tab no session has"
        );
        assert_eq!(s.owner("B"), Some(two.clone()));
        assert_eq!(s.owner("USER"), None, "the user's tabs are no session's");
        assert_eq!(s.tabs(&one).unwrap().len(), 1);
        s.forget("A");
        assert!(s.tab(&one, &a).is_err());
        assert_eq!(s.stop(&two).unwrap(), [tab("B")]);
        assert!(s.tab(&two, &b).is_err() && s.stop(&two).is_err());
        let three = s.start(vec![]);
        assert_eq!(three.0, "s3", "handles are not reused");
        s.add(&three, tab("C")).unwrap();
        assert_eq!(s.clear(), [tab("C")]);
    }

    #[test]
    fn a_new_document_makes_refs_stale() {
        let mut s = Sessions::default();
        let one = s.start(vec![]);
        let a = s.add(&one, tab("A")).unwrap();
        s.committed("cdp-A", "L1");
        s.committed("cdp-A", "L1");
        assert_eq!(
            s.tab(&one, &a).unwrap().generation,
            1,
            "the same document twice"
        );
        s.committed("cdp-A", "L2");
        assert_eq!(s.tab(&one, &a).unwrap().generation, 2);
        s.committed("cdp-X", "L3");
        assert_eq!(s.tab(&one, &a).unwrap().generation, 2);
    }

    #[test]
    fn sites() {
        let sites = vec!["example.com".to_owned(), "*.test".to_owned()];
        let cases = [
            ("https://example.com/a", true),
            ("http://www.example.com:8080/", true),
            ("https://user@example.com", true),
            ("https://badexample.com/", false),
            ("https://a.test/", true),
            ("https://test/", false),
            ("https://other.org/", false),
            ("file:///etc/passwd", false),
            ("javascript:alert(1)", false),
        ];
        for (url, ok) in cases {
            assert_eq!(allowed(&sites, url).is_ok(), ok, "{url}");
        }
        assert!(
            allowed(&[], "http://127.0.0.1:8000/").is_ok(),
            "no sites: any http(s)"
        );
        assert!(allowed(&[], "http://[::1]:80/").is_ok());
        assert!(allowed(&[], "chrome://settings").is_err());
        assert!(allowed(&["127.0.0.1".into()], "http://127.0.0.1:8000/x").is_ok());
    }

    #[test]
    fn more_sites() {
        let mut s = Sessions::default();
        let some = s.start(vec!["a.test".into()]);
        let any = s.start(vec![]);
        // (name, session, asked, added, the sites after)
        type Case<'a> = (
            &'a str,
            &'a SessionId,
            &'a [&'a str],
            &'a [&'a str],
            &'a [&'a str],
        );
        let cases: [Case; 5] = [
            (
                "new ones",
                &some,
                &["b.test", " C.test "],
                &["b.test", "c.test"],
                &["a.test", "b.test", "c.test"],
            ),
            (
                "had already, any case",
                &some,
                &["A.TEST", "b.test"],
                &[],
                &["a.test", "b.test", "c.test"],
            ),
            (
                "empty ones skipped",
                &some,
                &["", "  "],
                &[],
                &["a.test", "b.test", "c.test"],
            ),
            (
                "twice in one ask",
                &some,
                &["d.test", "d.test"],
                &["d.test"],
                &["a.test", "b.test", "c.test", "d.test"],
            ),
            ("any site already", &any, &["b.test"], &[], &[]),
        ];
        for (name, session, asked, added, after) in cases {
            let asked = asked.iter().map(|x| (*x).to_owned()).collect();
            let new = s.new_sites(session, asked).unwrap();
            assert_eq!(new, added, "{name}");
            s.add_sites(session, new).unwrap();
            assert_eq!(s.sites(session).unwrap(), after, "{name}");
        }
        assert!(s.new_sites(&SessionId("s9".into()), vec![]).is_err());
        assert!(allowed(s.sites(&some).unwrap(), "https://c.test/").is_ok());
    }

    #[test]
    fn scripts_stay_off_where_a_login_was_filled() {
        let mut s = Sessions::default();
        s.filled("https://login.test/form");
        s.filled("about:blank");
        // (where the tab is, whether a script may run there)
        let cases = [
            ("the page filled", "https://login.test/form", false),
            (
                "another page of its host, another port",
                "https://LOGIN.test:8443/home",
                false,
            ),
            ("another site", "https://other.test/", true),
            (
                "a subdomain is another host",
                "https://www.login.test/",
                true,
            ),
            ("not a web page", "about:blank", true),
        ];
        for (name, url, ok) in cases {
            assert_eq!(s.scripts(url).is_ok(), ok, "{name}");
        }
        assert_eq!(s.scripts("https://login.test/"), Err(FILLED.into()));
    }

    #[test]
    fn socket_paths() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        use Layout::*;
        let all: &[(&str, &str)] = &[
            ("WUBBLE_CONFIG_HOME", "/w"),
            ("XDG_CONFIG_HOME", "/x"),
            ("HOME", "/h"),
            ("LOCALAPPDATA", "C:/L"),
        ];
        let xdg: &[(&str, &str)] = &[
            ("WUBBLE_CONFIG_HOME", ""),
            ("XDG_CONFIG_HOME", "/x"),
            ("HOME", "/h"),
        ];
        let home: &[(&str, &str)] = &[("HOME", "/h")];
        // (name, layout, profile, environment, socket)
        let cases: &[(&str, Layout, Option<&str>, &[(&str, &str)], Option<&str>)] = &[
            ("a profile given", Linux, Some("/p"), &[], Some("/p/mcp.sock")),
            ("a profile given, Mac", Mac, Some("/p"), all, Some("/p/mcp.sock")),
            ("Wubble's own", Linux, None, all, Some("/w/wubble/mcp.sock")),
            ("XDG's", Linux, None, xdg, Some("/x/wubble/mcp.sock")),
            ("under HOME", Linux, None, home, Some("/h/.config/wubble/mcp.sock")),
            ("nothing set", Linux, None, &[], None),
            ("Mac", Mac, None, all, Some("/h/Library/Application Support/Wubble/mcp.sock")),
            ("Mac, no HOME", Mac, None, &[("LOCALAPPDATA", "C:/L")], None),
            ("Windows", Windows, None, all, Some("C:/L/Wubble/User Data/mcp.sock")),
            ("Windows, no LOCALAPPDATA", Windows, None, home, None),
        ];
        for (name, layout, profile, vars, want) in cases {
            assert_eq!(
                socket_path_on(*layout, profile.map(Path::new), env(vars)),
                want.map(PathBuf::from),
                "{name}"
            );
        }
    }
}
