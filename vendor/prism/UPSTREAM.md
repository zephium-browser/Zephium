# Upstream

FortoGraphy/prism-download-manager, MIT (`LICENSE`, unchanged), commit
`8de30b32e7afbbe1f3ff03983b1b56c7bd38fb51` (2026-12-18, "Site: 1.4.1 links,
demo rebuilt"), workspace version 1.4.1. Upstream's own attribution file is
kept as `THIRD_PARTY.upstream.md`.

Carried from that commit, byte-for-byte except for the patches listed in
ZEPHIUM_PATCHES.md: `crates/prism-engine`,
`crates/prism-video`, and `crates/prism-testserver` (dev-only, for upstream's
own tests). `Cargo.lock` is upstream's, pruned by Cargo to these members.
`Cargo.toml` here is upstream's root `[workspace.package]` and
`[workspace.dependencies]` with member paths adjusted; see ZEPHIUM_PATCHES.md.

Not carried: `prism-core` (its `rusqlite 0.40` cannot coexist with Zephium's
pinned `rusqlite =0.41.1`, both linking `sqlite3`; it also requires
`prism-torrent`/librqbit, `unrar`, an `axum` IPC server and clipboard access,
and duplicates Zephium's own store and queue), `prism-torrent`, `prism-send`,
`prism-native-host`, the Tauri app, the browser extension, `fuzz/`.
