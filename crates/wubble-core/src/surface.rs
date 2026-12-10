//! Shell surfaces drawn in the top overlay layer: each is a row of one table, and its phase is
//! decided here, never by the shell alone.
//!
//! One machine per surface ([`STEPS`]); the C++ host only runs its [`Step`]s. Across surfaces,
//! [`LAYERS`]: opening a surface closes the others of its layer, so the command bar and menus open
//! over a peek without closing it.

use serde::{Deserialize, Serialize};

/// Every surface of the top layer. Add one as a variant and a row of [`LAYERS`]; it shares [`STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Surface {
    CommandBar,
    /// A context menu: a tab's, a folder's, Chrome's (a page's, a field's in wubble's own UI).
    Menu,
    /// The Spaces popup over the sidebar's switcher: every Space, and New Space.
    Spaces,
    Peek,
    /// The sheet over the page: the question the window's first ask puts (`Session::asks`), an
    /// agent app's or a page's.
    Sheet,
    /// The extensions popover over the sidebar's puzzle button: every action, with its pin.
    Extensions,
    /// The downloads popover over the sidebar's download button: Chrome's downloads, newest first, each with the
    /// buttons its state allows.
    Downloads,
    /// The video controls over a page's main video (`video.rs`, `Session::strips`).
    VideoStrip,
    /// The tab peek beside a hovered sidebar row (`notices.rs`, `Notices::card`).
    TabCard,
    /// The tooltip of a hovered icon button of the sidebar (`Notices::tip`).
    Tooltip,
    /// The hovered link's address over its page (`Notices::status`).
    StatusBubble,
    /// A brief notice, the one toast of the window (`Notices::toast`).
    Toast,
    /// The hidden sidebar's button over the page's top left corner: it shows while the sidebar is
    /// hidden (`reduce` decides from `Sidebar::mode`).
    SidebarButton,
    /// The hidden sidebar slid in over the page as a card, asked for at the window's left edge;
    /// only while the sidebar is hidden.
    SidebarPeek,
    /// The Boost editor at the page's right edge (`boosting.rs`, `Session::editors`).
    Boost,
    /// The site menu over the address: the page's Boosts (`Session::site`).
    SiteMenu,
    /// The reader's typography controls, while the selected page's reader is on.
    ReaderDock,
    /// The screenshot's region picker over the page (`shot::Shot::Picking`).
    ShotPicker,
    /// The middle-click autoscroll's pointer over the page (`autoscroll.rs`, `Session::autoscroll`): drawn only.
    Autoscroll,
    /// The find bar at the selected page's top right corner (`find.rs`, `Tools::finds`).
    Find,
    /// A sidebar row dragged out of the tab list: its ghost at the pointer and the split drop zone
    /// (`tabdrag.rs`, `Session::drags`): drawn only.
    TabDrag,
    /// Chrome's autofill dropdown under the focused field (`autofill.rs`, `Session::autofill`).
    Autofill,
    /// The key chip over the page while its site has saved logins (`autofill.rs`).
    PasswordChip,
    /// Chrome's offer to save a login, in the chip's place (`autofill.rs`).
    PasswordPrompt,
    /// A site's permission prompt under the address field (`prompts.rs`, `Session::prompting`).
    Permission,
}

/// Surfaces of one layer show one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    /// The command bar and the popovers (the Spaces popup, the extensions popover): gone at the
    /// next gesture.
    Transient,
    /// A context menu: over the transient surfaces, so a field of the command bar has its menu
    /// without the bar closing; gone at the next gesture, and when a transient surface opens.
    Context,
    /// A peeked page, under the transient surfaces.
    Peek,
    /// A question only the user answers, over everything; a gesture elsewhere leaves it.
    Modal,
    /// Controls over the page that take the pointer only over themselves and never the keys.
    Video,
    /// Notices over the page, side by side: each opens and closes by its own hover machine
    /// (`notices.rs`), never because another surface opened.
    Notice,
    /// The hidden sidebar's button: takes the pointer only over itself.
    Float,
    /// The hidden sidebar's peek: takes the pointer only over its card.
    Edge,
    /// A panel beside the page that stays while the page is used (the Boost editor).
    Panel,
    /// The reader's controls: as the video controls, beside them.
    Dock,
    /// The whole page's pointer and the keys, until the user picks or cancels.
    Picker,
    /// What the shell draws at the pointer (in place of the system's, or a dragged row's ghost):
    /// takes no input at all.
    Pointer,
    /// The find bar: takes the pointer only over itself and the keys while its field has the focus.
    Find,
    /// Chrome's suggestions under a field: the pointer over their panel only, never the focus or
    /// the keys (Chrome's popup has the field's keys).
    Suggestions,
    /// The key chip and the save prompt in its place: the pointer over their panels only, never the
    /// focus (no key meant for the page answers them).
    Passwords,
    /// A site's question beside the page: it takes the pointer only over itself and never the keys, and stays while
    /// the page is used and other surfaces come and go.
    Prompt,
}

/// Layers a surface opening closes besides the others of its own (`Layer::exclusive`). Add a
/// pair here, not a branch where surfaces open.
const ALSO_CLOSES: [(Layer, Layer); 1] = [(Layer::Transient, Layer::Context)];

impl Layer {
    /// Whether opening a surface of this layer closes the others of it.
    pub fn exclusive(self) -> bool {
        self != Layer::Notice
    }

    /// Whether opening a surface of this layer closes the open surfaces of `other`.
    pub fn closes(self, other: Layer) -> bool {
        self.exclusive() && (other == self || ALSO_CLOSES.contains(&(self, other)))
    }
}

/// Each surface's layer. Add a surface as a row; a new layer is a new [`Layer`].
pub const LAYERS: [(Surface, Layer); 25] = [
    (Surface::CommandBar, Layer::Transient),
    (Surface::Menu, Layer::Context),
    (Surface::Spaces, Layer::Transient),
    (Surface::Extensions, Layer::Transient),
    (Surface::Peek, Layer::Peek),
    (Surface::Sheet, Layer::Modal),
    (Surface::VideoStrip, Layer::Video),
    (Surface::TabCard, Layer::Notice),
    (Surface::Tooltip, Layer::Notice),
    (Surface::StatusBubble, Layer::Notice),
    (Surface::Toast, Layer::Notice),
    (Surface::SidebarButton, Layer::Float),
    (Surface::SidebarPeek, Layer::Edge),
    (Surface::SiteMenu, Layer::Transient),
    (Surface::Boost, Layer::Panel),
    (Surface::ReaderDock, Layer::Dock),
    (Surface::ShotPicker, Layer::Picker),
    (Surface::Autoscroll, Layer::Pointer),
    (Surface::Find, Layer::Find),
    (Surface::TabDrag, Layer::Pointer),
    (Surface::Autofill, Layer::Suggestions),
    (Surface::PasswordChip, Layer::Passwords),
    (Surface::PasswordPrompt, Layer::Passwords),
    (Surface::Permission, Layer::Prompt),
    (Surface::Downloads, Layer::Transient),
];

/// TOP's stack, bottom to top: a surface draws over every surface of the layers before its own.
/// The notices sit under everything (a toast never covers a menu or the reader's dock), what
/// follows the pointer over everything. A new layer is a row here.
pub const STACK: [Layer; 16] = [
    Layer::Notice,
    Layer::Video,
    Layer::Dock,
    Layer::Float,
    Layer::Panel,
    Layer::Find,
    Layer::Passwords,
    Layer::Prompt,
    Layer::Edge,
    Layer::Peek,
    Layer::Suggestions,
    Layer::Transient,
    Layer::Context,
    Layer::Modal,
    Layer::Picker,
    Layer::Pointer,
];

impl Layer {
    /// The layer's place in [`STACK`], from 1 at the bottom (TOP's z-index).
    pub fn z(self) -> usize {
        STACK
            .iter()
            .position(|l| *l == self)
            .expect("STACK lists every layer")
            + 1
    }
}

/// Each surface's place in TOP's stack, by name (`Layer::z`): what TOP stacks its surfaces by.
pub fn stack() -> std::collections::BTreeMap<Surface, usize> {
    LAYERS.iter().map(|(s, l)| (*s, l.z())).collect()
}

impl Surface {
    pub fn layer(self) -> Layer {
        LAYERS
            .iter()
            .find(|(s, _)| *s == self)
            .expect("LAYERS lists every surface")
            .1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceEvent {
    /// The shell asks for the surface (a key, a click).
    Open,
    /// The shell's page shows its panels (after its open animation, and again on resize).
    Presented,
    /// Escape, the key again, a click outside.
    Close,
    /// The shell finished the close animation.
    Closed,
}

/// What the host does for a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Show the overlay page (created on first use) and focus it.
    Show,
    /// Native blur under the reported panels.
    Glass,
    /// No blur.
    ClearGlass,
    /// Hide the overlay page (kept warm), focus the page.
    Hide,
}

/// Every transition is a row: `(from, event) → (to, host steps)`. A pair missing here changes
/// nothing (closing a closed surface, presenting a closing one). Add behavior as a row, not as a
/// branch in the reducer; the host runs each [`Step`] (`engine/src/wubble/host_view.cc`, `Overlay`).
pub const STEPS: [(Phase, SurfaceEvent, Phase, Step); 7] = [
    (
        Phase::Closed,
        SurfaceEvent::Open,
        Phase::Opening,
        Step::Show,
    ),
    (
        Phase::Closing,
        SurfaceEvent::Open,
        Phase::Opening,
        Step::Show,
    ),
    (
        Phase::Opening,
        SurfaceEvent::Presented,
        Phase::Open,
        Step::Glass,
    ),
    (
        Phase::Open,
        SurfaceEvent::Presented,
        Phase::Open,
        Step::Glass,
    ),
    // Closed before the page presented: nothing is on screen to animate out.
    (
        Phase::Opening,
        SurfaceEvent::Close,
        Phase::Closed,
        Step::Hide,
    ),
    (
        Phase::Open,
        SurfaceEvent::Close,
        Phase::Closing,
        Step::ClearGlass,
    ),
    (
        Phase::Closing,
        SurfaceEvent::Closed,
        Phase::Closed,
        Step::Hide,
    ),
];

/// The row for `event` in `from`, if any.
pub fn transition(from: Phase, event: SurfaceEvent) -> Option<(Phase, Step)> {
    STEPS
        .iter()
        .find(|(f, e, _, _)| *f == from && *e == event)
        .map(|&(_, _, to, step)| (to, step))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Phase::*;
    use SurfaceEvent as E;

    #[test]
    fn which_layers_an_opening_closes() {
        use Layer::*;
        for (layer, other, closes) in [
            (Transient, Transient, true),
            (Transient, Context, true),
            (Context, Context, true),
            (Context, Transient, false),
            (Peek, Context, false),
            (Notice, Notice, false),
            (Modal, Transient, false),
        ] {
            assert_eq!(layer.closes(other), closes, "{layer:?} → {other:?}");
        }
    }

    #[test]
    fn the_stack_lists_every_layer_once_and_the_notices_lowest() {
        for (surface, layer) in LAYERS {
            assert_eq!(
                STACK.iter().filter(|l| **l == layer).count(),
                1,
                "{surface:?}'s {layer:?}"
            );
        }
        assert_eq!(Layer::Notice.z(), 1);
        for (under, over) in [
            (Surface::Toast, Surface::Menu),
            (Surface::Toast, Surface::ReaderDock),
            (Surface::Toast, Surface::Spaces),
            (Surface::TabCard, Surface::CommandBar),
            (Surface::Peek, Surface::Menu),
            (Surface::Peek, Surface::Autofill),
            (Surface::SidebarPeek, Surface::Spaces),
            (Surface::CommandBar, Surface::Menu),
            (Surface::Menu, Surface::Sheet),
            (Surface::Sheet, Surface::TabDrag),
        ] {
            assert!(
                under.layer().z() < over.layer().z(),
                "{under:?} under {over:?}"
            );
        }
        assert_eq!(stack().len(), LAYERS.len());
    }

    #[test]
    fn every_phase_and_event() {
        use Step::*;
        let cases = [
            (Closed, E::Open, Some((Opening, Show))),
            (Closed, E::Presented, None),
            (Closed, E::Close, None),
            (Closed, E::Closed, None),
            (Opening, E::Open, None),
            (Opening, E::Presented, Some((Open, Glass))),
            (Opening, E::Close, Some((Closed, Hide))),
            (Opening, E::Closed, None),
            (Open, E::Open, None),
            (Open, E::Presented, Some((Open, Glass))),
            (Open, E::Close, Some((Closing, ClearGlass))),
            (Open, E::Closed, None),
            (Closing, E::Open, Some((Opening, Show))),
            (Closing, E::Presented, None),
            (Closing, E::Close, None),
            (Closing, E::Closed, Some((Closed, Hide))),
        ];
        for (from, event, want) in cases {
            assert_eq!(transition(from, event), want, "{from:?} × {event:?}");
        }
    }
}
