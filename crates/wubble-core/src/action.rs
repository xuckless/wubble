//! What comes in (an [`Action`]: Chrome's events and the shell's requests) and what goes out (an
//! [`Effect`]: what Chrome must do). Both are serde-tagged by `type` for the bridge.
//!
//! A shell request names the window it came from: each window shows its own space.

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::arc::Imported;
use crate::archive::ArchiveAfter;
use crate::autofill::{self, Answer, Command, Gesture};
use crate::autoscroll::{At, Input};
use crate::boosting::{Edit, JumpRow};
use crate::devtools::{Event as DockEvent, Leave};
use crate::extpanel::Event as ExtPanelEvent;
use crate::hints::{HintEvent, HintKey};
use crate::media::detect::Candidate;
use crate::media::downloader::{JobCmd, JobId, JobInput, MediaFx, MediaPrefs};
use crate::media::{Refusal, Resolution};
use crate::notices::{Hovered, ToastButton};
use crate::offers::{Origin, Pick};
use crate::pagetools::{HintCall, Notice, PageToolPrefs, ReaderCall, Tool};
use crate::prompts::{Asked, Indicator, PermissionCall, SiteAct};
use crate::reader::ReaderEvent;
use crate::routing::Route;
use crate::shot::{Capture, ShotEvent, ShotOutput};
use crate::sleep::{Busy, SleepPolicy};
use crate::state::{
    Agents, Appearance, Asking, ContainerId, ItemId, Node, Page, Place, Question, RequestId,
    SidebarMode, SpaceId, TabId, Theme, WindowId,
};
use crate::surface::{Step, Surface, SurfaceEvent};
use crate::tabmenu::{Entry, List, Point, Target};
use crate::touch::InputEvent;
use crate::video::{Over, PageCmd, VideoCmd};

/// Where a new page goes (the design's command bar modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenMode {
    /// In the selected row's tab.
    Here,
    /// A new row after the selected one.
    NewTab,
    /// A new row, split beside the selected one.
    Beside,
}

/// How Chrome's history counts a page the store opens (`ui::PageTransition`): an address typed
/// or picked in the command bar (`Typed`), a search made there (`Generated`), or a page Chrome
/// opens by itself, such as a row's own page when it opens lazily (`Auto`), or a link or a file
/// dropped on the window's shell (`Dropped`: a link to Chrome's history, as its tab strip opens
/// drops; the host lets drops open fewer schemes, kOpenable in store.cc). Chrome's omnibox
/// learns from the first two (typed counts, shortcuts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Transition {
    #[default]
    Typed,
    Generated,
    Auto,
    Dropped,
}

/// A keyboard shortcut of Chrome's on the window's rows: the host takes Chrome's tab commands
/// (Ctrl+W, Ctrl+Shift+T, Ctrl+Tab, Ctrl+1–9) and the store runs them in the sidebar's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shortcut {
    /// Close the selected row (`Close`).
    Close,
    /// Bring back the last closed tab (`Reopen`).
    Reopen,
    /// The row after the selected one, wrapping (Ctrl+Tab).
    Next,
    /// The row before it, wrapping (Ctrl+Shift+Tab).
    Previous,
    /// The space's `n`th row from the top, essentials first (Ctrl+1–8); none past the end.
    Index(usize),
    /// The space's last row (Ctrl+9).
    Last,
    /// Hide the sidebar, or bring a hidden one back extended (the design's Ctrl+S; Chrome's Save
    /// page gives way).
    Sidebar,
    /// A Space after the last, in the design's look next in turn (`state::default_space`), named
    /// for its place; the window shows it (the sidebar's menu, the command bar, the Spaces menu).
    NewSpace,
    /// A folder at the end of the window's Space's pinned rows.
    NewFolder,
    /// The window's `n`th Space (Alt+1–9, Alt+0 the tenth); none past the end (0.6.6's keys).
    Space(usize),
    /// The next Space, wrapping (Ctrl+Alt+Right).
    NextSpace,
    /// The previous Space, wrapping (Ctrl+Alt+Left).
    PreviousSpace,
    /// Split the selected row with the next one (Ctrl+\).
    Split,
    /// Take the selected row out of its split (Ctrl+|).
    Unsplit,
    /// The selected row one place up its list (Ctrl+Shift+PgUp).
    MoveUp,
    /// The selected row one place down its list (Ctrl+Shift+PgDn).
    MoveDown,
    /// Pin the selected row, or unpin a pinned one (0.6.6's Ctrl+Shift+D).
    Pin,
    /// Copy the selected row's address (0.6.6's Ctrl+Shift+C).
    CopyUrl,
}

/// Where Chrome shows a new tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Host {
    /// The window's tab strip.
    Window,
    LittleWindow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Action {
    // ----- Chrome's events
    /// A tab exists: one the store asked for (`request`), or one Chrome opened itself. One opened
    /// in the background (`!active`) counts as hidden from `now` (ms) for the sleep policy. `agent`:
    /// an agent session opened it (DevTools' `Target.createTarget` while wubble hosts): it is a row
    /// of the Agent space.
    TabOpened {
        request: Option<RequestId>,
        tab: TabId,
        window: WindowId,
        page: Page,
        container: ContainerId,
        opener: Option<TabId>,
        active: bool,
        now: u64,
        #[serde(default)]
        agent: bool,
        /// It opened in a little window (a popup a page made with `window.open`): its holder is
        /// that window, as for a page another app opened there.
        #[serde(default)]
        little: bool,
    },
    /// Chrome's session restore brought back a tab the host had stamped with `row`.
    TabRestored {
        tab: TabId,
        window: WindowId,
        row: ItemId,
        page: Page,
        container: ContainerId,
    },
    /// The one page Chrome opened a window with when it had nothing to restore (its new tab page,
    /// at Ctrl+N or a launch without a session): the window shows its space's selection instead
    /// (opened lazily) and the page closes. Any other page, or a space without rows, makes a row
    /// as `TabOpened` does.
    StartPage {
        tab: TabId,
        window: WindowId,
        page: Page,
        container: ContainerId,
        now: u64,
    },
    /// Chrome's session restore brought back a tab that was a peek when the browser quit: it
    /// closes (Zen does not restore glances).
    PeekRestored {
        tab: TabId,
    },
    /// Chrome selected the tab (a click in Chrome, a key, our `ActivateTab`, its own pick of the
    /// next tab when the active one closed).
    TabActivated {
        tab: TabId,
    },
    /// The tab's URL or title changed.
    TabUpdated {
        tab: TabId,
        page: Page,
    },
    /// Chrome closed the tab (not with its window: `WindowClosed` comes first). A tab moved into a
    /// window wubble does not draw (a popup, an app) is closed for the store too.
    TabClosed {
        tab: TabId,
    },
    /// A tab the store knows arrived in another drawn window (an extension's `tabs.move`,
    /// `windows.create({tabId})`): its row joins that window's space.
    TabMoved {
        tab: TabId,
        window: WindowId,
    },
    /// Chrome did not open the tab of an `Effect::OpenTab` (no window for it, a URL the host does
    /// not open): nobody waits for it any more.
    OpenFailed {
        request: RequestId,
    },
    /// The tab's page became visible.
    TabShown {
        tab: TabId,
    },
    /// The tab's page stopped being visible, at `now` (ms) and `wall` (unix ms; 0: unknown): its
    /// row's last visit for the archive.
    TabHidden {
        tab: TabId,
        now: u64,
        #[serde(default)]
        wall: u64,
    },
    /// A reason to stay awake started (`on`) or ended.
    TabBusy {
        tab: TabId,
        reason: Busy,
        on: bool,
    },
    /// Time passed: apply the sleep policy (ms, on the clock `TabHidden` uses) and the archive
    /// (`wall`, unix ms; 0: unknown).
    Tick {
        now: u64,
        #[serde(default)]
        wall: u64,
    },
    /// A window opened: it shows the last shown space.
    WindowOpened {
        window: WindowId,
    },
    /// A window closed: its tabs go with it, their rows stay (to reopen lazily or by restore).
    WindowClosed {
        window: WindowId,
    },
    /// New windows show this window's space.
    WindowFocused {
        window: WindowId,
    },

    // ----- spaces
    ActivateSpace {
        window: WindowId,
        space: SpaceId,
    },
    /// A new Space, entered: "Space n" in the default looks in turn (the store names it).
    CreateSpace {
        window: WindowId,
        #[serde(default)]
        container: ContainerId,
    },
    /// A new Space no window shows (Settings > Spaces' "+"): "Space n" in the default looks in
    /// turn, as `CreateSpace` makes it.
    AddSpace,
    /// Closes its tabs, forgets its rows and the routes to it. The last space stays.
    DeleteSpace {
        space: SpaceId,
    },
    MoveSpace {
        space: SpaceId,
        index: usize,
    },
    RenameSpace {
        space: SpaceId,
        name: String,
    },
    SetSpaceIcon {
        space: SpaceId,
        icon: String,
    },
    SetSpaceTheme {
        space: SpaceId,
        theme: Theme,
    },
    /// A change of the space's colours from its editor (theme.rs `Edit`): a Space colour, the field's handles, the
    /// harmony, the intensity or the grain.
    EditSpaceTheme {
        space: SpaceId,
        edit: crate::theme::Edit,
    },
    /// Moves the space's live tabs into the partition.
    SetSpaceContainer {
        space: SpaceId,
        container: ContainerId,
    },
    /// `None` follows the global policy.
    SetSpaceSleep {
        space: SpaceId,
        sleep: Option<SleepPolicy>,
    },
    SetSleep {
        sleep: SleepPolicy,
    },
    /// Settings: peek, full URLs, tabs kept awake, history kept, video controls, pages' motion and contrast
    /// (`prefs.rs`).
    SetBrowse {
        browse: crate::prefs::BrowsePrefs,
    },
    /// Settings: the video controls show on `site` again (it was hidden from its strip).
    ShowVideoSite {
        site: String,
    },

    // ----- rows and the sidebar tree
    /// Select a row in the window; one without a tab opens its page.
    Activate {
        window: WindowId,
        row: ItemId,
    },
    Open {
        window: WindowId,
        url: String,
        mode: OpenMode,
        #[serde(default)]
        transition: Transition,
    },
    /// A pinned row or essential unloads and stays; an unpinned row goes onto the undo list.
    Close {
        row: ItemId,
    },
    /// Bring back the last closed tab where it was, as the row it was.
    Reopen {
        window: WindowId,
    },
    /// History's "Recently closed": bring back the closed `row` (any on the undo list, not only the
    /// last) where it was, as Reopen does.
    ReopenClosed {
        window: WindowId,
        row: ItemId,
    },
    /// History's "Recently closed": forget the closed `row`, or (`None`) the whole undo list.
    ForgetClosed {
        row: Option<ItemId>,
    },
    Shortcut {
        window: WindowId,
        shortcut: Shortcut,
        /// The store's clock (ms), for the toast a key may show (Copy URL).
        #[serde(default)]
        now: u64,
    },
    /// Drag: reorder, pin or unpin, into or out of a folder or the essentials, to another space.
    Move {
        node: Node,
        to: Place,
        index: usize,
    },
    /// A pinned row's home page (replace with the current page, edit, rename).
    SetPinPage {
        row: ItemId,
        page: Page,
    },
    /// Back to the pinned row's home page.
    ResetPin {
        row: ItemId,
    },
    CreateFolder {
        to: Place,
        index: usize,
        name: String,
    },
    RenameFolder {
        folder: ItemId,
        name: String,
    },
    ToggleFolder {
        folder: ItemId,
    },
    /// Closes and forgets everything in it.
    DeleteFolder {
        folder: ItemId,
    },
    /// Drag: `node` dropped onto the line `onto` in `window`'s sidebar (not between lines): a row
    /// onto a row makes a folder of both, anything onto a folder goes into it.
    DropOnto {
        window: WindowId,
        node: Node,
        onto: Node,
    },

    // ----- split view (of the window's space)
    SplitWith {
        window: WindowId,
        row: ItemId,
    },
    SplitNext {
        window: WindowId,
    },
    Unsplit {
        window: WindowId,
        row: ItemId,
    },
    SetSplitStops {
        window: WindowId,
        stops: Vec<f64>,
    },

    // ----- peek and little windows
    /// Chrome opened a link of the window's page in a background tab of its strip, through all of
    /// its checks (a Shift+click): the tab is the peek over the window's selected row. One opened
    /// in the background counts as hidden from `now` (ms) for the sleep policy.
    OpenPeek {
        window: WindowId,
        tab: TabId,
        page: Page,
        container: ContainerId,
        now: u64,
    },
    /// The peeked page in `window` becomes a row after the one it was opened over; `beside`: split
    /// beside that row (Zen's glance split button).
    ExpandPeek {
        window: WindowId,
        #[serde(default)]
        beside: bool,
    },
    OpenLittleWindow {
        window: WindowId,
        url: String,
    },
    /// A little window's tab becomes a row of `space` (the window's if `None`), shown in `window`.
    LittleToSpace {
        tab: TabId,
        window: WindowId,
        space: Option<SpaceId>,
    },

    // ----- video controls (video.rs)
    /// `tab`'s page (on `site`, its URL's host) has this main video: a snapshot of the page,
    /// checked here (`VideoState::from_json`); `None` without one.
    VideoSnapshot {
        tab: TabId,
        site: String,
        video: Option<serde_json::Value>,
        now: u64,
    },
    /// A new document in `tab`: nothing of the old one's video is left.
    VideoNavigated {
        tab: TabId,
    },
    /// The pointer is over `tab`'s video (`Video`), off it (`Away`) or on its controls (`Strip`).
    VideoPointer {
        window: WindowId,
        tab: TabId,
        over: Over,
        now: u64,
    },
    /// A control of `tab`'s video controls was used, the pointer `over`.
    VideoCommand {
        window: WindowId,
        tab: TabId,
        cmd: VideoCmd,
        over: Over,
        now: u64,
    },

    // ----- middle-click autoscroll's pointer (autoscroll.rs)
    /// What reached `window`'s autoscroll: the page asked for a cursor (`Cursor`), a button or a key
    /// went down (`Pressed`), the pointer moved (`Moved`); the pointer at `at` (window logical px)
    /// over a page at `zoom` (1 = 100 %).
    AutoscrollInput {
        window: WindowId,
        input: Input,
        at: At,
        zoom: f64,
    },

    // ----- an extension's side panel (extpanel.rs)
    /// Chrome shows or hid `window`'s extension side panel (the host's report, never the shell's).
    ExtPanel {
        window: WindowId,
        event: ExtPanelEvent,
    },
    /// The pane's seam settled at `width` px (clamped to the φ-scale range).
    SetExtPanelWidth {
        window: WindowId,
        width: u32,
    },
    /// The pane's close button.
    CloseExtPanel {
        window: WindowId,
    },

    // ----- DevTools docked in the window's pane (devtools.rs)
    /// Chrome docks `tab`'s DevTools in wubble's pane, or it went (closed, undocked): the host's report.
    DevTools {
        tab: TabId,
        docked: bool,
    },
    /// The pane of `window`'s shown page: its seam, its keys and buttons.
    DockPane {
        window: WindowId,
        event: DockEvent,
    },

    // ----- password autofill (autofill.rs)
    /// What Chrome's autofill popup or save bubble in `window` did (the host only).
    AutofillInput {
        window: WindowId,
        input: autofill::Input,
    },
    /// Whether `tab`'s page has saved logins Chrome would fill (its passwords key icon).
    PasswordLogins {
        tab: TabId,
        on: bool,
    },
    /// The user's gesture on `window`'s dropdown, key chip or prompt (TOP).
    AutofillUse {
        window: WindowId,
        gesture: Gesture,
    },

    // ----- permission prompts and the address field's indicators (prompts.rs)
    /// Chrome made a permission prompt for `tab` (the host is its prompt in a window wubble draws); a newer one of the
    /// tab's replaces it.
    PermissionAsked {
        tab: TabId,
        asked: Asked,
    },
    /// Chrome dropped `tab`'s prompt `prompt` (answered, the page left, the tab hidden: Chrome makes it again when
    /// shown).
    PermissionGone {
        tab: TabId,
        prompt: u64,
    },
    /// The user answered the prompt `prompt` `window` shows: Allow or Block, and the "Remember for this site" toggle.
    AnswerPermission {
        window: WindowId,
        prompt: u64,
        allow: bool,
        #[serde(default)]
        remember: bool,
    },
    /// The user pressed the badge of the quiet prompt `prompt` `window` shows: Chrome asks out loud.
    ShowQuietPermission {
        window: WindowId,
        prompt: u64,
    },
    /// Chrome's location-bar icons on `tab` now (none: an empty list).
    Indicators {
        tab: TabId,
        indicators: Vec<Indicator>,
    },
    /// A row of the site menu for the page `window` shows (its indicators' acts).
    SiteAct {
        window: WindowId,
        act: SiteAct,
    },

    // ----- the tab list's tools (archive.rs, tidy.rs, sitesound.rs, tabmenu.rs)
    /// Settings: how long a row may go unvisited before the archive takes it.
    SetArchive {
        after: ArchiveAfter,
    },
    /// The archived `row` opens again in `window`, in its Space when that still exists.
    Unarchive {
        window: WindowId,
        row: ItemId,
    },
    /// Forget an archived row, or (`None`) the whole archive.
    ClearArchive {
        row: Option<ItemId>,
    },
    /// Group the unpinned top-level rows of `window`'s Space into folders by site: `sites` maps
    /// each row's address to its registrable domain (the host's, from Chromium).
    TidyTabs {
        window: WindowId,
        sites: BTreeMap<String, String>,
        /// The store's clock (ms), for the toast.
        #[serde(default)]
        now: u64,
    },
    /// Put the rows back as they were before the last tidy (the toast's Undo, the command bar).
    UndoTidyTabs {
        window: WindowId,
        #[serde(default)]
        now: u64,
    },
    /// Close the unpinned rows of `window`'s Space that show a page another row shows.
    CloseDuplicates {
        window: WindowId,
    },
    /// The sound badge or the menu: mute or unmute the row's tab.
    ToggleMute {
        row: ItemId,
    },
    /// Put the row's site on Chrome's muted list, or take the entry covering it off.
    ToggleMuteSite {
        row: ItemId,
    },
    /// Chrome's muted sites now (its SOUND exceptions): at load and whenever they change.
    SitesMuted {
        sites: Vec<String>,
    },
    /// A right click on a row or a folder's header, at `at` in the window: its menu opens there.
    OpenMenu {
        window: WindowId,
        target: Target,
        at: Point,
    },
    /// A right click on the back or forward button: the menu of the page's history at `at`, one entry per
    /// `(title, offset)` from the current one (Chrome's `NavigationController`, as the host listed them).
    OpenHistory {
        window: WindowId,
        row: ItemId,
        at: Point,
        entries: Vec<(String, i32)>,
    },
    /// The entry `index` of `window`'s open menu was chosen.
    MenuPick {
        window: WindowId,
        index: usize,
        /// The store's clock (ms), for the toast a pick may show (Copy Link).
        #[serde(default)]
        now: u64,
    },
    /// The submenus `open` show in `window`'s menu (`Menu::open`: the pointer or the keys on a
    /// submenu's row, or off it); a chain that is not the menu's changes nothing.
    MenuSub {
        window: WindowId,
        open: Vec<usize>,
    },
    /// From the host: Chrome's context menu `menu` (the host's number for it: a page's, or a
    /// field's in wubble's own UI) at `at` in `window`, as these entries (`Run::Chrome`). It is
    /// answered once, `Effect::ChromeMenuDone`.
    ChromeMenu {
        window: WindowId,
        menu: u64,
        at: Point,
        entries: Vec<Entry>,
        /// A page's `<select>` list: `at` is its field's bottom-left corner.
        #[serde(default)]
        list: Option<List>,
    },

    // ----- notices and touch input (notices.rs)
    /// The pointer in `window`'s shell is on this thing now (a row: its tab peek; an element with a
    /// hint: its tooltip), or on none of them.
    Hover {
        window: WindowId,
        on: Option<Hovered>,
        now: u64,
    },
    /// A press, a drag, a menu or a scroll in `window`'s shell, or a press, a key or a scroll in
    /// its page: no tab peek or tooltip, and no instant next one.
    DismissHover {
        window: WindowId,
    },
    /// `tab`'s page hovers a link (Chrome's `UpdateTargetURL`): its address as Chrome formats it,
    /// cut after the host (`host`, `rest`); both empty when no link is hovered.
    LinkHovered {
        tab: TabId,
        host: String,
        rest: String,
        now: u64,
    },
    /// `tab`'s page shows `text` as its tooltip under the pointer (a `title`; Chrome's
    /// `UpdateTooltipUnderCursor`), empty when it shows none: the pointer at `x`, `y` and the page's
    /// box (window px).
    PageTip {
        tab: TabId,
        text: String,
        x: f64,
        y: f64,
        page: crate::video::Rect,
        now: u64,
    },
    /// Show `text` in `window`'s toast, replacing the one there: for `notices::TOAST_TIMES`, or
    /// until answered when `sticky`; a `button` runs its action when pressed. The one toast of
    /// wubble: the host's, and other reducers' through `notices::toast`. Never the shell's (a
    /// button carries an action).
    ShowToast {
        window: WindowId,
        text: String,
        #[serde(default)]
        button: Option<ToastButton>,
        #[serde(default)]
        sticky: bool,
        now: u64,
    },
    /// The user pressed the button of `window`'s toast `toast` (`acted`), or its close button.
    ToastAnswered {
        window: WindowId,
        toast: u64,
        acted: bool,
        /// The second button (`Toast::alt`) was pressed.
        #[serde(default)]
        alt: bool,
    },
    /// A scroll over `window`'s sidebar (px, web sign): a two-finger sideways swipe switches the
    /// window's Space (`touch::SpaceSwipe`).
    SidebarScroll {
        window: WindowId,
        dx: f64,
        dy: f64,
        now: u64,
    },
    /// A shell page's pointer event: touch sizing follows a finger (`touch::next`).
    Pointer {
        input: InputEvent,
    },

    // ----- Boosts and SponsorBlock (boosting.rs)
    /// The editor on a new Boost for the site of the page `window` shows (a web page's).
    NewBoost {
        window: WindowId,
    },
    /// The editor on stored Boost `id`, over the page `window` shows.
    EditBoost {
        window: WindowId,
        id: i64,
    },
    /// Stored Boost `id` on or off (the site menu): the page `window` shows reloads.
    ToggleBoost {
        window: WindowId,
        id: i64,
    },
    /// A change in `window`'s editor.
    BoostEdit {
        window: WindowId,
        edit: Edit,
    },
    /// The element picker on `tab`'s page ended: the selector of the element picked, as the page answered (checked
    /// by `boost::zap_rule`), or none.
    BoostZapped {
        tab: TabId,
        selector: Option<String>,
    },
    /// Settings: Boosts apply to pages, or none does.
    SetBoosting {
        on: bool,
    },
    /// Settings: SponsorBlock on or off (its server and categories stay as saved: no page sets a URL the host
    /// fetches).
    SetSponsor {
        on: bool,
    },
    /// The answer to `Effect::SponsorLookup`: the body, or none when no answer came (offline, an error status).
    SponsorFound {
        tab: TabId,
        video: String,
        body: Option<String>,
    },
    /// `tab`'s page took jump `jump` of the table it was given, at `now` (ms).
    SponsorSkipped {
        tab: TabId,
        jump: usize,
        now: u64,
    },
    /// Undo the skip `tab`'s page took at `now` (ms): the button of the toast it showed.
    SponsorUndo {
        tab: TabId,
        now: u64,
    },

    // ----- page tools (pagetools.rs)
    /// A page tool on `window`'s selected page: a key, the command bar, the address bar, the
    /// screenshot picker's buttons.
    PageTool {
        window: WindowId,
        tool: Tool,
        now: u64,
    },
    // ----- find in page (find.rs)
    /// The find bar's field of `window` now holds `query`.
    FindQuery {
        window: WindowId,
        query: String,
    },
    /// The bar's previous (`forward` false) or next match.
    FindStep {
        window: WindowId,
        forward: bool,
    },
    /// The bar's close button, Escape.
    FindClose {
        window: WindowId,
    },
    /// `tab`'s page counted `count` matches of the search, the `active` one selected, `done` once every frame is
    /// scoped (Chromium's `FindTabHelper`: `DidReceiveFindReply`).
    FindResult {
        tab: TabId,
        count: u32,
        active: u32,
        done: bool,
    },
    /// A new document started loading in `tab`'s main frame.
    PageStarted {
        tab: TabId,
    },
    /// `tab`'s main frame finished loading.
    PageLoaded {
        tab: TabId,
    },
    /// The colour of `tab`'s page (`Effect::SamplePageColour`): its theme-color, else the commonest colour of its top
    /// row of pixels, `#rrggbb`; none on an error page or when it could not be read.
    PageColour {
        tab: TabId,
        colour: Option<String>,
    },
    /// A reader script went out in `tab` (`ProbeSent`, `ExtractSent`, `LeaveSent`), or its
    /// answer (`Probed`, `Extracted`, `Left`).
    Reader {
        tab: TabId,
        event: ReaderEvent,
        now: u64,
    },
    /// The link hints' measuring script went out in `tab` (`Sent`).
    Hints {
        tab: TabId,
        event: HintEvent,
        now: u64,
    },
    /// Its answer: the page's targets, as the page wrote them (checked here).
    HintTargets {
        tab: TabId,
        id: u64,
        targets: serde_json::Value,
        now: u64,
    },
    /// A key while `window`'s link hints show: the host takes it from the page.
    HintKey {
        window: WindowId,
        key: HintKey,
        shift: bool,
        now: u64,
    },
    /// The screenshot picker's drag in `window`: its corners and the page view's size, the
    /// view's logical px.
    ShotPicked {
        window: WindowId,
        a: (f64, f64),
        b: (f64, f64),
        size: (f64, f64),
        now: u64,
    },
    /// `window`'s screenshot of `tab`: a capture went out or answered, the image was saved.
    Shot {
        window: WindowId,
        tab: TabId,
        event: ShotEvent,
        now: u64,
    },
    /// The click guard held a pop-up or refused a download in `tab`'s page: a toast says so.
    PageNotice {
        tab: TabId,
        notice: Notice,
        now: u64,
    },
    /// Settings (and the reader's dock): the page tools' settings.
    SetPageTools {
        pagetools: PageToolPrefs,
    },

    // ----- the media downloader (media/downloader.rs)
    /// The response hook saw a stream in `tab`'s page (`media::detect::classify`).
    MediaSeen {
        tab: TabId,
        candidate: Candidate,
    },
    /// The answer to `MediaFx::Resolve`: stream `id` of `tab`'s list, read (or not).
    MediaResolved {
        tab: TabId,
        id: u32,
        result: Result<Resolution, Refusal>,
    },
    /// What the host did of download `job`.
    MediaJob {
        job: JobId,
        input: JobInput,
    },
    /// Whether the host has an ffmpeg to join tracks with (told as the store starts).
    MediaJoiner {
        can_join: bool,
    },
    /// The video controls' save button, over `tab`'s video in `window`.
    MediaPress {
        window: WindowId,
        tab: TabId,
        now: u64,
    },
    /// A save menu row: choice `choice` of stream `item` of `tab`'s page.
    MediaSave {
        window: WindowId,
        tab: TabId,
        item: u32,
        choice: usize,
        now: u64,
    },
    /// A save menu row: the subtitles of variant `index` of stream `item`.
    MediaSaveSubtitle {
        window: WindowId,
        tab: TabId,
        item: u32,
        index: usize,
        now: u64,
    },
    /// A download row's button.
    MediaCommand {
        job: JobId,
        cmd: JobCmd,
    },
    /// Settings, Downloads: the media downloader's settings.
    SetMedia {
        media: MediaPrefs,
    },

    // ----- shell surfaces, sidebar, routing, import
    Surface {
        window: WindowId,
        surface: Surface,
        event: SurfaceEvent,
    },
    SetSidebarMode {
        mode: SidebarMode,
    },
    SetSidebarWidth {
        width: u32,
    },
    SetAppearance {
        appearance: Appearance,
    },
    /// Settings, Agents (MCP): whether the browser hosts agent sessions (`Effect::Hosting`).
    SetAgents {
        agents: Agents,
    },
    /// Settings, Agents (MCP): "Add" on an app wubble was taken out of: in again, and into its
    /// file now while hosting (`Effect::McpApps`).
    AgentAppAdd {
        id: String,
    },
    /// Settings, Agents (MCP): "Remove" on an app: wubble's own entry out of its file now, and
    /// the app left out from now on.
    AgentAppRemove {
        id: String,
    },
    /// The host wrote (or removed) an app's file: `entry` is what wubble owns there now, `None`
    /// when it owns nothing.
    AgentAppRecorded {
        id: String,
        entry: Option<serde_json::Value>,
    },
    /// An agent app asks (`ask`, the host's id for it; `client`, the name it gave) for what
    /// `asking` says: the user allows or denies it in `window`'s `Surface::Sheet`. Denied at
    /// once while not hosting.
    AgentAsked {
        ask: u64,
        client: String,
        window: WindowId,
        #[serde(default)]
        asking: Asking,
    },
    /// The user's answer to the ask `window`'s sheet shows (Allow; Deny or Escape); `login`, the
    /// saved login picked for an agent's fill (an index into `Asking::Fill::logins`). From the host
    /// alone (`sheet.answer`), which keeps what a page's answer carries (`Effect::AnswerSheet`).
    SheetAnswered {
        ask: u64,
        window: WindowId,
        allow: bool,
        #[serde(default)]
        login: usize,
    },
    /// What ask `ask` waited for went (its connection closed, its tab closed or left the page):
    /// its sheet stops asking, with nothing to answer.
    AgentAskGone {
        ask: u64,
    },
    /// A page asks `question` (`ask`, the host's id for it) in `window`'s sheet: the host holds
    /// what asked until `Effect::AnswerSheet`. Refused at once in a window the store does not show.
    SheetAsked {
        ask: u64,
        window: WindowId,
        question: Question,
    },
    /// What page question `ask` waited for went (its dialog closed, its page went): its sheet
    /// stops asking, with nothing to answer.
    SheetGone {
        ask: u64,
    },
    /// An agent app's connection to the browser opened (`open`) or closed (`connection`, the
    /// host's id for it): while any is open, agent tabs never sleep.
    AgentConnection {
        connection: String,
        open: bool,
    },
    /// The kill switch (the row's agent mark, the command bar's "Stop all agents"): every agent app's
    /// connection ends and the asks waiting for the user are refused (`Effect::StopAgents`); hosting
    /// stays as Settings has it. Nothing while not hosting. The shell's only agent action: it never
    /// turns hosting on (`SetAgents` is Settings').
    StopAgents,
    /// Task manager's Discard: `tab` unloads now (`Effect::Discard`), as the sleep policy would
    /// later. Not a tab the window shows.
    DiscardTab {
        tab: TabId,
    },
    SetRoutes {
        routes: Vec<Route>,
    },
    /// The host imported from `source` (its id) at `at` (ms since the Unix epoch), with Arc's
    /// sidebar when the user chose its spaces (`arc::parse`): they are added as new spaces,
    /// except what an earlier import already took. Answered by `Effect::Imported`.
    Import {
        source: String,
        at: u64,
        arc: Option<Imported>,
    },

    // ----- the updater (update.rs)
    /// Wubble opened (the host, as the store is made) at `wall` (unix ms): the check on open, when
    /// Settings' switch is on and the last one is `update::EVERY_MS` old.
    UpdateOpened {
        wall: u64,
    },
    /// Settings > Updates: checks on or off (off forgets a check on its way).
    SetUpdates {
        on: bool,
    },
    /// Settings' "Check now" (only while checks are on).
    CheckUpdates,
    /// The answer to `Effect::FetchUpdates`: the manifest's text, or none (offline, an error
    /// status, too large).
    UpdateManifest {
        #[serde(default)]
        body: Option<String>,
        now: u64,
    },
    /// The program on disk is another than the one running (a package manager replaced it).
    UpdateInstalled {
        now: u64,
    },
    /// "Get it": the release page of the version a check found, in a new tab.
    GetUpdate,
    /// "Restart to update", once another program is on disk.
    RestartToUpdate,
    // ----- quitting (quit.rs)
    /// The quit key was pressed in `window` at `now` (ms): the browser quits, or warns first
    /// (`Saved::warn_quit`). Only the host reports it (Chrome's `IDC_EXIT`).
    QuitPressed {
        window: WindowId,
        now: u64,
    },
    /// Chrome would show its download bubble (a partial one: `name` started, or `done` ended) in `window`: the
    /// downloads button pulses, or a hidden sidebar's toast says it (`download_notice.rs`). Only the host reports it.
    DownloadNoticed {
        window: WindowId,
        name: String,
        done: bool,
        now: u64,
    },
    // ----- Chrome's questions that wait (offers.rs)
    /// Chrome asks something that hung from a view wubble hides (the crash-restore bubble, an
    /// infobar): `text` and the button's `label` say it in `window`'s toast until answered.
    /// Only the host reports it.
    Offered {
        window: WindowId,
        origin: Origin,
        id: u64,
        text: String,
        label: String,
        /// A second button's label (a two-button infobar's Cancel).
        #[serde(default)]
        alt: Option<String>,
        now: u64,
    },
    /// The question went by itself (its infobar was removed): nothing to answer.
    OfferGone {
        window: WindowId,
        origin: Origin,
        id: u64,
    },
    /// The user pressed the question's button (`accept`) or its close: a toast's `then`.
    OfferAnswered {
        window: WindowId,
        origin: Origin,
        id: u64,
        pick: Pick,
    },
    /// Settings: warn before quitting, or quit at once.
    SetWarnQuit {
        on: bool,
    },
    /// A sidebar row dragged out of `window`'s tab list (BOTTOM), or the open Spaces popup's part
    /// under it (TOP), at `now` (ms): `tabdrag::transition`.
    TabDrag {
        window: WindowId,
        input: crate::tabdrag::Input,
        #[serde(default)]
        now: u64,
    },
    // ----- private windows (`private.rs`)
    /// The store is a private window's (an off-the-record profile's), with `parent`'s settings: the
    /// profile's saved document, sent first and again whenever it changes.
    Private {
        #[serde(deserialize_with = "crate::private::parent_from_json")]
        parent: Box<crate::state::Saved>,
    },
    /// Chrome opened `request`'s page in another profile's window (a page a private window does
    /// not show, such as Settings): its row goes, unrecorded.
    OpenedElsewhere {
        request: RequestId,
    },
    // ----- the command bar's place (`startbar.rs`)
    /// A key or a click opens `window`'s command bar in `mode` (or gives the open bar that mode):
    /// its field goes to the start page's capsule when that page is shown, else to the overlay.
    OpenCommandBar {
        window: WindowId,
        mode: crate::startbar::BarMode,
    },
    /// The start page in `tab` laid out its search capsule at `capsule` (window px): on load, on
    /// resize, when it shows again.
    StartCapsule {
        tab: TabId,
        capsule: crate::video::Rect,
    },
    // ----- the system's light or dark
    /// The system asks for a dark (or a light) look: at start and whenever it changes (Chrome's
    /// native theme, as pages get it in `prefers-color-scheme`). The appearance's System choice
    /// follows it.
    SystemScheme {
        dark: bool,
    },
}

/// What an `Action::Import` added from Arc's sidebar, for the import's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    /// New spaces, a space of its own for the Favorites included.
    pub spaces: usize,
    /// Spaces an earlier import already took, left as they are.
    pub known: usize,
    /// Favorites added as essentials.
    pub essentials: usize,
    /// Favorites past the essentials' room, in a "Favorites" folder.
    pub overflow: usize,
    /// Rows left out as unreadable or unsupported (`Imported::skipped`).
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Effect {
    /// Open a tab and answer with `Action::TabOpened { request, .. }`, or `Action::OpenFailed`.
    OpenTab {
        request: RequestId,
        window: WindowId,
        url: String,
        container: ContainerId,
        host: Host,
        active: bool,
        transition: Transition,
    },
    ActivateTab {
        tab: TabId,
    },
    /// The tab shows `row` now: Chrome keeps the row in the tab's session data, so its session
    /// restore brings the tab back as this row (`TabRestored`).
    StampRow {
        tab: TabId,
        row: ItemId,
    },
    CloseTab {
        tab: TabId,
    },
    /// Chrome closes the window's active tab its own way: Ctrl+W where the store has no row to
    /// close, so the key never does nothing.
    CloseActiveTab {
        window: WindowId,
    },
    Navigate {
        tab: TabId,
        url: String,
        transition: Transition,
    },
    /// A peek or little window's tab joins the window's tab strip.
    MoveTab {
        tab: TabId,
        window: WindowId,
    },
    /// The window's strip holds the live tabs of its space in this order (the sidebar's), so
    /// Ctrl+Tab and Ctrl+1–9 follow it; sent when the order changes.
    OrderTabs {
        window: WindowId,
        tabs: Vec<TabId>,
    },
    /// Move the tab into the partition (it reloads there).
    SetPartition {
        tab: TabId,
        container: ContainerId,
    },
    Freeze {
        tab: TabId,
    },
    Unfreeze {
        tab: TabId,
    },
    Discard {
        tab: TabId,
    },
    Overlay {
        window: WindowId,
        surface: Surface,
        step: Step,
    },
    /// Close extension `id`'s side panel in `window` (Chrome's side panel UI).
    CloseExtPanel {
        window: WindowId,
        id: String,
    },
    /// Close `tab`'s docked DevTools, or move it to Chrome's own DevTools window.
    LeaveDevTools {
        tab: TabId,
        leave: Leave,
    },
    /// Host agent sessions (`on`) or stop: Chrome's DevTools protocol on the profile's private
    /// socket, while `Saved::agents.host` (docs/decisions.md "Agent hosting"). Sent when the setting
    /// changes, and with the first action after the store loads.
    Hosting {
        on: bool,
    },
    /// End every agent app's connection to the browser (`Action::StopAgents`): the host closes its
    /// DevTools server and opens it again, so the apps may connect (and ask) anew.
    StopAgents,
    /// Bring wubble's entry in the agent apps' MCP files to `moment` (`harness::step` for each,
    /// the host reading and writing the files): `only` that app, else every app found here that
    /// wubble writes and is not left out (`TurnOff`: those it owns). `added` and `left_out` are
    /// the store's records at this moment. The host answers with `AgentAppRecorded` per app.
    McpApps {
        moment: crate::harness::Moment,
        only: Option<String>,
        added: BTreeMap<String, serde_json::Value>,
        left_out: std::collections::BTreeSet<String>,
    },
    /// Let an agent app have what it asked for (`allow`) or refuse it (`Action::AgentAsked`);
    /// `login`, the saved login a fill may use (allowed fills only).
    AnswerAgent {
        ask: u64,
        allow: bool,
        login: Option<usize>,
    },
    /// Accept a page's question (`allow`) or cancel it (`Action::SheetAsked`), with what the user
    /// gave the host (`sheet.answer`).
    AnswerSheet {
        ask: u64,
        allow: bool,
    },
    /// Run `cmd` on the main video of `tab`'s page.
    PlayerCommand {
        tab: TabId,
        cmd: PageCmd,
    },
    /// Put `tab`'s video into Chrome's picture-in-picture.
    Pip {
        tab: TabId,
    },
    /// Mute (`muted`) or unmute the tab's page (Chrome's `WebContents::SetAudioMuted`).
    SetMuted {
        tab: TabId,
        muted: bool,
    },
    /// The muted list gained (`muted`) or lost `site`: Chrome's SOUND exception for it and its
    /// subdomains follows.
    SiteSound {
        site: String,
        muted: bool,
    },
    /// Load `tab`'s page again (a Boost's script changed, a tab menu's Reload).
    Reload {
        tab: TabId,
    },
    /// `tab`'s page goes `offset` entries back (negative) or forward in its history (a history menu's pick).
    GoToOffset {
        tab: TabId,
        offset: i32,
    },
    /// Put `text` on the clipboard.
    Clipboard {
        text: String,
    },
    /// Chrome's context menu `menu` of `window` (`Action::ChromeMenu`) is done: run its `item`,
    /// or none (it closed, or another menu took its place). Once per menu.
    ChromeMenuDone {
        window: WindowId,
        menu: u64,
        item: Option<u32>,
    },
    /// Every document starts with these scripts (`boost::page_scripts`, after the page kit): sent when the Boosts
    /// change, and with the first action of a store that has some.
    PageScripts {
        scripts: [String; 2],
    },
    /// Chrome reads the colour of `tab`'s page and answers with `Action::PageColour`.
    SamplePageColour {
        tab: TabId,
    },
    /// `tab`'s document shows its selection tint as this CSS (theme.rs `selection_css`; empty: none), in a sheet of
    /// the page kit's own beside the Boosts'.
    SelectionTint {
        tab: TabId,
        css: String,
    },
    /// `tab`'s page shows this Boost CSS now (the editor's preview, or the stored Boosts' again).
    BoostCss {
        tab: TabId,
        css: String,
    },
    /// The element picker on `tab`'s page, on or off; it answers with `Action::BoostZapped`.
    Zap {
        tab: TabId,
        on: bool,
    },
    /// Fetch `url` (no cookies) and answer with `Action::SponsorFound { tab, video }`.
    SponsorLookup {
        tab: TabId,
        video: String,
        url: String,
    },
    /// The jumps `tab`'s page carries out (none: it stops skipping); it reports each it takes
    /// (`Action::SponsorSkipped`).
    Jumps {
        tab: TabId,
        jumps: Vec<JumpRow>,
    },
    /// Search `tab`'s page for `text`, the same text again going on to the next match (`forward`: or the previous);
    /// the page reports with `Action::FindResult`.
    FindStart {
        tab: TabId,
        text: String,
        forward: bool,
    },
    /// End `tab`'s search; `clear`: the matches lose their highlight and the selection goes, else the active one stays
    /// selected.
    FindStop {
        tab: TabId,
        clear: bool,
    },
    /// `window`'s find bar asked for again: its field takes the keys.
    FindFocus {
        window: WindowId,
    },
    /// Run a reader script in `tab`'s page, and report it (`Action::Reader`).
    ReaderScript {
        tab: TabId,
        call: ReaderCall,
    },
    /// Run a link hints script in `tab`'s page, and report it (`Action::Hints`, `HintTargets`).
    HintScript {
        tab: TabId,
        call: HintCall,
    },
    /// A real click at this point of `tab`'s page, viewport CSS px.
    HintClick {
        tab: TabId,
        x: f64,
        y: f64,
    },
    /// `url`, a link of `tab`'s page, in a new tab, as the page's own link would open it.
    OpenLink {
        tab: TabId,
        url: String,
    },
    /// Take `window`'s screenshot of `tab`, and report it (`Action::Shot`).
    Capture {
        window: WindowId,
        tab: TabId,
        capture: Capture,
    },
    /// Write and copy the screenshot the host holds for `window`, as `output` says.
    SaveShot {
        window: WindowId,
        tab: TabId,
        output: ShotOutput,
    },
    /// These tabs' pages are shown in their themes again (`pagetools::theme_of`): Chromium
    /// computes their web preferences anew.
    PageTheme {
        tabs: Vec<TabId>,
    },
    /// The media downloader's fetches, files and joins (`media::downloader::MediaFx`).
    Media {
        media: MediaFx,
    },
    /// Answer `tab`'s permission prompt `prompt` with Chrome's `call` (prompts.rs); nothing when it is gone.
    Permission {
        tab: TabId,
        prompt: u64,
        call: PermissionCall,
    },
    /// The site menu's `act` on `tab`'s page (prompts.rs SiteAct).
    SiteAct {
        tab: TabId,
        act: SiteAct,
    },
    /// The saved document changed: write `State::save` (atomically, debounced: the host's call).
    Persist,
    /// Delete the profile's history older than `days` days (`prefs.rs` `history_days`): asked when the setting
    /// changes and as each window opens.
    ExpireHistory {
        days: u32,
    },
    /// The answer to `Action::Import`: what it added of Arc's sidebar (none without one).
    Imported {
        source: String,
        report: Option<ImportReport>,
    },
    /// GET the update manifest at `url` (https, no cookies, at most `update::MAX_MANIFEST` bytes)
    /// and answer with `Action::UpdateManifest`.
    FetchUpdates {
        url: String,
    },
    /// Restart into the program on disk: Chrome's relaunch (the session comes back).
    Relaunch,
    /// Quit the browser as Chrome's Exit does (`quit.rs`).
    Quit,
    /// Pulse `window`'s downloads button once (the host's `downloads.pulse` event).
    DownloadsPulse {
        window: WindowId,
    },
    /// Chrome's answer to the question `origin`/`id` (`Action::Offered`): its restore, or the
    /// infobar's accept (`accept`), else its dismissal.
    AnswerOffer {
        origin: Origin,
        id: u64,
        pick: Pick,
    },
    /// A new window, for a row the store put in the Space the next window shows (`WindowOpened`):
    /// Chrome moves `tab` into it (`TabMoved`), or, for a row without one, opens it with its start
    /// page, which gives way to the row (`StartPage`).
    NewWindow {
        tab: Option<TabId>,
    },
    /// Run `command` on Chrome's autofill popup `popup` in `window`, if it still shows.
    Autofill {
        window: WindowId,
        popup: u64,
        command: Command,
    },
    /// Answer Chrome's offer `prompt` to save a login in `window`.
    PasswordAnswer {
        window: WindowId,
        prompt: u64,
        answer: Answer,
    },
    /// Show Chrome's dropdown of saved logins on `tab`'s login form (the key chip).
    ShowLogins {
        tab: TabId,
    },
}
