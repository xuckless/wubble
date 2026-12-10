# Ozone/Wayland on an embedder's wl_display, as subsurfaces of a foreign wl_surface (Chromium 156.0.8078.96)

Status (2026-12-10): current as the record behind docs/decisions.md "Native shell" (not pursued); read on a CEF-patched Chromium 156 checkout.

## Verdict

**FEASIBLE WITH CONDITIONS.** Confidence: **medium-high (about 80%)** that it works after the patch described below; **high (about 95%)** that nothing in Ozone or libwayland makes it impossible.

Nothing was built or run. Every claim is tagged `[verified: path:line]` (read in the source) or `[inferred]` (not readable from this tree, mostly compositor behaviour). Paths are relative to `chromium/src` unless absolute. The tree is the CEF-patched checkout, so a few lines (for example `g_multi_threaded_message_loop`) are CEF's, and line numbers can differ slightly from upstream.

No blocker was found. Four things are certain to break without a patch or a build setting, and they are the conditions:

1. **One libwayland in the process.** Chromium defaults to its own bundled, symbol-hidden copy; it must be built with `use_system_libwayland=true`.
2. **Three unchecked user-data casts** crash as soon as an event names the embedder's `wl_surface` or `wl_output`.
3. **Two readers on one thread deadlock** in libwayland. Chromium must either read on its existing separate thread (`use_threaded_polling`) or not read at all and be told when to dispatch.
4. **Keyboard focus never reaches a subsurface.** Keys, text input and activation need an explicit mapping from the embedder's toplevel to the embedded window, with the embedder arbitrating focus.

The strongest single piece of evidence: Chrome 156 already ships a window type that is exactly "a full platform window, with its own compositor and zero-copy frames, whose role is a desynchronised `wl_subsurface`": `WaylandBubble`, on by default. The patch is a variant of it with a foreign parent.

---

## 1. Connection adoption

**Where the display is made and destroyed**
- Created at one site only: `display_.reset(wl_display_connect(nullptr))` [verified: ui/ozone/platform/wayland/host/wayland_connection.cc:208]. A grep of `ui`, `chrome/browser/ui`, `content`, `gpu`, `media`, ANGLE and Dawn finds no other production call (the rest are exo test clients) [verified: grep; components/exo/wayland/clients/client_base.cc:1035 is a test client].
- Owned by `wl::Object<wl_display> display_` [verified: host/wayland_connection.h:402], whose deleter is `wl_display_disconnect` [verified: common/wayland_object.cc:131]. An adopted display must be released without disconnecting.
- No existing path, test hook or constructor takes an external `wl_display*` [verified: grep of `wl_display_connect`, `connect_to_fd` in the tree]. Unit tests use a real in-process server and a normal connect [verified: test/test_wayland_server_thread.h:97].

**Ozone already isolates itself from the default queue**
- Right after connecting, it wraps the display, creates a private queue and puts the wrapper on it: [verified: host/wayland_connection.cc:214-219], with the comment "Create a non-default event queue so that we wouldn't flush messages for client applications".
- The header states the purpose: avoid "cases when other clients' events are consumed (such as GTK and others) if both Ozone/Wayland and those clients use the default display returned by wl_display_connect" [verified: host/wayland_connection.h:407-413].
- The registry and sync callbacks come from the wrapper [verified: host/wayland_connection.cc:808, 817], and libwayland gives every new proxy its factory's queue [verified: third_party/wayland/src/src/wayland-client.c:492, 557]. So every Ozone object, including server-created ones such as data offers, lands on Ozone's queue.
- Dispatch and read calls are all queue-specific: `wl_display_prepare_read_queue`, `wl_display_dispatch_queue_pending`, `wl_display_roundtrip_queue` [verified: ui/events/platform/wayland/wayland_event_watcher.cc:254, 310, 199]. No call to `wl_display_dispatch` or `wl_display_roundtrip` on the default queue exists in `ui/ozone`, `ui/gl`, `ui/gtk`, `ui/events` [verified: grep].

**Second binding of globals**
- Ozone binds through its own `wl_registry` [verified: host/wayland_connection.cc:221, 247]: `wl_compositor`, `wl_subcompositor`, `xdg_wm_base`, `wp_presentation`, `wp_viewporter`, text-input v1/v3 managers, shortcuts inhibit, decoration, syncobj, content type, xdg-output, `wl_fixes` [verified: host/wayland_connection.cc:633-800], plus factory-registered globals: seat, output, shm, dmabuf, drm, data device manager, primary selection, pointer constraints/gestures, relative pointer, activation, xdg-foreign, idle inhibit, cursor shape, fractional scale, tablet, colour manager, session manager [verified: host/wayland_connection.cc:153-206].
- Binding a global more than once per client is ordinary Wayland; each bind is a separate object id. [inferred: protocol design; not stated as a rule in wayland.xml]. text-input-v3 says so explicitly: "If client has created multiple text input objects, compositor must send this event to all of them" [verified: third_party/wayland-protocols/src/unstable/text-input/text-input-unstable-v3.xml:337].
- `xdg_wm_base` ping: each binding is pinged separately; Ozone answers its own [verified: host/wayland_connection.cc:585-590]. If either side's loop stalls, the compositor can mark the client unresponsive [inferred].
- Per-surface add-ons that allow one object per surface (`wp_viewport` → `viewport_exists`, `wp_fractional_scale_v1` → `fractional_scale_exists`) [verified: third_party/wayland-protocols/src/stable/viewporter/viewporter.xml:46-55; staging fractional-scale-v1.xml:61-69] are only created by Ozone on its own surfaces [verified: host/wayland_surface.cc:133-136, fractional scale on its own surface], so no clash, provided the patch never attaches them to the foreign surface.

**Hard condition: one libwayland-client**
- Default build: `use_system_libwayland = false` [verified: third_party/wayland/features.gni:8], bundled 1.26.0 [verified: third_party/wayland/wayland_version.gni] built with a hide-symbols config [verified: third_party/wayland/BUILD.gn:44, 67, 85, 113]. A `wl_display*` from the system library passed to the bundled functions is a private struct crossing two library copies: undefined behaviour.
- With `use_system_libwayland=true` the build requires system `wayland-client >= 1.26.0` [verified: third_party/wayland/BUILD.gn:240-258]. This machine has `libwayland-client-1.26.0-1.fc44` [verified: rpm -q].
- The embedder side matches: GPUI enables `wayland-backend` features `client_system` and `dlopen` [verified: ~/.cargo/registry/.../gpui-pre-linux-0.3.14/Cargo.toml:205-209], so it has a real `wl_display*`, exposed by `display_ptr()` [verified: ~/.cargo/registry/.../wayland-backend-0.3.17/src/sys/client_impl/mod.rs:153, 226].

**Alternative direction worth knowing:** wayland-rs can itself adopt a foreign display and then creates its own queue [verified: wayland-backend-0.3.17/src/sys/client_impl/mod.rs:276-283]. So Chromium could keep opening the display and GPUI could adopt it. That removes patch item A1 below but moves the work into GPUI; everything else in this report is unchanged.

**Shared fate.** A protocol error from either side kills the connection for both. Ozone then `CHECK`-crashes the process unless the error is `EPIPE`/`ECONNRESET` [verified: ui/events/platform/wayland/wayland_event_watcher.cc:316-339]. Ozone also replaces the process-wide libwayland log handler [verified: wayland_event_watcher.cc:96, 167; third_party/wayland/src/src/wayland-client.c:2848-2851].

## 2. Event dispatch and threading

**How Ozone reads**
- `WaylandEventSource` owns a `WaylandEventWatcher` built from the display and the private queue [verified: host/wayland_event_source.cc:208].
- With glib (the Linux desktop build) the watcher is a `GSource`: `prepare` calls `wl_display_prepare_read_queue`, `check` calls `wl_display_read_events` or cancels, `dispatch` calls `wl_display_dispatch_queue_pending` [verified: ui/events/platform/wayland/wayland_event_watcher_glib.cc:27-56, 127-141; wayland_event_watcher.cc:247-311].
- Without glib it watches the fd on the UI message pump and keeps a standing prepare between wake-ups [verified: wayland_event_watcher_fdwatch.cc:23-53].
- A threaded mode exists: a dedicated `wayland-fd` thread does prepare/read, and dispatch is posted to the UI thread [verified: wayland_event_watcher.cc:74-105, 132-160, 286-300]. It is chosen only for single-process without a DRM render node [verified: ozone_platform_wayland.cc:273-289] and is forced off under the test config [verified: host/wayland_connection.cc:227-230].

**libwayland's rules**
- `prepare_read` only increments `reader_count`; it takes no exclusive access [verified: third_party/wayland/src/src/wayland-client.c:1975-1993; doc 1962-1966].
- `read_events` decrements; the caller that brings the count to zero reads the socket and wakes the others; every other caller sleeps on a condition variable until then [verified: wayland-client.c:1742-1790].
- Consequence across threads: safe, this is the designed use.
- Consequence on one thread: **two outstanding prepares on the same thread deadlock** at the first `read_events`, because the second reader is the same thread. Chromium knows this: "may block if there are more than one preparation for reading within the same thread" [verified: wayland_event_watcher.cc:190-196], and the platform file describes the same deadlock against EGL [verified: ozone_platform_wayland.cc:266-272; wayland_event_watcher.cc:74-90]. Phase-aligning two sources in one glib loop does not help: both prepare, the first `check` blocks.

**What this requires (condition 3).** One of:
- (a) Force `use_threaded_polling=true`: existing code, a one-line policy change. Chromium reads on `wayland-fd`, the embedder reads on its thread. The `wayland-fd` thread holds no prepare while it waits for the UI thread to dispatch [verified: sequence in wayland_event_watcher_fdwatch.cc:46-52 and wayland_event_watcher_glib.cc:127-141]. GPUI holds its prepare only around its poll [inferred: calloop-wayland-source behaviour; not read].
- (b) A watcher that never reads: the embedder is the only reader and calls a hook after each read that runs `wl_display_dispatch_queue_pending(display, ozone_queue)` on Chromium's UI thread. About 60 lines; no extra thread; simplest to reason about.
- Either way, `RoundTripQueue()` still blocks and reads on the calling thread [verified: wayland_event_watcher.cc:182-199]. Callers: init, dmabuf, drm, data device, session manager, a window helper [verified: host/wayland_connection.cc:266; wayland_zwp_linux_dmabuf.cc:97; wayland_drm.cc:72, 165; wayland_data_device_base.cc:64; xdg_session_manager.cc:139; wayland_window.cc:1690]. It is safe if the embedder holds no prepare on that same thread at that moment; with (b) and a shared thread this holds whenever Chromium code runs from an embedder callback. [inferred]
- `wl_display_flush` is called freely by Ozone [verified: host/wayland_connection.cc:372; wayland_event_watcher.cc:240-243]. It is thread-safe and also sends the embedder's buffered requests; harmless.

**Not settled here:** how Chromium's browser UI thread and GPUI's main loop share or split a thread. That is a message-pump question outside Ozone. It bounds which of (a)/(b) is used; it does not change the verdict.

## 3. Windows without an xdg_toplevel

- The base `WaylandWindow` creates only a `wl_surface`; no role [verified: host/wayland_window.cc:961-1031]. Roles are added by subclasses chosen in one switch [verified: host/wayland_window_factory.cc:23-58].
- **`WaylandBubble` is the template.** It is a `WaylandWindow` whose role is `wl_subsurface` of the parent window's root surface, set desynchronised "so it should not require a parent wl_surface commit for the frame to be visible", and treated as configured immediately because subsurfaces get no configure [verified: host/wayland_bubble.cc:145-175, 210-217].
- It is production code: `kOzoneBubblesUsePlatformWidgets` is enabled by default [verified: ui/base/ui_base_features.cc:119] and selects `PlatformWindowType::kBubble` [verified: ui/views/widget/desktop_aura/desktop_window_tree_host_platform.cc:112, 360].
- What a bubble takes from its parent, and so what a foreign-parent variant must replace:
  - the parent `wl_surface` for `wl_subcompositor.get_subsurface` [verified: host/wayland_surface.cc:494-502; wayland_bubble.cc:153-155];
  - a **parent commit** after `set_position` [verified: wayland_bubble.cc:177-188]. Adding a subsurface and moving it are parent-side double-buffered state [verified: third_party/wayland/src/protocol/wayland.xml:3225-3228, 3280]. With a foreign parent, the embedder must commit (or allow Chromium to call `wl_surface_commit` on its surface; legal on one connection but it can commit the embedder's half-built state [inferred]);
  - scale: initial state copied from the parent [verified: wayland_bubble.cc:196-197]; preferred output resolved through the root parent [verified: host/wayland_window.cc:291-296]; fractional scale inherited at construction [verified: host/wayland_surface.cc:100-103]. A foreign-parent window must get scale from the embedder or from its own surface's fractional-scale/enter events. Note the `DCHECK` that only `kWindow`/`kPopup` types use their own entered outputs [verified: wayland_window.cc:309-310]; keep the type `kWindow`;
  - activation: `IsActive()` is parent-derived [verified: wayland_bubble.cc:124-130]; base returns false [verified: wayland_window.cc:1084-1087]. The variant needs an embedder-driven active state;
  - configured state: `parent->IsSurfaceConfigured()` [verified: wayland_bubble.cc:210-217]; replace with "embedder says parent is mapped".
- `WaylandWindowManager` is a map from widget id to window plus focus pointers [verified: host/wayland_window_manager.cc:97-262]; it does not require a toplevel. `gfx::AcceleratedWidget` ids are allocated integers [verified: wayland_window_manager.cc:316], so a foreign surface needs a registration call rather than being passed as `parent_widget`.
- Window-state requests on the base class are no-ops [verified: wayland_window.cc:638-644]; the views layer null-checks the toplevel extension [verified: ui/views/widget/desktop_aura/desktop_window_tree_host_linux.cc:562-567].
- **Menus and tooltips are `xdg_popup`s** and need an `xdg_surface` parent. Today the code walks to a toplevel or popup ancestor and `CHECK`s that it found one [verified: host/xdg_popup.cc:131-149; host/wayland_window.cc:1071-1077; host/wayland_popup.cc:51-54]. With a foreign parent the embedder's `xdg_surface` proxy must be supplied. Passing it is legal on a shared connection; whether every compositor accepts a parent created through a different `xdg_wm_base` binding is [inferred], and is the least certain protocol point in this report. A warning already notes popups parented to bubbles may not show on Mutter when the anchor is outside the parent xdg_surface [verified: host/wayland_popup.cc:33-40].
- xdg-activation, toplevel icon, decorations, session management, appmenu: all live in `WaylandToplevelWindow` [verified: host/wayland_toplevel_window.cc:347, 358, 1094] and simply do not exist on the variant; the embedder owns them.

## 4. The frame path stays zero-copy

- The host side is role-agnostic. `WaylandFrameManager` waits for `received_configure_event()` and `IsSurfaceConfigured()` only [verified: host/wayland_frame_manager.cc:186, 237, 278]; grep for toplevel/popup/xdg in `wayland_frame_manager.cc`, `wayland_buffer_manager_host.cc`, `wayland_subsurface.cc`, `gpu/gbm_surfaceless_wayland.cc`, `gpu/wayland_buffer_manager_gpu.cc` finds only a comment [verified: grep].
- A bubble satisfies both by calling `OnSurfaceConfigureEvent()` itself [verified: host/wayland_bubble.cc:163-170]; the variant does the same.
- Frame callbacks and presentation feedback are requested on the window's own surfaces [verified: host/wayland_frame_manager.cc:511-525, 550-558]. Neither protocol depends on role. They already work for desynchronised bubbles in production, whose parent is committed independently. [verified for the code path; compositor delivery inferred]
- Desynchronised means the subsurface's commits apply at once as long as no ancestor is synchronised; a main surface counts as desynchronised [verified: third_party/wayland/src/protocol/wayland.xml:3264-3275]. The embedder's toplevel is a main surface, so Chromium frames do not wait for embedder commits.
- The embedder must commit its parent once after the subsurface is created, and after each move or restack [verified: wayland.xml:3225-3228, 3280]. A subsurface is shown only while the parent is mapped [verified: wayland.xml:3255-3256].
- A stalled frame callback (parent hidden) is covered by an existing timeout [verified: host/wayland_frame_manager.cc:516-522].
- Overlay delegation adds Chromium's own child subsurfaces under the window's root surface [verified: host/wayland_window.cc:1012-1020]; nesting under a desynchronised subsurface is allowed [verified: wayland.xml:3267-3272].
- The GPU process never touches the display; it talks to `WaylandBufferManagerHost` over IPC [verified: ozone_platform_wayland.cc:337-345; `GetNativeDisplay` use is in the wl_egl path only, gpu/wayland_surface_factory.cc:177-185].
- Design note: the web surface covers the embedder's pixels unless it is placed below the parent with a transparent hole, which the protocol allows (`place_below`), used today for Chromium's own underlays [verified: host/wayland_subsurface.cc:141-149].

## 5. Input

**Delivery to two bindings.** Compositors send pointer, keyboard and touch events to every matching resource of the focused client, so both the embedder's and Chromium's `wl_pointer`/`wl_keyboard` receive them, including events naming the other side's surface. [inferred: wlroots, Mutter, Weston behaviour; not in this tree]. text-input-v3 requires it [verified: text-input-unstable-v3.xml:337].

**Certain crash without a patch (condition 2).** Ozone maps a `wl_surface` to its window by casting the proxy's user data with no ownership check:
- `RootWindowFromWlSurface`: `static_cast<ui::WaylandSurface*>(wl_proxy_get_user_data(surface))` then `->root_window()` [verified: common/wayland_util.cc:273-281].
- Called from pointer enter/leave [verified: host/wayland_pointer.cc:84, 106], keyboard enter/leave [verified: host/wayland_keyboard.cc:277, 290], touch down [verified: host/wayland_touch.cc:70], tablet [verified: host/wayland_tablet_tool.cc:211], data device enter [verified: host/wayland_data_device.cc:103], text-input-v3 enter [verified: host/zwp_text_input_v3.cc:394].
- Same pattern for outputs: `static_cast<WaylandOutput*>(wl_output_get_user_data(output))` then `->output_id()` [verified: host/wayland_surface.cc:855-860, 886-888]. Compositors send `wl_surface.enter` once per `wl_output` resource the client holds, so Ozone's surface will be told about the embedder's output proxy [inferred].
- The embedder's proxies carry wayland-rs user data, so these casts read foreign memory. No `wl_proxy_set_tag`/`get_tag` use exists in Ozone [verified: grep].
- These three casts are the only raw user-data lookups in `host/` and `common/` [verified: grep]. Fix: tag Ozone's proxies (or compare `wl_proxy_get_listener`) and return null for foreign ones.
- After that fix, events for foreign surfaces are dropped cleanly: every handler tolerates a null window or null focus [verified: host/wayland_pointer.cc:87-89; host/wayland_event_source.cc:274-278, 360, 417-419, 467-472].
- The embedder side already does the equivalent: wayland-backend checks the listener before trusting user data [verified: wayland-backend-0.3.17/src/sys/client_impl/mod.rs:124-125, 960-961], and GPUI ignores unknown surfaces and outputs [verified: gpui-pre-linux-0.3.14/src/linux/wayland/client.rs:2385, 2064, 681; window.rs:1430-1435].

**Pointer and touch** then split naturally by surface: over the web subsurface Chromium's `wl_pointer` gets `enter(own surface)` and handles it; GPUI gets the same enter, finds no window and ignores it. [verified for both code paths; delivery inferred]

**Keyboard (condition 4).** Subsurfaces do not get keyboard focus; Chromium says so itself: "Typically wl_keyboard.enter and leave are not called for wl_subsurfaces" [verified: host/wayland_window.cc:766-769]. Chromium's `wl_keyboard` will see `enter(embedder toplevel)`, map it to no window, and drop every key for lack of focus [verified: host/wayland_keyboard.cc:277-280; host/wayland_event_source.cc:274-278]. Needed:
- map the registered foreign parent surface to the embedded window in `WaylandKeyboard::OnEnter/OnLeave` and in text-input enter/leave;
- an embedder call "web view has / lost focus" that sets or clears `SetKeyboardFocusedWindow` [verified target: host/wayland_event_source.cc:228-237];
- the embedder must ignore keys while the web view has focus, since GPUI's keyboard also receives them [verified: client.rs:2063-2064 sets its focused window on the same enter].

**Forwarding instead of binding a seat.** Possible: events enter through `WaylandEventSource`'s delegate methods, which take plain values [verified: host/wayland_event_source.cc:243-250, 333-337, 380-387, 449-453], and a missing seat is tolerated at init [verified: host/wayland_connection.cc:284-287]. Cost: serials. Popups grab with a seat and serial [verified: host/xdg_popup.cc:228, 309], cursors need the enter serial [verified: host/wayland_cursor.cc:99-106], and clipboard, drag and activation need serials too, so the embedder would have to feed the serial tracker and lend its seat. Note `CreateMouseDevices` dereferences `seat_` unconditionally [verified: host/wayland_connection.cc:384-392]. Binding a second seat is less work.

## 6. Other global-ownership assumptions

| Area | Status | Evidence |
|---|---|---|
| Clipboard (`wl_data_device`, primary selection) | Compatible after the cast fix. Two data devices per seat per client are ordinary; each gets its own offers. Last `set_selection` wins, as between any two clients. | Enter handler uses the unchecked cast [verified: host/wayland_data_device.cc:103]; multiple-device delivery [inferred] |
| Drag and drop | Needs the cast fix. Drags into the web surface work on Chromium's device. Drags started by Chromium use its own surface as origin [verified: host/wayland_data_device.cc:52]. Tab-drag-out to a new window uses toplevel-drag paths that assume toplevels [inferred; not read in depth]. | |
| Text input v3 | Needs patch plus coordination. Enter arrives for the foreign toplevel [verified: zwp_text_input_v3.cc:394]. Only one text input may be enabled per seat; extra enables are ignored [verified: text-input-unstable-v3.xml:97-100], so the embedder must disable its own while the web view has focus. | |
| Cursor | Compatible with discipline. Each side has its own `wl_pointer`; last `set_cursor` wins [verified: wayland.xml:2161-2165]. Ozone records the enter serial before checking ownership [verified: host/wayland_pointer.cc:82-84], so it can hold a valid serial while over embedder UI; it sets cursors only on window request [verified: host/wayland_window.cc:670-683]. | |
| xdg-activation | Embedder-owned. Ozone uses it only from toplevels [verified: host/wayland_toplevel_window.cc:347, 358; xdg_activation.cc:204]. `Activate()` on the variant should call the embedder. | |
| Idle inhibit | Compatible: created on the window's own surface [verified: host/zwp_idle_inhibit_manager.cc:69-72]; whether a compositor honours it on a subsurface is [inferred]. | |
| Outputs and scale | Needs the output cast fix; otherwise independent. Ozone binds its own `wl_output`s and builds its own screen [verified: host/wayland_connection.cc:178-179, 351-357]. | |
| Pointer constraints | Needs a small patch. Lock is on the window's root surface via the toplevel class only [verified: host/wayland_toplevel_window.cc:830; wayland_zwp_pointer_constraints.cc:62]; move to the variant. One constraint per surface per seat [verified: pointer-constraints-unstable-v1.xml:61-63]; Chromium's own surface, so no clash. | |
| Keyboard shortcuts inhibit | Needs patch or accept loss. Inhibitor is created on the window's own surface [verified: host/wayland_keyboard.cc:226-236], which never has keyboard focus. Using the foreign toplevel is legal but raises `already_inhibited` if the embedder did the same [verified: keyboard-shortcuts-inhibit-unstable-v1.xml:60-61]. | |
| Registry removal acks | Compatible; per registry [verified: host/wayland_connection.cc:574-578]. | |
| GTK (`LinuxUi`) | Unchanged: GTK keeps its own connection and is parented by xdg-foreign export of a Chromium **toplevel** [verified: host/linux_ui_delegate_wayland.cc:38-62]. With no toplevel, export returns an empty handle and GTK dialogs are unparented; fix by exporting the embedder's toplevel or using portal dialogs. | |

## 7. Prior art

- None found for an externally supplied display or for embedding in another toolkit's surface [verified: grep, section 1].
- Closest design evidence: the private-queue wrapper and its comment about sharing a display with GTK-like clients [verified: host/wayland_connection.h:407-413].
- Closest window evidence: `WaylandBubble` [verified: section 3].
- GTK in Chrome is a second connection in the same process, joined only by xdg-foreign stacking, which gives no embedding [verified: host/linux_ui_delegate_wayland.cc:38-62].
- `wl::WaylandProxy` exposes the connection to test code only [verified: host/wayland_connection.cc:289-290].

---

## What a patch must change

Line counts are rough estimates for new or changed lines.

**A. Required for anything to work**

| # | File / function | Change | Lines |
|---|---|---|---|
| A1 | `host/wayland_connection.{h,cc}` `Initialize` (cc:208), dtor | Accept an external `wl_display*`; do not disconnect it; keep the wrapper and queue as they are | 40 |
| A2 | Build args | `use_system_libwayland=true` | 1 |
| A3 | `common/wayland_util.cc:273` `RootWindowFromWlSurface`; `host/wayland_surface.cc:855, 886`; proxy creation in `wayland_surface.cc`, `wayland_output.cc` | Tag Ozone proxies and reject foreign ones | 40 |
| A4 | `ozone_platform_wayland.cc:273-289`, or a new watcher in `ui/events/platform/wayland/` | Force threaded polling, or add an externally driven watcher with a dispatch hook | 5 or 80 |
| A5 | New `host/wayland_foreign_child_window.{h,cc}` (from `wayland_bubble.cc`, 227 lines); `host/wayland_window_factory.cc:52`; a registration API for the foreign `wl_surface` / `xdg_surface`; an init property | The window type itself: subsurface role, embedder-driven bounds, scale, active and mapped state, parent-commit request | 300-400 |
| A6 | `host/wayland_keyboard.cc:271-300`, `host/zwp_text_input_v3.cc:390-400` (and v1), embedder focus API | Map the foreign toplevel to the embedded window; focus arbitration | 80 |

**B. Required for a usable browser**

| # | File / function | Change | Lines |
|---|---|---|---|
| B1 | `host/xdg_popup.cc:131-149`, `host/wayland_popup.cc:38, 51, 192, 236`, `host/wayland_window.cc:1071` | Menus and tooltips parented to the embedder's `xdg_surface`, with the offset of the subsurface | 80 |
| B2 | `host/wayland_toplevel_window.cc:820-835` logic | Pointer lock on the new window type | 40 |
| B3 | `host/linux_ui_delegate_wayland.cc:38` | Export the embedder's toplevel for GTK dialogs | 30 |
| B4 | `host/wayland_keyboard.cc:226`, idle inhibit, activation | Route to the foreign toplevel or the embedder | 60 |
| B5 | `wayland_event_watcher.cc:96, 316-339` | Do not take over the log handler; decide the shared-error policy | 20 |

Total: roughly 700-900 lines in Ozone, plus the embedder-facing API and the embedder's own changes (parent commits, input region or hole, focus and IME arbitration). Not covered: making `chrome`'s browser window code content with a non-toplevel `kWindow` (window state, tab dragging between windows, immersive/fullscreen). That is above Ozone and was not read.

## Blockers and risks, ranked

1. **Thread and loop ownership** (risk, not a blocker). The same-thread double-reader deadlock is real [verified]. Options (a) and (b) both avoid it, but (b) needs Chromium's UI thread to be reachable from the embedder's loop, which is the unsettled message-pump question.
2. **Foreign-proxy casts** (certain crash; small fix). If any cast site is missed, the failure is memory corruption, not a clean error. All three raw sites are listed above.
3. **Keyboard / IME arbitration** (certain to need design). Both sides see every key; one text input per seat.
4. **Popups under a foreign `xdg_surface` across two `xdg_wm_base` bindings** (compositor-dependent; inferred). If a compositor rejects it, fallback is to have Chromium use the embedder's `xdg_wm_base` proxy through a wrapper on Ozone's queue.
5. **Compositor delivery assumptions** (inferred): events to all resources of a client; frame callbacks and presentation feedback on desynchronised subsurfaces (already relied on by bubbles); `wl_surface.enter` per output resource.
6. **Parent-commit choreography**: resize and move of the web area are applied on the embedder's commit; mismatched timing shows as a one-frame offset. The bubble code carries the same known issue [verified: host/wayland_bubble.cc:63-78].
7. **Shared fate** on protocol errors and the process-wide log handler.
8. **System libwayland version pin**: needs 1.26.0 or newer on every target distribution, or a shipped copy both sides load.
9. **Browser-level assumptions** about toplevels above Ozone (not examined).

## Cheapest experiment

No Chromium build is needed for the first, decisive test. It answers risks 1, 4 and 5 in a few hundred lines of C against system libwayland:

1. Client X opens a display, creates an `xdg_toplevel` with an shm buffer, and dispatches the default queue on the main thread.
2. In the same process, "guest" code takes the same `wl_display*`, creates a wrapper and private queue exactly as `wayland_connection.cc:214-219`, binds its own registry, compositor, subcompositor, seat, `xdg_wm_base`, `wp_presentation`.
3. Guest creates a `wl_surface`, makes it a desynchronised subsurface of X's surface, attaches buffers in a loop driven by its own frame callbacks and presentation feedback, read on a second thread (mirrors option a).
4. Guest creates an `xdg_popup` whose parent is X's `xdg_surface`.
5. Log, per side: pointer enter/leave/motion with the surface id, keyboard enter and keys, `wl_surface.enter` output ids.

Run under Mutter, KWin and a wlroots compositor with `WAYLAND_DEBUG=1`. Pass means: guest frames advance without X committing; both sides receive input naming the other's surfaces; the popup maps; no protocol error. Then repeat step 3 with both readers on one thread to see the deadlock and confirm the need for condition 3.

The second experiment, only after the first passes and with the owner's go for an engine build: patch A1-A5 into `ozone_unittests`-style code or a `content_shell` build and show one page in a GPUI window.
