# Vendored gpui-fast-windows provenance

crates.io `gpui-fast-windows` 0.1.23 (Apache-2.0,
<https://github.com/longbridge/gpui-fast>), copied unchanged from the registry
and then patched as below.

## Purpose

A window stopped drawing frames for good if it asked for one while it could
not be seen. Every window does: it is created hidden and asks for its first
frame before it is shown. The VSync worker skips a window that is hidden,
minimized or cloaked and leaves its request pending; later requests coalesce
into a pending one without waking the worker, which sleeps until a device
notification. `show_initially` draws one frame itself, so the window appeared,
then never drew again except on a real `WM_PAINT`: typed text and hover showed
up only when the window was dragged or resized.

## Patch

- `src/events.rs`, `src/window.rs` and `src/fast/caption_buttons.rs` hit-test
  signed screen points against the last frame's clipped controls and
  occluders. Reject stale sizes and scales, and skip fullscreen controls.
  Restored resize edges take priority. Maximized clients use the target
  monitor's work area and leave room for auto-hide on each edge.
- Capture a mouse press until release and track touch or pen by contact id.
  Cancel on lost capture, cancel mode, deactivation, DPI change, teardown
  or a release nested in input dispatch. Clear pressed styling when dispatch
  resumes. A matching release and accessibility Invoke use the same commands.
  Tests cover scaled points, edges, cancellation, release routing and actions.
- Keep native snap hover, caption drag and double-click. Register double
  clicks and route client double clicks as presses. Track the system menu
  for a right click or context request on free caption space. Leave Alt+Space
  to Windows in `src/platform.rs`.
- Report contrast colours and changes to the shell. Use an opaque fallback
  if the window's Mica backdrop cannot be applied.
- On Windows MSVC, `build.rs` links Common Controls v6 into the library
  test executable when the host supplies its own manifest. The test imports
  `TaskDialogIndirect` and runs without the host.
- `src/fast/composition.rs` and `src/fast/teardown.rs` pass the foreground
  executor for the D3D11 overlay and tile cache's shared delayed release.
  `src/events.rs` consumes the single presentation retry after an overlay
  allocation failure. `src/fast/popup_host/mod.rs` pools the hidden
  windows without retaining their swap chains, depth views and tile caches.
- `src/window.rs` uses the last client position when the input desktop is
  inaccessible. `src/fast/native_tests.rs` uses GPUI's JSON re-export.
  Run both renderer and window tests with `cargo test -p gpui-fast-d3d11
  -p gpui-fast-windows -p zephium-canvas --lib` for platform test support.

- In `src/events.rs`, give a binding for explicit Ctrl+Left Alt precedence
  even if Windows translates the chord like AltGr. Reject invalid or oversized
  IMM counts before allocating and read composition text into aligned UTF-16.

- `FrameRequest::rearm` (`src/fast/frame_schedule.rs`) wakes the worker for a
  request left pending; `WM_WINDOWPOSCHANGED`, sent after a window is shown,
  restored or moved, calls it (`src/events.rs`).
- While a window that cannot be seen still wants a frame, the worker rechecks
  every 250 ms instead of sleeping until a wake (`src/platform.rs`), because DWM
  cloaking sends the window no message. A window with nothing pending costs
  nothing; an idle visible window still costs no wakes at all.
- Tests for both in `src/fast/frame_schedule.rs`.
- In `src/window.rs`, restore a minimized window before activating it. Switch
  windows on the foreground input queue with `SetActiveWindow` and return
  keyboard focus to the frame only when no child holds it. In `src/events.rs`,
  recheck activation on delivery after a nested message loop.
- In `src/direct_manipulation.rs`, a touchpad scroll ends when the fingers lift;
  what glides on arrives as `Moved`, as on macOS. It ended only with the glide,
  up to 0.8 s later.
- Read the native caption in `src/window.rs` with `get_title`. The default
  implementation always returned an empty string on Windows.

## Updating

Re-copy from the new release and re-apply (search for `rearm` and `deferred`),
unless upstream fixed the stuck request. The change is shaped to be offered
upstream.
