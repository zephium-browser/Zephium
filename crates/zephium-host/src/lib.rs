//! Native services for workspace cards.
mod account;
pub mod awake;
mod blocker_service;
pub mod cards;
pub mod data_export;
pub mod default_browser;
pub mod diagnostics;
mod door;
pub mod keymap;
#[cfg(all(debug_assertions, feature = "life-check"))]
pub mod life;
pub mod login_item;
pub mod looks;
pub mod network;
#[cfg(windows)]
mod private_windows;
mod profile;
mod raster;
mod webext;
#[cfg(windows)]
pub mod windows_log;

pub use profile::ProfileDirectory;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownOutcome {
    Clean,
    Unclean,
}

pub mod contract;
pub mod watching;
pub mod product {
    pub use crate::door::Fixture;
    pub use zephium_core::product::*;
    pub use zephium_product::{
        paragraph, sites::site_name, sites::site_of, words, Book, CanvasEdit, Clock, Learning,
        Pending, Proposal, TOLD,
    };
}
pub mod documents;
pub mod launch;
pub use zephium_updater as updater;
pub mod bookmarks;
/// Small maps, drawn by ourselves.
pub mod maps {
    pub use zephium_atlas::{Atlas, Drawn, Frame, Inks, Name, NameKind, CREDIT};
}
/// What another launcher exported.
pub use zephium_import::launcher as exported;
pub mod clipboard;
pub mod credentials;
pub mod downloads;
pub mod folders;
pub mod history;
pub mod owner;
pub mod page_tools;
pub mod passwords;
pub mod profiles;
pub mod settings;
pub mod sites;
pub mod spot;
pub mod updates;
pub use webext::management as extensions;
pub mod memory;
pub mod migration;
pub mod moments;
pub mod over;
pub mod own_keys;
pub mod voice;
