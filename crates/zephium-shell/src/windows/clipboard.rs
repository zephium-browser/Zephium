//! What Zephium's windows know that decides what of the clipboard is kept,
//! and which run of the program may keep it where.

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyWindowHandle, App, Entity};
use zephium_host::clipboard::{History, SystemVault};
use zephium_shell::clips::{Clips, Front, Hands};
use zephium_shell::Shell;
use zephium_system::Clipboard;

use super::{Desktop, State};

/// Where what the person copies may go in this run.
pub(crate) enum Kept {
    /// Encrypted in this folder, with its key in the system's vault. Only the
    /// signed and installed program.
    Always(PathBuf),
    /// Encrypted in a folder that goes when this copy quits, with a key that is
    /// only in memory. The vault isn't even looked at.
    UntilQuit,
    /// Nothing of the person is read: a clipboard of its own, for checks.
    MadeUp,
}

impl Kept {
    /// `installed` is where the signed and installed program keeps its things.
    /// A copy with a profile that is thrown away is used by a person like any
    /// other, also in a build with debug assertions. Every other run with a word
    /// on its line only checks something.
    pub fn of(installed: Option<PathBuf>, mut flags: impl Iterator<Item = OsString>) -> Self {
        let checks = |flag: OsString| {
            let flag = flag.to_string_lossy();
            flag.starts_with("--") && flag != "--temporary"
        };
        match installed {
            Some(root) => Self::Always(root),
            None if flags.any(checks) => Self::MadeUp,
            None => Self::UntilQuit,
        }
    }

    /// A run that only checks something never takes the person's key.
    pub fn takes_keys(&self) -> bool {
        !matches!(self, Self::MadeUp)
    }
}

impl State {
    fn shell_in_front(&self, active: Option<AnyWindowHandle>, cx: &App) -> Option<Entity<Shell>> {
        let mut windows = self.session.iter().flat_map(|session| &session.windows);
        let link = windows.find(|w| Some(w.handle) == active && !w.private)?;
        Some(link.app.upgrade()?.read(cx).shell.clone())
    }

    /// The window of ours in front of every other program, if one is.
    fn in_front(&self, active: Option<AnyWindowHandle>, cx: &App) -> Front {
        let windows = self.session.iter().flat_map(|session| &session.windows);
        let link = active.and_then(|active| windows.clone().find(|w| w.handle == active));
        let Some(link) = link else {
            return Front {
                ours: active.is_some(),
                ..Front::default()
            };
        };
        let app = link.app.upgrade().filter(|_| !link.private);
        Front {
            ours: true,
            private: link.private,
            page: app.and_then(|app| app.read(cx).shell.read(cx).over_page_in_front()),
        }
    }
}

impl Desktop {
    pub(super) fn share_clipboard(&self, kept: Kept, cx: &mut App) {
        let (history, board, hands) = match kept {
            Kept::Always(root) => (
                History::at(&root, Arc::new(SystemVault)),
                Clipboard::of_the_person(),
                Hands::of_the_person(),
            ),
            Kept::UntilQuit => (
                History::passing(),
                Clipboard::of_the_person(),
                Hands::of_the_person(),
            ),
            Kept::MadeUp => (History::passing(), Clipboard::made_up(), Hands::none()),
        };
        let state = Rc::downgrade(&self.0);
        let own = state.clone();
        let spots = move |cx: &App| {
            let state = own.upgrade()?;
            let state = state.try_borrow().ok()?;
            let shell = state.shell_in_front(cx.active_window(), cx)?;
            shell.read(cx).over_spot_in_front(cx)
        };
        let front = move |cx: &App| {
            let state = state.upgrade();
            let front = state.as_ref().and_then(|state| {
                let state = state.try_borrow().ok()?;
                Some(state.in_front(cx.active_window(), cx))
            });
            // What can't be known now is taken for a private one.
            front.unwrap_or(Front {
                private: true,
                ..Front::default()
            })
        };
        Clips::new(board, history, hands, front, cx)
            .with_spots(spots)
            .share(cx);
    }

    /// A window came to the front or went from there.
    pub(crate) fn moved_front(&self, window: AnyWindowHandle, cx: &App) {
        let state = self.0.borrow();
        let mut windows = state.session.iter().flat_map(|session| &session.windows);
        if windows.any(|w| w.handle == window && w.private)
            && let Some(clips) = Clips::of(cx)
        {
            clips.private_window(cx);
        }
    }
}

#[test]
fn a_temporary_copy_takes_the_key_and_a_check_never_does() {
    let kept = |flags: &[&str]| Kept::of(None, flags.iter().map(Into::into));
    for person in [
        &["--temporary"][..],
        &["--temporary", "https://example.org/"],
    ] {
        let kept = kept(person);
        assert!(kept.takes_keys());
        assert!(matches!(kept, Kept::UntilQuit));
    }
    for check in [
        "--check-app",
        "--measure",
        "--walk-launcher",
        "--verify-start",
        "--verify-install",
    ] {
        assert!(!kept(&["--temporary", check]).takes_keys());
    }
}
