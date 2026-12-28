# Linux builds

Zephium does not support Linux as a browser platform. `run()` in
[desktop/src/lib.rs](../desktop/src/lib.rs) reports that Zephium is not
available on Linux and exits with status 1 before it creates a runtime, and no
Linux package is built or published. The [security model](security-model.md)
records the WebKitGTK admission policy that applies to the Linux code kept in
the tree.

Linux is still a supported tool host for the platform-neutral part of the
workspace. This page says which part builds and tests there, so a green Linux
run is not mistaken for browser support.

## The Linux CI job

`Rust (Linux)` in [ci.yml](../.github/workflows/ci.yml) runs on Ubuntu:

```sh
cargo test -p zephium-core -p zephium-app --locked
```

`zephium-core` owns the domain types, reducers and port contracts;
`zephium-app` is the actor shell around it. Neither dependency graph contains
GTK, WebKitGTK or X11 crates, so the job needs no system packages beyond the
Rust toolchain.

Every other workspace member except `zephium-desktop` is platform-neutral
enough to compile on Linux with default features
(`cargo check -p <crate> --locked`); `zephium-engine` additionally needs the
GTK3 and WebKitGTK 4.1 development packages. Those crates' tests are not part
of the Linux job because they have not been qualified on Linux. Run them
deliberately and report the exact command and result.

## The desktop does not build on Linux

`zephium-desktop` fails to compile on Linux. The composition root compiles
platform-specific dependencies unconditionally:

- `desktop/src/launcher_trigger.rs` imports `tauri-plugin-global-shortcut`,
  which [desktop/Cargo.toml](../desktop/Cargo.toml) declares only for non-Linux
  targets. Linux shortcut code lives in
  `desktop/src/linux_global_shortcuts.rs`, `desktop/src/linux_shortcut.rs`,
  `desktop/src/linux_shortcut_portal.rs` and
  `desktop/src/linux_x11_shortcut.rs`.
- `desktop/src/page_assist.rs` uses `zephium_engine::page_reader` and
  `zephium-work-composition`. The reader module is behind the engine's
  `agentic-browser` feature, and the composition crate requires macOS or
  Windows.
- `desktop/src/mini.rs` also imports `raw_window_handle`, which is declared
  only for macOS and Windows.

These modules also carry the macOS and Windows behavior, so making them
conditional needs a decision about which commands a Linux build keeps.

## What a supported Linux browser still needs

- A desktop composition root that compiles and runs on Linux, including the
  GTK/WebKitGTK window host, shortcut integration and Work composition.
- Runtime admission and sandbox evidence from a packaged WebKitGTK
  application, not only source review.
- Packaging, signing, release ownership and native CI hardware.
