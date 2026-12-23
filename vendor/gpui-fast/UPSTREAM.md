# Vendored gpui-fast provenance

`vendor/gpui-fast` and `vendor/gpui-fast-d3d11` are the crates.io packages
`gpui-fast` 0.1.23 and `gpui-fast-d3d11` 0.1.23 (Apache-2.0,
<https://github.com/longbridge/gpui-fast>), copied unchanged from the registry
and then patched as below. The Apple renderer and Windows window integration have their own UPSTREAM.md files.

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

`gpui-fast`:

- Use the SVG renderer’s existing Skrifa version for character coverage, fixed
  pitch and color glyph metadata. Keep the platform limits on COLR versions
  and bitmap support. This removes the unmaintained ttf-parser from desktop builds.
- `TextStyle::quantize_glyphs` keeps half-point raster sizes for zooming text
  while retaining fractional line heights, advances and wrapping.

- `src/platform.rs` and `src/fast/misc/reentrant_window.rs` let the platform
  supply the point of a window-control query. Check the last frame's clipped,
  visible controls at that point without moving the pointer. The frame records
  its size and scale in `src/window.rs` so a resize or DPI change invalidates
  old control positions. Platforms without a query point keep the existing callback.
- In `src/elements/div.rs`, Windows caption buttons show a left press only
  while hovered and clear the press when pointer capture is cancelled.
  The test platform and `TestAppContext` can query a window control at a
  position independently of the current pointer.
- With `profiler`, `Window::atlas_texture_bytes` reports the distinct backend
  texture bytes referenced by resident images and cached glyphs for memory checks.
- `Window::paint_composition_cutout(surface, hitbox)` (`src/fast/composition.rs`)
  inserts the existing `PaintNativeView` primitive for a composition surface
  placed below the base surface, and registers `hitbox` as its input anchor.
- Native input routing (`native_target`) sends pointer input to an anchored
  surface where its anchor is the topmost blocking hitbox, as over a
  `NativeView`. Anchors are carried through retained-view replay like hitbox
  owners. Windows without anchors route exactly as before.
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
- Retained subtrees distinguish offset reads during layout from later reads.
  Layout splicing checks the former before layout and after each gap, so a
  later write cannot mask the offset a view between two gaps should see.
  Cached views can splice when only the gaps being rebuilt read offsets, as
  with the editor of a focused note. Reads in the surrounding view or a kept
  sibling still force a rebuild, since a gap can move an offset in prepaint.
- Short clamped labels that fit as shaped skip per-character truncation.
- The profiler counts entity renders per thread. Test support exposes the
  existing window shaping counters for the headless measurement tool.

## Updating

Re-copy both crates from the new release, re-apply the patch (search for
"cutout" and `commit_geometry`), and run the Windows page composition check.
The change is shaped to be offered upstream.
