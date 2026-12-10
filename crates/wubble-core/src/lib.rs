//! wubble's store: the state wubble adds on top of Chromium's (spaces and their containers, the
//! sidebar tree, split view, peek and little windows, shell surfaces, tab sleep, URL routing, Arc
//! import, video controls, page tools).
//! Chrome owns tabs, navigation, history, downloads, passwords and storage; this crate
//! refers to its tabs by [`state::TabId`] and asks for changes as [`Effect`]s.
//!
//! Pure: [`reduce`] takes an [`Action`] (a Chrome event or a shell request; time comes in as data)
//! and returns Effects. No I/O, no clocks, no threads. [`State::save`] and [`State::load`] are the
//! saved JSON document; writing it is the host's.

pub mod action;
pub mod answer;
pub mod arc;
pub mod archive;
pub mod autofill;
pub mod autoscroll;
pub mod boost;
pub mod boosting;
pub mod click_guard;
pub mod devtools;
pub mod download_notice;
pub mod dye;
pub mod extpanel;
pub mod find;
pub mod gesture;
pub mod harness;
pub mod hints;
pub mod hovercard;
pub mod jsonc;
pub mod media;
pub mod notices;
pub mod offers;
pub mod pagetheme;
pub mod pagetools;
pub mod palette;
pub mod prefs;
pub mod private;
pub mod prompts;
pub mod quit;
pub mod reader;
mod reduce;
pub mod routing;
pub mod secret;
pub mod shot;
pub mod sitesound;
pub mod sleep;
pub mod split;
pub mod sponsor;
pub mod startbar;
pub mod state;
pub mod surface;
pub mod tabdrag;
pub mod tabmarks;
pub mod tabmenu;
pub mod theme;
pub mod tidy;
pub mod touch;
pub mod update;
pub mod url;
pub mod video;

pub use action::{Action, Effect, Host, OpenMode, Shortcut};
pub use reduce::reduce;
pub use state::State;

#[cfg(test)]
mod tests;
