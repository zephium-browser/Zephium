//! Observe the first browser while the controller constructor pumps messages.
use super::*;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct StartingBrowser {
    process: std::cell::OnceCell<BrowserProcess>,
    observer: std::cell::OnceCell<BrowserProcessExitObserver>,
    changes: RefCell<Option<(ICoreWebView2Environment8, i64)>>,
    conflict: Cell<bool>,
}

impl StartingBrowser {
    pub(crate) fn watch(self: &Rc<Self>, environment: &ICoreWebView2Environment) {
        let weak = Rc::downgrade(self);
        let handler = webview2_com::ProcessInfosChangedEventHandler::create(Box::new(
            move |environment, _| {
                if let (Some(browser), Some(environment)) = (weak.upgrade(), environment) {
                    browser.capture(&environment);
                }
                Ok(())
            },
        ));
        let mut token = 0;
        if let Ok(env) = environment.cast::<ICoreWebView2Environment8>()
            && unsafe { env.add_ProcessInfosChanged(&handler, &mut token) }.is_ok()
        {
            self.changes.replace(Some((env, token)));
        }
        self.capture(environment);
    }

    fn capture(&self, environment: &ICoreWebView2Environment) {
        let Ok(process) = browser_process_for_environment(environment) else {
            return;
        };
        self.retain(environment, process);
    }

    pub(crate) fn controller(&self, environment: &ICoreWebView2Environment, core: &ICoreWebView2) {
        let mut id = 0;
        if unsafe { core.BrowserProcessId(&mut id) }.is_ok()
            && let Ok(process) = open_browser_process(id)
        {
            self.retain(environment, process);
        }
    }

    fn retain(&self, environment: &ICoreWebView2Environment, process: BrowserProcess) {
        let id = process.id();
        let retained = self.process.get_or_init(|| process);
        if retained.id() != id {
            self.conflict.set(true);
        } else if self.observer.get().is_none()
            && let Ok(observer) = install_browser_process_exit_observer(environment, id, |_| {})
        {
            let _ = self.observer.set(observer);
        }
    }

    pub(crate) fn matches(&self, id: u32) -> bool {
        !self.conflict.get()
            && self
                .process
                .get()
                .is_none_or(|process| process.id() == id && process.is_running())
            && self
                .observer
                .get()
                .is_none_or(BrowserProcessExitObserver::is_pending)
    }

    pub(crate) fn finish(&self, environment: &ICoreWebView2Environment, deadline: Instant) -> bool {
        self.capture(environment);
        if self.conflict.get() {
            return false;
        }
        if let (Some(process), Some(observer)) = (self.process.get(), self.observer.get()) {
            return wait_for_browser_process_exit(process, &observer.proof(), deadline)
                && !self.conflict.get();
        }
        let count = || -> windows_core::Result<u32> {
            let env = environment.cast::<ICoreWebView2Environment8>()?;
            let mut count = 0;
            unsafe { env.GetProcessInfos()?.Count(&mut count)? };
            Ok(count)
        };
        // A broken environment cannot certify its own absence.
        untracked_group_gone(count(), leftover_processes::no_runtime_processes)
            && self.process.get().is_none_or(BrowserProcess::has_exited)
            && self.observer.get().is_none()
            && !self.conflict.get()
    }
}

fn untracked_group_gone(
    count: windows_core::Result<u32>,
    no_runtime: impl FnOnce() -> bool,
) -> bool {
    use windows::Win32::Foundation::{E_ABORT, E_UNEXPECTED};
    match count {
        Ok(0) => no_runtime(),
        Err(error) if matches!(error.code(), E_ABORT | E_UNEXPECTED) => no_runtime(),
        _ => false,
    }
}

#[test]
fn failed_construction_needs_independent_absence_even_during_quit() {
    use windows::Win32::Foundation::{E_ABORT, E_ACCESSDENIED, E_UNEXPECTED};
    let failed = |hr| Err(windows_core::Error::from_hresult(hr));
    for count in [Ok(0), failed(E_ABORT), failed(E_UNEXPECTED)] {
        assert!(!untracked_group_gone(count.clone(), || false));
        assert!(untracked_group_gone(count, || true));
    }
    assert!(!untracked_group_gone(Ok(1), || true));
    assert!(!untracked_group_gone(failed(E_ACCESSDENIED), || true));
}

impl Drop for StartingBrowser {
    fn drop(&mut self) {
        if let Some((env, token)) = self.changes.get_mut().take() {
            let _ = unsafe { env.remove_ProcessInfosChanged(token) };
        }
    }
}
