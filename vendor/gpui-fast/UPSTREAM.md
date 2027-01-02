# Vendored gpui-fast provenance

[GPUI Fast](https://github.com/longbridge/gpui-fast), Apache-2.0.
The crates.io archive `gpui-fast-0.1.24.crate` has SHA-256
`f7124dfc2d1ac20f672de5723b8bbe9d13e25e7c099854c80f9e8f9a86324c69`.

Each platform fork has its own UPSTREAM.md. The shared composition
contract with D3D11 is documented here.

## Purpose

On macOS a page is a `NativeView`: it sits beneath all of GPUI's content, the
renderer erases GPUI's pixels where the view's element paints, and whatever
paints later covers it. On Windows `NativeView` is unavailable, and a page's
composition surface sits above GPUI's whole base surface, so menus, sheets,
the search field's results and other cards' chrome painted in the root view
are hidden under live pages.

The patch gives composition surfaces the `NativeView` model on Windows, so
paint order decides what covers a page on both platforms.

## Patch

- On Windows, `windows_underlay` reserves the lower composition target.
  The window reports when the renderer has replaced the upper one.
  Keep the pending underlay on the root scene through rounded clip
  compilation and retained draws until the swap succeeds or a newer
  change or target replaces it.

`gpui-fast`:

- Use the SVG renderer’s existing Skrifa version for character coverage, fixed
  pitch and color glyph metadata. Keep the platform limits on COLR versions
  and bitmap support. This removes the unmaintained ttf-parser from desktop builds.
- `TextStyle::quantize_glyphs` keeps half-point raster sizes for zooming text
  while retaining fractional line heights, advances and wrapping.

- On Windows, `src/fast/composition.rs` publishes clipped control rectangles
  in composition order at the frame swap, with the size and scale used to
  draw them. The frame can answer native queries during a nested update.
  The test platform can query controls independently of the current pointer.
  Both paths reject stale geometry. Other platforms keep their hover callback.
  Windows hitboxes carry pointer ownership through layer replay. Client
  targets, including disabled controls and individual link spans, mask the
  caption beneath them. A pointer blocker covers earlier drag areas, leaving
  drag areas on the blocker itself or above it free. Group styling and
  outside listeners leave the caption free.
- `src/elements/div.rs` shows a left press on Windows caption buttons only
  while hovered and clears it on cancellation. The window exposes contrast
  colours and caption invocation. A backdrop cutout uses the existing eraser
  without attaching an input target, with solid backing over a live page.
- `Window::is_key_repeat` reports a held key during action dispatch and
  restores the outer value after nested dispatch. The Windows voice shortcut
  uses it to ignore repeats.
- `AsyncWindowContext` updates an entity in the window its task was spawned in
  (`src/app/async_context.rs`). Upstream took the entity's current window, the
  last one that drew anything read from it. A panel that showed something of
  another window became that window's place for its tasks, and left them
  without one when it closed.
- With `profiler`, `Window::atlas_texture_bytes` reports the distinct backend
  texture bytes referenced by resident images and cached glyphs for memory checks.
- On Windows, the day check reads shared cache sizes even in the tray.
  With a window it also counts scene vectors, line layouts and renderer storage.
- `Window::paint_composition_cutout(surface, hitbox)` (`src/fast/composition.rs`)
  inserts the existing `PaintNativeView` primitive for a composition surface
  placed below the base surface, and registers `hitbox` as its input anchor.
- Native input routing (`native_target`) sends pointer input to an anchored
  surface where its anchor is the topmost blocking hitbox, as over a
  `NativeView`. Anchors are carried through retained-view replay like hitbox
  owners. Windows without anchors route exactly as before.
- `NativeView::leave_ground` places a view without erasing its rectangle. The
  material over a live page is no rectangle, so it is seen where the canvas was
  opened in its outline, and what stands beside that stays.
- `NativeViewId::for_cutout` names a cutout apart from `NativeView` ids.
- `Window::paint_opening` (`src/fast/rounded_clip.rs`) inserts the same
  primitive without a view, inside a rounded clip of its own, so the window's
  material shows where content was painted before. Its hitbox takes no input.
  A negative radius of a clip's shape hollows that corner. Both shaders
  (`rounded_clip_shader.rs`, `rounded_clip_shader_build.rs`) know it.
- `WindowComposition::place_below` accepts the base surface as the sibling of a
  native surface. Moving the base surface itself is still refused.

`gpui-fast-d3d11`:

- The `NativeViews` batch, previously ignored on Windows, erases the target in
  paint order (`draw_cutouts`, `create_cutout_blend_state`): the quad shader
  draws full-coverage quads with a blend that keeps only what their coverage
  leaves, at the batch's scene depth, so later opaque quads from the pre-pass
  keep their pixels.
- Native surface geometry is committed after the frame's presents instead of
  from `set_bounds` during prepaint, so a page and its cutout move together.
- A portal's `platform_handle` returns `[IUnknown; 2]`, its visual and the
  `IDCompositionDevice` that owns it, instead of the visual alone.
  DirectComposition only parents visuals of one device, so a page's visual has
  to be made on the portal's. `set_surface_order` reads the visual from the pair
  and still accepts a visual alone from other producers.
- A cutout is drawn as a bordered quad: the quad pass skips plain opaque
  rectangles, which the opaque pass draws, so a plain one erased nothing.

## Canvas rendering

- Background tag 4 draws a phased dot lattice with antialiasing and fading
  intermediate dots. Metal and D3D11 share the existing background layout.
- `Window::paint_dots` paints an image as a screen of round dots: one dot for
  each pixel, its alpha the dot's size. It is a polychrome sprite whose
  `grayscale` field is 2 (`PaddedBool32::DOTS`), so a window full of dots is
  one primitive and nothing new has to be batched. Keep the field's raw value
  in the tile fingerprints and both shaders in step.
- The background of a run of words (`paint_line_background`) has round corners
  of a fifth of its line, for code within a sentence.
- Short clamped labels that fit as shaped skip per-character truncation.
- The profiler counts entity renders per thread. Test support exposes the
  existing window shaping counters for the headless measurement tool.
- In `fast/misc/idle_frame_power.rs`, reference `Cell` only in the test
  counter so normal builds have no unused import.
- The slow-view profiler test clears the opening draw and requests a fresh
  render so it measures the parent and child in the same frame.

## Updating

0.1.24 replaces our retained-layout and cached-view offset patches.
Keep upstream's dependency tracking and splice retries. They recheck copied
reads between gaps, including the case where a later write hides the first,
and retry prepaint if a cached child moves an offset. Run the splice tests
and check a press during a slide, zoomed notes and the page composition
order on both platforms.
