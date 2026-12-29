//! What the computer itself has: its apps, its files and their icons, its
//! settings and the place a person comes from. It knows nothing of Zephium and draws
//! nothing. Everything here may wait for the system, so none of it is called
//! where something is drawn, except where it says so.

mod apps;
mod big;
pub mod clipboard;
pub mod files;
pub mod helper;
pub mod keyboard;
mod lines;
#[cfg(target_os = "macos")]
mod mac;
pub mod power;
mod settings;
#[cfg(target_os = "windows")]
mod windows;

pub use apps::{App, Apps};
pub use big::Big;
pub use clipboard::Clipboard;
pub use files::File;
pub use helper::{look, Looked};
pub use settings::{
    display_off, lock, may_look_into, open_allows, open_pane, panes, sleep, Allows, Pane,
};

#[cfg(target_os = "windows")]
use self::windows as system;
#[cfg(target_os = "macos")]
use mac as system;

#[cfg(target_os = "macos")]
pub use system::OwnKey;
#[cfg(target_os = "windows")]
pub use system::{message_time, named_here, writes, Ear};
pub use system::{Before, Front};

/// A square picture, four bytes a point: blue, green, red and how much of it
/// covers what is below, already multiplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub side: u32,
    pub bgra: Vec<u8>,
}

/// What the system's own dictionary writes of a word. Nothing where the system
/// has none.
#[cfg(target_os = "macos")]
pub const MEANING: Option<fn(&str) -> Option<String>> = Some(system::meaning);
#[cfg(not(target_os = "macos"))]
pub const MEANING: Option<fn(&str) -> Option<String>> = None;

/// The icon of an app or a file as the system shows it.
pub fn icon(path: &str, side: u32) -> Option<Picture> {
    system::icon(path, side)
}

/// The icon of every file that ends like this one. The file isn't touched.
pub fn icon_of_kind(ending: &str, folder: bool, side: u32) -> Option<Picture> {
    system::icon_of_kind(ending, folder, side)
}

/// Whether this program is signed as the ones we give out are.
pub fn signed() -> bool {
    system::signed()
}

/// The apps with windows that run now, by their [`App::id`], the one in
/// front first. Quick enough to ask when a window opens.
pub fn running() -> Vec<String> {
    system::running()
}

/// Opens an app, or brings it to the front if it runs.
pub fn open_app(app: &App) {
    system::open(&app.path, true);
}

/// Opens a file with the app it belongs to.
pub fn open_file(path: &str) {
    system::open(path, false);
}

/// Shows where a file or an app lies.
pub fn reveal(path: &str) {
    system::reveal(path);
}

pub fn hide(id: &str) {
    system::hide(id);
}

/// Asks an app to quit. It may still ask the person something.
pub fn quit(id: &str) {
    system::quit(id);
}

/// The marks the person's region writes numbers with: the one before the
/// decimals, and the one between thousands.
pub fn figures() -> (char, char) {
    let (decimal, group) = system::figures();
    let decimal = decimal.chars().next().unwrap_or('.');
    // A region that puts nothing between thousands still gets the mark that
    // reads well beside its other one.
    let apart = if decimal == ',' { '.' } else { ',' };
    (decimal, group.chars().next().unwrap_or(apart))
}
