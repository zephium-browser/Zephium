# Syncing the Prism fork with an upstream release

Downloads → Settings → Tools & Engine Updates names the latest upstream
release (`prism_upstream_status`). The fork is pinned in `FORK.toml`
(`[upstream] version` and `commit`); the browser reads that pin at build time.

## 1. Prepare (read-only)

```sh
cargo xtask sync-prism <tag>
```

This fetches `<tag>` from upstream into a temporary directory and lists the
upstream files that changed, were added or were removed against
`vendor/prism`. Files that carry a Zephium patch set (`FORK.toml`
`[[patch_sets]]`) are marked `[Zephium patch: re-apply]`. It never writes to
`vendor/`.

## 2. Rebase

Follow [UPSTREAM.md](UPSTREAM.md):

1. Replace the upstream files with the tag's copies, on a task branch.
2. Re-apply every patch in [ZEPHIUM_PATCHES.md](ZEPHIUM_PATCHES.md), file by
   file, keeping each patch set's `paths` in `FORK.toml` exact.
3. Update `[upstream] version` and `commit` in `FORK.toml`, and
   `reviewed_on`.
4. Refresh the standalone lockfile with `cargo update --manifest-path
   vendor/prism/Cargo.toml --offline` only where the upstream manifests
   changed, then the application lockfile with `--locked` checks.

## 3. Verify

```sh
cargo test --manifest-path vendor/prism/Cargo.toml --locked
cargo clippy --manifest-path vendor/prism/Cargo.toml --locked --all-targets -- -D warnings
cargo test -p zephium-prism --locked
cargo xtask check-security-fork-locks
```

Then the native media-tool qualification on Windows and macOS, as
`FORK.toml` `[release_gates]` requires. A sync is reviewed by at least the
number of people `[maintenance] minimum_reviewers` names.
