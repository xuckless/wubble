//! Screenshots of the visible page: what is on screen, the whole page or a dragged region. This
//! is the lifecycle ([`Shot`], [`transition`]) and the file name; one [`Shot`] per window, the
//! host runs the [`ShotEffect`]s and feeds back the [`ShotEvent`]s.
//!
//! Chromium takes them. What is on screen and a region of it are the page's own compositor frame
//! (`RenderWidgetHostView::CopyFromSurface`), so a region is a rectangle of the view as the user
//! dragged it, whatever the zoom, the scroll or a pinch; only the whole page goes through
//! DevTools (`Page.captureScreenshot` with `captureBeyondViewport`), as 0.6.6 took every shot.
//! The image stays with the host: the store hears only whether a capture and its saving worked.

use serde::{Deserialize, Serialize};

/// A rectangle of the page's view, DIPs (the view's logical px).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A dragged region smaller than this (logical px) on either side is a click, not a region.
pub const MIN_REGION: f64 = 8.0;

impl RectF {
    /// The region dragged from `a` to `b` (view logical px, either corner first), clamped to the
    /// view's `size`; `None` when it is too small to mean anything.
    pub fn from_drag(a: (f64, f64), b: (f64, f64), size: (f64, f64)) -> Option<RectF> {
        let clamp = |v: f64, max: f64| v.clamp(0.0, max.max(0.0));
        let (x0, x1) = (clamp(a.0.min(b.0), size.0), clamp(a.0.max(b.0), size.0));
        let (y0, y1) = (clamp(a.1.min(b.1), size.1), clamp(a.1.max(b.1), size.1));
        let r = RectF {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
        (r.w >= MIN_REGION && r.h >= MIN_REGION).then_some(r)
    }
}

/// What to capture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Capture {
    /// What the view shows.
    Visible,
    /// The whole document: Chromium measures it itself (DevTools' `captureBeyondViewport`).
    FullPage,
    /// A part of the view.
    Region(RectF),
    /// A part of the page in CSS px (a video's box): the host scales it by the page's zoom into the view's DIPs.
    Frame(RectF),
}

/// Where a screenshot goes (the screenshot-output setting).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotOutput {
    #[default]
    Both,
    File,
    Clipboard,
}

impl ShotOutput {
    pub fn file(self) -> bool {
        matches!(self, Self::Both | Self::File)
    }

    pub fn clipboard(self) -> bool {
        matches!(self, Self::Both | Self::Clipboard)
    }
}

/// A local date and time, as the host reads its clock (the store has none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Stamp {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// The file a screenshot of a page titled `title`, taken at `at`, is saved as, before the
/// downloads folder makes it unique and safe.
pub fn file_name(title: &str, at: Stamp) -> String {
    let Stamp {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = at;
    let when = format!("{year:04}-{month:02}-{day:02} at {hour:02}.{minute:02}.{second:02}");
    match title.trim() {
        "" => format!("Screenshot {when}.png"),
        title => format!("Screenshot {when} {title}.png"),
    }
}

/// The toast after a screenshot: which outputs worked.
pub fn saved_text(file: Option<bool>, clipboard: Option<bool>) -> &'static str {
    match (file, clipboard) {
        (Some(true), Some(true)) => "Screenshot saved to Downloads and copied",
        (Some(true), Some(false)) => "Screenshot saved to Downloads, not copied",
        (Some(true), None) => "Screenshot saved to Downloads",
        (Some(false), Some(true)) | (None, Some(true)) => "Screenshot copied",
        _ => "Could not save the screenshot",
    }
}

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ShotRequest {
    Visible,
    FullPage,
    /// Drag a region on the overlay.
    Region,
    /// This part of the page, CSS px, at once (a video's frame: the video's box).
    Rect(RectF),
}

/// One window's screenshot in flight: at most one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Shot {
    #[default]
    Idle,
    /// The region overlay is up.
    Picking,
    /// The capture `id` is out.
    Capturing(u64),
    /// The image is being written and copied.
    Saving,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ShotEvent {
    Request(ShotRequest),
    /// The overlay's region (`RectF::from_drag`).
    Picked(RectF),
    /// Escape on the overlay, or a navigation under it: ignored once a capture is out.
    Cancel,
    /// The page's view is gone (closed, discarded, crashed): no answer can come any more.
    PageGone,
    CaptureSent(u64),
    /// The capture's answer: whether the host holds an image.
    Captured(u64, bool),
    /// Saving ended: whether the file was written and the image copied (`None`: not asked for).
    Saved {
        file: Option<bool>,
        clipboard: Option<bool>,
    },
    /// The engine could not take the call.
    SendFailed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShotEffect {
    ShowOverlay,
    HideOverlay,
    /// Take the capture, then `CaptureSent`.
    Capture(Capture),
    /// Write and copy the image the host holds, then `Saved`.
    Save,
    Toast(&'static str),
}

pub fn transition(state: Shot, event: ShotEvent) -> (Shot, Vec<ShotEffect>) {
    use ShotEffect as E;
    use ShotEvent::*;
    const FAILED: &str = "Could not take the screenshot";
    match (state, event) {
        (Shot::Idle, Request(ShotRequest::Visible)) => {
            (Shot::Idle, vec![E::Capture(Capture::Visible)])
        }
        (Shot::Idle, Request(ShotRequest::FullPage)) => {
            (Shot::Idle, vec![E::Capture(Capture::FullPage)])
        }
        (Shot::Idle, Request(ShotRequest::Region)) => (Shot::Picking, vec![E::ShowOverlay]),
        (Shot::Idle, Request(ShotRequest::Rect(rect))) => {
            (Shot::Idle, vec![E::Capture(Capture::Frame(rect))])
        }
        // The overlay's own buttons.
        (Shot::Picking, Request(ShotRequest::Visible)) => (
            Shot::Idle,
            vec![E::HideOverlay, E::Capture(Capture::Visible)],
        ),
        (Shot::Picking, Request(ShotRequest::FullPage)) => (
            Shot::Idle,
            vec![E::HideOverlay, E::Capture(Capture::FullPage)],
        ),
        (Shot::Picking, Request(ShotRequest::Region)) | (Shot::Picking, Cancel) => {
            (Shot::Idle, vec![E::HideOverlay])
        }
        (Shot::Picking, Picked(rect)) => (
            Shot::Idle,
            vec![E::HideOverlay, E::Capture(Capture::Region(rect))],
        ),
        (_, Request(_)) => (state, vec![E::Toast("A screenshot is already being taken")]),
        (Shot::Idle, CaptureSent(id)) => (Shot::Capturing(id), vec![]),
        (Shot::Capturing(want), Captured(id, true)) if id == want => (Shot::Saving, vec![E::Save]),
        (Shot::Capturing(want), Captured(id, false)) if id == want => {
            (Shot::Idle, vec![E::Toast(FAILED)])
        }
        (Shot::Saving, Saved { file, clipboard }) => {
            (Shot::Idle, vec![E::Toast(saved_text(file, clipboard))])
        }
        (Shot::Picking, PageGone) => (Shot::Idle, vec![E::HideOverlay]),
        (Shot::Capturing(_), PageGone) => (Shot::Idle, vec![]),
        (Shot::Idle | Shot::Capturing(_), SendFailed) => (Shot::Idle, vec![E::Toast(FAILED)]),
        // Stale answers; a cancel with no overlay up; a page gone while saving (the saver still
        // answers).
        (state, _) => (state, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ShotEffect as E;
    use ShotEvent::*;

    const FAILED: &str = "Could not take the screenshot";

    fn r(x: f64, y: f64, w: f64, h: f64) -> RectF {
        RectF { x, y, w, h }
    }

    #[test]
    fn a_drag_is_normalised_clamped_and_needs_some_size() {
        let view = (800.0, 600.0);
        let cases = [
            (
                "backwards",
                (300.0, 200.0),
                (100.0, 50.0),
                Some(r(100.0, 50.0, 200.0, 150.0)),
            ),
            (
                "past the view",
                (700.0, 500.0),
                (900.0, 700.0),
                Some(r(700.0, 500.0, 100.0, 100.0)),
            ),
            (
                "before the view",
                (-20.0, 10.0),
                (40.0, 30.0),
                Some(r(0.0, 10.0, 40.0, 20.0)),
            ),
            ("too narrow", (10.0, 10.0), (15.0, 300.0), None),
            ("a click", (10.0, 10.0), (10.0, 10.0), None),
            (
                "just big enough",
                (0.0, 0.0),
                (8.0, 8.0),
                Some(r(0.0, 0.0, 8.0, 8.0)),
            ),
            ("all outside", (900.0, 0.0), (950.0, 50.0), None),
        ];
        for (name, a, b, want) in cases {
            assert_eq!(RectF::from_drag(a, b, view), want, "{name}");
        }
    }

    #[test]
    fn names_and_outputs() {
        let at = Stamp {
            year: 2026,
            month: 11,
            day: 18,
            hour: 9,
            minute: 5,
            second: 7,
        };
        assert_eq!(
            file_name(" Example ", at),
            "Screenshot 2026-11-18 at 09.05.07 Example.png"
        );
        assert_eq!(file_name("", at), "Screenshot 2026-11-18 at 09.05.07.png");
        for (word, o) in [
            ("both", ShotOutput::Both),
            ("file", ShotOutput::File),
            ("clipboard", ShotOutput::Clipboard),
        ] {
            let json = format!("\"{word}\"");
            assert_eq!(serde_json::from_str::<ShotOutput>(&json).unwrap(), o);
            assert_eq!(serde_json::to_string(&o).unwrap(), json);
            assert!(o.file() || o.clipboard());
        }
        let texts = [
            (
                Some(true),
                Some(true),
                "Screenshot saved to Downloads and copied",
            ),
            (
                Some(true),
                Some(false),
                "Screenshot saved to Downloads, not copied",
            ),
            (Some(true), None, "Screenshot saved to Downloads"),
            (Some(false), Some(true), "Screenshot copied"),
            (None, Some(true), "Screenshot copied"),
            (Some(false), None, "Could not save the screenshot"),
            (None, Some(false), "Could not save the screenshot"),
        ];
        for (file, clipboard, want) in texts {
            assert_eq!(saved_text(file, clipboard), want, "{file:?} {clipboard:?}");
        }
    }

    #[test]
    fn visible_and_full_page_capture_and_save() {
        for (request, capture) in [
            (ShotRequest::Visible, Capture::Visible),
            (ShotRequest::FullPage, Capture::FullPage),
            (
                ShotRequest::Rect(r(1.0, 2.0, 30.0, 20.0)),
                Capture::Frame(r(1.0, 2.0, 30.0, 20.0)),
            ),
        ] {
            let (s, e) = transition(Shot::Idle, Request(request));
            assert_eq!((s, e), (Shot::Idle, vec![E::Capture(capture)]));
            let (s, _) = transition(s, CaptureSent(9));
            assert_eq!(s, Shot::Capturing(9));
            let (s, e) = transition(s, Captured(9, true));
            assert_eq!((s, e), (Shot::Saving, vec![E::Save]));
            let saved = Saved {
                file: Some(true),
                clipboard: None,
            };
            let (s, e) = transition(s, saved);
            assert_eq!(
                (s, e),
                (Shot::Idle, vec![E::Toast("Screenshot saved to Downloads")])
            );
        }
    }

    #[test]
    fn a_region_is_picked_then_captured() {
        let (s, e) = transition(Shot::Idle, Request(ShotRequest::Region));
        assert_eq!((s, e), (Shot::Picking, vec![E::ShowOverlay]));
        let region = r(10.0, 20.0, 100.0, 80.0);
        let (s, e) = transition(s, Picked(region));
        assert_eq!(
            (s, e),
            (
                Shot::Idle,
                vec![E::HideOverlay, E::Capture(Capture::Region(region))]
            )
        );
        // the overlay's own buttons, and the request again (its key) closes it
        let rows = [
            (
                ShotRequest::Visible,
                vec![E::HideOverlay, E::Capture(Capture::Visible)],
            ),
            (
                ShotRequest::FullPage,
                vec![E::HideOverlay, E::Capture(Capture::FullPage)],
            ),
            (ShotRequest::Region, vec![E::HideOverlay]),
        ];
        for (request, want) in rows {
            assert_eq!(
                transition(Shot::Picking, Request(request)),
                (Shot::Idle, want),
                "{request:?}"
            );
        }
        // a region with nothing picking it is stale
        assert_eq!(transition(Shot::Idle, Picked(region)), (Shot::Idle, vec![]));
    }

    #[test]
    fn busy_ignores_escape_cancels_and_stale_answers_are_dropped() {
        for busy in [Shot::Capturing(1), Shot::Saving] {
            assert_eq!(
                transition(busy, Request(ShotRequest::Visible)),
                (busy, vec![E::Toast("A screenshot is already being taken")])
            );
            assert_eq!(transition(busy, Cancel), (busy, vec![]));
        }
        assert_eq!(
            transition(Shot::Picking, Cancel),
            (Shot::Idle, vec![E::HideOverlay])
        );
        assert_eq!(transition(Shot::Idle, Cancel), (Shot::Idle, vec![]));
        let s = Shot::Capturing(2);
        assert_eq!(transition(s, Captured(1, true)), (s, vec![]));
        assert_eq!(
            transition(Shot::Capturing(2), Captured(2, false)),
            (Shot::Idle, vec![E::Toast(FAILED)])
        );
        for from in [Shot::Idle, Shot::Capturing(2)] {
            assert_eq!(
                transition(from, SendFailed),
                (Shot::Idle, vec![E::Toast(FAILED)])
            );
        }
        let saved = Saved {
            file: Some(true),
            clipboard: Some(true),
        };
        assert_eq!(transition(Shot::Idle, saved), (Shot::Idle, vec![]));
    }

    #[test]
    fn a_page_gone_mid_shot_frees_the_machine() {
        let (s, e) = transition(Shot::Capturing(1), PageGone);
        assert_eq!((s, e), (Shot::Idle, vec![]));
        // The next screenshot is taken, not refused.
        assert_eq!(
            transition(s, Request(ShotRequest::Visible)).1,
            vec![E::Capture(Capture::Visible)]
        );
        assert_eq!(
            transition(Shot::Picking, PageGone),
            (Shot::Idle, vec![E::HideOverlay])
        );
        // Saving does not need the page: its answer still comes.
        assert_eq!(transition(Shot::Saving, PageGone), (Shot::Saving, vec![]));
    }
}
