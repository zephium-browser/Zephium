//! Observe the first browser while the controller constructor pumps messages.
use super::*;
use std::time::Instant;

pub(crate) struct StartingBrowser {
    process: std::cell::OnceCell<BrowserProcess>,
    observer: RefCell<Option<BrowserProcessExitObserver>>,
    on_exit: Rc<dyn Fn(BrowserProcessExitEvent)>,
    changes: RefCell<Option<(ICoreWebView2Environment8, i64)>>,
    conflict: Cell<bool>,
    handed_off: Cell<bool>,
}

impl StartingBrowser {
    pub(crate) fn new(on_exit: impl Fn(BrowserProcessExitEvent) + 'static) -> Rc<Self> {
        Rc::new(Self {
            process: Default::default(),
            observer: Default::default(),
            on_exit: Rc::new(on_exit),
            changes: Default::default(),
            conflict: Cell::new(false),
            handed_off: Cell::new(false),
        })
    }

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
        if self.handed_off.get() {
            return;
        }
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
        self.retain_with(process, |id| {
            let on_exit = self.on_exit.clone();
            install_browser_process_exit_observer(environment, id, move |event| on_exit(event))
        });
    }

    fn retain_with(
        &self,
        process: BrowserProcess,
        register: impl FnOnce(u32) -> windows_core::Result<BrowserProcessExitObserver>,
    ) {
        if self.handed_off.get() {
            return;
        }
        let id = process.id();
        let retained = self.process.get_or_init(|| process);
        if retained.id() != id {
            self.conflict.set(true);
        } else if let Ok(mut slot) = self.observer.try_borrow_mut()
            && slot.is_none()
        {
            *slot = register(id).ok();
        }
    }

    /// Keep the first handle and registration together. Only the temporary
    /// process-list subscription ends when the controller succeeds.
    pub(crate) fn hand_off(
        &self,
        process: &mut BrowserProcess,
        same_environment: impl FnOnce(&BrowserProcessExitObserver) -> bool,
    ) -> windows_core::Result<Option<BrowserProcessExitObserver>> {
        if self.handed_off.replace(true) || self.conflict.get() {
            return Err(windows_core::Error::from_hresult(
                windows::Win32::Foundation::E_UNEXPECTED,
            ));
        }
        if let Some((env, token)) = self.changes.take() {
            let _ = unsafe { env.remove_ProcessInfosChanged(token) };
        }
        if let Some(early) = self.process.get() {
            if early.id() != process.id() || !early.is_running() {
                return Err(windows_core::Error::from_hresult(
                    windows::Win32::Foundation::E_UNEXPECTED,
                ));
            }
            *process = early.clone();
        }
        let observer = self.observer.take();
        if let Some(observer) = &observer
            && (!same_environment(observer)
                || observer.expected_process_id() != process.id()
                || !observer.is_pending())
        {
            return Err(windows_core::Error::from_hresult(
                windows::Win32::Foundation::E_UNEXPECTED,
            ));
        }
        Ok(observer)
    }

    pub(crate) fn finish(&self, environment: &ICoreWebView2Environment, deadline: Instant) -> bool {
        self.capture(environment);
        if self.conflict.get() {
            return false;
        }
        let proof = self
            .observer
            .borrow()
            .as_ref()
            .map(BrowserProcessExitObserver::proof);
        if let (Some(process), Some(proof)) = (self.process.get(), proof) {
            if crate::ViewConstruction::current().stopping() {
                // A failed constructor still owns the apartment. Pump while
                // checking the same terminal evidence as the shutdown worker.
                let Some(group) = BrowserProcessShutdownObligation::new(process.clone(), proof)
                else {
                    return false;
                };
                return wait_for_exact_exit_with_pump(
                    deadline,
                    || match group.poll_group(None) {
                        Some(false) => Some(false),
                        Some(true) if process.has_exited() => Some(true),
                        _ => None,
                    },
                    pump_browser_exit_callbacks,
                ) && !self.conflict.get();
            }
            return wait_for_browser_process_exit(process, &proof, deadline)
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
            && self.observer.borrow().is_none()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    // Keep an actual kernel process alive through the controller handoff.
    // Only the COM registration is replaced, so the callback can be withheld.
    fn constructed() -> (
        Child,
        BrowserProcess,
        BrowserProcessExitObserver,
        BrowserProcessExitProof,
    ) {
        let child = Command::new("cmd.exe")
            .args(["/d", "/q"])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let starting = StartingBrowser::new(|_| {});
        let original = open_browser_process(child.id()).unwrap();
        let proof = process_exit_tests::proof(child.id());
        starting.retain_with(original.clone(), |id| {
            assert_eq!(id, proof.expected_process_id());
            Ok(BrowserProcessExitObserver {
                registration: ExitRegistration::Test,
                proof: proof.clone(),
            })
        });
        let mut process = open_browser_process(child.id()).unwrap();
        starting.retain_with(process.clone(), |_| panic!("duplicate registration"));
        let observer = starting.hand_off(&mut process, |_| true).unwrap().unwrap();
        assert!(Arc::ptr_eq(&original.handle, &process.handle));
        assert!(Arc::ptr_eq(&proof.shared, &observer.proof.shared));
        assert!(starting.hand_off(&mut process, |_| true).is_err());
        drop(starting);
        (child, process, observer, proof)
    }

    fn end(mut child: Child) {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"exit 0\r\n")
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    fn event(proof: &BrowserProcessExitProof, failed: bool) {
        proof.record(BrowserProcessExitEvent::Exited {
            expected_process_id: proof.expected_process_id(),
            observed_process_id: proof.expected_process_id(),
            generation: proof.generation(),
            failed,
        });
    }

    #[test]
    fn successful_first_controller_drains_with_missing_early_or_late_exit_event() {
        #[derive(Debug)]
        enum Delivery {
            Missing,
            Before,
            During,
            After,
        }
        for delivery in [
            Delivery::Missing,
            Delivery::Before,
            Delivery::During,
            Delivery::After,
        ] {
            let (child, process, observer, proof) = constructed();
            end(child);
            if matches!(delivery, Delivery::Before) {
                event(&proof, false);
            }
            let obligation =
                BrowserProcessShutdownObligation::new(process, observer.proof()).unwrap();
            // The console host can outlive cmd. Only Before supplies group
            // proof before the first poll, so allow time for a recheck.
            let result = wait_for_browser_process_shutdown(
                vec![obligation],
                Duration::from_secs(3),
                true,
                |step| {
                    if matches!(step, crate::ShutdownMilestone::Handles)
                        && matches!(delivery, Delivery::During)
                    {
                        event(&proof, false);
                    }
                },
            );
            assert_eq!(result, (true, true), "{delivery:?}");
            if matches!(delivery, Delivery::Missing | Delivery::After) {
                assert!(observer.is_pending(), "{delivery:?}");
            }
            if matches!(delivery, Delivery::After) {
                event(&proof, false);
            }
            assert_eq!(
                observer.observed_expected_exit(),
                !matches!(delivery, Delivery::Missing),
                "{delivery:?}"
            );
        }
    }

    #[test]
    fn a_live_handle_or_invalid_event_blocks_shutdown_and_failure_is_unclean() {
        for (delivery, invalid) in [("Failed", false), ("Invalid", true)] {
            let (child, process, observer, proof) = constructed();
            let drain = || {
                let obligation =
                    BrowserProcessShutdownObligation::new(process.clone(), observer.proof())
                        .unwrap();
                wait_for_browser_process_shutdown(vec![obligation], Duration::ZERO, true, |_| {})
            };
            assert_eq!(drain(), (false, false), "{delivery} before delivery");
            if invalid {
                proof.record(BrowserProcessExitEvent::Invalid {
                    expected_process_id: process.id(),
                    generation: proof.generation(),
                });
            } else {
                event(&proof, true);
            }
            assert_eq!(drain(), (false, false), "{delivery} while running");
            end(child);
            // Waiting for cmd does not wait for its console host. Keep the
            // drain nonblocking and wait for the fixture's child handles here.
            assert!(process.has_exited());
            let mut children = leftover_processes::ShutdownChildren::default();
            if !children.drained(&process) {
                assert!(children.wait(Instant::now() + Duration::from_secs(3)));
                assert!(children.drained(&process));
            }
            assert_eq!(drain(), (!invalid, false), "{delivery} after exit");
        }
    }

    #[test]
    fn private_erasure_rechecks_the_handle_without_a_second_callback() {
        use zephium_core::{ids::ProfileId, ports::engine::ProfileDataErasureOutcome};
        for (delivery, early_event) in [("Missing", false), ("Before", true)] {
            let temp = tempfile::tempdir().unwrap();
            let root = crate::erasure::canonical_owned_root(&temp.path().join("profiles")).unwrap();
            let profile = ProfileId::generate();
            let path = crate::erasure::prepare_profile_directory(&root, profile).unwrap();
            let (child, process, observer, proof) = constructed();
            let (send, receive) = std::sync::mpsc::channel();
            let completion = crate::erasure::Completion::start(
                Box::new(move |result| send.send(result).unwrap()),
                Arc::new(std::sync::atomic::AtomicBool::new(true)),
            );
            if early_event {
                event(&proof, false);
            }
            wait_for_exit_and_remove(
                Some(process),
                Some(observer.proof()),
                vec![root],
                profile,
                completion,
            );
            assert_eq!(
                receive.recv_timeout(Duration::from_millis(40)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout),
                "{delivery}"
            );
            assert!(path.exists(), "{delivery}");
            end(child);
            assert_eq!(
                receive.recv_timeout(Duration::from_secs(3)),
                Ok(ProfileDataErasureOutcome::Verified),
                "{delivery}"
            );
            assert!(!path.exists(), "{delivery}");
        }
    }
}
