# gpui-fast-apple

Apache-2.0, crates.io gpui-fast-apple 0.1.23 from https://github.com/longbridge/gpui-fast.
Archive SHA256 f02857bf7e02597504f9439e4c2ee462140eccd5a30cbfcb4cdfff572373286e.
For the dot pattern in src/shaders.metal keep tag 4 in sync
with gpui-fast/src/color.rs and gpui-fast-d3d11/src/shaders.hlsl on update.
In src/metal_atlas.rs packed image sheets are 512 pixels square to bound
the unused space per window. Images over half a sheet use exact-size textures.
Glyph sheets are unchanged.
