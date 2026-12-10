# 01 Performance: the one plan

The only performance plan (owner, 2026-11-27: "keep just 1 CANONICAL plan"). Anything that doesn't fit it is in
[shelved/optimization.md](../shelved/optimization.md). Research: [page-road-3.md](../../docs/research/page-road-3.md).

Legend: `[ ]` open · `[~]` in progress. How items move: [todo/README.md](../README.md).

## The goal
The main process under 5 % CPU during video, and no copy on the frame path: the engine hands over a compositor
handle, never pixels. Measured on the M2 Pro on 2026-11-27: 12 to 20 % with video playing on the page layer, 0 to 1 % idle.

Measure with instructions per second per process, plus WindowServer's (or gnome-shell's) GPU time, in interleaved
runs on the same session. CPU % and GPU ms/s move with clock speed and are only the second numbers. Measured by hand
only: nothing in `cargo test` or CI asserts a timing.

## The plan, in order
- [ ] 1. **Experiment 0, the target number.** On the M2 Pro, cefclient windowed (Chrome's path) against cefclient
  `--off-screen-rendering-enabled`, with the same 1080p60 clip and the 120 fps canvas. Every later step is judged against it
- [ ] 2. **macOS, road 3.** A CEF patch so the GPU process presents the page into a `CALayerHost` in our window while
  windowless mode stays. It removes both copies, the per-frame IPC, `OnAcceleratedPaint` and our transaction. It goes into
  the one engine build ([engine-build.md](engine-build.md#optimization)), followed by experiments 1 and 2 of page-road-3.md
- [ ] 3. **Linux, road 2, keep the buffer.** A CEF patch so the embedder holds the frame's dmabuf until
  `wl_buffer.release`, and we attach it straight to the page's subsurface. It removes our copy. It goes into the same
  engine build. Later, a windowless dmabuf output device removes the GPU process's capture copy too (page-road-3.md, "Linux")
- [ ] 4. **Native-view defaults, built once in Parallax** (xuckless/parallax#1): a color tag that matches the display
  (wubble's wgpu surface is tagged sRGB, GPUI's Display P3, a suspect for WindowServer's 2x), opaque regions everywhere but
  the holes, and damage limited to CEF's dirty rect
- [ ] 5. **Engine-side leftovers:**
  - #19: the page drops to 60 fps after the pointer has been over it;
  - the two sections below.

## Agent sessions: apply hidden tabs' accessibility updates lazily (`agent-ax-lazy-mirror`)

Key: `agent-ax-lazy-mirror` · engine patch: no · state: [~] written blind on sprint/perf, not compiled (`wubble_ax::lazy`: events kept unparsed, `MAX_EVENTS` 4096 / `MAX_BYTES` 16 MiB, past them dropped and CEF's tree off until a call turns it on; `Host::ax_settle` at each agent call and each waiting call's check; the screen reader's path still applies at once).

Chrome builds no accessibility tree for a hidden tab unless something reads it. In wubble, with no screen reader running, every tab of an agent session still keeps CEF's tree on, and each tree or location event is parsed and applied at once (`Host::ax_event` in crates/wubble/src/host/ax.rs, `AxValue::from_json` then `PageTree::apply`/`move_nodes`). Ten idle tabs in one session cost 6.6 of the main thread's 8.8 % busy time (TODO Optimization 2a).

To build: in `WebAx` (host/ax.rs), give each tab that is driven only by an agent (`agent_drives(tab) && !self.ax.on`) a queue of raw event strings (`Vec<(String, bool)>`, capped; on overflow, drop the queue and mark the tree for a full re-read). `ax_event` only pushes onto that queue and does no JSON parsing. Replace `ax_tree(&self)` with `ax_tree_mut`/`ax_settle(tab)`, which drains the queue into the `PageTree` the first time a call needs it. Its callers in crates/wubble/src/host/agent.rs (`read_page`, refs, `read_text`, the viewport at ~2396/2511/2562/2583/2885/4657) call it at the start of the call. The navigate wait needs to know that "the new document's tree arrived". Keep that answer cheap: detect a root or document change from the event header without a full parse, or settle the queue only when a waiting call asks. Optional second step: switch CEF's tree off for a session tab that is hidden and that no call has read for N seconds (`View::set_accessibility(false)`), and on again with one fresh full tree on the next call. Unit-test the queue and settle rules as a pure helper (wubble-ax or a small module). Linux and macOS.

## Hidden tabs and idle glass free their GPU targets (`hidden-tabs-free-gpu`)

Key: `hidden-tabs-free-gpu` · engine patch: no · state: [~] written blind on sprint/perf, not compiled: (1) welding change 67 (a hidden view keeps and copies no frame, through `set_visible`); (2) `FramePresenter::release` from `WindowHost::release_slots` (panes gone, DevTools, extension popup) and with no `<select>` popup; (3) `PageBlur::Free`: `P` goes at the first render `PAGE_KEEP` (5 s) after its last build with nothing reading it (the over-layer images already went with their glass); (4) was already so (lifecycle `ReleaseSnapshot` on close, `favicons.retain`); `gpu_targets` (live ring targets) in the `--measure memory` report.

Chrome frees a hidden tab's compositor surfaces. wubble does not need the CEF patch (M6) for its own part of this: (1) Each welding view keeps its last copied frame in its `PendingFrameSlot` (vendor/welding/src/linux_cef/mod.rs `frame_slot`, macos_cef likewise). That is a full-size wgpu texture from `copy_to_owned` (vendor/welding/src/native_frame/mod.rs), held until taken, even after the view is hidden. Add a welding API (mark it `wubble change` and list it in WUBBLE_CHANGES.md) that clears the slot and stops storing copies while the view is hidden. Call it from wubble-engine `View::set_hidden` or wherever views are hidden (crates/wubble-engine/src/view.rs). (2) The per-window `FramePresenter` rings (crates/wubble/src/host/window.rs `presenters`, `popup_presenter`, PEEK_SLOT, PANEL_SLOT) keep their two-texture ring after a slot's pane goes away (split closed, peek closed, DevTools closed). Add `FramePresenter::release()` (crates/wubble-gfx/src/import.rs) and call it when a slot is emptied. (3) The scene's page pyramid P and the over-layer textures (scene/render.rs `sz.page`, over images) are dropped after a few seconds with no overlay glass and no ambience. They are rebuilt on demand, as after a resize. (4) Closing a tab drops its snapshot texture (host/snapshots.rs `release`) and its favicon image if nothing else uses it. Count live targets in `--measure` (`gpu_targets`), so the owner's open-10/close-10 run can tell a cache from a leak (TODO Optimization 3 and 4). Linux and macOS.

