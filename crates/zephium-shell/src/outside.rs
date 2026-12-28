//! What the shell sets going in other programs. A test only notes it: it runs
//! on somebody's computer, where nothing may open, hide or quit.

#[cfg(not(test))]
pub use zephium_system::{hide, open_allows, open_app, open_file, open_pane, quit, reveal};

#[cfg(test)]
pub use noted::*;

#[cfg(test)]
mod noted {
    use std::cell::RefCell;

    use zephium_system::{Allows, App};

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
}
