# Road 3: the GPU process presents the page itself

Status (2026-12-10): superseded: CEF windowless only; in the Chromium fork the page is Chrome's own view.

Research, 2026-11-27. I read the sources only; nothing was built or run. The Chromium and CEF checkout is
`.local/engine/cef-build/chromium_git/chromium/src` (CEF 156). [v] means checked in that checkout, [u] means it still
has to be tested on a machine, and [g] marks an estimate. This goes with [page-layer.md](page-layer.md) (Layer:
windowed) and [linux-page-layer.md](linux-page-layer.md) (on `research/linux-layer`).

## Why the main process works on every frame

Measured on the Mac, 2026-11-27: the main process uses 12 to 20 % with video playing, and 0 to 1 % idle. Every page
frame passes through it:

```
renderer → viz (GPU process): composites into an OFFSCREEN buffer
         → FrameSinkVideoCapturer: a GPU copy into the capture pool (in the GPU process)
         → IPC to the browser process (that is us) → CEF's video consumer → OnAcceleratedPaint
         → wubble: import the IOSurface, a GPU copy into our own pool, then a CATransaction
         → WindowServer
```

- **Offscreen output** [v]. CEF's windowless view gives its `ui::Compositor` no widget:
  `compositor_->SetAcceleratedWidget(gfx::kNullAcceleratedWidget)` in
  `cef/libcef/browser/osr/render_widget_host_view_osr.cc:257`. Viz then picks `SkiaOutputDeviceOffscreen` for a null
  surface handle (`components/viz/service/display_embedder/skia_output_surface_impl_on_gpu.cc`, about line 1909). It
  has no Core Animation layer tree and no overlays.
- **The capture copy** [v]. `video_consumer_osr.cc` asks the capturer for each frame and hands the buffer back to the
  pool when the callback returns. That is why wubble has to copy it.
- **Our copy and commit.** In the Mac flame graph `Engine::pump` was about 47 % and `on_accelerated_paint` about 22 %.

That makes two GPU copies, about one IPC per frame, and per-frame work on our main thread. Chrome does none of this.

## How Chrome does it [v]

1. **The GPU process draws into a `CAContext`.** `ui/accelerated_widget_mac/ca_layer_tree_coordinator.mm` creates it
   with `[CAContext contextWithCGSConnection:…]` whenever `ui::RemoteLayerAPISupported()` (on by default, in
   `ui/base/cocoa/remote_layer_api.mm`). The output is a tree of `CALayer`s (`CARendererLayerTree`). Video frames can
   be layers of their own, which WindowServer can send straight to the display.
2. **The browser process only hosts that context.** `ui::DisplayCALayerTree(CALayer* root)` makes a `CALayerHost` and
   sets `contextId = ca_context_id` (`display_ca_layer_tree.mm:143-156`). WindowServer shows the GPU process's layers
   inside the browser's window, with no pixels crossing a process.
3. **The browser hears only about changes.** `RootCompositorFrameSinkImpl::DisplayDidReceiveCALayerParams`
   (`components/viz/service/frame_sinks/root_compositor_frame_sink_impl.cc:932-956`) returns early when the params are
   unchanged. It sends to the browser only on a change (a new context or a new size), or every 10 s for vsync. During
   playback the browser process does nothing per frame.
4. **The parts are already factored.** `ui::AcceleratedWidgetMac` is an NSView-less widget for a `ui::Compositor`, and
   a `CALayerFrameSink` (`accelerated_widget_mac.h:28-33`). Its `AcceleratedWidgetMacNSView` delegate receives
   `AcceleratedWidgetCALayerParamsUpdated`. Chrome's views windows feed that into `DisplayCALayerTree`
   (`ui/views/cocoa/native_widget_mac_ns_window_host.mm:2073`, `ui/compositor/recyclable_compositor_mac.cc:41`).

## The patch: a windowless view that presents through a layer (macOS)

Off-screen mode stays for everything else: input still goes in as `SendMouseEvent`, keys and IME stay on the same
path, `wubble-ax` is unchanged, and agents' hidden views keep working. Only the frame output changes:

1. **Opt in per browser.** A new `CefWindowInfo` field, for example `layer_output` (macOS, windowless only).
2. **A real widget.** In `CefRenderWidgetHostViewOSR`, when the field is set:
   - make a `ui::AcceleratedWidgetMac` and `compositor_->SetAcceleratedWidget(widget->accelerated_widget())` in place
     of the null widget;
   - in `CreateHostDisplayClient`, pass that widget, so that `HostDisplayClient::OnDisplayReceivedCALayerParams` finds
     it through `CALayerFrameSink::FromAcceleratedWidget`;
   - set `UseProxyOutputDevice()` to false.

   Viz then takes `SkiaOutputDeviceBufferQueue` with the CA layer tree, as Chrome does.
3. **Host the layer.** The view implements `AcceleratedWidgetMacNSView` and feeds the params into a
   `ui::DisplayCALayerTree` built on a `CALayer` that CEF owns.
4. **Hand the layer to the embedder.** A new `CefRenderHandler::OnPageLayer(browser, void* ca_layer)`, or a getter on
   `CefBrowserHost`. wubble adds that layer where the page layer sits today: under the shell, in the hole.
5. **No capture.** With `layer_output`, the video consumer is never started, so `OnAcceleratedPaint` stops.
   `RequestRefreshFrame` and `Invalidate` still work, because they reach the compositor.
6. **Pacing.** The external begin frames stop. Viz follows the display (DisplayLinkMac) as in Chrome. A later
   follow-up could keep `send_external_begin_frame` [u].

**Size:** about 300 to 500 lines of CEF [g]. The parts are copied from Chrome (BSD): `RecyclableCompositorMac`,
`BrowserCompositorMac` and `NativeWidgetMacNSWindowHost`'s handler. It uses private API (`CAContext`, `CALayerHost`),
the same that Chrome ships notarised. It is one more patch in the one engine build
([engine-build.md](../../todo/upcoming/engine-build.md)).

**What goes away on each frame:**

| | windowless today | road 3 |
|---|---|---|
| viz output | offscreen, one flat buffer | CA layer tree; video can be its own layer and go straight to the display |
| capture copy (GPU process) | 1 | 0 |
| IPC to the browser process | about 1 per frame | only on a change |
| `OnAcceleratedPaint`, our copy, our CATransaction | each frame | none |
| main-process CPU during video | 12 to 20 % | about Chrome's browser process; the earlier estimate was 2 to 5 % [g] |

Bonuses: HDR (Core Animation carries the headroom), overlay planes for video (battery), and one frame less latency.

**What has to be worked out [u]:**
- **Resize.** Chrome keeps the old context frozen until the new frame arrives (`ca_context_fence_mach_port`, and
  `AcceleratedWidgetMac::HasFrameOfSize`). The page layer's placement has to follow the frame that arrives, as the
  route machine already does for IOSurfaces.
- **Popups** such as `<select>`. A windowless popup is its own view; the first version can keep the capture path for
  popups only, since they are rare.
- **Hidden tabs.** The compositor is hidden on hide; check that the `CAContext` frees its buffers.
- **Pixels for us.** `--shot` and MCP screenshots already use CDP, so they are unaffected. The low-rate glass snapshot
  loses its IOSurface source; a CDP or `CopyOutputRequest` snapshot on demand would replace it. Glass is a frosted
  gradient now, so possibly nothing needs it.
- **The GPU process sandbox.** It must allow `CAContext`; Chrome's does, and CEF uses the same sandbox profile. Check
  it in the first build.

**The experiments, in order:**
0. **The ceiling, before any patch.** The same 1080p60 clip and the 120 fps canvas in cefclient **windowed**
   (Chrome's path, no patch) and in cefclient `--off-screen-rendering-enabled`, on the M2 Pro. Measure instructions per
   second per process, and WindowServer. This gives the target number before an engine build is spent.
1. **Patched, the layer shows.** A `CALayerHost` from a windowless view, under another layer in our window, shows the
   page and stays in place through moves and resizes.
2. **Patched, it measures.** The Mac benchmark (instructions/s, interleaved runs) against 0.6.6 and against
   experiment 0.

## Not windowed CEF under the hole, again

Windowed CEF in a child `NSView` gets Chrome's path with no patch at all. Parallax's `NativeView` is designed for a
web view's `NSView`, including how it routes key equivalents. The 2026-11-23 rejection
([decisions.md](../decisions.md), "Page roads") gave these reasons:
- **No glass fallback** (a browser cannot switch modes). This is moot now: glass is a gradient, and the rebuild
  deletes the composited path.
- **Native `<select>` and menus leave the kit.**
- **No Wayland.** This still holds, and it is the deciding reason. A Wayland subsurface must live on the same client
  connection as its parent, and CEF's Wayland connection is its own. Linux therefore stays windowless whatever
  happens, and windowed mode on the Mac would mean two input, IME, drag-and-drop and accessibility paths.

Road 3 keeps one windowless path on both platforms. Windowed CEF remains useful as experiment 0's yardstick.

## Linux: no CAContext equivalent

Wayland cannot show one process's surface inside another client's window. Even Chrome's own Ozone/Wayland browser
process attaches every frame: the GPU process makes dmabufs, and the browser's `WaylandBufferManagerHost` attaches
them to subsurfaces. That costs one IPC and one attach per frame, with no copy. Our equivalent:
- **Road 2, keep the buffer.** CEF lets the embedder hold the frame's dmabuf until `wl_buffer.release`. We attach it
  straight to the page's subsurface, which removes our copy. The capture copy in the GPU process stays.
- **Further, a patch like road 3.** A windowless output device that hands viz's own buffer-queue dmabufs to the
  embedder in place of capture. That removes the capture copy too, and puts Linux on Chrome's own Ozone level. It is
  bigger than the macOS patch [g], because Chromium has no NSView-less widget equivalent to reuse.

## The rule for any engine (CEF today, another later)

The engine port hands over **a compositor handle, never pixels**:
- macOS: a `CALayer` (CEF with road 3; `WKWebView` is an NSView whose layers WebKit's processes draw through the same
  remote-layer mechanism);
- Wayland: a dmabuf the engine keeps alive until the compositor releases it;
- an in-process engine (Servo): a surface or texture of ours that it renders into.

A copy on the frame path is a defect of the adapter, not a design choice. Today's two copies are CEF windowless's
defaults, and road 3 (macOS) and road 2 then the Linux patch remove them.
