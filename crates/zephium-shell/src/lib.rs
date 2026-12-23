//! The window's content: sidebar, canvas, open card and field, as one view.
//! It reads its data and asks for every change through [`model::Product`], and
//! shows pages through [`pages::Surfaces`].

pub mod launcher;
pub mod material;
pub mod media;
pub mod model;
pub mod motion;
pub mod pages;
mod person;
mod shell;
pub mod system;
#[cfg(all(debug_assertions, feature = "check-app"))]
pub use shell::check;
#[cfg(feature = "measure")]
pub use shell::measure;

#[cfg(target_os = "macos")]
pub use shell::install_menus;
pub use shell::{
    actions, answer, ask, bind_keys, civil, downloads, flow, island, places, search, Chrome,
    Command, SearchAsked, Shell,
};

/// Leave the current window update before asking the desktop to drain all
/// windows. Windows must keep dispatching native messages during that work.
pub fn request_quit(cx: &mut gpui::App) {
    #[cfg(windows)]
    {
        zephium_host::cards::stop_view_construction(
            &zephium_host::cards::ViewConstruction::current(),
        );
        cx.defer(|cx| cx.dispatch_action(&actions::Quit));
    }
    #[cfg(not(windows))]
    cx.quit();
}
