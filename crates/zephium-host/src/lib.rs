//! Native services for workspace cards.
mod account;
mod blocker_service;
pub mod cards;
pub mod data_export;
pub mod default_browser;
pub mod diagnostics;
pub mod keymap;
pub mod login_item;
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

// The window still owns the product worker until it moves into this host.
pub mod product {
    pub use zephium_core::product::*;
    pub use zephium_product::{sites::site_name, CanvasEdit, Learning, ProductService, Proposal};
}
pub mod launch;
pub use zephium_updater as updater;
