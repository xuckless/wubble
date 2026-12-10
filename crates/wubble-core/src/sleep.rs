//! Tab sleep: why a tab must stay awake, and how long a hidden, idle tab waits before it is frozen
//! and then discarded. The reducer applies it on `Action::Tick`; Chrome freezes and discards.
//!
// Ported from wubble v0.6.6 crates/wubble-core/src/{busy,sleep,lifecycle}.rs (our own code). The busy
// reasons there were adapted from Chromium `components/performance_manager/freezing/freezing_policy.cc`
// `CannotFreezeReason` (BSD-3-Clause) and Firefox `TabUnloader.sys.mjs` (MPL-2.0), no code copied. Left
// out: memory pressure (Chrome's own discarder handles it) and the "never sleep" reason (a space's
// `SleepPolicy::NEVER` now).

use serde::{Deserialize, Serialize};

/// One reason a tab must stay awake, as Chrome reports it (`Action::TabBusy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Busy {
    Loading,
    /// A running download (a discard would end it).
    Download,
    Audible,
    /// Camera, microphone or screen capture.
    Capture,
    WebRtc,
    /// A form holds input the user has not submitted.
    UnsavedInput,
    /// The page asks before it is left.
    BeforeUnload,
    DevTools,
    PictureInPicture,
}

/// How awake a tab's page is. Ordered: a tick only ever moves a tab down this list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Liveness {
    #[default]
    Awake,
    Frozen,
    Discarded,
}

/// How long (ms hidden) before a hidden, idle tab is frozen and discarded; `None` never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SleepPolicy {
    pub freeze_after: Option<u64>,
    pub discard_after: Option<u64>,
}

impl SleepPolicy {
    pub const NEVER: SleepPolicy = SleepPolicy {
        freeze_after: None,
        discard_after: None,
    };

    /// The liveness a tab hidden for `hidden` ms should have. A discard delay shorter than the
    /// freeze delay discards straight from awake.
    pub fn target(&self, hidden: u64) -> Liveness {
        let past = |after: Option<u64>| after.is_some_and(|after| hidden >= after);
        if past(self.discard_after) {
            Liveness::Discarded
        } else if past(self.freeze_after) {
            Liveness::Frozen
        } else {
            Liveness::Awake
        }
    }

    /// How long hidden (ms) a tab at `liveness` must be before [`target`](Self::target) puts it
    /// deeper; `None` when nothing will.
    pub fn next(&self, liveness: Liveness) -> Option<u64> {
        [
            (self.freeze_after, Liveness::Frozen),
            (self.discard_after, Liveness::Discarded),
        ]
        .into_iter()
        .filter(|(_, deeper)| *deeper > liveness)
        .filter_map(|(after, _)| after)
        .min()
    }
}

impl Default for SleepPolicy {
    /// The old core's defaults: frozen after a minute, discarded after fifteen.
    fn default() -> Self {
        SleepPolicy {
            freeze_after: Some(60_000),
            discard_after: Some(15 * 60_000),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Liveness::*;

    #[test]
    fn target_by_hidden_time() {
        let short = SleepPolicy {
            freeze_after: Some(100),
            discard_after: Some(50),
        };
        let only_freeze = SleepPolicy {
            freeze_after: Some(10),
            discard_after: None,
        };
        let cases = [
            ("default, just hidden", SleepPolicy::default(), 0, Awake),
            (
                "default, before freeze",
                SleepPolicy::default(),
                59_999,
                Awake,
            ),
            ("default, at freeze", SleepPolicy::default(), 60_000, Frozen),
            (
                "default, before discard",
                SleepPolicy::default(),
                899_999,
                Frozen,
            ),
            (
                "default, at discard",
                SleepPolicy::default(),
                900_000,
                Discarded,
            ),
            ("never, a day", SleepPolicy::NEVER, 86_400_000, Awake),
            ("discard before freeze", short, 60, Discarded),
            ("only freeze, long", only_freeze, u64::MAX, Frozen),
        ];
        for (name, policy, hidden, want) in cases {
            assert_eq!(policy.target(hidden), want, "{name}");
        }
    }

    #[test]
    fn next_by_liveness() {
        let short = SleepPolicy {
            freeze_after: Some(100),
            discard_after: Some(50),
        };
        let only_discard = SleepPolicy {
            freeze_after: None,
            discard_after: Some(30),
        };
        let cases = [
            (
                "default, awake",
                SleepPolicy::default(),
                Awake,
                Some(60_000),
            ),
            (
                "default, frozen",
                SleepPolicy::default(),
                Frozen,
                Some(900_000),
            ),
            (
                "default, discarded",
                SleepPolicy::default(),
                Discarded,
                None,
            ),
            ("never", SleepPolicy::NEVER, Awake, None),
            ("discard before freeze, awake", short, Awake, Some(50)),
            ("discard before freeze, frozen", short, Frozen, Some(50)),
            ("only discard, awake", only_discard, Awake, Some(30)),
        ];
        for (name, policy, liveness, want) in cases {
            assert_eq!(policy.next(liveness), want, "{name}");
            // at that time the target is deeper; a moment before it is not
            if let Some(at) = want {
                assert!(policy.target(at) > liveness, "{name}: at");
                assert!(policy.target(at - 1) <= liveness, "{name}: before");
            }
        }
    }
}
