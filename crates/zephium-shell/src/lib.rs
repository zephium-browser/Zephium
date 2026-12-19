//! The window's content: sidebar, canvas, open card and field, as one view.
//! It reads its data and asks for every change through [`model::Product`], and
//! shows pages through [`pages::Surfaces`].

pub mod material;
pub mod media;
pub mod model;
pub mod motion;
pub mod pages;
mod shell;
pub mod system;
#[cfg(all(debug_assertions, feature = "check-app"))]
pub use shell::check;
#[cfg(feature = "gallery")]
pub use shell::gallery;
#[cfg(feature = "measure")]
pub use shell::measure;

#[cfg(target_os = "macos")]
pub use shell::install_menus;
pub use shell::{
    actions, answer, ask, bind_keys, civil, downloads, flow, places, search, Chrome, Command,
    SearchAsked, Shell,
};

/// Opens a window of its own that forgets everything when it closes.
pub const PRIVATE: &str = "--private";

/// Asks the updater to look again. Set together with [`UpdateStatus`].
pub struct CheckUpdates(pub std::sync::Arc<tokio::sync::Notify>);
impl gpui::Global for CheckUpdates {}

/// Only installed builds check for updates. Observe this global for changes.
pub struct UpdateStatus(pub zephium_host::updater::State);
impl gpui::Global for UpdateStatus {}
