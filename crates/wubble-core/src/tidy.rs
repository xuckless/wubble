//! Tab tidy: group a Space's tabs into folders by site, and find duplicate tabs.
//!
//! Pure planning over what the host reports. Neither Zen's folders (`ZenFolders.mjs` only
//! groups the tabs the user selected) nor Firefox has a group-by-site or an undo, so this is
//! written for wubble. The site is the registrable domain, which the host computes (Chromium's
//! `GetDomainAndRegistry`; the store has no public-suffix list): `site: impl Fn(&str) -> Option<String>`,
//! the same shape as [`crate::click_guard`].
//!
//! Dropped from 0.6.6: the walk of the model (the host passes the tabs in order, with their
//! facts) and the `psl` crate (the host's `site`).

use std::collections::HashMap;

use crate::state::{ContainerId, Folder, ItemId, Node, SpaceId};
use crate::url::{is_web, url_key};

/// Fewest unpinned top-level tabs of one site that make a folder.
pub const MIN_GROUP: usize = 2;

/// The tabs of one site and the folder name they get.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub tabs: Vec<ItemId>,
}

/// For each site with at least [`MIN_GROUP`] tabs (or one, when a folder in `folders` already
/// bears the site's name, ignoring case), the site's tabs in their order. `tabs` are the
/// space's unpinned top-level tabs (id, address) in order: pinned tabs and tabs already in a
/// folder are the host's to leave out. Groups come in the order of each site's first tab.
pub fn plan_groups<S: AsRef<str>>(
    site: impl Fn(&str) -> Option<String>,
    tabs: &[(ItemId, &str)],
    folders: &[S],
) -> Vec<Group> {
    let mut groups: Vec<Group> = vec![];
    for &(id, url) in tabs {
        let Some(site) = site(url).filter(|_| is_web(url)) else {
            continue;
        };
        match groups.iter_mut().find(|g| g.name == site) {
            Some(g) => g.tabs.push(id),
            None => groups.push(Group {
                name: site,
                tabs: vec![id],
            }),
        }
    }
    groups.retain(|g| {
        g.tabs.len() >= MIN_GROUP
            || folders
                .iter()
                .any(|f| f.as_ref().eq_ignore_ascii_case(&g.name))
    });
    groups
}

/// What a tidy changed in a Space, kept to undo it (`Action::UndoTidyTabs`): the Space's tab list as
/// it was, the folders the tidy added rows to as they were, and the folders it made.
#[derive(Debug, Clone, PartialEq)]
pub struct Tidied {
    pub space: SpaceId,
    pub tabs: Vec<Node>,
    pub folders: Vec<(ItemId, Folder)>,
    pub made: Vec<ItemId>,
}

/// The toast after a tidy of `tabs` rows into `folders` folders.
pub fn summary(tabs: usize, folders: usize) -> String {
    let s = |n: usize| if n == 1 { "" } else { "s" };
    format!(
        "Grouped {tabs} tab{} into {folders} folder{}",
        s(tabs),
        s(folders)
    )
}

/// One tab of a Space as the duplicate rule sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tab {
    pub id: ItemId,
    pub url: String,
    pub container: ContainerId,
    pub pinned: bool,
    /// On screen in a window.
    pub shown: bool,
    /// In a window of its own.
    pub windowed: bool,
}

/// The tabs to close as duplicates: of the tabs with the same address (scheme, `www.` and
/// fragment do not count), all but one. The one kept is a pinned tab, else a tab on screen,
/// else the first. Pinned tabs, tabs on screen, tabs in their own window and internal pages
/// are never closed.
pub fn duplicates(tabs: &[Tab]) -> Vec<ItemId> {
    let mut groups: Vec<Vec<&Tab>> = vec![];
    let mut at: HashMap<(&ContainerId, String), usize> = HashMap::new();
    for t in tabs.iter().filter(|t| is_web(&t.url) && !t.windowed) {
        // containers have separate cookie jars: the same page in two is two sessions
        let key = (
            &t.container,
            url_key(t.url.split('#').next().unwrap_or(&t.url)),
        );
        let i = *at.entry(key).or_insert_with(|| {
            groups.push(vec![]);
            groups.len() - 1
        });
        groups[i].push(t);
    }
    groups
        .into_iter()
        .flat_map(|g| {
            let keep = g
                .iter()
                .find(|t| t.pinned)
                .or_else(|| g.iter().find(|t| t.shown))
                .unwrap_or(&g[0])
                .id;
            g.into_iter()
                .filter(move |t| t.id != keep && !t.pinned && !t.shown)
                .map(|t| t.id)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url::host_key;

    #[test]
    fn the_summary_counts_in_the_singular_and_the_plural() {
        assert_eq!(summary(1, 1), "Grouped 1 tab into 1 folder");
        assert_eq!(summary(5, 2), "Grouped 5 tabs into 2 folders");
    }

    fn ids(urls: &[&'static str]) -> Vec<(ItemId, &'static str)> {
        urls.iter()
            .enumerate()
            .map(|(i, u)| (ItemId(i as u64), *u))
            .collect()
    }

    fn group(name: &str, tabs: &[u64]) -> Group {
        Group {
            name: name.into(),
            tabs: tabs.iter().map(|&t| ItemId(t)).collect(),
        }
    }

    /// The last two labels of the host, as a stand-in for the registrable domain.
    fn site(url: &str) -> Option<String> {
        let labels: Vec<_> = host_key(url)?.split('.').map(str::to_owned).collect();
        Some(labels[labels.len().saturating_sub(2)..].join("."))
    }

    #[test]
    fn groups_need_two_tabs_or_a_folder_of_the_name() {
        for (name, urls, folders, want) in [
            (
                "two of a site, in first-tab order",
                vec![
                    "https://a.x.com/",
                    "https://solo.test/",
                    "https://b.x.com/",
                    "https://y.org/",
                    "https://y.org/2",
                ],
                vec![],
                vec![group("x.com", &[0, 2]), group("y.org", &[3, 4])],
            ),
            (
                "a lone tab joins a folder of its site, ignoring case",
                vec!["https://x.com/1", "https://z.com/"],
                vec!["Z.COM"],
                vec![group("z.com", &[1])],
            ),
            (
                "internal and blank pages",
                vec!["chrome://a/", "chrome://a/", "about:blank", ""],
                vec![],
                vec![],
            ),
        ] {
            assert_eq!(plan_groups(site, &ids(&urls), &folders), want, "{name}");
        }
    }

    fn tab(id: u64, url: &str) -> Tab {
        Tab {
            id: ItemId(id),
            url: url.into(),
            ..Tab::default()
        }
    }

    fn close(tabs: &[Tab]) -> Vec<u64> {
        duplicates(tabs).into_iter().map(|t| t.0).collect()
    }

    #[test]
    fn duplicates_keep_the_pinned_then_the_shown_then_the_first() {
        let base = || {
            vec![
                tab(0, "https://d.test/a"),
                tab(1, "https://www.d.test/a#frag"),
                tab(2, "http://d.test/a"),
                tab(3, "https://e.test/"),
                tab(4, "https://e.test/"),
                tab(5, "https://other.test/"),
                tab(6, "chrome://settings"),
                tab(7, "chrome://settings"),
            ]
        };
        assert_eq!(close(&base()), vec![1, 2, 4], "the first is kept");
        let mut shown = base();
        shown[4].shown = true;
        assert_eq!(close(&shown), vec![1, 2, 3], "the shown one is kept");
        let mut pinned = base();
        pinned[4].shown = true;
        pinned[2].pinned = true;
        pinned[0].pinned = true;
        assert_eq!(
            close(&pinned),
            vec![1, 3],
            "a pinned one wins and is never closed"
        );
    }

    #[test]
    fn duplicates_read_an_empty_path_as_slash_but_keep_path_case() {
        assert_eq!(
            close(&[tab(0, "https://d.test"), tab(1, "https://d.test/")]),
            vec![1],
            "no path and / are the same address"
        );
        assert_eq!(
            close(&[tab(0, "https://d.test/a"), tab(1, "https://d.test/a/")]),
            Vec::<u64>::new(),
            "a trailing slash past the first segment is a different address"
        );
        assert_eq!(
            close(&[tab(0, "https://d.test/Page"), tab(1, "https://d.test/page")]),
            Vec::<u64>::new(),
            "path case is significant"
        );
    }

    #[test]
    fn duplicates_in_other_containers_or_windows_are_kept() {
        let mut tabs = vec![
            tab(0, "https://c.test/"),
            tab(1, "https://c.test/"),
            tab(2, "https://c.test/"),
        ];
        tabs[1].container = ContainerId("1".into());
        assert_eq!(close(&tabs), vec![2]);
        tabs[2].windowed = true;
        assert_eq!(close(&tabs), Vec::<u64>::new());
    }
}
