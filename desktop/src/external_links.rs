//! Links other applications hand to Zephium: a clicked link once Zephium is
//! the default browser, or addresses on the command line of a launch. Core
//! admits every address before the shell sees it.

use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use zephium_core::navigation::{external_target, MAX_EXTERNAL_TARGETS};

/// Hand-offs that arrive before the shell exists. macOS delivers a link that
/// launched the app through the run loop, which can precede setup.
static WAITING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A running instance received links and wants the window that shows them
/// in front. The shell says which window that is once it has opened them.
static FORWARD: Forward = Forward(AtomicBool::new(false));

/// Whether the main window is still to come forward for the latest batch.
struct Forward(AtomicBool);

impl Forward {
    /// Each batch says afresh whether it wants the main window forward, so a
    /// batch that opened only mini windows leaves nothing for the next.
    fn request(&self, forward: bool) {
        self.0.store(forward, Ordering::Release);
    }

    /// The shell opened tabs: whether the window comes forward, once.
    fn take(&self) -> bool {
        self.0.swap(false, Ordering::AcqRel)
    }
}

/// The addresses among `arguments` that Zephium opens for another application.
fn admitted(arguments: impl IntoIterator<Item = String>) -> Vec<String> {
    arguments
        .into_iter()
        .filter_map(|argument| external_target(&argument))
        .map(|url| url.to_string())
        .take(MAX_EXTERNAL_TARGETS)
        .collect()
}

/// A second launch reached this running instance with `arguments`. Without a
/// link it only asks for the browser, so the main window comes forward now.
/// With one, the window that shows the link comes forward once it opened:
/// the main window for a tab, a mini window on its own.
pub(crate) fn second_launch(app: &tauri::AppHandle, arguments: impl IntoIterator<Item = String>) {
    let urls = admitted(arguments);
    if urls.is_empty() {
        bring_forward(app);
    } else {
        open(app, urls, true);
    }
}

/// Admits `arguments` and opens them. `forward` brings the window to the
/// front, which a running instance wants and a launch leaves to its own
/// startup reveal.
pub(crate) fn hand_off(
    app: &tauri::AppHandle,
    arguments: impl IntoIterator<Item = String>,
    forward: bool,
) {
    open(app, admitted(arguments), forward);
}

fn open(app: &tauri::AppHandle, urls: Vec<String>, forward: bool) {
    if urls.is_empty() || shutdown_started(app) {
        return;
    }
    let Some(shell) = app.try_state::<Handle>() else {
        let mut waiting = WAITING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let room = MAX_EXTERNAL_TARGETS.saturating_sub(waiting.len());
        waiting.extend(urls.into_iter().take(room));
        return;
    };
    FORWARD.request(forward);
    if !shell.dispatch(Command::OpenExternal(urls)) {
        FORWARD.request(false);
    }
}

/// Links opened as tabs: the main window comes forward to show them. A
/// link that opened a mini window leaves the request in place, since that
/// window comes forward on its own and a later link of the same batch may
/// still open as a tab; the shell reports tabs once per batch.
pub(crate) fn forward_pending(app: &tauri::AppHandle) {
    if FORWARD.take() {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || bring_forward(&handle));
    }
}

/// Runs once the shell is managed: what arrived early, then this launch's own
/// command line (Windows and Linux pass a clicked link as an argument).
pub(crate) fn adopt(app: &tauri::AppHandle) {
    let waiting = std::mem::take(
        &mut *WAITING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    hand_off(
        app,
        waiting.into_iter().chain(std::env::args().skip(1)),
        false,
    );
}

pub(crate) fn bring_forward(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_launch_without_a_link_has_nothing_to_wait_for() {
        for values in [
            &[][..],
            &["--flag"],
            &["C:\\page.html"],
            &["javascript:alert(1)"],
            &["file:///C:/page.html"],
        ] {
            assert!(admitted(arguments(values)).is_empty(), "{values:?}");
        }
    }

    #[test]
    fn a_link_is_kept_whole_and_the_batch_is_bounded() {
        assert_eq!(
            admitted(arguments(&[
                "--flag",
                "https://sign-in.example/authorize?state=a%20b&code=1#done",
            ])),
            ["https://sign-in.example/authorize?state=a%20b&code=1#done"]
        );
        let many = vec!["https://example.com/".to_owned(); MAX_EXTERNAL_TARGETS + 1];
        assert_eq!(admitted(many).len(), MAX_EXTERNAL_TARGETS);
    }

    #[test]
    fn the_main_window_comes_forward_once_for_a_batch_that_opened_tabs() {
        let forward = Forward(AtomicBool::new(false));
        assert!(!forward.take());
        forward.request(true);
        assert!(forward.take());
        assert!(!forward.take());
    }

    #[test]
    fn a_batch_of_mini_windows_leaves_nothing_for_the_next_launch() {
        let forward = Forward(AtomicBool::new(false));
        // Mini windows opened: the shell reported no tabs, so nothing took it.
        forward.request(true);
        // This process's own launch leaves the window to the startup reveal.
        forward.request(false);
        assert!(!forward.take());
    }
}
