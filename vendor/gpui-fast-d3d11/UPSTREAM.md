# Vendored gpui-fast-d3d11 provenance

[GPUI Fast](https://github.com/longbridge/gpui-fast), Apache-2.0.
The crates.io archive `gpui-fast-d3d11-0.1.24.crate` has SHA-256
`aa510f3e9f7fab0440928a7e65b9e41547fc415a99ab2b195e1eb5161a9f5393`.

See `../gpui-fast/UPSTREAM.md` for the page composition and canvas patches.

## Text rendering

The renderer keeps its font settings with its global buffers. Direct draws,
scroll tiles and rounded clips use those settings even when a second renderer
on the same device uses a different gamma, contrast or subpixel order.

## Windows graphics memory

- With `test-support`, `measure_storage` samples the live atlas, idle pool,
  staging, instance buffers, active chains, depth view and adapter usage.
  The chain estimate excludes detached resources. Sampling submits no frames.
- `directx_atlas.rs` keeps the original packing and backs packed rows in
  powers of two starting at 256. Growth copies the existing rows on the GPU.
  The 0.1.24 pool recycles the physical texture size. The allocator can be
  taller than its backing, and a reused texture can exceed the requested
  size. Use the actual dimensions for fit checks and byte counts. Keep
  upstream's upload validation, staging, idle flush and clip cache.
- `directx_renderer.rs`, `fast/occlusion.rs`, `fast/partial.rs` and
  `fast/popup_surface.rs` create depth views on the first opaque rectangle.
  Keep the depth predicate in sync with `is_opaque_rectangle` in the shader.
- `fast/composition.rs` merges the two root layers while all portals are
  hidden, drops stale partial redraw canvases and lends a detached chain
  to the next split frame for up to 750 ms. A returning portal stays hidden
  until the overlay is presented, including after device recovery. A failed
  allocation on a healthy device requests one more presentation. Recheck
  rapid page changes with a menu open, resize and device recovery when updating.
- `fast/layers/tile_cache.rs` releases the texture pool with the last aged-out
  layer. When the whole window stops using tiles, the cache shares the
  detached chain's one-shot expiry, even if no more frames arrive.
- `directx_devices.rs` handles an absent optional debug layer separately
  from unexpected DXGI errors and disables internal driver threading to
  limit worker memory. The layer pixel tests import their shared
  fixtures from the sibling `gpui-fast` fork.

- Carry the window's choice of topmost composition target through renderer
  creation and device recovery. Other windows keep the lower target.
  For a single surface, notify the underlay just before the swap and
  report whether the swap chain accepted the frame. Exercise the same
  order on a rounded window after occlusion, with and without a redraw.
- `polychrome_sprite_fragment` draws round dots where `grayscale` is 2, one
  for each texel. Such an image never hides what lies under it
  (`fast/occlusion.rs`), and its raw field is part of the partial redraw's
  fingerprint. Keep it in sync with `Window::paint_dots` and Metal.

## Caption regression

The layer pixel harness checks that an opaque ground becomes fully transparent
inside a caption cutout, including the first and last pixels, while later ink
and neighbouring pixels survive. Run with the test-support feature.
