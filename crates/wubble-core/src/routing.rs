//! URL → space routing (Arc's Air Traffic Control): a tab Chrome opens without an opener goes to
//! the space of the first rule its URL matches.
//!
// Ported from Zen `src/zen/space-routing/ZenSpaceRoutingManager.sys.mjs` (`isRouteMatching`,
// `#normalizeURL`) and its test `tests/space_routing/browser_space_routing_route_matching.js`
// (MPL-2.0). Not ported: the `regex` match type (no regex crate among Chromium's vendored ones) and
// the little-window and most-recent-space destinations (no route is "the current space" already).

use serde::{Deserialize, Serialize};

use crate::state::{Saved, SpaceId};

/// How a rule's pattern is compared with a URL, both lowercased.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Match {
    /// The URL contains the pattern.
    Contains,
    /// The URL equals the pattern, both without `http(s)://`, `www.` and a trailing `/`.
    EqualTo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub pattern: String,
    pub matching: Match,
    pub space: SpaceId,
}

impl Route {
    /// A blank pattern never matches.
    pub fn matches(&self, url: &str) -> bool {
        let pattern = self.pattern.trim().to_lowercase();
        let url = url.trim().to_lowercase();
        if pattern.is_empty() {
            return false;
        }
        let bare = |s: &str| -> String {
            let s = s
                .strip_prefix("https://")
                .or_else(|| s.strip_prefix("http://"))
                .unwrap_or(s);
            let s = s.strip_prefix("www.").unwrap_or(s);
            s.strip_suffix('/').unwrap_or(s).to_owned()
        };
        match self.matching {
            Match::Contains => url.contains(&pattern),
            Match::EqualTo => bare(&url) == bare(&pattern),
        }
    }
}

impl Saved {
    /// The space of the first route `url` matches whose space is still there.
    pub fn route(&self, url: &str) -> Option<SpaceId> {
        let mut routes = self.routes.iter();
        routes
            .find(|r| r.matches(url) && self.space(r.space).is_some())
            .map(|r| r.space)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Match::*;

    #[test]
    fn matching_follows_zens_cases() {
        let cases = [
            (
                "contains, any case",
                "GitHub",
                Contains,
                "https://github.com/zen",
                true,
            ),
            (
                "contains, url case",
                "GitHub",
                Contains,
                "https://api.GITHUB.com/v3",
                true,
            ),
            (
                "contains, absent",
                "GitHub",
                Contains,
                "https://gitlab.com/zen",
                false,
            ),
            (
                "equal, scheme www slash",
                "github.com",
                EqualTo,
                "https://www.github.com/",
                true,
            ),
            (
                "equal, http any case",
                "github.com",
                EqualTo,
                "HTTP://GitHub.com",
                true,
            ),
            (
                "equal, with a path",
                "github.com",
                EqualTo,
                "https://github.com/zen",
                false,
            ),
            (
                "equal, longer host",
                "github.com",
                EqualTo,
                "https://notgithub.com",
                false,
            ),
            ("contains, empty", "", Contains, "https://github.com", false),
            (
                "contains, blank",
                "   ",
                Contains,
                "https://github.com",
                false,
            ),
            ("equal, empty", "", EqualTo, "", false),
        ];
        for (name, pattern, matching, url, want) in cases {
            let route = Route {
                pattern: pattern.into(),
                matching,
                space: SpaceId(1),
            };
            assert_eq!(route.matches(url), want, "{name}");
        }
    }
}
