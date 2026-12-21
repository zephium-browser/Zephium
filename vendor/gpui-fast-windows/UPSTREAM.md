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

- In `src/events.rs` and `src/window.rs`, pass the signed screen point from
  `WM_NCHITTEST` to GPUI in logical client coordinates. A query may precede the
  first pointer move into the window. Keep `DefWindowProcW` in the path for
  moves over `HTMAXBUTTON` and double clicks on `HTCAPTION` so Windows can
  offer snap layouts and toggle the window size. Capture a custom caption
  press until release, check the control under the release point and cancel
  on lost capture or `WM_CANCELMODE`. A release nested inside an input
  callback also cancels the press. Clear the pressed style when dispatch
  resumes unless a new press owns capture. Only a confirmed release over
  the same button can act.
  Tests in these files and `src/fast/caption_buttons.rs` cover signed points
  at different scales, release routing, pointer exit, capture loss and the
  window command chosen on release.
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
- Read the native caption in `get_title` in the same file. The default
  implementation always returned an empty string on Windows.

## Updating

Re-copy from the new release and re-apply (search for `rearm` and `deferred`),
unless upstream fixed the stuck request. The change is shaped to be offered
upstream.
