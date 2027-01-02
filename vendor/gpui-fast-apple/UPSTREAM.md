# Vendored gpui-fast-apple provenance

[GPUI Fast](https://github.com/longbridge/gpui-fast), Apache-2.0.
The crates.io archive `gpui-fast-apple-0.1.24.crate` has SHA-256
`2b5d220867f350a7c9c2360efb2029d02e5e0db20dacd6a8581e2e839a74c63b`.

- The dot lattice in `src/shaders.metal` uses background tag 4. Keep it
  in sync with GPUI's `color.rs` and the D3D11 shader.
- `polychrome_sprite_fragment` draws round dots where `grayscale` is 2, one
  for each texel. Keep it in sync with `Window::paint_dots` and D3D11.
- `src/fast/rounded_clip_shader.rs` hollows corners with negative radii
  for material openings, matching GPUI hit testing and D3D11.
- `src/metal_renderer.rs` erases nothing for a native view that leaves the
  ground (`NativeView::leave_ground`).
- `src/metal_atlas.rs` packs images on 512-pixel sheets and gives images
  over half a sheet their own exact-size textures. Glyph sheets are unchanged.

0.1.24's text system accepts fonts without an “m” glyph. Keep that change
and the archive's original manifest and lockfile when updating.
