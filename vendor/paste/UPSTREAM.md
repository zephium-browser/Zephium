# paste compatibility package

This local package contains no code from the registry package named
`paste`. It re-exports the macros from crates.io `pastey` 0.2.3
(MIT OR Apache-2.0) under the name and version already used by the workspace.
GPUI Kit 1.1.0 uses `paste!` for theme colours and rav1e uses `item!`.
Remove the patch once both consumers have moved on.
