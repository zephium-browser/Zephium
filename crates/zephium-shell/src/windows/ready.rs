//! Windows lifetime outside a workspace. The launcher and the launch listener
//! belong to the desktop, just as on macOS.
use super::tray::{Action, Tray};
use super::*;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use zephium_host::cards::WindowlessRelease;
use zephium_shell::launcher;

pub(super) struct Ready {
    tray: Tray,
    pub(super) last: Option<Frame>,
    notice: Notice,
    changes: async_channel::Receiver<()>,
    release: RefCell<Option<(Arc<WindowlessRelease>, Vec<ProfileId>)>>,
    restore: RefCell<Vec<ProfileId>>,
    pub(super) notices: std::collections::HashMap<ProfileId, Vec<String>>,
    pub(super) retained: std::collections::HashSet<ProfileId>,
    retry_pending: std::cell::Cell<bool>,
    pub(super) opening: bool,
}

impl HasWindowHandle for Ready {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = std::num::NonZeroIsize::new(self.tray.hwnd.0 as isize)
            .ok_or(HandleError::Unavailable)?;
        // SAFETY: this desktop owns the tool window until the engine retires.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)))
        })
    }
}

impl Ready {
    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    pub(super) fn icon_visible(&self) -> bool {
        self.tray.visible()
    }

    pub(super) fn owner(&self) -> isize {
        self.tray.hwnd.0 as isize
    }

    pub(super) fn hide(&self) {
        if let Some((current, profiles)) = self.release.take()
            && !current.take_pending()
        {
            self.restore.replace(profiles);
        }
        self.tray.hide();
    }

    pub(super) fn resume(&self, id: ProfileId) -> bool {
        let mut restore = self.restore.borrow_mut();
        let Some(i) = restore.iter().position(|p| *p == id) else {
            return false;
        };
        restore.swap_remove(i);
        true
    }
}

fn quit_on_close(
    count: usize,
    available: bool,
    assigned: bool,
    saving: bool,
    running: Option<usize>,
) -> bool {
    count == 1 && (!available || quit_when_idle(true, assigned, saving, running))
}

fn quit_when_idle(windowless: bool, assigned: bool, saving: bool, running: Option<usize>) -> bool {
    windowless && !assigned && !saving && running == Some(0)
}

impl Session {
    pub(super) fn running_downloads(
        &self,
    ) -> Option<Vec<(ProfileId, zephium_core::ids::DownloadId)>> {
        let mut running = self.profiles[0].core.running_downloads()?;
        // A temporary regular workspace can also use an ephemeral partition.
        // Only the desktop knows which owners are private windows.
        running.retain(|(id, _)| {
            self.profiles
                .iter()
                .any(|p| !p.core.private() && p.core.profile().id() == *id)
        });
        Some(running)
    }

    pub(super) fn release_if_idle(&self) {
        let Some(ready) = &self.ready else { return };
        if self.windows.is_empty()
            && self.retiring.is_empty()
            && ready.tray.visible()
            && ready.release.borrow().is_none()
        {
            let current = Arc::new(WindowlessRelease::default());
            if self.profiles[0]
                .core
                .release_windowless_views(current.clone())
            {
                let profiles = self
                    .profiles
                    .iter()
                    .filter(|p| !p.core.private())
                    .map(|p| p.core.profile().id())
                    .collect();
                ready.release.replace(Some((current, profiles)));
            }
        }
    }

    pub(super) fn quits_on_close(&self, cx: &gpui::App) -> bool {
        quit_on_close(
            self.windows.len(),
            !self.check && self.ready.is_some(),
            launcher::enabled(cx),
            launcher::saving(cx),
            self.running_downloads().map(|d| d.len()),
        )
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub(super) fn checking() -> Option<String> {
    #[cfg(feature = "measure")]
    if super::day::asked() {
        return Some("day".into());
    }
    (zephium_shell::check::windows::asked() && flags().any(|a| a == "--temporary"))
        .then(|| std::env::var("ZEPHIUM_CHECK_PART").ok())
        .flatten()
        .filter(|s| matches!(s.as_str(), "ready" | "ready-off" | "ready-probe"))
}

#[derive(PartialEq)]
enum Notice {
    New,
    Submitted,
    Done,
}

impl Notice {
    fn offer(&mut self, submit: impl FnOnce() -> bool) {
        if *self == Self::New && submit() {
            *self = Self::Submitted;
        }
    }

    fn shown(&mut self) -> bool {
        if *self != Self::Submitted {
            return false;
        }
        *self = Self::Done;
        true
    }
}

impl Desktop {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn check_icon_quit(&self) {
        if let Some(ready) = self
            .0
            .borrow()
            .session
            .as_ref()
            .and_then(|s| s.ready.as_ref())
        {
            ready.tray.check_quit();
        }
    }

    pub(super) fn install_ready(&self, core: &CardHost, cx: &mut gpui::App) {
        let (send, events) = async_channel::bounded(16);
        let (changed, changes) = async_channel::bounded(1);
        let Some(tray) = Tray::new(send, changed) else {
            eprintln!("Couldn’t create the notification area window.");
            return;
        };
        let ready = Ready {
            tray,
            last: None,
            changes,
            release: RefCell::default(),
            restore: RefCell::default(),
            notices: Default::default(),
            retained: Default::default(),
            retry_pending: Default::default(),
            opening: false,
            notice: if core.profile().temporary() || core.profile().explained_ready_icon() {
                Notice::Done
            } else {
                Notice::New
            },
        };
        let (wake, downloads) = async_channel::bounded(1);
        if core.background_downloads(ready.owner(), move || {
            let _ = wake.try_send(());
        }) {
            let owner = Rc::downgrade(&self.0);
            cx.spawn(async move |cx| {
                while downloads.recv().await.is_ok() {
                    let Some(state) = owner.upgrade() else { break };
                    cx.update(|cx| Desktop(state).downloads_changed(cx));
                }
            })
            .detach();
        }
        if let Some(session) = &mut self.0.borrow_mut().session {
            session.ready = Some(ready);
        }
        cx.set_quit_mode(gpui::QuitMode::Explicit);
        let owner = self.clone();
        launcher::when_disabled(cx, move |cx| {
            owner.downloads_changed(cx);
        });
        let owner = Rc::downgrade(&self.0);
        cx.spawn(async move |cx| {
            while let Ok((generation, action)) = events.recv().await {
                let Some(state) = owner.upgrade() else { break };
                let desktop = Desktop(state);
                cx.update(|cx| desktop.icon_action(generation, action, cx));
            }
        })
        .detach();
    }

    fn icon_action(&self, generation: u64, action: Action, cx: &mut gpui::App) {
        // Explorer can accept a balloon and suppress it. Persist only its
        // display receipt, even if a click has already reopened the workspace.
        if matches!(action, Action::NoticeShown) {
            if let Some(s) = &mut self.0.borrow_mut().session
                && let Some(ready) = &mut s.ready
                && ready.notice.shown()
            {
                let kept = s.profiles[0].core.profile().remember_ready_icon();
                s.saves
                    .push(Closing::new(async move { kept.await.unwrap_or(false) }));
            }
            return;
        }
        let state = self.0.borrow();
        let Some(session) = &state.session else {
            return;
        };
        let Some(ready) = &session.ready else { return };
        if state.shutdown.is_some()
            || !session.windows.is_empty()
            || !ready.tray.current(generation)
        {
            return;
        }
        let panel = state.launcher.clone();
        drop(state);
        match action {
            Action::NoticeShown => {}
            Action::Open => cx.dispatch_action(&ShowWindow),
            Action::Launcher => {
                if let Some(panel) = panel
                    && !panel.is_open()
                {
                    panel.toggle(cx);
                }
            }
            Action::Quit => {
                #[cfg(all(debug_assertions, feature = "check-app"))]
                if checking().is_some() {
                    println!("PASS icon quit");
                }
                zephium_shell::request_quit(cx);
            }
            Action::Refresh | Action::Restart => {
                self.show_icon(matches!(action, Action::Restart), cx)
            }
        }
    }

    pub(super) fn show_if_empty(&self, cx: &mut gpui::App) {
        self.show_icon(false, cx);
    }

    fn show_icon(&self, restart: bool, cx: &mut gpui::App) {
        let mut state = self.0.borrow_mut();
        if state.shutdown.is_some() {
            return;
        }
        let Some(s) = &mut state.session else { return };
        if !s.windows.is_empty() {
            return;
        }
        let running = s.running_downloads().map(|d| d.len());
        let Some(ready) = &mut s.ready else { return };
        if !ready.tray.show(restart, running.unwrap_or_default()) {
            // Never strand a process with neither an icon nor a working key.
            eprintln!("Couldn’t put Zephium in the notification area.");
            cx.defer(|cx| cx.dispatch_action(&ShowWindow));
            return;
        }
        if ready.tray.listening()
            && let Some(clips) = zephium_shell::clips::Clips::of(cx)
        {
            clips.windowless(Some(ready.changes.clone()));
        }
        ready.notice.offer(|| ready.tray.explain());
        s.release_if_idle();
        drop(state);
        self.downloads_changed(cx);
    }

    pub(super) fn downloads_changed(&self, cx: &mut gpui::App) {
        let mut state = self.0.borrow_mut();
        if state.shutdown.is_some() {
            return;
        }
        let Some(s) = &mut state.session else { return };
        let Some(ready) = &s.ready else { return };
        if !ready.tray.visible() && ready.retained.is_empty() {
            return;
        }
        let Some(running) = s.running_downloads() else {
            // A nested native message cannot inspect the download manager.
            // Retry after the owning callback returns, never infer zero.
            if ready.retry_pending.replace(true) {
                return;
            }
            let owner = self.clone();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if let Some(ready) = owner
                    .0
                    .borrow()
                    .session
                    .as_ref()
                    .and_then(|s| s.ready.as_ref())
                {
                    ready.retry_pending.set(false);
                }
                cx.update(|cx| owner.downloads_changed(cx));
            })
            .detach();
            return;
        };
        // Opening hides the icon before profile restoration can yield.
        let windowless = s.windows.is_empty() && ready.tray.visible() && !ready.opening;
        if quit_when_idle(
            windowless,
            launcher::enabled(cx),
            launcher::saving(cx),
            Some(running.len()),
        ) {
            drop(state);
            cx.dispatch_action(&zephium_shell::actions::Quit);
            return;
        }
        if windowless && !ready.tray.update_downloads(running.len()) {
            cx.defer(|cx| cx.dispatch_action(&ShowWindow));
        }
        if ready.opening || !s.retiring.is_empty() || ready.retained.is_empty() {
            return;
        }
        let Some(ready) = &mut s.ready else { return };
        for i in (1..s.profiles.len()).rev() {
            let p = &s.profiles[i];
            let id = p.core.profile().id();
            if !ready.retained.contains(&id)
                || running.iter().any(|(owner, _)| *owner == id)
                || Rc::strong_count(&p.core) != 1
                || s.windows.iter().any(|w| w.owner == id)
            {
                continue;
            }
            ready.retained.remove(&id);
            let profile = s.profiles.remove(i);
            let closing = Closing::new(async move {
                profile.core.begin_shutdown();
                profile.finish(Instant::now() + SHUTDOWN_WORK).await
            });
            s.retiring.push(closing.clone());
            let owner = self.clone();
            cx.spawn(async move |cx| {
                let clean = closing.wait().await;
                if let Some(s) = &mut owner.0.borrow_mut().session {
                    s.clean &= clean;
                    s.retiring.retain(|v| !v.0.ptr_eq(&closing.0));
                    s.release_if_idle();
                }
                cx.update(|cx| owner.downloads_changed(cx));
            })
            .detach();
        }
    }

    // GPUI's broadcast window accepts WM_QUERYENDSESSION immediately. Normal
    // Quit posts WM_QUIT only after the drain. A synchronous observer with a
    // live session is the final opportunity to save on WM_ENDSESSION.
    pub(super) fn end_session(&self, cx: &mut gpui::App) {
        let deadline = Instant::now() + PRIVATE_SAVE;
        let saving = self.0.borrow().saving.clone();
        let save = saving.unwrap_or_else(|| self.save_before_stop(cx, deadline));
        let saved = cx
            .foreground_executor()
            .block_on(save_until(save, deadline));
        if !saved {
            eprintln!("Couldn’t finish saving before Windows closed.");
        }
    }
}

async fn save_until(save: Closing, deadline: Instant) -> bool {
    tokio::time::timeout_at(deadline.into(), save.wait())
        .await
        .unwrap_or(false)
}

#[test]
fn only_the_last_close_can_quit_and_key_registration_is_not_required() {
    assert!(!quit_on_close(2, false, false, false, Some(0)));
    assert!(quit_on_close(1, true, false, false, Some(0)));
    assert!(!quit_on_close(1, true, true, false, Some(0)));
    assert!(!quit_on_close(1, true, false, true, Some(0)));
    assert!(quit_on_close(1, false, true, false, Some(0)));
    assert!(!quit_on_close(1, true, false, false, Some(2)));
    assert!(!quit_on_close(1, true, false, false, None));
}

#[test]
fn completion_quits_only_while_still_windowless_and_disabled() {
    for count in [Some(2), Some(1), None] {
        assert!(!quit_when_idle(true, false, false, count));
    }
    assert!(quit_when_idle(true, false, false, Some(0)));
    assert!(!quit_when_idle(false, false, false, Some(0)));
    assert!(!quit_when_idle(true, true, false, Some(0)));
    assert!(!quit_when_idle(true, false, true, Some(0)));
}

#[test]
fn explanation_survives_reopen_and_taskbar_restart_but_retries_failed_submission() {
    let mut notice = Notice::New;
    notice.offer(|| false);
    assert!(!notice.shown());
    notice.offer(|| true);
    notice.offer(|| panic!("duplicate notice while waiting for Explorer"));
    assert!(notice.shown());
    assert!(!notice.shown());
    notice.offer(|| panic!("notice after restart"));
}

#[tokio::test]
async fn end_session_waits_only_for_saves_and_respects_the_deadline() {
    let deadline = Instant::now() + Duration::from_secs(1);
    let save = Closing::new(async {
        tokio::task::yield_now().await;
        true
    });
    assert!(save_until(save, deadline).await);
    let stalled = Closing::new(std::future::pending());
    assert!(!save_until(stalled, Instant::now()).await);
}

#[test]
fn reopened_placement_preserves_monitor_offsets_and_zoom_without_cascading() {
    let last = Frame {
        screen: "left".into(),
        bounds: [95., 42., 960., 740.],
        maximized: true,
    };
    assert_eq!(
        fit(last.bounds, [-1600., 20., 1600., 950.], true),
        [-1505., 62., 960., 740.]
    );
    assert!(maximized(None, Some(&last), true));
    assert!(!maximized(None, Some(&last), false));
    assert!(maximized(Some(false), Some(&last), true));
    assert!(!maximized(Some(false), None, true));
}
