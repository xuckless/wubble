//! What a tab row marks besides its title: whether an agent session drives the tab (`Tab::agent`),
//! and the sound badge (the extended row's speaker, the rail's badge on the favicon's top-right
//! corner).
//!
//! The shell only draws what [`Marks::of`] says and reports a press on the badge; one state
//! (the page plays sound, the tab is muted) gives one badge on both layouts. A tab of a muted
//! site (`sitesound`) that has no view to report its mute is muted too: its page will be when
//! it loads.

use serde::{Deserialize, Serialize};

/// The sound badge's state: the page plays sound, or the tab is muted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sound {
    /// Audible and not muted: a press mutes the tab.
    Playing,
    /// Muted, audible or not: a press unmutes the tab.
    Muted,
}

impl Sound {
    /// What a press on the badge does, for assistive technology and a tooltip.
    pub fn press_label(self) -> &'static str {
        match self {
            Sound::Playing => "Mute tab",
            Sound::Muted => "Unmute tab",
        }
    }
}

/// A tab row's marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    /// An agent session drives the tab: the agent badge on its favicon's bottom-right corner.
    pub agent: bool,
    /// None while the tab is quiet and not muted. A muted tab keeps its badge whether or not it
    /// plays, so it can be unmuted.
    pub sound: Option<Sound>,
}

impl Marks {
    /// `muted` is the view's mute as it reported it; `site_muted`, the tab's site is muted and
    /// no view reports for it.
    pub fn of(agent: bool, audible: bool, muted: bool, site_muted: bool) -> Marks {
        let sound = if muted || site_muted {
            Some(Sound::Muted)
        } else if audible {
            Some(Sound::Playing)
        } else {
            None
        };
        Marks { agent, sound }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_by_input() {
        // (agent, audible, muted, site_muted) -> (agent, sound, press label)
        for (name, input, want) in [
            ("quiet", (false, false, false, false), (false, None, None)),
            (
                "playing",
                (false, true, false, false),
                (false, Some(Sound::Playing), Some("Mute tab")),
            ),
            (
                "muted and silent",
                (false, false, true, false),
                (false, Some(Sound::Muted), Some("Unmute tab")),
            ),
            (
                "muted and playing",
                (false, true, true, false),
                (false, Some(Sound::Muted), Some("Unmute tab")),
            ),
            (
                "muted site, no view",
                (false, false, false, true),
                (false, Some(Sound::Muted), Some("Unmute tab")),
            ),
            (
                "agent alone",
                (true, false, false, false),
                (true, None, None),
            ),
            (
                "agent and playing",
                (true, true, false, false),
                (true, Some(Sound::Playing), Some("Mute tab")),
            ),
            (
                "agent flag is not sound",
                (false, true, true, false),
                (false, Some(Sound::Muted), Some("Unmute tab")),
            ),
        ] {
            let m = Marks::of(input.0, input.1, input.2, input.3);
            assert_eq!(
                (m.agent, m.sound, m.sound.map(Sound::press_label)),
                want,
                "{name}"
            );
        }
    }
}
