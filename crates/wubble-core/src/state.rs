//! The store's state: what is saved ([`Saved`], one JSON document) and what lives only while
//! Chrome runs ([`Session`]: the tabs Chrome reported, pending opens, the peek, the surfaces).
//!
//! A sidebar row is an [`ItemId`] with the page it opens when it has no tab; which Chrome tab
//! shows it is the session's ([`Tab::holder`]), so a restart keeps every row and forgets the tabs.
//! Pinned rows and folders live in a space's `pinned` tree, unpinned rows and folders (tidy's, as
//! 0.6.6 made them) in its `tabs` tree, essentials in one list per container: each is a [`Place`].
//!
// Ported from the design, xuckless/the-wallpaper-project `src/wubble/browser/model.ts` (`Space`,
// `SplitGroup`, closed-tab undo, sidebar mode and width) and `src/wubble/core/tokens.ts` (`spaces`,
// `chrome.sidebar*`), the owner's own; and from Zen `src/zen/spaces/ZenSpaceManager.mjs`
// (a space's `uuid`, `name`, `icon`, `theme`, `containerTabId`), `src/zen/folders/ZenFolders.mjs`
// (`zen.folders.max-subfolders`) and `src/zen/tabs/ZenPinnedTabManager.mjs` (`zen.tabs.essentials.max`,
// essentials per container as `zen.workspaces.separate-essentials`) (MPL-2.0).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::arc::Bookmark;
use crate::archive::{Archive, Archived};
use crate::autofill::Autofill;
use crate::autoscroll::Pointer;
use crate::boost::Boost;
use crate::boosting::{Editor, SiteRows, SponsorTab};
use crate::extpanel::ExtPanel;
use crate::media::downloader::{Downloader, MediaPrefs};
use crate::notices::Notices;
use crate::pagetheme::ThemeTable;
use crate::pagetools::{PageToolPrefs, Tools};
use crate::prompts::{Asked, Indicator, Prompting};
use crate::quit::QuitGuard;
use crate::routing::Route;
use crate::sitesound::Mute;
use crate::sleep::{Busy, Liveness, SleepPolicy};
use crate::split::Split;
use crate::sponsor;
use crate::startbar::Placement;
use crate::surface::{Phase, Surface};
use crate::tabmarks::Marks;
use crate::tabmenu::Menu;
use crate::tidy::Tidied;
use crate::touch::{InputKind, SpaceSwipe};
use crate::video::{Overlay, Rect, Slot, VideoPrefs};

/// The saved document's format; bump it with a migration when a field changes meaning.
pub const SCHEMA: u32 = 1;
/// What a tab the store opens without a page of its own loads.
pub const NEW_TAB: &str = "chrome://newtab/";
/// wubble's start page, which Chrome's new tab page opens (//wubble/pages.h `kStartUrl`).
pub const START_PAGE: &str = "chrome://wubble-start/";

/// Whether a page is the start page: Chrome's new tab page, as a new row has it until it loads, or
/// wubble's own.
pub fn is_start_page(url: &str) -> bool {
    url == NEW_TAB || url == START_PAGE
}
/// Helium's first-run page (`chrome::kHeliumSetupURL`): every launch opens it until the setup finishes.
pub const SETUP: &str = "chrome://setup/";
pub const MAX_ESSENTIALS: usize = 12;
/// Folder levels in a pinned tree (Zen's `zen.folders.max-subfolders`).
pub const MAX_FOLDER_DEPTH: usize = 5;
/// Recently closed tabs kept for undo.
pub const MAX_CLOSED: usize = 12;
/// An extension panel's width, px, on the φ scale (13·φ^(n/2), as `shell/src/core/tokens.ts`): narrowest, the sheet's
/// width at first, widest.
pub const PANEL_MIN: u32 = 233;
pub const PANEL_DEFAULT: u32 = 377;
pub const PANEL_MAX: u32 = 610;
/// Docked DevTools' width, px: wubble 0.6.6's (`split.rs` SourceSeam: 320–720, 480 at first, the keys' 24 px step).
pub const DEVTOOLS_MIN: u32 = 320;
pub const DEVTOOLS_DEFAULT: u32 = 480;
pub const DEVTOOLS_MAX: u32 = 720;
pub const DEVTOOLS_STEP: u32 = 24;
/// The extended sidebar's width range and default, px: the shell's φ scale (shell/src/core/tokens.ts chrome
/// `sidebarMin`, `sidebarMax`, `sidebarDefault`: 13·φ^5, 13·φ^6.5, 13·φ^5.5, rounded down).
pub const SIDEBAR_MIN: u32 = 144;
pub const SIDEBAR_MAX: u32 = 296;
pub const SIDEBAR_DEFAULT: u32 = 183;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);
    )*};
}

ids!(
    /// A Chrome tab, as the host maps Chrome's tab handles. Never made by the store.
    TabId,
    SpaceId,
    /// A sidebar row or folder.
    ItemId,
    /// An `Effect::OpenTab` waiting for its `Action::TabOpened`.
    RequestId,
    /// A browser window, as the host maps Chrome's.
    WindowId
);

/// A storage partition (Brave's containers, via Helium); the empty id is the default one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContainerId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub url: String,
    pub title: String,
}

impl Page {
    /// Chrome's report of a page, with `known`'s title where Chrome has none for the same address
    /// (a restored tab not loaded yet, a page loading; the host sends no address in its place): a
    /// row keeps its title across a relaunch and a reload.
    pub fn titled(mut self, known: Option<&Page>) -> Page {
        if let Some(known) = known.filter(|k| {
            self.title.is_empty() && crate::url::url_key(&k.url) == crate::url::url_key(&self.url)
        }) {
            self.title.clone_from(&known.title);
        }
        self
    }
}

/// A space's tint: its accent and the three dyes of its backdrop on wubble's dark shell (`#rrggbb`), the same for the
/// light appearance, how strongly the tint shows and its grain, and the colour editor's record once the Space has
/// colours of its own (`palette`, else its accent is a Space colour's or Arc's). The store derives `dye` (from the
/// accent or the palette), `light`, `strength` and `handles` (theme.rs `Theme::edited`, `Theme::shaded`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub accent: String,
    pub dye: [String; 3],
    pub light: Shade,
    /// How strongly the tint shows, 0..1 (`palette::alpha`): 0.5 is the design's.
    pub intensity: f64,
    /// The tint's alpha at `intensity` over the design's (theme.rs `shaded`): what the liquid's strength is multiplied by.
    pub strength: f64,
    /// The grain over the tint, 0..1: none by default.
    pub grain: f64,
    pub palette: Option<crate::palette::Palette>,
    /// Where the editor's field shows the colours (its handles, the palette's or the accent's), dark.
    pub handles: Vec<Handle>,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            accent: String::new(),
            dye: Default::default(),
            light: Shade::default(),
            intensity: 0.5,
            strength: 1.0,
            grain: 0.0,
            palette: None,
            handles: Vec::new(),
        }
    }
}

/// An appearance's accent and dyes, `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shade {
    pub accent: String,
    pub dye: [String; 3],
}

/// A handle of the colour editor's field: where it sits (0..1, y down) and its colour.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Handle {
    pub x: f64,
    pub y: f64,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    /// The design's icon id, or an emoji (Arc).
    pub icon: String,
    pub theme: Theme,
    /// Every tab of the space is in this partition.
    pub container: ContainerId,
    /// Pinned rows and folders.
    pub pinned: Vec<Node>,
    /// Unpinned rows, top first.
    pub tabs: Vec<Node>,
    /// The selected row, shown when the space is.
    pub active: Option<ItemId>,
    pub split: Option<Split>,
    /// Overrides the global sleep policy.
    pub sleep: Option<SleepPolicy>,
    /// The space agent sessions open their tabs in (`agent_space`): made with the first, kept
    /// (and renamed or deleted) as any space.
    pub agent: bool,
}

/// The Agent space as the store makes it: name, icon (an emoji, as Arc's are; the design has no
/// agent space) and the design's space whose colours it takes.
pub const AGENT_SPACE: (&str, &str, usize) = ("Agent", "agent", 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Node {
    Row(ItemId),
    Folder(ItemId),
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub name: String,
    pub collapsed: bool,
    pub children: Vec<Node>,
}

/// A list of nodes. `Essentials` hold rows only; a row under `Tabs` (in a folder or not) is unpinned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Pinned(SpaceId),
    Tabs(SpaceId),
    Folder(ItemId),
    Essentials(ContainerId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SidebarMode {
    #[default]
    Extended,
    Rail,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sidebar {
    pub mode: SidebarMode,
    /// The extended width, px.
    pub width: u32,
}

impl Default for Sidebar {
    fn default() -> Self {
        Sidebar {
            mode: SidebarMode::Extended,
            width: SIDEBAR_DEFAULT,
        }
    }
}

/// How the shell moves (wubble's settings page, Appearance): `breathe` keeps the liquid behind the window and the start
/// page's bubble drifting at rest, as the design's do, where by default they stop and cost nothing; `calm` is the
/// design's Calmer motion (controls settle at once, without stretch or overshoot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub breathe: bool,
    pub calm: bool,
    /// Touch-sized rows (44 px): under a finger (`Auto`), always or never (0.6.6's `ui.touch_sizing`).
    pub touch: crate::touch::Sizing,
    /// Light or dark, or the device's: what pages are told to prefer.
    pub scheme: Scheme,
    /// Text selected in pages takes the Space's accent (theme.rs `selection_css`): on, as Phi has it.
    pub selection_tint: bool,
    /// The page's own colour (its theme-color, else its top row) rings the page instead of the Space's tint: off.
    pub page_colour: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            breathe: false,
            calm: false,
            touch: crate::touch::Sizing::default(),
            scheme: Scheme::default(),
            selection_tint: true,
            page_colour: false,
        }
    }
}

/// The appearance asked for (Settings > Appearance, Phi's System/Light/Dark): the device's, light or dark. Pages are
/// told it (`prefers-color-scheme`) where their site has no theme of its own (`pagetheme.rs`); wubble's own window
/// stays dark until it has a light look (docs/decisions.md, "Light and dark").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Scheme {
    /// Pages follow the device, as they did before the setting (engine/patches/native-dark.patch).
    #[default]
    System,
    Light,
    Dark,
}

/// Agent sessions (wubble's settings page, Agents (MCP)): `host` lets an agent app reach the browser
/// over Chrome's DevTools protocol on a socket only this user can open, each connection approved
/// in Chrome's own dialog (docs/decisions.md "Agent hosting"). Off by default: nothing listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Agents {
    pub host: bool,
}

/// The agent apps' MCP files (`harness.rs`): the entries wubble wrote, by app id, as it wrote
/// them (it removes and refreshes only what is still that), and the apps the owner took wubble
/// out of (hosting does not add it back).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct McpApps {
    pub added: BTreeMap<String, serde_json::Value>,
    pub left_out: BTreeSet<String>,
}

/// A closed tab, for undo: the row it was, where it was and what it showed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Closed {
    /// `None` in a document saved before rows came back as themselves.
    pub row: Option<ItemId>,
    pub page: Page,
    pub space: SpaceId,
    pub index: usize,
    /// Set for a closed folder or Space: `page` then names it (`title`) and `row` is its own id.
    pub group: Option<Group>,
}

/// What a closed folder or Space keeps of itself, to come back as a whole (Chromium's
/// `TabRestoreService` group entries; 0.6.6's `closed::Entry::Folder` and `Space`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub kind: GroupKind,
    pub name: String,
    /// A Space's icon, theme and container; unused by a folder.
    pub icon: String,
    pub theme: Theme,
    pub container: ContainerId,
    /// The rows in their order, a folder's nested ones flattened.
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GroupKind {
    #[default]
    Folder,
    Space,
}

/// A row of a closed group: its page, and where it sat (the pinned tree or not; in a folder of
/// the closed Space, by name).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub page: Page,
    pub pinned: bool,
    pub folder: Option<String>,
}

/// The saved document. Unknown fields are ignored and missing ones defaulted ([`State::load`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub schema: u32,
    /// The next id for a space, row, folder or request.
    pub next_id: u64,
    pub spaces: Vec<Space>,
    /// The space last shown: a new window shows it.
    pub last_space: SpaceId,
    /// Every row's page: a pinned row's home, an unpinned row's last page (reopened after a restart).
    pub rows: BTreeMap<ItemId, Page>,
    pub folders: BTreeMap<ItemId, Folder>,
    pub essentials: BTreeMap<ContainerId, Vec<Node>>,
    pub routes: Vec<Route>,
    /// Newest last.
    pub closed: Vec<Closed>,
    pub sidebar: Sidebar,
    /// The width extension panels open at: the last one the user set, px.
    pub panel_width: u32,
    /// Docked DevTools' width: the last one the user set, px.
    pub devtools_width: u32,
    pub sleep: SleepPolicy,
    pub appearance: Appearance,
    pub agents: Agents,
    /// Where wubble is in the agent apps' MCP files.
    pub mcp_apps: McpApps,
    /// What was imported, by id, with when (ms since the Unix epoch): each source the host
    /// imported from (its id), and Arc's spaces and Favorites (`arc:` and Arc's id), so importing
    /// the same Arc profile again adds only what is new.
    pub imported: BTreeMap<String, u64>,
    /// The video controls' per-site speeds, hidden sites and fold (`video.rs`).
    pub video: VideoPrefs,
    /// Auto-archive: its setting and the rows' last visits (`archive.rs`).
    pub archive: Archive,
    /// The rows the archive took, newest first, at most `archive::MAX_ARCHIVED`.
    pub archived: Vec<Archived>,
    /// The user's Boosts, every site's (`boost.rs`; the editor and the page scripts: `boosting.rs`).
    pub boosts: Vec<Boost>,
    /// Settings: Boosts apply to pages (off: no page gets any).
    pub boosting: bool,
    /// Settings: SponsorBlock, off until the user turns it on (`sponsor.rs`).
    pub sponsor: sponsor::Config,
    /// Reader, link hints, screenshots and the pages' default theme (`pagetools.rs`).
    pub pagetools: PageToolPrefs,
    /// Each site's page theme where it is not the default (`pagetheme.rs`).
    pub page_themes: ThemeTable,
    /// The media downloader's settings (`media::downloader`).
    pub media: MediaPrefs,
    /// Peek, full URLs, tabs kept awake, history kept, video controls, pages' motion and contrast (`prefs.rs`).
    pub browse: crate::prefs::BrowsePrefs,
    /// Settings > Updates: checks off until the user turns them on (`update.rs`).
    pub update: crate::update::UpdatePrefs,
    /// Settings: the quit key quits only when pressed twice or held (`quit.rs`).
    pub warn_quit: bool,
}

/// The `n`th default space (`theme::TABLE`'s, in turn) with id `id`.
pub fn default_space(n: usize, id: SpaceId) -> Space {
    let spaces = &crate::theme::TABLE.spaces;
    let space = &spaces[n % spaces.len()];
    let colour = crate::theme::TABLE.colour(&space.colour);
    Space {
        id,
        name: space.name.clone(),
        icon: space.icon.clone(),
        theme: Theme {
            accent: colour.accent.clone(),
            dye: colour.dye.clone().unwrap_or_default(),
            ..Theme::default()
        }
        .shaded(),
        ..Space::default()
    }
}

impl Default for Saved {
    fn default() -> Self {
        let spaces: Vec<Space> = (0..crate::theme::TABLE.spaces.len())
            .map(|n| default_space(n, SpaceId(n as u64 + 1)))
            .collect();
        Saved {
            schema: SCHEMA,
            next_id: spaces.len() as u64 + 1,
            last_space: spaces[0].id,
            spaces,
            rows: BTreeMap::new(),
            folders: BTreeMap::new(),
            essentials: BTreeMap::new(),
            routes: Vec::new(),
            closed: Vec::new(),
            sidebar: Sidebar::default(),
            panel_width: PANEL_DEFAULT,
            devtools_width: DEVTOOLS_DEFAULT,
            sleep: SleepPolicy::default(),
            appearance: Appearance::default(),
            agents: Agents::default(),
            mcp_apps: McpApps::default(),
            imported: BTreeMap::new(),
            video: VideoPrefs::default(),
            archive: Archive::default(),
            archived: Vec::new(),
            boosts: Vec::new(),
            boosting: true,
            sponsor: sponsor::Config::default(),
            pagetools: PageToolPrefs::default(),
            page_themes: ThemeTable::new(),
            media: MediaPrefs::default(),
            browse: crate::prefs::BrowsePrefs::default(),
            update: crate::update::UpdatePrefs::default(),
            warn_quit: false,
        }
    }
}

/// What holds a Chrome tab: a row, the peek, or a little window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Holder {
    Row(ItemId),
    Peek,
    LittleWindow,
}

/// A tab Chrome reported, while it lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub holder: Holder,
    /// The window it is in.
    pub window: WindowId,
    /// What it shows now.
    pub page: Page,
    pub container: ContainerId,
    pub busy: BTreeSet<Busy>,
    /// When Chrome last hid it (ms); `None` while it is visible.
    pub hidden_since: Option<u64>,
    pub liveness: Liveness,
    /// An agent session opened it, or a page of such a tab did: it never sleeps while an agent
    /// app is connected (`Session::connections`).
    #[serde(default)]
    pub agent: bool,
    /// Why its page is muted (`sitesound.rs`); Chrome's view follows `Effect::SetMuted`.
    #[serde(default)]
    pub mute: Mute,
}

impl Tab {
    /// A tab just reported: awake, idle, visible.
    pub fn new(holder: Holder, window: WindowId, page: Page, container: ContainerId) -> Tab {
        Tab {
            holder,
            window,
            page,
            container,
            busy: BTreeSet::new(),
            hidden_since: None,
            liveness: Liveness::Awake,
            agent: false,
            mute: Mute::Unmuted,
        }
    }
}

/// A page peeked over the active row (Arc's Peek, Zen's Glance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peek {
    pub window: WindowId,
    /// The row it was opened over; expanding puts it after this one.
    pub parent: Option<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Session {
    pub next_request: u64,
    /// Each window's shown space (its selected row is the space's `active`). A space is shown by
    /// one window at most, unless there are more windows than spaces.
    pub windows: BTreeMap<WindowId, SpaceId>,
    pub tabs: BTreeMap<TabId, Tab>,
    pub requests: BTreeMap<RequestId, Holder>,
    pub peek: Option<Peek>,
    /// Each window's surfaces not closed (each host view runs its own overlay machine).
    pub surfaces: BTreeMap<WindowId, BTreeMap<Surface, Phase>>,
    /// What the host was last told by `Effect::Hosting` (nothing before the first action).
    pub hosting: bool,
    /// What waits for the user's answer, oldest first (agent apps' connections and requests, pages'
    /// questions): each window's first shows in its `Surface::Sheet`.
    pub asks: Vec<Ask>,
    /// Agent apps' connections open now, by the host's id (`Action::AgentConnection`).
    pub connections: BTreeSet<String>,
    /// The video controls of each tab Chrome says has a video (`Action::VideoSnapshot`).
    pub videos: BTreeMap<TabId, TabVideo>,
    /// Each window's video controls while they show (`Surface::VideoStrip`).
    pub strips: BTreeMap<WindowId, Slot>,
    /// Each window's tab or folder menu while it shows (`Surface::Menu`).
    pub menus: BTreeMap<WindowId, Menu>,
    /// The folder whose name each window's sidebar edits (the folder menu's Rename).
    pub renaming: BTreeMap<WindowId, ItemId>,
    /// The last (ms on `Tick`'s clock, unix ms) pair the host reported: the archive's deadline
    /// on the tick's clock.
    pub clock: Option<(u64, u64)>,
    /// The sites Chrome mutes (its SOUND exceptions, `Action::SitesMuted`; a host covers its
    /// subdomains, `sitesound.rs`). Chrome owns the list; the store only reads it.
    pub muted_sites: Vec<String>,
    /// Each window's notices (`notices.rs`): the tab peek, the tooltip, the status bubble, the toast.
    #[serde(default)]
    pub notices: BTreeMap<WindowId, Notices>,
    /// Each window's sidebar swipe so far (`touch::SpaceSwipe`): input, not published.
    #[serde(skip)]
    pub swipes: BTreeMap<WindowId, SpaceSwipe>,
    /// The pointer the user is on (`touch::next`): input, not published; `touch` is what it means.
    #[serde(skip)]
    pub input: InputKind,
    /// The chrome is touch-sized: `touch::is_touch` of `Appearance::touch` and `input` (set by `reduce`).
    #[serde(default)]
    pub touch: bool,
    /// Each window's Boost editor (`Surface::Boost`).
    pub editors: BTreeMap<WindowId, Editor>,
    /// What each window's site menu and Boost button show of the page it shows (`boosting::SiteRows`).
    pub site: BTreeMap<WindowId, SiteRows>,
    /// SponsorBlock of each tab showing a YouTube video while the setting is on.
    pub sponsor: BTreeMap<TabId, SponsorTab>,
    /// The host has the page scripts (`Effect::PageScripts`) since the store loaded.
    pub scripted: bool,
    /// The selection tint each tab's document was given (`Effect::SelectionTint`, theme.rs `follow`): a document
    /// Chrome started (`Action::PageStarted`) is here, with none at first.
    pub tints: BTreeMap<TabId, String>,
    /// Each web page's colour as Chrome found it (`Action::PageColour`), while Settings shows it around the page;
    /// kept across a navigation until the new page's.
    pub page_colours: BTreeMap<TabId, String>,
    /// Reader mode, link hints, screenshots and toasts (`pagetools.rs`).
    pub pagetools: Tools,
    /// The media downloader: each tab's streams, the downloads, what the controls show.
    pub media: Downloader,
    /// Each window's middle-click autoscroll while it runs (`Surface::Autoscroll`).
    #[serde(default)]
    pub autoscroll: BTreeMap<WindowId, Pointer>,
    /// The updater in this run (`update.rs`): Settings > Updates reads it.
    #[serde(default)]
    pub update: crate::update::Status,
    /// The quit key's guard (`quit.rs`): input, not published.
    #[serde(skip)]
    pub quit: QuitGuard,
    /// Chrome's questions waiting for an answer, oldest first (`offers.rs`): not published.
    #[serde(skip)]
    pub offers: Vec<crate::offers::Offer>,
    /// What the last tidy changed, to undo it (`tidy.rs`): not published.
    #[serde(skip)]
    pub tidied: Option<Tidied>,
    /// Each window's drag of a sidebar row out of its tab list (`tabdrag.rs`, `Surface::TabDrag`).
    #[serde(default)]
    pub drags: BTreeMap<WindowId, crate::tabdrag::Drag>,
    /// Each window's extension side panel while Chrome shows one (`extpanel.rs`).
    #[serde(default)]
    pub panels: BTreeMap<WindowId, ExtPanel>,
    /// The tabs whose DevTools Chrome docks in wubble's pane (`devtools.rs`).
    #[serde(default)]
    pub devtools: BTreeSet<TabId>,
    /// Each window's autofill dropdown and save prompt while Chrome shows them (`autofill.rs`).
    #[serde(default)]
    pub autofill: BTreeMap<WindowId, Autofill>,
    /// The tabs whose page has saved logins Chrome would fill: the key chip (`Action::PasswordLogins`).
    #[serde(default)]
    pub logins: BTreeSet<TabId>,
    /// Chrome's permission prompt of each tab that has one (`prompts.rs`).
    #[serde(default)]
    pub prompts: BTreeMap<TabId, Asked>,
    /// What each window's prompt shows (`prompts::settle`; `Surface::Permission` while it is loud).
    #[serde(default)]
    pub prompting: BTreeMap<WindowId, Prompting>,
    /// Chrome's location-bar icons of each tab that has any (`prompts.rs`): the address field's badges.
    #[serde(default)]
    pub indicators: BTreeMap<TabId, Vec<Indicator>>,
    /// Where each window's command bar has its field while it is not closed (`startbar.rs`).
    #[serde(default)]
    pub bars: BTreeMap<WindowId, Placement>,
    /// The search capsule of each start page that laid one out, window px (`startbar.rs`).
    #[serde(default)]
    pub capsules: BTreeMap<TabId, Rect>,
    /// Who draws the windows' traffic lights: the shell hides its own where the system's stand in.
    #[serde(default)]
    pub lights: Lights,
    /// The system asks for a dark look (`Action::SystemScheme`). The system owns it; the store
    /// only reads it.
    #[serde(default)]
    pub system_dark: bool,
}

/// Who draws a window's traffic lights. The shell lays out their box either way and tells the host
/// where it is (`layout.content {lights}`); on macOS the system's own window buttons go there
/// (`//wubble/frame_mac.mm`: macOS's hover, full screen and tiling), so the shell draws none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lights {
    /// The shell's own (Linux, Windows).
    Drawn,
    /// The system's (macOS).
    Native,
}

impl Default for Lights {
    /// This build's platform's.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Lights::Native
        } else {
            Lights::Drawn
        }
    }
}

/// A tab's video controls, and the site its page is on (for the site's speed and hiding).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TabVideo {
    pub site: String,
    pub overlay: Overlay,
}

/// What the browser holds until the user allows or denies it in the sheet: an agent app's
/// (`Effect::AnswerAgent`) or a page's (`Asking::Page`, `Effect::AnswerSheet`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// The host's id for it, one id space per kind (`Asking::agent`).
    pub ask: u64,
    /// The name the connecting program gave for its agent app (a claim, not checked); empty for a
    /// page's question.
    pub client: String,
    /// The window that asks.
    pub window: WindowId,
    /// What it asks for.
    #[serde(default)]
    pub asking: Asking,
}

/// What an agent app asks the user for in the sheet.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Asking {
    /// Its connection to the browser.
    #[default]
    Connect,
    /// `fill_secret` on `site` (as Chrome's password store keys it): one of the site's saved
    /// logins, by username (`logins`, never a password), filled by the browser where the agent
    /// asks on that site until its connection closes.
    Fill { site: String, logins: Vec<String> },
    /// `request_more`: `sites` join the sites the agent's session may load (the relay adds them
    /// on Allow only).
    MoreSites { sites: Vec<String> },
    /// A page's question (`Action::SheetAsked`): a JavaScript dialog, leaving a page, signing in to
    /// a site, opening another app, more downloads, adding an extension.
    Page(Question),
}

impl Asking {
    /// An agent app asks (answered by `Effect::AnswerAgent`), not a page.
    pub fn agent(&self) -> bool {
        !matches!(self, Asking::Page(_))
    }
}

/// A page's question as the sheet puts it, worded by the host (Chrome's own strings where it has
/// them, wubble 0.6.6's elsewhere); the store only decides when it shows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Question {
    pub title: String,
    pub message: String,
    /// Lines under the message: an extension's permissions, the link another app would open.
    pub lines: Vec<String>,
    /// The small print under them.
    pub note: String,
    /// The accepting button's label.
    pub accept: String,
    /// The cancelling button's label; empty: none (an alert, which only says something).
    pub cancel: String,
    pub field: Field,
    /// The label of the switch that keeps the answer for the site; empty: none.
    pub remember: String,
    /// Enter accepts: a page's own dialog, as 0.6.6's kit Sheet. Never where a stray key must not
    /// allow (another app, downloads, an extension).
    pub enter: bool,
}

/// What the user types into a question.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Field {
    #[default]
    None,
    /// A prompt's text, starting as the page proposed it.
    Text { text: String },
    /// A username and a password (HTTP authentication).
    SignIn,
    /// A bookmark's name and folder (0.6.6's bookmark sheet): `folders` is Chrome's folder tree flattened, `folder` the
    /// chosen one's id, `can_remove` set when the page is bookmarked already. Names and folders only, never a page's
    /// content.
    Bookmark {
        name: String,
        folder: i64,
        folders: Vec<FolderChoice>,
        can_remove: bool,
    },
}

/// A folder the bookmark sheet offers, in the tree's order: `depth` is its indent.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderChoice {
    pub id: i64,
    pub label: String,
    pub depth: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    pub saved: Saved,
    pub session: Session,
    /// A private window's store (an off-the-record profile's, `private.rs`): nothing of it is saved,
    /// and its windows show the private tint.
    #[serde(default)]
    pub private: bool,
}

impl State {
    /// The saved document, tolerant: unknown fields are ignored, missing ones defaulted, a
    /// missing or bad last space is the first, and ids already used are never handed out again.
    /// The file's bytes as they are: one that is not UTF-8 does not load.
    pub fn load(json: &[u8]) -> Result<State, serde_json::Error> {
        let mut saved: Saved = serde_json::from_slice(json)?;
        if saved.spaces.is_empty() {
            saved.spaces = Saved::default().spaces;
        }
        // what the store derives of a theme, as this version derives it
        for space in &mut saved.spaces {
            space.theme = std::mem::take(&mut space.theme).shaded();
        }
        if saved.space(saved.last_space).is_none() {
            saved.last_space = saved.spaces[0].id;
        }
        let used = saved.spaces.iter().map(|s| s.id.0);
        let used = used.chain(saved.rows.keys().chain(saved.folders.keys()).map(|i| i.0));
        let used = used.chain(saved.boosts.iter().map(|b| b.id.max(0) as u64));
        saved.next_id = saved.next_id.max(used.max().unwrap_or(0).saturating_add(1));
        saved.schema = SCHEMA;
        Ok(State {
            saved,
            session: Session::default(),
            private: false,
        })
    }

    pub fn save(&self) -> String {
        serde_json::to_string(&self.saved).expect("the saved state is plain data")
    }

    /// The tabs the sleep policy applies to: hidden, idle, not a window's shown row (a minimized
    /// window's page keeps its state) and not an agent's while an agent app is connected; with
    /// when Chrome hid them, their space's policy and how awake they are.
    pub fn sleepers(&self) -> impl Iterator<Item = (TabId, u64, SleepPolicy, Liveness)> + '_ {
        let saved = &self.saved;
        let windows = self.session.windows.values();
        let shown: Vec<ItemId> = windows.filter_map(|s| saved.space(*s)?.active).collect();
        let agents = !self.session.connections.is_empty();
        self.session.tabs.iter().filter_map(move |(&id, t)| {
            let hidden = t.hidden_since?;
            if !t.busy.is_empty()
                || (t.agent && agents)
                || matches!(t.holder, Holder::Row(r) if shown.contains(&r))
            {
                return None;
            }
            let place = match t.holder {
                Holder::Row(r) => saved.locate(Node::Row(r)).map(|(place, _)| place),
                Holder::Peek | Holder::LittleWindow => None,
            };
            let pinned = place.as_ref().is_some_and(|p| saved.is_pinned(p));
            if saved.browse.keeps_awake(&t.page.url, pinned) {
                return None;
            }
            let space = place.and_then(|p| saved.space_of(&p));
            let policy = space
                .and_then(|s| saved.space(s)?.sleep)
                .unwrap_or(saved.sleep);
            Some((id, hidden, policy, t.liveness))
        })
    }

    /// When (ms, on the clock of `TabHidden`) a `Tick` would next change a tab, hide a window's
    /// video controls or move a notice: the host's one timer, so nothing wakes for nothing. `None`
    /// while nothing will.
    pub fn next_deadline(&self) -> Option<u64> {
        let sleep = self.sleepers().filter_map(|(_, hidden, policy, liveness)| {
            Some(hidden.saturating_add(policy.next(liveness)?))
        });
        let strips = self.session.strips.values().filter_map(|s| s.until);
        let notices = self.session.notices.values().flat_map(Notices::deadlines);
        let drags = self.session.drags.values().filter_map(|d| d.deadline());
        sleep
            .chain(strips)
            .chain(notices)
            .chain(drags)
            .chain(self.archive_deadline())
            .min()
    }

    /// When the archive next changes a row, on `Tick`'s clock: at once while a row waits for
    /// its first stamp, else as the first row falls due. `None` while it is off or before the
    /// host told the time.
    fn archive_deadline(&self) -> Option<u64> {
        let (now, wall) = self.session.clock?;
        let after = self.saved.archive.after;
        let tabs = crate::archive::tabs(self);
        if after != crate::archive::ArchiveAfter::Off
            && crate::archive::unstamped(&tabs).next().is_some()
        {
            return Some(now);
        }
        let due = crate::archive::next_due(&tabs, after)?;
        Some(now.saturating_add(u64::try_from(due).unwrap_or(0).saturating_sub(wall)))
    }

    /// The page `row` shows: its tab's, else the one it opens.
    pub fn page_of(&self, row: ItemId) -> Option<&Page> {
        let session = &self.session;
        let tab = session
            .tab_of(Holder::Row(row))
            .and_then(|t| session.tabs.get(&t));
        tab.map(|t| &t.page).or_else(|| self.saved.rows.get(&row))
    }

    /// Each tab of a Space's row with that Space and whether it never sleeps (its `SleepPolicy::NEVER`
    /// override): the Task manager's Never sleep switch. An essential's tab has no Space.
    pub fn sleeps(&self) -> BTreeMap<TabId, (SpaceId, bool)> {
        let saved = &self.saved;
        let rows = self.session.tabs.iter().filter_map(|(&id, t)| {
            let Holder::Row(row) = t.holder else {
                return None;
            };
            let space = saved.space_of(&saved.locate(Node::Row(row))?.0)?;
            let never = saved.space(space)?.sleep == Some(SleepPolicy::NEVER);
            Some((id, (space, never)))
        });
        rows.collect()
    }

    /// Each row's marks that are not blank: an agent's tab, sound or a mute (`tabmarks.rs`). A row
    /// without a tab is marked muted when its site is.
    pub fn marks(&self) -> BTreeMap<ItemId, Marks> {
        let (saved, session) = (&self.saved, &self.session);
        saved
            .rows
            .iter()
            .map(|(&row, page)| {
                let marks = match session
                    .tab_of(Holder::Row(row))
                    .and_then(|t| session.tabs.get(&t))
                {
                    Some(t) => Marks::of(
                        t.agent,
                        t.busy.contains(&Busy::Audible),
                        t.mute.muted(),
                        false,
                    ),
                    None => Marks::of(
                        false,
                        false,
                        false,
                        crate::sitesound::is_muted(&self.session.muted_sites, &page.url),
                    ),
                };
                (row, marks)
            })
            .filter(|(_, m)| *m != Marks::default())
            .collect()
    }
}

impl Saved {
    pub fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// A new row showing `page`, in no list yet.
    pub fn add_page(&mut self, page: Page) -> ItemId {
        let row = ItemId(self.fresh_id());
        self.rows.insert(row, page);
        row
    }

    /// Rows and folders for imported bookmarks, in no list yet.
    pub fn plant(&mut self, bookmarks: Vec<Bookmark>) -> Vec<Node> {
        bookmarks
            .into_iter()
            .map(|b| match b {
                Bookmark::Page(page) => Node::Row(self.add_page(page)),
                Bookmark::Folder { name, children } => {
                    let folder = ItemId(self.fresh_id());
                    let children = self.plant(children);
                    let f = Folder {
                        name,
                        collapsed: false,
                        children,
                    };
                    self.folders.insert(folder, f);
                    Node::Folder(folder)
                }
            })
            .collect()
    }

    pub fn space(&self, id: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|s| s.id == id)
    }

    pub fn space_mut(&mut self, id: SpaceId) -> Option<&mut Space> {
        self.spaces.iter_mut().find(|s| s.id == id)
    }

    pub fn list(&self, place: &Place) -> Option<&Vec<Node>> {
        match place {
            Place::Pinned(s) => self.space(*s).map(|s| &s.pinned),
            Place::Tabs(s) => self.space(*s).map(|s| &s.tabs),
            Place::Folder(f) => self.folders.get(f).map(|f| &f.children),
            Place::Essentials(c) => self.essentials.get(c),
        }
    }

    pub fn list_mut(&mut self, place: &Place) -> Option<&mut Vec<Node>> {
        match place {
            Place::Pinned(s) => self.space_mut(*s).map(|s| &mut s.pinned),
            Place::Tabs(s) => self.space_mut(*s).map(|s| &mut s.tabs),
            Place::Folder(f) => self.folders.get_mut(f).map(|f| &mut f.children),
            Place::Essentials(c) => Some(self.essentials.entry(c.clone()).or_default()),
        }
    }

    /// Where `node` is, and at which index.
    pub fn locate(&self, node: Node) -> Option<(Place, usize)> {
        let spaces = self
            .spaces
            .iter()
            .flat_map(|s| [Place::Pinned(s.id), Place::Tabs(s.id)]);
        let folders = self.folders.keys().map(|f| Place::Folder(*f));
        let essentials = self.essentials.keys().map(|c| Place::Essentials(c.clone()));
        spaces.chain(folders).chain(essentials).find_map(|place| {
            let at = self.list(&place)?.iter().position(|n| *n == node)?;
            Some((place, at))
        })
    }

    /// Whether rows in `place` are unpinned: under a space's `tabs`, in a folder or not.
    pub fn unpinned(&self, place: &Place) -> bool {
        match place {
            Place::Tabs(_) => true,
            Place::Folder(f) => self
                .locate(Node::Folder(*f))
                .is_some_and(|(p, _)| self.unpinned(&p)),
            Place::Pinned(_) | Place::Essentials(_) => false,
        }
    }

    /// The space a place belongs to; essentials belong to none.
    /// Whether a place is a pinned one: a space's pinned tree, essentials, or a folder in either.
    pub fn is_pinned(&self, place: &Place) -> bool {
        match place {
            Place::Pinned(_) | Place::Essentials(_) => true,
            Place::Tabs(_) => false,
            Place::Folder(f) => self
                .locate(Node::Folder(*f))
                .is_some_and(|(p, _)| self.is_pinned(&p)),
        }
    }

    pub fn space_of(&self, place: &Place) -> Option<SpaceId> {
        match place {
            Place::Pinned(s) | Place::Tabs(s) => Some(*s),
            Place::Folder(f) => self.space_of(&self.locate(Node::Folder(*f))?.0),
            Place::Essentials(_) => None,
        }
    }

    /// The partition of the tabs in a place.
    pub fn container_of(&self, place: &Place) -> Option<ContainerId> {
        match place {
            Place::Essentials(c) => Some(c.clone()),
            _ => self
                .space(self.space_of(place)?)
                .map(|s| s.container.clone()),
        }
    }

    /// The level a folder put in `place` would have, 0 at a space's pinned list.
    pub fn level(&self, place: &Place) -> usize {
        match place {
            Place::Folder(f) => self
                .locate(Node::Folder(*f))
                .map_or(0, |(p, _)| self.level(&p) + 1),
            _ => 0,
        }
    }

    /// The folder levels `nodes` span (0 without folders).
    pub fn height(&self, nodes: &[Node]) -> usize {
        nodes
            .iter()
            .filter_map(|n| match n {
                Node::Folder(f) => self.folders.get(f).map(|f| 1 + self.height(&f.children)),
                Node::Row(_) => None,
            })
            .max()
            .unwrap_or(0)
    }

    /// The rows under `nodes`, top to bottom.
    pub fn flatten(&self, nodes: &[Node]) -> Vec<ItemId> {
        nodes
            .iter()
            .flat_map(|n| match n {
                Node::Row(r) => vec![*r],
                Node::Folder(f) => self
                    .folders
                    .get(f)
                    .map_or_else(Vec::new, |f| self.flatten(&f.children)),
            })
            .collect()
    }

    /// The folders under `nodes`, themselves included.
    pub fn folders_under(&self, nodes: &[Node]) -> Vec<ItemId> {
        nodes
            .iter()
            .filter_map(|n| match n {
                Node::Folder(f) => Some(*f),
                Node::Row(_) => None,
            })
            .flat_map(|f| {
                let inner = self
                    .folders
                    .get(&f)
                    .map_or_else(Vec::new, |d| self.folders_under(&d.children));
                std::iter::once(f).chain(inner)
            })
            .collect()
    }

    /// The rows a space shows, top to bottom: its container's essentials, its pinned tree, its tabs.
    pub fn visible(&self, space: SpaceId) -> Vec<ItemId> {
        let Some(s) = self.space(space) else {
            return Vec::new();
        };
        let essentials = self
            .essentials
            .get(&s.container)
            .map_or(&[][..], Vec::as_slice);
        [essentials, &s.pinned, &s.tabs]
            .iter()
            .flat_map(|nodes| self.flatten(nodes))
            .collect()
    }
}

impl Session {
    pub fn tab_of(&self, holder: Holder) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|(_, t)| t.holder == holder)
            .map(|(id, _)| *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_state_loads_back_equal() {
        let mut state = State::default();
        state.saved.rows.insert(
            ItemId(4),
            Page {
                url: "https://a.test/".into(),
                title: "A".into(),
            },
        );
        state.saved.spaces[0].tabs.push(Node::Row(ItemId(4)));
        state.saved.spaces[0].active = Some(ItemId(4));
        state.saved.next_id = 5;
        state.session.peek = Some(Peek {
            window: WindowId(1),
            parent: None,
        });
        let back = State::load(state.save().as_bytes()).unwrap();
        assert_eq!(back.saved, state.saved);
        assert_eq!(back.session, Session::default(), "the session is not saved");
    }

    #[test]
    fn load_is_tolerant() {
        let cases = [
            ("empty object", "{}", 3, SpaceId(1), 4),
            (
                "unknown fields, missing ids",
                r#"{"future":1,"spaces":[{"id":7,"name":"Only","wat":[]}],"rows":{"9":{"url":"u"}}}"#,
                1,
                SpaceId(7),
                10,
            ),
            (
                "a last space that is gone",
                r#"{"next_id":50,"last_space":3,"spaces":[{"id":2}]}"#,
                1,
                SpaceId(2),
                50,
            ),
            ("no spaces", r#"{"spaces":[]}"#, 3, SpaceId(1), 4),
            (
                "a space id at u64::MAX saturates instead of overflowing",
                r#"{"spaces":[{"id":18446744073709551615}]}"#,
                1,
                SpaceId(u64::MAX),
                u64::MAX,
            ),
            (
                "a next_id at u64::MAX is kept, not wrapped",
                r#"{"next_id":18446744073709551615,"spaces":[{"id":1}]}"#,
                1,
                SpaceId(1),
                u64::MAX,
            ),
        ];
        for (name, json, spaces, active, next) in cases {
            let s = State::load(json.as_bytes()).unwrap().saved;
            assert_eq!(
                (s.spaces.len(), s.last_space, s.next_id, s.schema),
                (spaces, active, next, SCHEMA),
                "{name}"
            );
        }
        let unloadable: [(&str, &[u8]); 3] = [
            ("not json", b"not json"),
            (
                "a Latin-1 byte in a name",
                b"{\"spaces\":[{\"id\":7,\"name\":\"Caf\xe9\"}]}",
            ),
            ("a lone continuation byte", b"\x80{}"),
        ];
        for (name, bytes) in unloadable {
            assert!(State::load(bytes).is_err(), "{name}");
        }
        let looks = [
            ("no appearance", "{}", Appearance::default()),
            (
                "half an appearance",
                r#"{"appearance":{"breathe":true}}"#,
                Appearance {
                    breathe: true,
                    ..Appearance::default()
                },
            ),
        ];
        for (name, json, appearance) in looks {
            assert_eq!(
                State::load(json.as_bytes()).unwrap().saved.appearance,
                appearance,
                "{name}"
            );
        }
    }

    #[test]
    fn titled_keeps_the_known_title_at_the_same_address() {
        let known = |url: &str| Page {
            url: url.into(),
            title: "Ex".into(),
        };
        let cases = [
            ("https://EXAMPLE.com", "https://example.com/", true),
            ("https://ex.test/a#x", "https://ex.test/a#y", true),
            ("https://ex.test/Page", "https://ex.test/page", false),
            ("https://ex.test/", "https://other.test/", false),
        ];
        for (have, got, kept) in cases {
            let page = Page {
                url: got.into(),
                title: String::new(),
            }
            .titled(Some(&known(have)));
            assert_eq!(page.title == "Ex", kept, "{have} -> {got}");
        }
    }
}
