//! What the shell sets going in other programs. A test only notes it: it runs
//! on somebody's computer, where nothing may open, hide or quit.

#[cfg(not(test))]
pub use zephium_system::{
    display_off, hide, lock, may_look_into, open_allows, open_app, open_file, open_pane, quit,
    reveal, sleep,
};

/// Brings back what somebody was in.
#[cfg(not(test))]
pub fn go_back(to: &zephium_system::Before) -> bool {
    to.go_back()
}

#[cfg(test)]
pub use noted::*;

#[cfg(test)]
mod noted {
    use std::cell::RefCell;

    use zephium_system::{Allows, App, Before};

    thread_local! {
        static DONE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    /// What was set going since the last time this was asked.
    pub fn done() -> Vec<String> {
        DONE.take()
    }

    fn note(what: &str, of: &str) {
        DONE.with_borrow_mut(|done| done.push(format!("{what} {of}")));
    }

    pub fn open_app(app: &App) {
        note("open", &app.name);
    }

    pub fn open_file(path: &str) {
        note("open", path);
    }

    pub fn reveal(path: &str) {
        note("reveal", path);
    }

    pub fn hide(id: &str) {
        note("hide", id);
    }

    pub fn quit(id: &str) {
        note("quit", id);
    }

    pub fn open_pane(id: &str) {
        note("pane", id);
    }

    pub fn open_allows(_: Allows) {
        note("pane", "allows");
    }

    /// Only in a folder of the test itself: in one of a person their system
    /// would ask them.
    pub fn may_look_into(folder: &std::path::Path) -> Option<bool> {
        assert!(folder.starts_with(std::env::temp_dir()), "{folder:?}");
        let name = folder.file_name().unwrap_or_default();
        note("look into", &name.to_string_lossy());
        zephium_system::may_look_into(folder)
    }

    pub fn go_back(to: &Before) -> bool {
        note("back to", to.id());
        true
    }

    pub fn lock() -> bool {
        note("lock", "");
        true
    }

    pub fn sleep() -> bool {
        note("sleep", "");
        true
    }

    pub fn display_off() -> bool {
        note("display off", "");
        true
    }
}
