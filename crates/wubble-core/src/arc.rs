//! Arc import: `StorableSidebar.json` (spaces with their names, emoji and colours, their pinned
//! tabs and folders, their open tabs, the Favorites) and `StorableLinkRouting.json` (Air Traffic
//! Control) parsed into [`Imported`], which `Action::Import` adds as new spaces; [`profiles`] names
//! the Arc profiles a sidebar holds spaces of. Pure: the host reads the files, and hands their
//! bytes as they are (a file that is not UTF-8 is no sidebar).
//!
// Ported from Tarn `crates/import/src/arc.rs` and the `title`/`web_url` helpers of
// `crates/import/src/lib.rs` (github.com/Quavon-dev/tarn-browser @ c04af54, GPL-3.0-or-later), with
// its tests. Changed: folders deeper than wubble's `MAX_FOLDER_DEPTH` give their pages to the folder
// above; Arc's "matches" rules become `Match::EqualTo`. A space's colours as Ardia's Arc importer
// reads them (github.com/ardia-browser/ardia @ a1780e3, `packages/import/ios/Core/ArcSidebar.swift`
// `midTone`/`gradient`, Apache-2.0): the accent is `customInfo.windowTheme.primaryColorPalette.midTone`,
// the backdrop the theme's `baseColors`, channels 0–1 in extended sRGB (clamped).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::routing::Match;
use crate::state::{MAX_FOLDER_DEPTH, Page};

/// How deep a space's theme is searched for its `baseColors`.
const MAX_THEME_DEPTH: usize = 8;

// What one import may add to the store, so a crafted sidebar cannot bloat it (at most about
// 5,000 × 3 KB). A heavy Arc user has a few hundred pinned and open tabs across a dozen spaces;
// the sidebar's items also hold folders, split views and containers.
/// Sidebar items read.
const MAX_ITEMS: usize = 20_000;
/// Pages (pinned, open and Favorites, all spaces together) one import adds.
const MAX_PAGES: usize = 5_000;
const MAX_SPACES: usize = 100;
const MAX_ROUTES: usize = 1000;
const MAX_ROUTE_TEXT: usize = 512;
/// Nesting read at all (a crafted file cannot overflow the stack).
const MAX_DEPTH: usize = 64;
/// Bytes of a page's address (the classic 2 KB browsers and sitemaps keep to): longer ones are
/// left out.
const MAX_URL: usize = 2048;
/// Characters of a title or name (a tab shows a few dozen): longer ones are cut.
const MAX_TITLE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Imported {
    pub spaces: Vec<ImportedSpace>,
    /// Arc's Favorites, shared by every space: wubble's essentials.
    pub essentials: Vec<Page>,
    /// Arc's id of the Favorites' container (empty if none), so the store takes them once.
    pub favorites: String,
    pub routes: Vec<ImportedRoute>,
    /// Rows left out as unreadable or unsupported.
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportedSpace {
    /// Arc's id of the space (empty if none), so the store takes it once.
    pub id: String,
    pub name: String,
    /// An emoji, or empty.
    pub icon: String,
    /// The space's colour (`#rrggbb`), if Arc kept one: the space's accent.
    pub accent: Option<String>,
    /// Its gradient's colours (`#rrggbb`, at most 3): the dyes of the space's backdrop.
    pub dyes: Vec<String>,
    pub pinned: Vec<Bookmark>,
    /// Open (unpinned) tabs, without folders.
    pub open: Vec<Page>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bookmark {
    Page(Page),
    Folder {
        name: String,
        children: Vec<Bookmark>,
    },
}

/// A rule sending links to `spaces[space]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedRoute {
    pub pattern: String,
    pub matching: Match,
    pub space: usize,
}

/// The spaces of the profile folder `profile` (`Default`, `Profile 2`, …) and that profile's
/// Favorites from `sidebar`, and from `routing` the rules to those spaces. `None` when `sidebar`
/// is no Arc sidebar. A bad `routing` counts as one skipped.
pub fn parse(sidebar: &[u8], routing: Option<&[u8]>, profile: &str) -> Option<Imported> {
    let json: Value = serde_json::from_slice(sidebar).ok()?;
    let container = container(&json)?;
    let list = |key: &str| {
        container
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|v| v.is_object())
    };
    let mut out = Imported::default();
    let mut tree = Tree {
        items: HashMap::new(),
        by_parent: HashMap::new(),
        seen: HashSet::new(),
        pages: 0,
        skipped: 0,
    };
    for item in list("items") {
        match item.get("id").and_then(Value::as_str) {
            Some(id) if tree.items.len() < MAX_ITEMS => {
                tree.items.insert(id, item);
                if let Some(parent) = item.get("parentID").and_then(Value::as_str) {
                    tree.by_parent.entry(parent).or_default().push(id);
                }
            }
            _ => tree.skipped += 1,
        }
    }
    let mut ids = Vec::new();
    for (n, space) in list("spaces")
        .filter(|s| profile_of(s.get("profile")) == Some(profile))
        .enumerate()
    {
        let containers = space
            .get("newContainerIDs")
            .or_else(|| space.get("containerIDs"));
        let pinned = container_id(containers, |m| is_key(m, "pinned"));
        let unpinned = container_id(containers, |m| is_key(m, "unpinned"));
        if pinned.is_none() && unpinned.is_none() {
            continue;
        }
        if out.spaces.len() == MAX_SPACES {
            tree.skipped += 1;
            continue;
        }
        let pinned = pinned.map_or_else(Vec::new, |id| tree.children(id, 0));
        let open = unpinned.map_or_else(Vec::new, |id| pages(tree.children(id, 0)));
        let name = space
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let name = name.map_or_else(|| format!("Space {}", n + 1), str::to_owned);
        let icon = space
            .pointer("/customInfo/iconType/emoji_v2")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let theme = space.pointer("/customInfo/windowTheme");
        let accent = theme.and_then(|t| t.pointer("/primaryColorPalette/midTone"));
        let dyes = theme.and_then(|t| find(t, "baseColors", 0));
        let id = space.get("id").and_then(Value::as_str).unwrap_or_default();
        ids.push(id);
        out.spaces.push(ImportedSpace {
            id: title(id),
            name: title(&name),
            icon: icon.chars().take(16).collect(),
            accent: accent.and_then(hex),
            dyes: dyes
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(hex)
                .take(3)
                .collect(),
            pinned,
            open,
        });
    }
    if let Some(id) = container_id(container.get("topAppsContainerIDs"), |m| {
        profile_of(Some(m)) == Some(profile)
    }) {
        out.essentials = pages(tree.children(id, 0));
        out.favorites = title(id);
    }
    out.skipped = tree.skipped;
    if let Some(routing) = routing {
        let rules = serde_json::from_slice::<Value>(routing).ok();
        let rules = rules.as_ref().and_then(|j| j.get("rules")?.as_array());
        let Some(rules) = rules else {
            out.skipped += 1;
            return Some(out);
        };
        for rule in rules {
            match route(rule, &ids).filter(|_| out.routes.len() < MAX_ROUTES) {
                Some(r) => out.routes.push(r),
                None => out.skipped += 1,
            }
        }
    }
    Some(out)
}

/// The Arc profile folders (`Default`, `Profile 2`, …) that `sidebar`'s spaces belong to, in the
/// order of their first space: what [`parse`] takes. Empty when `sidebar` is no Arc sidebar.
pub fn profiles(sidebar: &[u8]) -> Vec<String> {
    let json: Option<Value> = serde_json::from_slice(sidebar).ok();
    let spaces = json
        .as_ref()
        .and_then(container)
        .and_then(|c| c.get("spaces")?.as_array());
    let mut out: Vec<String> = Vec::new();
    for space in spaces.into_iter().flatten().filter(|s| s.is_object()) {
        match profile_of(space.get("profile")) {
            Some(p) if !out.iter().any(|o| o == p) && out.len() < MAX_SPACES => out.push(p.into()),
            _ => {}
        }
    }
    out
}

/// The sidebar's container that holds the spaces and the items.
fn container(json: &Value) -> Option<&Value> {
    json.pointer("/sidebar/containers")?
        .as_array()?
        .iter()
        .find(|c| c.get("spaces").is_some() && c.get("items").is_some())
}

/// An Arc colour (`{red, green, blue}`, 0–1, extended sRGB) as `#RRGGBB`.
fn hex(colour: &Value) -> Option<String> {
    let channel = |key: &str| {
        let v = colour.get(key)?.as_f64()?;
        Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let [r, g, b] = [channel("red")?, channel("green")?, channel("blue")?];
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

/// The first value under `key` in `value`, depth first, at most `MAX_THEME_DEPTH` down.
fn find<'a>(value: &'a Value, key: &str, depth: usize) -> Option<&'a Value> {
    if depth > MAX_THEME_DEPTH {
        return None;
    }
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find(v, key, depth + 1))),
        Value::Array(items) => items.iter().find_map(|v| find(v, key, depth + 1)),
        _ => None,
    }
}

/// The pages of `nodes` in order, out of their folders.
fn pages(nodes: Vec<Bookmark>) -> Vec<Page> {
    nodes
        .into_iter()
        .flat_map(|n| match n {
            Bookmark::Page(p) => vec![p],
            Bookmark::Folder { children, .. } => pages(children),
        })
        .collect()
}

/// A rule sending links whose address contains or matches a text to one of `spaces` (Arc's
/// space ids, in `Imported::spaces` order). Another destination (Little Arc, the most recent
/// space, another profile) or more than one condition is no rule.
fn route(rule: &Value, spaces: &[&str]) -> Option<ImportedRoute> {
    let [component] = rule.get("sourceComponents")?.as_array()?.as_slice() else {
        return None;
    };
    let matching = component.pointer("/componentType/urlMatch")?;
    let kind = matching.get("_0")?;
    let matching_kind = [("contains", Match::Contains), ("matches", Match::EqualTo)]
        .into_iter()
        .find(|(key, _)| is_key(kind, key))?
        .1;
    let text = matching.get("_1")?.as_str()?.trim();
    let id = rule.pointer("/destination/space/_0/space/_0")?.as_str()?;
    let space = spaces.iter().position(|s| !s.is_empty() && *s == id)?;
    (!text.is_empty() && text.len() <= MAX_ROUTE_TEXT).then(|| ImportedRoute {
        pattern: text.to_owned(),
        matching: matching_kind,
        space,
    })
}

/// Arc lists containers as markers each followed by its id: the id after the first marker
/// `wanted` accepts.
fn container_id(ids: Option<&Value>, wanted: impl Fn(&Value) -> bool) -> Option<&str> {
    let ids = ids?.as_array()?;
    ids.windows(2)
        .find(|w| w[1].is_string() && wanted(&w[0]))
        .and_then(|w| w[1].as_str())
}

/// A marker that is the string `key` or an object with that key.
fn is_key(marker: &Value, key: &str) -> bool {
    marker.as_str() == Some(key) || marker.get(key).is_some()
}

/// The profile folder a space's or the Favorites' profile marker names; a missing or `default`
/// marker is the `Default` folder's, any other none.
fn profile_of(marker: Option<&Value>) -> Option<&str> {
    match marker
        .and_then(|m| m.pointer("/custom/_0/directoryBasename"))
        .and_then(Value::as_str)
    {
        Some(dir) => Some(dir),
        None => marker
            .is_none_or(|m| is_key(m, "default"))
            .then_some("Default"),
    }
}

/// At most `MAX_TITLE` characters.
fn title(s: &str) -> String {
    s.chars().take(MAX_TITLE).collect()
}

struct Tree<'a> {
    items: HashMap<&'a str, &'a Value>,
    /// Item ids by `parentID`, in file order.
    by_parent: HashMap<&'a str, Vec<&'a str>>,
    /// Each item is expanded once, so repeated ids or cycles in a crafted file stay linear.
    seen: HashSet<&'a str>,
    /// Pages kept so far (`MAX_PAGES`).
    pages: usize,
    skipped: usize,
}

impl<'a> Tree<'a> {
    /// The children of `id` in the order its `childrenIds` gives, or in file order by `parentID`.
    fn children(&mut self, id: &str, depth: usize) -> Vec<Bookmark> {
        let listed = self
            .items
            .get(id)
            .and_then(|i| i.get("childrenIds"))
            .and_then(Value::as_array);
        let ids: Vec<&'a str> = match listed {
            Some(ids) => ids.iter().filter_map(Value::as_str).collect(),
            None => self.by_parent.get(id).cloned().unwrap_or_default(),
        };
        let mut out = Vec::new();
        for child in ids {
            self.node(child, depth, &mut out);
        }
        out
    }

    /// Adds item `id` to `out`: a tab, a folder (its pages, past wubble's folder depth), or the
    /// tabs of another container such as a split view, in the container's place.
    fn node(&mut self, id: &'a str, depth: usize, out: &mut Vec<Bookmark>) {
        let Some(item) = self.items.get(id).copied().filter(|_| self.seen.insert(id)) else {
            self.skipped += 1;
            return;
        };
        let named = item.get("title").and_then(Value::as_str);
        let container = item.get("childrenIds").is_some() || self.by_parent.contains_key(id);
        match item.pointer("/data/tab") {
            // Only pages a tab can open again: http(s), not too long, within the import's room.
            Some(tab) => match tab.get("savedURL").and_then(Value::as_str).filter(|u| {
                let scheme = u.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
                let room = self.pages < MAX_PAGES;
                room && u.len() <= MAX_URL && matches!(scheme.as_deref(), Some("http" | "https"))
            }) {
                Some(url) => {
                    self.pages += 1;
                    let name = named
                        .filter(|t| !t.trim().is_empty())
                        .or_else(|| tab.get("savedTitle").and_then(Value::as_str));
                    out.push(Bookmark::Page(Page {
                        url: url.to_owned(),
                        title: title(name.unwrap_or_default()),
                    }));
                }
                None => self.skipped += 1,
            },
            None if depth < MAX_DEPTH && item.pointer("/data/list").is_some() => {
                let children = self.children(id, depth + 1);
                if depth < MAX_FOLDER_DEPTH {
                    let name = title(named.unwrap_or_default());
                    out.push(Bookmark::Folder { name, children });
                } else {
                    out.extend(pages(children).into_iter().map(Bookmark::Page));
                }
            }
            None if depth < MAX_DEPTH && container => {
                let children = self.children(id, depth + 1);
                out.extend(children);
            }
            None => self.skipped += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse` of text.
    fn read(sidebar: &str, routing: Option<&str>, profile: &str) -> Option<Imported> {
        parse(sidebar.as_bytes(), routing.map(str::as_bytes), profile)
    }

    fn page(title: &str, url: &str) -> Bookmark {
        Bookmark::Page(Page {
            url: url.into(),
            title: title.into(),
        })
    }

    fn open(title: &str, url: &str) -> Page {
        Page {
            url: url.into(),
            title: title.into(),
        }
    }

    fn folder(name: &str, children: Vec<Bookmark>) -> Bookmark {
        Bookmark::Folder {
            name: name.into(),
            children,
        }
    }

    fn rule(destination: &str, components: &str) -> String {
        format!(r#"{{"id":"r","destination":{destination},"sourceComponents":[{components}]}}"#)
    }

    fn to_space(id: &str) -> String {
        format!(r#"{{"space":{{"_0":{{"space":{{"_0":"{id}"}}}}}}}}"#)
    }

    fn url_match(kind: &str, text: &str) -> String {
        format!(
            r#"{{"id":"c","componentType":{{"urlMatch":{{"_0":{{"{kind}":{{}}}},"_1":"{text}"}}}}}}"#
        )
    }

    const SIDEBAR: &str = r#"{"sidebar":{"containers":[{"global":{}},{
        "topAppsContainerIDs":[{"default":true},"fav",{"custom":{"_0":{"directoryBasename":"Profile 2"}}},"fav2"],
        "spaces":["s1",{"id":"s1","title":"Work","profile":{"default":true},"customInfo":{"iconType":{"emoji_v2":"💼"},
                        "windowTheme":{"primaryColorPalette":{"midTone":{"red":0.094,"green":0.514,"blue":0.722,"alpha":1,"colorSpace":"extendedSRGB"}},
                                       "background":{"single":{"_0":{"style":{"color":{"_0":{"blendedGradient":{"_0":{"baseColors":[
                                         {"red":-0.1,"green":1.2,"blue":0.5},{"red":1,"green":0,"blue":0},{"red":0,"green":0,"blue":1},{"red":1,"green":1,"blue":1}]}}}}}}}}}},
                        "newContainerIDs":[{"unpinned":{}},"u1",{"pinned":{}},"p1"]},
                  "s2",{"id":"s2","title":"","containerIDs":["unpinned","u2","pinned","p2"]},
                  "s3",{"id":"s3","title":"Other","profile":{"custom":{"_0":{"directoryBasename":"Profile 2"}}},"newContainerIDs":[{"pinned":{}},"p3"]}],
        "items":["p1",{"id":"p1","childrenIds":["t2","f1","sv","t1"],"data":{"itemContainer":{}}},
                 {"id":"sv","parentID":"p1","childrenIds":["t9"],"data":{"splitView":{}}},
                 {"id":"t9","parentID":"sv","title":"S","data":{"tab":{"savedURL":"https://s.test/"}}},
                 {"id":"t1","parentID":"p1","title":null,"data":{"tab":{"savedURL":"https://a.test/","savedTitle":"A"}}},
                 {"id":"f1","parentID":"p1","title":"Docs","childrenIds":["t3","t4","f1"],"data":{"list":{}}},
                 {"id":"t2","parentID":"p1","title":"Named","data":{"tab":{"savedURL":"https://b.test/","savedTitle":"B"}}},
                 {"id":"t3","parentID":"f1","title":"C","data":{"tab":{"savedURL":"https://c.test/"}}},
                 {"id":"t4","parentID":"f1","title":"J","data":{"tab":{"savedURL":"javascript:alert(1)"}}},
                 {"id":"u1x","parentID":"u1","title":"Unpinned","data":{"tab":{"savedURL":"https://u.test/"}}},
                 {"id":"t5","parentID":"p2","title":"E","data":{"tab":{"savedURL":"https://e.test/"}}},
                 {"id":"a5","parentID":"p2","title":"E2","data":{"tab":{"savedURL":"https://e2.test/"}}},
                 {"id":"t6","parentID":"p3","title":"O","data":{"tab":{"savedURL":"https://o.test/"}}},
                 {"id":"t7","parentID":"fav","title":"F","data":{"tab":{"savedURL":"https://f.test/"}}},
                 {"id":"t8","parentID":"fav2","title":"G","data":{"tab":{"savedURL":"https://g.test/"}}}]}]}}"#;

    #[test]
    fn reads_each_spaces_pinned_tree_in_order() {
        let s = read(SIDEBAR, None, "Default").unwrap();
        assert_eq!(s.spaces.len(), 2, "the other profile's space is left out");
        let work = &s.spaces[0];
        assert_eq!((work.name.as_str(), work.icon.as_str()), ("Work", "💼"));
        assert_eq!(
            work.pinned,
            [
                page("Named", "https://b.test/"),
                folder("Docs", vec![page("C", "https://c.test/")]),
                page("S", "https://s.test/"),
                page("A", "https://a.test/")
            ],
            "a split view's tabs keep its place"
        );
        assert_eq!(s.spaces[1].name, "Space 2", "an untitled space gets a name");
        assert_eq!(
            s.spaces[1].pinned,
            [page("E", "https://e.test/"), page("E2", "https://e2.test/")],
            "the old container list is read too, and parentID children keep file order"
        );
        assert_eq!(s.essentials, [open("F", "https://f.test/")]);
        assert_eq!(
            (
                s.spaces[0].id.as_str(),
                s.spaces[1].id.as_str(),
                s.favorites.as_str()
            ),
            ("s1", "s2", "fav"),
            "Arc's ids, so the store takes each once"
        );
        assert_eq!(
            s.skipped, 2,
            "the javascript: tab and the folder that holds itself"
        );
    }

    #[test]
    fn a_spaces_colours_are_its_accent_and_dyes() {
        let s = read(SIDEBAR, None, "Default").unwrap();
        let work = &s.spaces[0];
        assert_eq!(work.accent.as_deref(), Some("#1883B8"));
        assert_eq!(
            work.dyes,
            ["#00FF80", "#FF0000", "#0000FF"],
            "clamped, and at most three"
        );
        assert_eq!(
            (s.spaces[1].accent.as_deref(), s.spaces[1].dyes.len()),
            (None, 0),
            "a space without a theme keeps wubble's"
        );
        let bad = SIDEBAR.replace(r#""red":0.094"#, r#""red":"x""#);
        let s = read(&bad, None, "Default").unwrap();
        assert_eq!(
            s.spaces[0].accent, None,
            "a colour without a number is none"
        );
    }

    #[test]
    fn profiles_names_each_profile_once_in_order() {
        assert_eq!(profiles(SIDEBAR.as_bytes()), ["Default", "Profile 2"]);
        let other_first = SIDEBAR.replace(
            r#""s3",{"id":"s3""#,
            r#""s0",{"id":"s0","profile":{"custom":{"_0":{"directoryBasename":"Profile 3"}}}},"s3",{"id":"s3""#,
        );
        assert_eq!(
            profiles(other_first.as_bytes()),
            ["Default", "Profile 3", "Profile 2"]
        );
        assert!(profiles(b"not json").is_empty());
        assert!(profiles(b"{}").is_empty());
        let unknown =
            r#"{"sidebar":{"containers":[{"items":[],"spaces":[{"profile":{"other":{}}}]}]}}"#;
        assert!(
            profiles(unknown.as_bytes()).is_empty(),
            "a marker naming no folder"
        );
    }

    #[test]
    fn unpinned_tabs_open_in_their_space_without_folders() {
        let json = SIDEBAR.replace(
            r#"{"id":"u1x","parentID":"u1","#,
            r#"{"id":"uf","parentID":"u1","title":"Loose","childrenIds":["u2x"],"data":{"list":{}}},
               {"id":"u2x","parentID":"uf","title":"In","data":{"tab":{"savedURL":"https://in.test/"}}},
               {"id":"u1x","parentID":"u1","#,
        );
        let s = read(&json, None, "Default").unwrap();
        assert_eq!(
            s.spaces[0].open,
            [
                open("In", "https://in.test/"),
                open("Unpinned", "https://u.test/")
            ]
        );
        assert!(s.spaces[1].open.is_empty());
        let only_open = SIDEBAR.replace(
            r#""newContainerIDs":[{"unpinned":{}},"u1",{"pinned":{}},"p1"]"#,
            r#""newContainerIDs":[{"unpinned":{}},"u1"]"#,
        );
        let s2 = read(&only_open, None, "Default").unwrap();
        assert_eq!(
            (s2.spaces[0].name.as_str(), s2.spaces[0].pinned.len()),
            ("Work", 0)
        );
        assert_eq!(s2.spaces[0].open, [open("Unpinned", "https://u.test/")]);
        assert!(s.routes.is_empty(), "no routing file, no routes");
    }

    #[test]
    fn routes_to_this_profiles_spaces_are_read() {
        let rules = [
            rule(&to_space("s1"), &url_match("contains", " meet.google.com ")),
            rule(&to_space("s2"), &url_match("matches", "linear.app")),
            rule(
                r#"{"space":{"_0":{"mostRecent":{}}}}"#,
                &url_match("contains", "a.test"),
            ),
            rule(r#"{"littleArc":{}}"#, &url_match("contains", "a.test")),
            rule(&to_space("s3"), &url_match("contains", "other.test")),
            rule(&to_space("nope"), &url_match("contains", "a.test")),
            rule(
                &to_space("s1"),
                &format!(
                    "{},{}",
                    url_match("contains", "a.test"),
                    url_match("contains", "b.test")
                ),
            ),
            rule(&to_space("s1"), &url_match("regexMatches", "a.test")),
            rule(&to_space("s1"), &url_match("contains", " ")),
            rule(
                &to_space("s1"),
                &url_match("contains", &"a".repeat(MAX_ROUTE_TEXT + 1)),
            ),
            rule(
                &to_space("s1"),
                r#"{"id":"c","componentType":{"sourceApp":{}}}"#,
            ),
            r#""not a rule""#.to_owned(),
        ];
        let routing = format!(r#"{{"version":1,"rules":[{}]}}"#, rules.join(","));
        let s = read(SIDEBAR, Some(&routing), "Default").unwrap();
        let want = [
            ImportedRoute {
                pattern: "meet.google.com".into(),
                matching: Match::Contains,
                space: 0,
            },
            ImportedRoute {
                pattern: "linear.app".into(),
                matching: Match::EqualTo,
                space: 1,
            },
        ];
        assert_eq!(s.routes, want);
        assert_eq!(s.skipped, 2 + 10, "the sidebar's two and ten rules");
        let other = read(SIDEBAR, Some(&routing), "Profile 2").unwrap();
        assert_eq!(other.routes.len(), 1, "a space's index in its own profile");
        assert_eq!(
            (other.routes[0].pattern.as_str(), other.routes[0].space),
            ("other.test", 0)
        );
    }

    #[test]
    fn routes_past_the_cap_or_in_a_bad_file_are_skipped() {
        let rules = vec![rule(&to_space("s1"), &url_match("contains", "a.test")); MAX_ROUTES + 2];
        let s = read(
            SIDEBAR,
            Some(&format!(r#"{{"rules":[{}]}}"#, rules.join(","))),
            "Default",
        )
        .unwrap();
        assert_eq!((s.routes.len(), s.skipped), (MAX_ROUTES, 2 + 2));
        for bad in ["not json", r#"{"rules":{}}"#] {
            let s = read(SIDEBAR, Some(bad), "Default").unwrap();
            assert!(s.routes.is_empty(), "{bad}");
            assert_eq!(
                (s.spaces.len(), s.skipped),
                (2, 2 + 1),
                "a bad routing file leaves the spaces: {bad}"
            );
        }
    }

    #[test]
    fn another_profile_gets_only_its_own_spaces() {
        let s = read(SIDEBAR, None, "Profile 2").unwrap();
        assert_eq!(s.spaces.len(), 1);
        assert_eq!(s.spaces[0].pinned, [page("O", "https://o.test/")]);
        assert_eq!(s.essentials, [open("G", "https://g.test/")]);
    }

    #[test]
    fn deep_folders_give_their_pages_up_and_cycles_stay_linear() {
        let mut items = String::new();
        for i in 0..200 {
            items.push_str(&format!(
                r#"{{"id":"f{i}","title":"f","childrenIds":["t{i}","f{}","f0","f{i}"],"data":{{"list":{{}}}}}},
                   {{"id":"t{i}","title":"T","data":{{"tab":{{"savedURL":"https://t.test/{i}"}}}}}},"#,
                i + 1
            ));
        }
        let json = format!(
            r#"{{"sidebar":{{"containers":[{{"spaces":[{{"title":"S","newContainerIDs":[{{"pinned":{{}}}},"p"]}}],
               "items":[{items}{{"id":"p","childrenIds":["f0","f0"]}}]}}]}}}}"#
        );
        let s = read(&json, None, "Default").unwrap();
        let mut depth = 0;
        let mut node = &s.spaces[0].pinned[0];
        while let Bookmark::Folder { children, .. } = node {
            depth += 1;
            node = children.last().unwrap();
        }
        assert_eq!(depth, MAX_FOLDER_DEPTH, "folders stop at wubble's depth");
        assert_eq!(
            pages(s.spaces[0].pinned.clone()).len(),
            MAX_DEPTH,
            "pages to the read depth are kept"
        );
    }

    #[test]
    fn spaces_past_the_cap_are_skipped_unread() {
        let spaces: Vec<String> = (0..=MAX_SPACES)
            .map(|i| format!(r#"{{"title":"S{i}","newContainerIDs":[{{"pinned":{{}}}},"p{i}"]}}"#))
            .collect();
        let items: Vec<String> = (0..=MAX_SPACES)
            .map(|i| format!(r#"{{"id":"t{i}","parentID":"p{i}","data":{{"tab":{{"savedURL":"javascript:{i}"}}}}}}"#))
            .collect();
        let json = format!(
            r#"{{"sidebar":{{"containers":[{{"spaces":[{}],"items":[{}]}}]}}}}"#,
            spaces.join(","),
            items.join(",")
        );
        let s = read(&json, None, "Default").unwrap();
        assert_eq!(s.spaces.len(), MAX_SPACES);
        assert_eq!(
            s.skipped,
            MAX_SPACES + 1,
            "each kept space's bad tab, and the space past the cap"
        );
    }

    #[test]
    fn a_file_without_spaces_or_not_utf8_is_no_sidebar() {
        // "Work" with a Latin-1 é: a byte that is no UTF-8 inside a string.
        let mut latin1 = SIDEBAR.as_bytes().to_vec();
        let at = SIDEBAR.find("Work").unwrap() + 1;
        latin1[at] = 0xE9;
        let cases: [(&str, &[u8]); 5] = [
            ("empty object", b"{}"),
            ("not json", b"not json"),
            ("nothing", b""),
            ("a Latin-1 byte in a title", &latin1),
            ("a lone continuation byte", b"\x80{\"sidebar\":{}}"),
        ];
        for (name, bytes) in cases {
            assert_eq!(parse(bytes, None, "Default"), None, "{name}");
            assert!(profiles(bytes).is_empty(), "{name}");
        }
        let skipped = read(SIDEBAR, None, "Default").unwrap().skipped;
        let bad_routing = parse(
            SIDEBAR.as_bytes(),
            Some(b"{\"rules\":[\"\xff\"]}"),
            "Default",
        );
        assert_eq!(
            bad_routing.map(|s| s.skipped),
            Some(skipped + 1),
            "a routing file that is not UTF-8 counts as one skipped"
        );
    }

    #[test]
    fn pages_past_the_caps_are_left_out() {
        let tabs = |n: usize, url: &dyn Fn(usize) -> String, title: &str| {
            let items: Vec<String> = (0..n)
                .map(|i| {
                    format!(
                        r#"{{"id":"t{i}","parentID":"p","title":"{title}","data":{{"tab":{{"savedURL":"{}"}}}}}}"#,
                        url(i)
                    )
                })
                .collect();
            let json = format!(
                r#"{{"sidebar":{{"containers":[{{"spaces":[{{"id":"s","newContainerIDs":[{{"pinned":{{}}}},"p"]}}],"items":[{}]}}]}}}}"#,
                items.join(",")
            );
            read(&json, None, "Default").unwrap()
        };
        let short = |i: usize| format!("https://t.test/{i}");
        let s = tabs(MAX_PAGES + 2, &short, "T");
        assert_eq!(
            (s.spaces[0].pinned.len(), s.skipped),
            (MAX_PAGES, 2),
            "pages past the import's room"
        );
        let long = |i: usize| format!("https://t.test/{}", "a".repeat(MAX_URL - 15 + i));
        let s = tabs(2, &long, "T");
        assert_eq!(
            (s.spaces[0].pinned.len(), s.skipped),
            (1, 1),
            "an address of MAX_URL bytes is kept, one past it left out"
        );
        let s = tabs(1, &short, &"x".repeat(MAX_TITLE + 9));
        let Bookmark::Page(page) = &s.spaces[0].pinned[0] else {
            panic!("a page")
        };
        assert_eq!(page.title.chars().count(), MAX_TITLE, "a title is cut");
    }
}
