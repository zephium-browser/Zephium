//! Process-wide browser data root selected by `--user-data-dir`.
//!
//! Parsing and path policy live in [`zephium_core::user_data_dir`]; this module
//! only records the selected root and falls back to Tauri's application data
//! directory when the flag is absent.

use std::path::PathBuf;
use std::sync::OnceLock;

static SELECTED: OnceLock<PathBuf> = OnceLock::new();

/// Records the selected root for consumers that only receive an app handle.
pub(crate) fn install(path: PathBuf) {
    let _ = SELECTED.set(path);
}

/// Returns the selected root, or Tauri's application data directory.
pub(crate) fn root(app: &tauri::AppHandle) -> Result<PathBuf, tauri::Error> {
    use tauri::Manager as _;
    zephium_core::user_data_dir::select_root(
        || app.path().app_data_dir(),
        SELECTED.get().map(PathBuf::as_path),
    )
}
