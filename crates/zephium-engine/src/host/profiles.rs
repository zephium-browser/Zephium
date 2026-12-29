use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use zephium_core::ids::{ItemId, ProfileId};
#[cfg(target_os = "windows")]
use zephium_core::ports::engine::EngineEvent;
use zephium_core::ports::engine::Partition;

#[cfg(target_os = "windows")]
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;

#[cfg(all(unix, not(target_os = "macos")))]
use super::dispatch::try_with;
#[cfg(target_os = "macos")]
use super::dispatch::try_with_profile_erasure;
#[cfg(target_os = "windows")]
use super::dispatch::{
    drain_windows_cleanup_debts, windows_cleanup_invariant_failed, with_profile_exit,
};
use super::EngineHost;
#[cfg(target_os = "windows")]
use super::MAX_WINDOWS_CLEANUP_DEBTS;

#[cfg(windows)]
pub(super) fn profile_exit_handler(
    profile: ProfileId,
) -> impl Fn(crate::platform::imp::BrowserProcessExitEvent) {
    move |event| {
        with_profile_exit(profile, event.generation(), move |host| {
            host.on_browser_process_exit_event(profile, event);
        });
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
const MAX_LINUX_RETAINED_DATA_MANAGERS: usize = zephium_core::session::MAX_SESSION_PROFILES * 2;

// A distinct WebView2 environment/UDF owns its own browser/network process
// group. This is separate from the 64-profile persistence format limit and
// from the per-view ceiling above: retaining zero-view environments for every
// historical profile must not turn profile count into unbounded process/RAM
// growth. Closing a profile's final controller also closes its same-profile
// warm spare; Environment5 then proves whole-group exit before the retained
// native generation stops counting here. Refuse construction during that
// bounded asynchronous overlap rather than briefly creating a ninth group.
#[cfg(any(target_os = "windows", test))]
pub(super) const MAX_NATIVE_PROFILE_PROCESS_GROUPS: usize = 8;

#[cfg(any(target_os = "windows", test))]
fn profile_process_group_capacity_allows(
    existing: impl IntoIterator<Item = ProfileId>,
    requested: ProfileId,
) -> bool {
    let mut distinct = HashSet::with_capacity(MAX_NATIVE_PROFILE_PROCESS_GROUPS + 1);
    for profile in existing {
        if profile == requested {
            return true;
        }
        distinct.insert(profile);
    }
    distinct.len() < MAX_NATIVE_PROFILE_PROCESS_GROUPS
}

#[cfg(any(target_os = "windows", test))]
fn browser_group_absence_is_proven(
    had_environment: bool,
    had_native_profile: bool,
    construction_unproven: bool,
) -> bool {
    !had_environment && !had_native_profile && !construction_unproven
}

#[cfg(any(target_os = "windows", test))]
fn exact_browser_process_exit_proves_recovery(
    retained_process: Option<(u32, bool)>,
    observer_process_id: u32,
    callback_process_id: u32,
    callback_generation_matches: bool,
) -> bool {
    matches!(
        retained_process,
        Some((retained_process_id, true))
            if retained_process_id == observer_process_id
                && observer_process_id == callback_process_id
                && callback_generation_matches
    )
}

#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TransferredErasureExitSettlement {
    Stale,
    Pending,
    Proven,
    Invalid,
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn transferred_erasure_exit_settlement(
    observer_process_id: u32,
    event_process_id: u32,
    generation_matches: bool,
    proof_exited: bool,
    proof_invalid: bool,
) -> TransferredErasureExitSettlement {
    if observer_process_id != event_process_id || !generation_matches {
        TransferredErasureExitSettlement::Stale
    } else if proof_invalid {
        TransferredErasureExitSettlement::Invalid
    } else if proof_exited {
        TransferredErasureExitSettlement::Proven
    } else {
        TransferredErasureExitSettlement::Pending
    }
}

/// Group-exit delivery can precede the original kernel HANDLE's signal. That
/// exact retained pair remains pending; absence without shutdown ownership or
/// a disagreeing HANDLE is a permanent provenance failure.
#[cfg(any(target_os = "windows", test))]
pub(super) fn transferred_erasure_handle_settlement(
    observed: TransferredErasureExitSettlement,
    process: Option<(u32, bool)>,
    expected_process_id: u32,
    shutdown_transferred: bool,
) -> TransferredErasureExitSettlement {
    use TransferredErasureExitSettlement::*;
    if observed != Proven {
        return observed;
    }
    match process {
        Some((id, true)) if id == expected_process_id => Proven,
        Some((id, false)) if id == expected_process_id => Pending,
        None if shutdown_transferred => Pending,
        _ => Invalid,
    }
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn windows_profile_provenance_presence_is_consistent(
    environment: bool,
    process: bool,
    exit_observer: bool,
    version_observer: bool,
) -> bool {
    matches!(
        (environment, process, exit_observer, version_observer),
        (false, false, false, false) | (true, true, true, true)
    )
}

/// Erasure released the environment but still owns the original process.
/// The ordinary observer-only state is never valid shutdown provenance.
#[cfg(any(target_os = "windows", test))]
pub(super) fn windows_erasure_provenance_is_consistent(
    environment: bool,
    version_observer: bool,
    tombstoned: bool,
    process_id: Option<u32>,
    exit_observer: Option<(u32, bool)>,
) -> bool {
    !environment
        && !version_observer
        && tombstoned
        && matches!((process_id, exit_observer),
            (Some(process), Some((expected, false))) if process == expected)
}

#[cfg(any(target_os = "windows", test))]
fn windows_erasure_pair_is_reapable(
    environment: bool,
    version_observer: bool,
    tombstoned: bool,
    process: Option<(u32, bool)>,
    exit_observer: Option<(u32, bool, bool)>,
) -> bool {
    windows_erasure_provenance_is_consistent(
        environment,
        version_observer,
        tombstoned,
        process.map(|(id, _)| id),
        exit_observer.map(|(id, invalid, _)| (id, invalid)),
    ) && matches!(exit_observer, Some((_, false, true)))
        && matches!(process, Some((_, true)))
}

fn admit_profile_erasure(
    tombstones: &mut HashSet<ProfileId>,
    attempts: &mut HashMap<ProfileId, Arc<AtomicBool>>,
    profile: ProfileId,
    completion: &Arc<crate::erasure::Completion>,
) -> bool {
    if !completion.is_active() {
        return false;
    }
    if attempts
        .get(&profile)
        .is_some_and(|active| active.load(Ordering::Acquire))
    {
        completion.refuse_unproven();
        return false;
    }
    if (!tombstones.contains(&profile)
        && tombstones.len() >= zephium_core::session::MAX_SESSION_PROFILES)
        || (!attempts.contains_key(&profile)
            && attempts.len() >= zephium_core::session::MAX_SESSION_PROFILES)
    {
        // Never evict an old process-lifetime proof to admit an arbitrary new
        // identifier. The outer gate has already globally sealed access when
        // its matching bound is reached.
        completion.refuse_unproven();
        return false;
    }
    tombstones.insert(profile);
    attempts.insert(profile, completion.attempt_flag());
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProfilePersistenceClass {
    Durable,
    Ephemeral,
}

pub(super) const MAX_PROFILE_PERSISTENCE_BINDINGS: usize =
    zephium_core::session::MAX_SESSION_PROFILES;

fn profile_persistence_class(partition: Partition) -> ProfilePersistenceClass {
    match partition {
        Partition::Default(_) | Partition::Persistent(_) => ProfilePersistenceClass::Durable,
        Partition::Ephemeral(_) => ProfilePersistenceClass::Ephemeral,
    }
}

pub(super) fn bind_profile_persistence_class(
    bindings: &mut HashMap<ProfileId, ProfilePersistenceClass>,
    partition: Partition,
) -> bool {
    let profile = partition.profile();
    let class = profile_persistence_class(partition);
    if let Some(bound) = bindings.get(&profile) {
        return *bound == class;
    }
    if bindings.len() >= MAX_PROFILE_PERSISTENCE_BINDINGS {
        return false;
    }
    bindings.insert(profile, class);
    true
}

#[cfg(target_os = "windows")]
impl EngineHost {
    /// Settings can request saved permissions before the first page exists.
    /// Only the profile owner knows which store that page will use.
    pub(crate) fn prepare_profile(&mut self, partition: Partition) {
        if !self.erasure_tombstones.contains(&partition.profile()) {
            bind_profile_persistence_class(&mut self.profile_persistence_classes, partition);
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn profile_scoped_value<T: Clone, E>(
    values: &mut HashMap<ProfileId, T>,
    profile: ProfileId,
    create: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    match values.entry(profile) {
        std::collections::hash_map::Entry::Occupied(entry) => Ok(entry.get().clone()),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let value = create()?;
            entry.insert(value.clone());
            Ok(value)
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn profile_value_is_isolated<T>(
    values: &HashMap<ProfileId, T>,
    profile: ProfileId,
    value: &T,
    same_native_value: impl Fn(&T, &T) -> bool,
) -> bool {
    values.iter().all(|(other_profile, other_value)| {
        *other_profile == profile || !same_native_value(value, other_value)
    })
}

/// Release main-thread-bound WebsiteDataManager proof handles only after the
/// exact erasure attempt that used them verified disk absence. Failure to
/// enqueue this housekeeping closure is safe: it retains proof instead of
/// forgetting it.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn release_linux_erasure_obligations(profile: ProfileId, attempt: Arc<AtomicBool>) {
    let _ = try_with(move |host| {
        let exact_settled_attempt =
            linux_erasure_release_matches(host.erasure_attempts.get(&profile), &attempt);
        if exact_settled_attempt {
            host.linux_data_managers.remove(&profile);
        }
    });
}

/// Release a private profile's last host-owned WKWebsiteDataStore handle only
/// after the exact native erasure attempt has positively settled. A failed,
/// timed-out, or superseded callback must retain the handle so a retry cannot
/// mistake forgotten in-memory state for verified deletion.
#[cfg(target_os = "macos")]
pub(crate) fn release_macos_erasure_obligation(profile: ProfileId, attempt: Arc<AtomicBool>) {
    let _ = try_with_profile_erasure(move |host| {
        if macos_erasure_release_matches(host.erasure_attempts.get(&profile), &attempt) {
            host.macos_ephemeral_data_stores.remove(&profile);
            #[cfg(feature = "agentic-browser")]
            host.anonymous_work_stores
                .retain(|_, entry| entry.profile != profile);
        }
    });
}

#[cfg(any(target_os = "macos", test))]
fn macos_erasure_release_matches(
    current: Option<&Arc<AtomicBool>>,
    completed: &Arc<AtomicBool>,
) -> bool {
    current.is_some_and(|current| {
        Arc::ptr_eq(current, completed) && !completed.load(Ordering::Acquire)
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_erasure_release_matches(
    current: Option<&Arc<AtomicBool>>,
    completed: &Arc<AtomicBool>,
) -> bool {
    current.is_some_and(|current| {
        Arc::ptr_eq(current, completed) && !completed.load(Ordering::Acquire)
    })
}

impl EngineHost {
    #[cfg(target_os = "macos")]
    pub(crate) fn refresh_proxy(
        &self,
        owner: ProfileId,
        proxy: Option<&zephium_core::proxy::ProxyServer>,
    ) -> bool {
        let stores = self
            .macos_ephemeral_data_stores
            .iter()
            .filter(|&(&id, _)| id == owner || crate::network::owner(id) == Some(owner))
            .map(|(_, store)| store)
            .chain(self.webext.data_store(owner));
        crate::platform::imp::proxy::apply_stores(stores, proxy).is_ok()
    }

    #[cfg(windows)]
    pub(crate) fn refresh_proxy(
        &self,
        owner: ProfileId,
        proxy: Option<&zephium_core::proxy::ProxyServer>,
    ) -> bool {
        // A retained WebView2 environment ignores new browser arguments. Never
        // acknowledge a route switch while it can still use the old process.
        if crate::network::for_profile(owner).is_ok_and(|prior| prior.as_ref() == proxy) {
            return true;
        }
        #[cfg(feature = "agentic-browser")]
        if self
            .anonymous_work_environments
            .values()
            .any(|entry| entry.profile == owner)
        {
            return false;
        }
        !self
            .environments
            .keys()
            .chain(self.unproven_environments.keys())
            .any(|&id| id == owner || crate::network::owner(id) == Some(owner))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub(super) fn retain_linux_data_manager_obligation(
        &mut self,
        profile: ProfileId,
        obligation: crate::platform::imp::WebsiteDataManagerObligation,
    ) {
        use gtk::glib::prelude::ObjectType;

        if !obligation.provenance_complete {
            // Sticky by design: later successful constructions cannot prove
            // what an earlier opaque native object used for storage.
            self.linux_unverifiable_data_managers.insert(profile);
        }
        for manager in obligation.managers {
            let already_retained = self
                .linux_data_managers
                .get(&profile)
                .is_some_and(|managers| {
                    managers
                        .iter()
                        .any(|existing| existing.as_ptr() == manager.as_ptr())
                });
            if already_retained {
                continue;
            }
            let retained = self
                .linux_data_managers
                .values()
                .map(Vec::len)
                .sum::<usize>();
            if retained >= MAX_LINUX_RETAINED_DATA_MANAGERS {
                // Keep the unexpected native handle alive through process
                // exit and make deletion permanently unverifiable. A release
                // abort here would let page-driven construction terminate the
                // whole browser.
                self.linux_unverifiable_data_managers.insert(profile);
                std::mem::forget(manager);
                continue;
            }
            self.linux_data_managers
                .entry(profile)
                .or_default()
                .push(manager);
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn windows_profile_process_group_capacity_allows(
        &mut self,
        requested: ProfileId,
    ) -> bool {
        if self.windows_process_shutdown_started {
            return false;
        }
        // An exact group-exit event can precede the original HANDLE signal.
        // Recheck the existing bounded process-pair map on admission instead
        // of retaining an already exited group forever or adding a timer.
        let settled: Vec<_> = self
            .browser_process_exit_observers
            .iter()
            .filter_map(|(profile, observer)| {
                windows_erasure_pair_is_reapable(
                    self.environments.contains_key(profile),
                    self.browser_version_observers.contains_key(profile),
                    self.erasure_tombstones.contains(profile),
                    self.browser_processes
                        .get(profile)
                        .map(|process| (process.id(), process.has_exited())),
                    Some((
                        observer.expected_process_id(),
                        observer.is_invalid(),
                        observer.group_drained(),
                    )),
                )
                .then_some((
                    *profile,
                    observer.expected_process_id(),
                    observer.generation(),
                ))
            })
            .collect();
        for (profile, process_id, generation) in settled {
            self.settle_transferred_profile_erasure_exit(profile, process_id, generation);
        }
        profile_process_group_capacity_allows(
            self.environments
                .keys()
                .chain(self.browser_processes.keys())
                .chain(self.browser_process_exit_observers.keys())
                .chain(self.browser_version_observers.keys())
                .chain(self.exiting_browser_processes.iter())
                .chain(self.unverifiable_browser_processes.iter())
                .chain(self.construction_unproven.iter())
                .chain(self.unproven_browser_processes.keys())
                .chain(self.unproven_environments.keys())
                .chain(self.windows_cleanup_debts.keys())
                .copied(),
            requested,
        )
    }

    #[cfg(all(windows, feature = "agentic-browser"))]
    pub(super) fn capture_windows_environment(
        &mut self,
        profile: ProfileId,
        environment: ICoreWebView2Environment,
    ) -> windows_core::Result<(u32, crate::platform::imp::BrowserProcessGeneration)> {
        self.capture_windows_environment_impl(profile, environment, None, None)
    }

    #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
    pub(super) fn capture_windows_work_environment(
        &mut self,
        profile: ProfileId,
        environment: ICoreWebView2Environment,
        deadline: std::time::Instant,
    ) -> windows_core::Result<(u32, crate::platform::imp::BrowserProcessGeneration)> {
        if self.construction_unproven.contains(&profile) {
            return Err(windows_core::Error::from_hresult(
                windows::Win32::Foundation::E_UNEXPECTED,
            ));
        }
        self.capture_windows_environment_impl(profile, environment, Some(deadline), None)
    }

    #[cfg(target_os = "windows")]
    pub(super) fn capture_windows_environment_impl(
        &mut self,
        profile: ProfileId,
        environment: ICoreWebView2Environment,
        work_deadline: Option<std::time::Instant>,
        starting: Option<&crate::platform::imp::StartingBrowser>,
    ) -> windows_core::Result<(u32, crate::platform::imp::BrowserProcessGeneration)> {
        let mut process = match crate::platform::imp::browser_process_for_environment(&environment)
        {
            Ok(process) => process,
            Err(error) => {
                #[cfg(feature = "native-agentic-work-lifetime-diagnostic")]
                eprintln!("windows-work-construction: stage=process_capture capture_failed=true; content=redacted");
                self.unproven_environments
                    .entry(profile)
                    .or_insert(environment);
                self.unverifiable_browser_processes.insert(profile);
                self.exiting_browser_processes.insert(profile);
                return Err(error);
            }
        };
        let process_id = process.id();
        // A shared browser cannot carry private termination authority.
        // Keep both profiles unproven, including across a crash.
        if let Some(other) = self
            .browser_processes
            .iter()
            .chain(&self.unproven_browser_processes)
            .find_map(|(&id, p)| (id != profile && p.id() == process_id).then_some(id))
        {
            if let Some(shared) = self.browser_processes.get(&other) {
                shared.revoke_force();
            }
            self.unverifiable_browser_processes.extend([profile, other]);
            self.unproven_environments
                .entry(profile)
                .or_insert(environment);
            self.unproven_browser_processes
                .entry(profile)
                .or_insert(process);
            let _ = self.private_runtime.invalidate_process_record();
            return Err(windows_core::Error::from_hresult(
                windows::Win32::Foundation::E_UNEXPECTED,
            ));
        }
        if let Some(deadline) = work_deadline {
            self.settle_idle_windows_work_generation(
                profile,
                &environment,
                Some(process_id),
                deadline,
            );
        }
        if let Some(existing) = self.browser_processes.get(&profile) {
            let observer = self.browser_process_exit_observers.get(&profile);
            let observer_matches = observer.is_some_and(|observer| {
                crate::platform::imp::browser_process_reuse_is_safe(
                    existing.id(),
                    observer.expected_process_id(),
                    process_id,
                    observer.is_pending(),
                    existing.is_running(),
                )
            });
            let environment_matches = self.environments.get(&profile).is_some_and(|existing| {
                crate::platform::imp::same_environment(existing, &environment)
            });
            if starting.is_some()
                || !observer_matches
                || !environment_matches
                || !self.browser_version_observers.contains_key(&profile)
            {
                eprintln!(
                    "engine: warning: WebView2 profile provenance failed: {}",
                    failed_provenance(ProvenanceCheck {
                        same_process: existing.id() == process_id,
                        observer_for_process:
                            observer.is_some_and(
                                |observer| observer.expected_process_id() == existing.id()
                            ),
                        exit_unobserved: observer.is_some_and(|observer| observer.is_pending()),
                        process_running: existing.is_running(),
                        same_environment: environment_matches,
                        version_observed: self.browser_version_observers.contains_key(&profile),
                    })
                );
                #[cfg(feature = "native-agentic-work-lifetime-diagnostic")]
                eprintln!("windows-work-construction: stage=process_reuse observer_matches={observer_matches} environment_matches={environment_matches} retained_pid={} observer_pid={:?} returned_pid={process_id} observer_generation={:?} version_observer={} retained_running={} exit_observer_pending={}; content=redacted", existing.id(), observer.map(|observer| observer.expected_process_id()), observer.map(|observer| observer.generation()), self.browser_version_observers.contains_key(&profile),existing.is_running(), observer.is_some_and(|observer|observer.is_pending()));
                self.unproven_environments
                    .entry(profile)
                    .or_insert(environment);
                self.unproven_browser_processes
                    .entry(profile)
                    .or_insert(process);
                self.unverifiable_browser_processes.insert(profile);
                self.exiting_browser_processes.insert(profile);
                return Err(windows_core::Error::new(
                    windows::Win32::Foundation::E_UNEXPECTED,
                    "profile environment changed browser-process generation unexpectedly",
                ));
            }
            if let Some(observer) = observer {
                return Ok((process_id, observer.generation()));
            }
            self.unproven_environments
                .entry(profile)
                .or_insert(environment);
            self.unproven_browser_processes
                .entry(profile)
                .or_insert(process);
            self.unverifiable_browser_processes.insert(profile);
            self.exiting_browser_processes.insert(profile);
            return Err(windows_core::Error::new(
                windows::Win32::Foundation::E_UNEXPECTED,
                "validated WebView2 process had no exit observer",
            ));
        }

        if self.environments.contains_key(&profile)
            || self.browser_process_exit_observers.contains_key(&profile)
            || self.browser_version_observers.contains_key(&profile)
        {
            #[cfg(feature = "native-agentic-work-lifetime-diagnostic")]
            eprintln!("windows-work-construction: stage=process_partial_provenance refused=true; content=redacted");
            self.unproven_environments
                .entry(profile)
                .or_insert(environment);
            self.unproven_browser_processes
                .entry(profile)
                .or_insert(process);
            self.unverifiable_browser_processes.insert(profile);
            self.exiting_browser_processes.insert(profile);
            return Err(windows_core::Error::new(
                windows::Win32::Foundation::E_UNEXPECTED,
                "incomplete WebView2 browser-process provenance",
            ));
        }

        let registration = starting
            .map_or(Ok(None), |early| {
                early.hand_off(&mut process, |observer| {
                    observer.matches_environment(&environment)
                })
            })
            .and_then(|early| match early {
                Some(observer) => Ok(observer),
                None => crate::platform::imp::install_browser_process_exit_observer(
                    &environment,
                    process_id,
                    profile_exit_handler(profile),
                ),
            });
        let observer = match registration {
            Ok(observer) => observer,
            Err(error) => {
                // Exact environment and process HANDLE are retained. The
                // missing Environment5 registration makes release proof
                // impossible, so this profile remains terminally fail-closed.
                self.environments.insert(profile, environment);
                self.browser_processes.insert(profile, process);
                self.unverifiable_browser_processes.insert(profile);
                self.exiting_browser_processes.insert(profile);
                return Err(error);
            }
        };
        let generation = observer.generation();
        let update_sink = self.sink.clone();
        let version_observer =
            match crate::platform::imp::install_browser_version_observer(&environment, move || {
                update_sink.emit(EngineEvent::RuntimeRestartRequired);
            }) {
                Ok(observer) => observer,
                Err(error) => {
                    // Keep the exact environment, process and Environment5
                    // proof. Browsing is still rejected because admitting an
                    // unobserved environment could silently miss a security
                    // runtime update for the remainder of the process.
                    self.environments.insert(profile, environment);
                    self.browser_processes.insert(profile, process);
                    self.browser_process_exit_observers
                        .insert(profile, observer);
                    self.unverifiable_browser_processes.insert(profile);
                    self.exiting_browser_processes.insert(profile);
                    return Err(error);
                }
            };
        self.browser_version_observers
            .insert(profile, version_observer);
        self.record_private_browser_process(profile, &environment, &mut process);
        self.environments.insert(profile, environment);
        self.browser_processes.insert(profile, process);
        self.browser_process_exit_observers
            .insert(profile, observer);
        Ok((process_id, generation))
    }

    /// A private window's browser process goes into this run's private
    /// generation, so the next launch can wipe that data even if this run
    /// never proves the process gone.
    #[cfg(target_os = "windows")]
    fn record_private_browser_process(
        &self,
        profile: ProfileId,
        environment: &ICoreWebView2Environment,
        process: &mut crate::platform::imp::BrowserProcess,
    ) {
        let folder = crate::platform::imp::environment_user_data_folder(environment)
            .ok_or_else(|| std::io::Error::other("its user data folder could not be read"))
            .and_then(|folder| zephium_core::webview2::canonical_user_data_directory(&folder));
        let recorded = match folder {
            Ok(folder) if !folder.starts_with(self.private_runtime.root()) => return,
            Ok(folder)
                if folder == crate::erasure::profile_path(self.private_runtime.root(), profile) =>
            {
                process.record_private(&self.private_runtime)
            }
            Ok(_) => Err(std::io::Error::other(
                "unexpected private profile directory",
            )),
            Err(error) => Err(error),
        };
        // A browser that may be private and is not recorded leaves the
        // record incomplete, so this generation keeps the reboot-only rule.
        if recorded.is_err() {
            let invalidated = self.private_runtime.invalidate_process_record();
            eprintln!("privacy: private browser process could not be recorded");
            // Its expectation is still pending, which keeps the generation.
            if invalidated.is_err() {
                eprintln!("privacy: the private cleanup record could not be invalidated");
            }
        }
    }

    /// Whether anything still holds the profile's browser process. Without
    /// one it ends on its own, and a page opened meanwhile may start another.
    #[cfg(target_os = "windows")]
    pub(super) fn windows_profile_has_views(&self, profile: ProfileId) -> bool {
        #[cfg(feature = "agentic-browser")]
        if self.has_windows_agent_view_or_transfer_for_profile(profile)
            || self.work_resources.values().any(|resource| {
                resource
                    .view
                    .as_ref()
                    .is_some_and(|view| view.work_native_profile() == Some(profile))
            })
        {
            return true;
        }
        self.windows_extensions
            .has_native_views_for_profile(profile)
            || self
                .partitions
                .values()
                .any(|partition| partition.profile() == profile)
            || self
                .spare
                .as_ref()
                .is_some_and(|spare| spare.partition.profile() == profile)
    }

    #[cfg(target_os = "windows")]
    pub(super) fn settle_idle_windows_work_generation(
        &mut self,
        profile: ProfileId,
        environment: &ICoreWebView2Environment,
        returned_process_id: Option<u32>,
        deadline: std::time::Instant,
    ) -> bool {
        #[cfg(feature = "native-agentic-work-lifetime-diagnostic")]
        if returned_process_id.is_some_and(|id| {
            self.browser_processes
                .get(&profile)
                .is_some_and(|process| process.id() != id)
        }) {
            eprintln!(
                "windows-work-construction: stage=idle_generation owners_extension_partition_spare_agent_work={:?} remaining_ms={}; content=redacted",
                [
                    self.windows_extensions.has_native_views_for_profile(profile),
                    self.partitions.values().any(|partition| partition.profile() == profile),
                    self.spare.as_ref().is_some_and(|spare| spare.partition.profile() == profile),
                    self.has_windows_agent_view_or_transfer_for_profile(profile),
                    self.work_resources.values().any(|resource| resource.view.as_ref().is_some_and(|view| view.work_native_profile() == Some(profile))),
                ],
                deadline.saturating_duration_since(std::time::Instant::now()).as_millis()
            );
        }
        if self.erasure_tombstones.contains(&profile)
            || self.unverifiable_browser_processes.contains(&profile)
            || self.unproven_browser_processes.contains_key(&profile)
            || self.unproven_environments.contains_key(&profile)
            || self.windows_cleanup_debts.contains_key(&profile)
            || self.windows_cleanup_invariant_failed
            || self.native_resource_accounting_failed
            || !self.native_resources.is_healthy()
            || wry::webview2_cleanup_overflowed()
            || self.windows_profile_has_views(profile)
            || !self.environments.get(&profile).is_some_and(|existing| {
                crate::platform::imp::same_environment(existing, environment)
            })
        {
            return false;
        }
        let Some(process) = self.browser_processes.get(&profile) else {
            return false;
        };
        let Some(observer) = self.browser_process_exit_observers.get(&profile) else {
            return false;
        };
        if returned_process_id == Some(process.id())
            || observer.expected_process_id() != process.id()
            || !self.browser_version_observers.contains_key(&profile)
            || (returned_process_id.is_none()
                && !process.has_exited()
                && !observer.observed_expected_exit())
        {
            return false;
        }
        // The last controller may have closed just before this bootstrap
        // created a successor. Its native exit proof is recorded before the
        // reentrant host callback can settle the old generation. Keep both
        // exact native owners until the original group and HANDLE prove exit.
        if !crate::platform::imp::wait_for_browser_process_exit(
            process,
            &observer.proof(),
            deadline,
        ) {
            return false;
        }
        let old_process_id = process.id();
        let old_generation = observer.generation();
        if let Some(downloads) = &self.downloads {
            downloads.runtime_exited(profile);
        }
        self.finalize_and_authorize_profile_recovery(profile, old_process_id, old_generation);
        !self.browser_processes.contains_key(&profile)
    }
}

impl EngineHost {
    #[cfg(target_os = "windows")]
    pub(super) fn collect_pending_windows_cleanup_debts(&mut self) {
        let pending = drain_windows_cleanup_debts();
        for (profile, debt) in pending {
            self.retain_windows_cleanup_debt(profile, debt);
        }
        let invariant_failed =
            windows_cleanup_invariant_failed() || wry::webview2_cleanup_overflowed();
        if invariant_failed {
            self.fail_windows_cleanup_invariant();
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn fail_windows_cleanup_invariant(&mut self) {
        if self.windows_cleanup_invariant_failed {
            return;
        }
        self.windows_cleanup_invariant_failed = true;
        let mut profiles: HashSet<ProfileId> = self
            .partitions
            .values()
            .map(|partition| partition.profile())
            .chain(self.environments.keys().copied())
            .chain(self.windows_cleanup_debts.keys().copied())
            .collect();
        if let Some(spare) = self.spare.as_ref() {
            profiles.insert(spare.partition.profile());
        }
        for profile in profiles {
            self.unverifiable_browser_processes.insert(profile);
            self.exiting_browser_processes.insert(profile);
        }
        let ids: Vec<_> = self.views.keys().copied().collect();
        for id in ids {
            self.close(id);
        }
        self.spare = None;
    }

    #[cfg(target_os = "windows")]
    pub(super) fn retain_windows_cleanup_debt(
        &mut self,
        profile: ProfileId,
        mut debt: super::OwnedWindowsCleanupDebt,
    ) {
        if debt.retry().is_ok() {
            return;
        }
        if !debt.accounted_as_debt() {
            self.native_resource_accounting_failed = true;
            self.fail_windows_cleanup_invariant();
        }
        let debt_count: usize = self.windows_cleanup_debts.values().map(Vec::len).sum();
        if debt_count >= MAX_WINDOWS_CLEANUP_DEBTS {
            // Dropping the new debt would only move it to Wry's fallback and
            // lose profile provenance. This indicates a violated global view
            // bound. Retain the native references until process exit and
            // quarantine every profile rather than aborting from teardown or
            // continuing with unknown cleanup.
            std::mem::forget(debt);
            self.fail_windows_cleanup_invariant();
            return;
        }
        self.windows_cleanup_debts
            .entry(profile)
            .or_default()
            .push(debt);

        let announcement = quarantine(&mut self.unverifiable_browser_processes, profile);
        self.exiting_browser_processes.insert(profile);
        if let Some(events) = announcement {
            let ids = self.retire_profile_process_views(profile);
            self.remember_profile_recovery_ids(profile, ids);
            self.announce(events);
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn retry_windows_cleanup_debts(&mut self, attempts: usize) {
        self.collect_pending_windows_cleanup_debts();
        let profiles: Vec<_> = self.windows_cleanup_debts.keys().copied().collect();
        for profile in profiles {
            let Some(mut debts) = self.windows_cleanup_debts.remove(&profile) else {
                continue;
            };
            for _ in 0..attempts {
                debts.retain_mut(|debt| debt.retry().is_err());
                if debts.is_empty() {
                    break;
                }
            }
            if !debts.is_empty() {
                self.windows_cleanup_debts.insert(profile, debts);
            }
        }
    }

    pub(crate) fn erase_profile_data(
        &mut self,
        profile: ProfileId,
        completion: Arc<crate::erasure::Completion>,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.forget_certificate_exceptions(profile);
        #[cfg(feature = "agentic-browser")]
        self.public_cards.remove(&profile);
        #[cfg(all(feature = "agentic-browser", any(target_os = "macos", windows)))]
        self.temporary_reader.forget(profile);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(downloads) = self
            .downloads
            .as_ref()
            .filter(|downloads| !downloads.is_retired(profile))
        {
            downloads.quiesce(
                Some(profile),
                Box::new(move |clean| {
                    if !clean {
                        completion.refuse_unproven();
                        return;
                    }
                    let rejected = completion.clone();
                    if !super::dispatch::try_with_profile_erasure(move |host| {
                        host.erase_profile_data(profile, completion)
                    }) {
                        rejected.refuse_unproven();
                    }
                }),
            );
            return;
        }
        if !admit_profile_erasure(
            &mut self.erasure_tombstones,
            &mut self.erasure_attempts,
            profile,
            &completion,
        ) {
            return;
        }
        completion.stores.get_or_init(|| self.shared_stores.clone());
        self.forget_discarded_state(profile, None);
        #[cfg(all(
            feature = "agentic-browser",
            any(target_os = "macos", target_os = "windows")
        ))]
        if self.has_agent_context_for_profile(profile) {
            // The shell-side profile lease is the primary deletion fence. A
            // native caller bypassing it still cannot clear storage out from
            // under an owned context. Preserve the process-lifetime tombstone
            // and every exact native obligation for an orderly close + retry.
            completion.refuse_unproven();
            return;
        }
        #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
        let completion = self.prepare_windows_anonymous_erasure(profile, completion);
        #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
        let completion = if completion.private_window {
            // Private windows can have anonymous sessions, never a named Work store.
            completion
        } else {
            self.prepare_windows_work_store_erasure(profile, completion)
        };
        #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
        self.work_site_stores
            .retain(|(selected, _), _| *selected != profile);
        #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
        self.release_work_profile_cookie_sources(Some(profile));
        // Durable erasure tombstones the profile and synchronously retires
        // every transient extension routing projection before native cleanup.
        self.retire_extension_browser_surface(profile);
        #[cfg(target_os = "windows")]
        self.pending_profile_recovery.remove(&profile);

        // Tombstone before touching any native reference. Reentrant creation
        // or navigation callbacks during teardown must observe the deny state,
        // and no failure path below removes it.
        // Removing the host policy state also generation-cancels any delayed
        // WebKit compilation callback. Per-view exact registrations remain
        // owned until the controllers are closed below.
        self.retire_content_policy(profile);
        self.user_content.remove_profile(profile);
        #[cfg(any(target_os = "macos", windows))]
        crate::platform::sign_in::remove_profile(profile);
        #[cfg(target_os = "macos")]
        let ephemeral_stores = self
            .macos_ephemeral_data_stores
            .get(&profile)
            .cloned()
            .into_iter()
            .collect::<Vec<_>>();
        #[cfg(all(target_os = "macos", feature = "agentic-browser"))]
        let ephemeral_stores = ephemeral_stores
            .into_iter()
            .chain(
                self.anonymous_work_stores
                    .values()
                    .filter(|entry| entry.profile == profile)
                    .map(|entry| entry.store.clone()),
            )
            .collect();

        #[cfg(all(unix, not(target_os = "macos")))]
        let managers = self
            .linux_data_managers
            .get(&profile)
            .cloned()
            .unwrap_or_default();
        #[cfg(all(unix, not(target_os = "macos")))]
        let manager_provenance_valid = !self.linux_unverifiable_data_managers.contains(&profile)
            && (!self.web_contexts.contains_key(&profile) || !managers.is_empty());

        #[cfg(target_os = "windows")]
        let native_profile = self
            .views
            .iter()
            .find_map(|(id, view)| {
                self.partitions
                    .get(id)
                    .is_some_and(|partition| partition.profile() == profile)
                    .then(|| crate::platform::imp::profile_for_erasure(view))
            })
            .or_else(|| {
                self.spare
                    .as_ref()
                    .filter(|spare| spare.partition.profile() == profile)
                    .map(|spare| crate::platform::imp::profile_for_erasure(&spare.view))
            })
            .or_else(|| self.windows_extension_profile_for_erasure(profile))
            .and_then(|result| match result {
                Ok(profile) => Some(profile),
                Err(error) => {
                    eprintln!("privacy: cannot access WebView2 profile clear API: {error}");
                    None
                }
            });
        #[cfg(target_os = "windows")]
        let had_environment = self.environments.contains_key(&profile);
        #[cfg(target_os = "windows")]
        self.forget_windows_extensions(profile);
        #[cfg(target_os = "windows")]
        let browser_process_exit_proof = self
            .browser_process_exit_observers
            .get(&profile)
            .map(crate::platform::imp::BrowserProcessExitObserver::proof);
        #[cfg(target_os = "windows")]
        // The erasure continuation and shutdown share the same original
        // HANDLE. Only the exact group-exit callback retires the host's pair.
        let browser_process = self.browser_processes.get(&profile).cloned();
        #[cfg(target_os = "windows")]
        let process_pair_valid = match (&browser_process, &browser_process_exit_proof) {
            (Some(process), Some(proof)) => process.id() == proof.expected_process_id(),
            (None, None) => browser_group_absence_is_proven(
                had_environment,
                native_profile.is_some(),
                self.construction_unproven.contains(&profile),
            ),
            _ => false,
        };
        #[cfg(target_os = "windows")]
        if !process_pair_valid {
            self.unverifiable_browser_processes.insert(profile);
        }
        #[cfg(target_os = "windows")]
        let mut process_provenance_valid = !self.unverifiable_browser_processes.contains(&profile)
            && !self.construction_unproven.contains(&profile)
            && !self.unproven_browser_processes.contains_key(&profile)
            && !self.unproven_environments.contains_key(&profile)
            && !self.windows_cleanup_invariant_failed;

        let mut ids: Vec<ItemId> = self
            .partitions
            .iter()
            .filter_map(|(id, partition)| (partition.profile() == profile).then_some(*id))
            .collect();
        ids.sort();
        for id in ids {
            self.close(id);
        }
        #[cfg(target_os = "macos")]
        self.release_closing_views(profile);
        if self
            .spare
            .as_ref()
            .is_some_and(|spare| spare.partition.profile() == profile)
        {
            // ObservedView drops its observer before its native WebView.
            self.spare = None;
        }
        #[cfg(target_os = "windows")]
        {
            self.retry_windows_cleanup_debts(3);
            process_provenance_valid &= !self.windows_cleanup_debts.contains_key(&profile)
                && !self.unverifiable_browser_processes.contains(&profile)
                && !self.windows_cleanup_invariant_failed;
        }
        #[cfg(not(target_os = "macos"))]
        self.web_contexts.remove(&profile);
        #[cfg(target_os = "windows")]
        self.browser_version_observers.remove(&profile);
        #[cfg(target_os = "windows")]
        self.environments.remove(&profile);

        // WebKit removes a named store only once nothing holds it.
        #[cfg(all(target_os = "macos", feature = "agentic-browser"))]
        self.work_data_stores.remove(&profile);
        #[cfg(target_os = "macos")]
        crate::platform::imp::erase_profile_data(
            profile,
            ephemeral_stores,
            self.scriptlets.private_dir(profile),
            completion,
        );
        #[cfg(all(unix, not(target_os = "macos")))]
        crate::platform::imp::erase_profile_data(
            managers,
            manager_provenance_valid,
            vec![self.profiles_root.clone()],
            profile,
            completion,
        );
        #[cfg(target_os = "windows")]
        crate::platform::imp::erase_profile_data(
            native_profile,
            browser_process,
            browser_process_exit_proof,
            process_provenance_valid,
            if completion.private_window {
                vec![self.private_runtime.root().to_owned()]
            } else {
                vec![
                    self.profile_root(profile).clone(),
                    self.private_runtime.root().to_owned(),
                ]
            },
            profile,
            completion,
        );
    }
}

impl EngineHost {
    #[cfg(target_os = "windows")]
    pub(super) fn on_profile_process_exit(
        &mut self,
        profile: ProfileId,
        process_id: u32,
        generation: crate::platform::imp::BrowserProcessGeneration,
    ) {
        if self.windows_process_shutdown_started {
            // Environment5 recorded its shared proof before this queued task.
            // The original shutdown worker now owns HANDLE validation.
            return;
        }
        // The exact Environment5 callback may have recorded its proof and
        // queued settlement just before this equal-key ProcessFailed task
        // replaced it. Erasure has transferred the HANDLE out of the normal
        // maps, so settle from the observer's durable proof state first.
        if self.settle_transferred_profile_erasure_exit(profile, process_id, generation) {
            return;
        }
        // ProcessFailed and BrowserProcessExited are explicitly unordered.
        // A delayed callback from an old controller must never retire a newer
        // environment that reused the same logical ProfileId.
        let Some(process) = self.browser_processes.get(&profile) else {
            return;
        };
        let Some(observer) = self.browser_process_exit_observers.get(&profile) else {
            return;
        };
        if observer.expected_process_id() != process_id
            || !crate::platform::imp::browser_process_callback_matches(
                process.id(),
                observer.generation(),
                process_id,
                generation,
            )
        {
            return;
        }
        self.exiting_browser_processes.insert(profile);
        let ids = self.retire_profile_process_views(profile);
        self.remember_profile_recovery_ids(profile, ids);

        let observer = self.browser_process_exit_observers.get(&profile);
        if observer.is_some_and(crate::platform::imp::BrowserProcessExitObserver::is_invalid) {
            self.unverifiable_browser_processes.insert(profile);
        } else if observer
            .is_some_and(crate::platform::imp::BrowserProcessExitObserver::observed_expected_exit)
        {
            // If the Environment5 callback was delivered first, its adjacent
            // host task may be coalesced by this ProcessFailed task. The proof
            // is recorded before queuing, so this ordering still finalizes the
            // matching generation and never a replacement process.
            self.finalize_and_authorize_profile_recovery(profile, process_id, generation);
        }
    }

    #[cfg(target_os = "windows")]
    fn on_browser_process_exit_event(
        &mut self,
        profile: ProfileId,
        event: crate::platform::imp::BrowserProcessExitEvent,
    ) {
        use crate::platform::imp::BrowserProcessExitEvent;
        if self.windows_process_shutdown_started {
            return;
        }

        let (expected_process_id, generation) = match event {
            BrowserProcessExitEvent::Exited {
                expected_process_id,
                generation,
                ..
            }
            | BrowserProcessExitEvent::Invalid {
                expected_process_id,
                generation,
            } => (expected_process_id, generation),
        };
        if self.settle_transferred_profile_erasure_exit(profile, expected_process_id, generation) {
            return;
        }
        // Generation correlation is mandatory for both event families. A
        // delayed callback owned by an already-retired observer is a no-op.
        let Some(observer) = self.browser_process_exit_observers.get(&profile) else {
            return;
        };
        if observer.expected_process_id() != expected_process_id
            || observer.generation() != generation
        {
            return;
        }
        let Some(process) = self.browser_processes.get(&profile) else {
            // Outside terminal erasure, an observer without its retained
            // exact HANDLE is an unverifiable native lifecycle. Fail closed;
            // numeric PID correlation must never authorize recovery.
            self.quarantine_unverifiable_windows_profile(profile);
            return;
        };
        if !crate::platform::imp::browser_process_callback_matches(
            process.id(),
            observer.generation(),
            expected_process_id,
            generation,
        ) {
            // This event exactly matches the currently registered observer,
            // so a disagreeing retained process is not merely a stale task:
            // the profile's native provenance is internally inconsistent.
            self.quarantine_unverifiable_windows_profile(profile);
            return;
        }

        let group_exit_matches = match event {
            BrowserProcessExitEvent::Exited {
                observed_process_id,
                ..
            } => observed_process_id == expected_process_id,
            BrowserProcessExitEvent::Invalid { .. } => false,
        };
        if !group_exit_matches {
            // The registration fired but did not prove the exact generation.
            // Close controllers to drive the expected group toward exit, but
            // retain all provenance and keep erasure permanently fail-closed.
            self.unverifiable_browser_processes.insert(profile);
            self.exiting_browser_processes.insert(profile);
            let ids = self.retire_profile_process_views(profile);
            self.remember_profile_recovery_ids(profile, ids);
            return;
        }

        if let Some(downloads) = &self.downloads {
            downloads.runtime_exited(profile);
        }
        // BrowserProcessExited means the whole process group and UDF resources
        // for this exact PID are released. It can subsume a coalesced
        // ProcessFailed callback, so retire any still-associated controllers.
        let ids = self.retire_profile_process_views(profile);
        self.remember_profile_recovery_ids(profile, ids);
        self.finalize_and_authorize_profile_recovery(profile, expected_process_id, generation);
    }

    /// Settles the observer half retained on the UI apartment after profile
    /// erasure shared its exact process HANDLE and cloneable exit proof
    /// with the bounded erasure continuation. Returns `true` whenever the
    /// profile is tombstoned, including stale/pending callbacks that must not
    /// enter ordinary recovery.
    #[cfg(target_os = "windows")]
    fn settle_transferred_profile_erasure_exit(
        &mut self,
        profile: ProfileId,
        process_id: u32,
        generation: crate::platform::imp::BrowserProcessGeneration,
    ) -> bool {
        if !self.erasure_tombstones.contains(&profile) {
            return false;
        }
        let settlement = self.browser_process_exit_observers.get(&profile).map_or(
            TransferredErasureExitSettlement::Stale,
            |observer| {
                transferred_erasure_exit_settlement(
                    observer.expected_process_id(),
                    process_id,
                    observer.generation() == generation,
                    observer.group_drained(),
                    observer.is_invalid(),
                )
            },
        );
        let retained = self
            .browser_processes
            .get(&profile)
            .map(|process| (process.id(), process.has_exited()));
        let settlement = transferred_erasure_handle_settlement(
            settlement,
            retained,
            process_id,
            self.windows_process_shutdown_started,
        );
        match settlement {
            TransferredErasureExitSettlement::Stale | TransferredErasureExitSettlement::Pending => {
            }
            TransferredErasureExitSettlement::Proven => {
                // An Environment5 event alone cannot release original HANDLE
                // ownership or turn a missing/mismatched pair into absence.
                self.browser_version_observers.remove(&profile);
                self.environments.remove(&profile);
                self.web_contexts.remove(&profile);
                self.browser_processes.remove(&profile);
                self.browser_process_exit_observers.remove(&profile);
                self.exiting_browser_processes.remove(&profile);
            }
            TransferredErasureExitSettlement::Invalid => {
                self.unverifiable_browser_processes.insert(profile);
                self.browser_process_exit_observers.remove(&profile);
                self.exiting_browser_processes.remove(&profile);
            }
        }
        true
    }

    /// Permanently fail-closes a profile whose WebView2 process provenance can
    /// no longer be proved. Every controller for the profile is retired so a
    /// still-live sibling cannot keep using storage owned by an untrusted or
    /// mismatched process generation. The sticky unverifiable marker prevents
    /// reconstruction even if the known Environment5 observer later proves
    /// that its own process group exited.
    #[cfg(target_os = "windows")]
    pub(super) fn quarantine_unverifiable_windows_profile(&mut self, profile: ProfileId) {
        let announcement = quarantine(&mut self.unverifiable_browser_processes, profile);
        self.exiting_browser_processes.insert(profile);
        let ids = self.retire_profile_process_views(profile);
        self.remember_profile_recovery_ids(profile, ids);
        if let Some(events) = announcement {
            self.announce(events);
        }
    }

    #[cfg(target_os = "windows")]
    fn announce(&self, events: [EngineEvent; 2]) {
        for event in events {
            self.sink.emit(event);
        }
    }

    #[cfg(target_os = "windows")]
    fn retire_profile_process_views(&mut self, profile: ProfileId) -> Vec<ItemId> {
        self.forget_windows_extensions(profile);
        let mut ids: Vec<ItemId> = self
            .partitions
            .iter()
            .filter_map(|(id, partition)| (partition.profile() == profile).then_some(*id))
            .collect();
        ids.sort();
        for id in &ids {
            self.close(*id);
        }
        if self
            .spare
            .as_ref()
            .is_some_and(|spare| spare.partition.profile() == profile)
        {
            self.spare = None;
        }
        // The old context only carries this environment's UDF path. Recreate
        // it only after the full process-group event retires the generation.
        self.web_contexts.remove(&profile);
        ids
    }

    #[cfg(target_os = "windows")]
    fn remember_profile_recovery_ids(&mut self, profile: ProfileId, ids: Vec<ItemId>) {
        if ids.is_empty() {
            return;
        }
        let recovery = self.pending_profile_recovery.entry(profile).or_default();
        recovery.extend(ids);
        recovery.sort();
        recovery.dedup();
        if recovery.len() > zephium_core::session::MAX_SESSION_ITEMS {
            // This cannot occur through an admitted session, but a native
            // lifecycle inconsistency must not become an unbounded queue or an
            // incomplete recreation authorization.
            recovery.clear();
            self.unverifiable_browser_processes.insert(profile);
        }
    }

    #[cfg(target_os = "windows")]
    fn finalize_and_authorize_profile_recovery(
        &mut self,
        profile: ProfileId,
        process_id: u32,
        generation: crate::platform::imp::BrowserProcessGeneration,
    ) {
        // The last controller can deliver its event between stop and the
        // shutdown worker taking ownership. Leave the pair (including any
        // FAILED result) for that worker even if the handle is still live.
        if crate::ViewConstruction::current().stopping() {
            return;
        }
        if !self.finalize_browser_process_exit(profile, process_id, generation) {
            return;
        }
        let ids = self
            .pending_profile_recovery
            .remove(&profile)
            .unwrap_or_default();
        if self.unverifiable_browser_processes.contains(&profile) {
            // Exact release of the retained environment does not repair an
            // earlier missing/mismatched process obligation. Do not tell the
            // shell that reconstruction is authorized for a profile that is
            // intentionally poisoned until process restart/remediation.
            return;
        }
        if !ids.is_empty() {
            // The exiting gate and exact environment/process records were
            // cleared before this synchronous event. The shell may therefore
            // recreate every visible member without racing the old process.
            self.sink
                .emit(EngineEvent::ProfileProcessExited { profile, ids });
        }
    }

    #[cfg(target_os = "windows")]
    fn finalize_browser_process_exit(
        &mut self,
        profile: ProfileId,
        process_id: u32,
        generation: crate::platform::imp::BrowserProcessGeneration,
    ) -> bool {
        let Some(observer) = self.browser_process_exit_observers.get(&profile) else {
            return false;
        };
        if observer.expected_process_id() != process_id || observer.generation() != generation {
            return false;
        }
        let retained_process = self
            .browser_processes
            .get(&profile)
            .map(|process| (process.id(), process.has_exited()));
        if !exact_browser_process_exit_proves_recovery(
            retained_process,
            observer.expected_process_id(),
            process_id,
            observer.generation() == generation,
        ) {
            // Environment5 and the retained exact HANDLE disagree. Never use
            // numeric PID/event correlation alone to authorize a replacement.
            // Missing handles, WAIT_TIMEOUT, WAIT_FAILED and every unexpected
            // wait result all remain fail-closed.
            self.unverifiable_browser_processes.insert(profile);
            return false;
        }
        if self
            .browser_processes
            .get(&profile)
            .is_some_and(|p| !p.private_children_gone())
        {
            return false;
        }
        // A forced exit can arrive before erasure is dispatched. The same
        // exact event and handle have then already discharged the obligation.
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if observer.observed_expected_exit() && crate::erasure_check::recorded_browser(process_id) {
            println!("PASS private exit proven");
        }
        self.browser_version_observers.remove(&profile);
        self.environments.remove(&profile);
        self.browser_processes.remove(&profile);
        self.browser_process_exit_observers.remove(&profile);
        self.exiting_browser_processes.remove(&profile);
        true
    }
}

/// What a new WebView2 controller had to share with the profile's retained
/// browser process for the profile to keep browsing.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) struct ProvenanceCheck {
    pub(super) same_process: bool,
    pub(super) observer_for_process: bool,
    pub(super) exit_unobserved: bool,
    pub(super) process_running: bool,
    pub(super) same_environment: bool,
    pub(super) version_observed: bool,
}

/// The checks that failed, for a log line a person can share: it names
/// conditions only, never a process, path or page.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn failed_provenance(check: ProvenanceCheck) -> String {
    let failed: Vec<&str> = [
        (check.same_process, "the browser process changed"),
        (
            check.observer_for_process,
            "the exit observer watches another process",
        ),
        (
            check.exit_unobserved,
            "the browser process exit was already observed",
        ),
        (
            check.process_running,
            "the browser process is no longer running",
        ),
        (check.same_environment, "the environment changed"),
        (check.version_observed, "no runtime version observer"),
    ]
    .into_iter()
    .filter_map(|(held, name)| (!held).then_some(name))
    .collect();
    if failed.is_empty() {
        "no single check failed".to_owned()
    } else {
        failed.join(", ")
    }
}

/// Marks `profile` quarantined. Only a new process can browse it again, so
/// the first time chrome is told why its tabs stopped and offered a restart.
#[cfg(target_os = "windows")]
fn quarantine(
    quarantined: &mut HashSet<ProfileId>,
    profile: ProfileId,
) -> Option<[EngineEvent; 2]> {
    quarantined.insert(profile).then_some([
        EngineEvent::RuntimeRestartRequired,
        EngineEvent::ProfileRestartRequired { profile },
    ])
}

#[cfg(test)]
mod tests;

/// Before anything that may start a browser process in `folder`: one in the
/// private generation is expected there first, so a run that ends before
/// recording it leaves the generation for a reboot. False when that browser
/// must not start. It takes the runtime alone, for callers that hold other
/// parts of the host mutably.
#[cfg(target_os = "windows")]
#[must_use]
pub(super) fn expect_private_browser(
    private_runtime: &zephium_core::webview2::RuntimeGeneration,
    folder: &std::path::Path,
) -> bool {
    if !folder.starts_with(private_runtime.root()) {
        return true;
    }
    match private_runtime.expect_browser() {
        Ok(()) => true,
        Err(error) if error.is_covered() => {
            eprintln!(
                "privacy: a private WebView2 browser starts unexpected, so its data waits for a reboot after an unclean quit: {error}"
            );
            true
        }
        Err(error) => {
            eprintln!(
                "privacy: a private WebView2 browser was not started, since its data could be cleared while it runs: {error}"
            );
            false
        }
    }
}

/// The page joined the browser its profile already had, so the one expected
/// for it never started.
#[cfg(target_os = "windows")]
pub(super) fn withdraw_private_browser(
    private_runtime: &zephium_core::webview2::RuntimeGeneration,
    folder: &std::path::Path,
) {
    if !folder.starts_with(private_runtime.root()) {
        return;
    }
    if let Err(error) = private_runtime.withdraw_browser() {
        eprintln!(
            "privacy: an expected private WebView2 browser could not be withdrawn, so its data waits for a reboot after an unclean quit: {error}"
        );
    }
}

/// Whether a profile environment's bootstrap starts a browser process: a new
/// environment always does, and so does one whose browser has exited.
#[cfg(target_os = "windows")]
pub(super) fn bootstrap_starts_browser(existing_environment: bool, browser_running: bool) -> bool {
    !existing_environment || !browser_running
}

#[cfg(windows)]
impl EngineHost {
    pub(super) fn profile_root(&self, profile: ProfileId) -> &std::path::PathBuf {
        self.shared_stores
            .get()
            .and_then(|stores| stores.root(profile))
            .unwrap_or(&self.profiles_root)
    }
}
