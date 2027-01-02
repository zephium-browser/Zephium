#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::dispatch::with_fullscreen_observation;
#[cfg(target_os = "windows")]
use super::dispatch::with_profile_exit;
use super::dispatch::{with_renderer_exit, with_source_observation, with_title_observation};
use super::permits::{
    queue_navigation_commit, queue_navigation_completion, queue_navigation_failure, EventPermit,
};
use super::profiles::bind_profile_persistence_class;
#[cfg(target_os = "windows")]
use super::profiles::MAX_NATIVE_PROFILE_PROCESS_GROUPS;
#[cfg(target_os = "macos")]
use super::profiles::{
    profile_scoped_value, profile_value_is_isolated, MAX_PROFILE_PERSISTENCE_BINDINGS,
};
use super::resources::{NativeResourceAdmissionError, NativeResourceClass};
#[cfg(not(all(unix, not(target_os = "macos"))))]
use super::Spare;
use super::{EngineHost, ObservedView};

use std::cell::Cell;
#[cfg(target_os = "windows")]
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use wry::dpi::{LogicalPosition, LogicalSize, Position, Size};
use wry::{DownloadPolicy, WebViewBuilder};

use crate::navigation_epoch::{NavigationEpochTracker, NavigationTransition};
use zephium_core::geometry::Rect;
use zephium_core::ids::ItemId;
use zephium_core::ports::engine::{
    EngineEvent, NavigationFailureReason, Partition, RunAt, UserScript, World,
};

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "windows")]
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;

// A frame can reach LaunchingExternalUriScheme without a top-level start.
// The Windows PDF viewer has only the separate, web-only link path.
#[cfg(any(windows, target_os = "macos"))]
fn app_link_target(local_pdf: bool, target: &str) -> Option<url::Url> {
    if cfg!(windows) && local_pdf {
        return None;
    }
    zephium_core::navigation::external_app_link(target)
}

fn admit_native_url_refusal(
    target: wry::NativeUrlTarget,
    clocks: &[Cell<Option<std::time::Instant>>; 2],
    now: std::time::Instant,
) -> bool {
    let last = &clocks[usize::from(target == wry::NativeUrlTarget::Subframe)];
    if last
        .get()
        .is_some_and(|at| now.saturating_duration_since(at) < std::time::Duration::from_secs(1))
    {
        return false;
    }
    last.set(Some(now));
    true
}

fn refuse_initial_navigation(permit: &EventPermit, sink: &super::Sink, id: ItemId) {
    // The terminal event retires this generation. Give the page its load
    // failure first, as for a refusal before the first navigation commits.
    permit.emit(
        sink,
        EngineEvent::NativeNavigationRefused {
            id,
            embedded: false,
        },
    );
    permit.emit(sink, EngineEvent::ViewCreationFailed { id });
}

pub(super) enum NativeViewPurpose {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    NativeTab(wry::NewWindowOpener),
    Tab,
    #[cfg(windows)]
    FirstTab(Rc<Cell<bool>>),
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    Workflow,
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    WarmSpare,
}

impl NativeViewPurpose {
    const fn resource_class(&self) -> NativeResourceClass {
        match self {
            Self::Tab => NativeResourceClass::Tab,
            #[cfg(windows)]
            Self::FirstTab(_) => NativeResourceClass::Tab,
            #[cfg(all(
                feature = "agentic-browser",
                any(target_os = "macos", target_os = "windows")
            ))]
            Self::Workflow => NativeResourceClass::Tab,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Self::NativeTab(_) => NativeResourceClass::Tab,
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            Self::WarmSpare => NativeResourceClass::WarmSpare,
        }
    }

    const fn reports_failure(&self) -> bool {
        #[cfg(windows)]
        if matches!(self, Self::FirstTab(_)) {
            return true;
        }
        matches!(self, Self::Tab)
    }
}

#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowsConstructionSettlement {
    built_view_exists: bool,
    native_cleanup_debts: usize,
    native_cleanup_overflowed: bool,
    host_cleanup_invariant_failed: bool,
    native_accounting_failed: bool,
    profile_is_quarantined: bool,
}

#[cfg(any(target_os = "windows", test))]
impl WindowsConstructionSettlement {
    /// A constructed controller is publishable only when the same native
    /// construction attempt produced no competing cleanup obligation and no
    /// host barrier became sticky while WebView2 pumped the message loop.
    const fn admits_view(self) -> bool {
        self.built_view_exists
            && self.native_cleanup_debts == 0
            && !self.native_cleanup_overflowed
            && !self.host_cleanup_invariant_failed
            && !self.native_accounting_failed
            && !self.profile_is_quarantined
    }
}

/// Hour, minute and second in UTC, to set a line beside another log.
#[cfg(windows)]
fn clock() -> String {
    let day = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_secs() % 86_400);
    format!("{:02}:{:02}:{:02}Z", day / 3600, day / 60 % 60, day % 60)
}

/// Only the first page of a run may be tried again. A later page that fails
/// says so at once.
#[cfg(windows)]
fn first_page(asked: &AtomicBool, retry: &Rc<Cell<bool>>) -> NativeViewPurpose {
    if asked.swap(true, Ordering::Relaxed) {
        NativeViewPurpose::Tab
    } else {
        NativeViewPurpose::FirstTab(retry.clone())
    }
}

#[cfg(windows)]
fn native_failure(kind: &str, step: &str, error: &wry::Error) -> bool {
    use windows::Win32::Foundation::{
        ERROR_CANCELLED, ERROR_OPERATION_ABORTED, E_ABORT, E_FAIL, E_UNEXPECTED,
    };
    let quit = crate::ViewConstruction::current().stopping();
    let wry::Error::WebView2Error(webview2_com::Error::WindowsError(error)) = error else {
        eprintln!("engine: {kind} failed step={step} quit={quit}");
        return false;
    };
    let code = error.code();
    eprintln!(
        "engine: {kind} failed step={step} quit={quit} hr={code:?} at={}",
        clock()
    );
    matches!(step, "environment" | "controller")
        && [
            E_FAIL,
            E_UNEXPECTED,
            E_ABORT,
            ERROR_CANCELLED.to_hresult(),
            ERROR_OPERATION_ABORTED.to_hresult(),
        ]
        .contains(&code)
}

#[cfg(windows)]
fn request_retry(retry: Option<&Cell<bool>>, transient: bool) -> bool {
    if let Some(retry) = retry
        && transient
        && !crate::ViewConstruction::current().stopping()
    {
        retry.set(true);
        return true;
    }
    false
}

impl EngineHost {
    #[cfg(windows)]
    fn settle_failed_start(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        error: Option<&wry::Error>,
        starting: Option<&Rc<crate::platform::imp::StartingBrowser>>,
        environment: &ICoreWebView2Environment,
        folder: &std::path::Path,
        deadline: std::time::Instant,
    ) -> Option<bool> {
        // A cancelled message pump or a pending native cleanup is not a completed refusal.
        let Some(wry::Error::WebView2Error(webview2_com::Error::WindowsError(_))) = error else {
            return None;
        };
        let fresh = starting.is_some();
        let starting = match starting {
            Some(early) => early.clone(),
            None => {
                // A cached group keeps its own proof. Check separately for a successor.
                let previous = self.environments.get(&profile)?;
                if !crate::platform::imp::same_environment(previous, environment)
                    || !self.browser_processes.get(&profile)?.has_exited()
                {
                    return None;
                }
                crate::platform::imp::StartingBrowser::new(|_| {})
            }
        };
        if starting.finish(environment, deadline) {
            self.construction_unproven.remove(&profile);
            if fresh {
                super::profiles::withdraw_private_browser(&self.private_runtime, folder);
            }
            Some(
                fresh
                    || self.settle_idle_windows_work_generation(
                        profile,
                        environment,
                        None,
                        deadline,
                    ),
            )
        } else {
            // Keep the construction marker across erasure and retry admission.
            self.failed_starts
                .insert(profile, (starting, environment.clone()));
            eprintln!(
                "engine: exit pending step=process-capture quit={}",
                crate::ViewConstruction::current().stopping()
            );
            Some(false)
        }
    }

    pub(crate) fn create_view(
        &mut self,
        id: ItemId,
        partition: Partition,
        url: &str,
        bounds: Rect,
        event_token: Arc<AtomicBool>,
    ) {
        self.create_bound_view(id, partition, url, bounds, event_token, None);
    }

    pub(crate) fn create_bound_view(
        &mut self,
        id: ItemId,
        partition: Partition,
        url: &str,
        bounds: Rect,
        event_token: Arc<AtomicBool>,
        document: Option<crate::Document>,
    ) {
        #[cfg(any(windows, target_os = "macos"))]
        if crate::ViewConstruction::current().stopping() {
            return;
        }
        if !event_token.load(Ordering::Acquire) {
            // This closure may have waited in the reentrant host queue after
            // the outer retirement check. Token state is the actual host-side
            // admission proof at physical execution time.
            return;
        }
        if crate::network::for_profile(partition.profile()).is_err()
            || self.erasure_tombstones.contains(&partition.profile())
        {
            eprintln!("privacy: rejected view creation for unavailable profile");
            self.sink
                .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
            return;
        }
        if !self.has_applied_content_policy(partition.profile()) {
            eprintln!("content blocker: rejected view creation before explicit policy application");
            self.sink
                .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
            return;
        }
        #[cfg(target_os = "windows")]
        {
            // A reentrant WebView2 close can make the process-wide cleanup
            // barrier sticky immediately before this queued create runs. Do
            // this before warm-spare adoption as well as fresh construction;
            // adoption otherwise bypasses build_view's native boundary.
            self.collect_pending_windows_cleanup_debts();
            if self.windows_view_admission_blocked(partition.profile()) {
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            }
        }
        if !bind_profile_persistence_class(&mut self.profile_persistence_classes, partition) {
            eprintln!("privacy: rejected profile persistence-class mismatch or capacity");
            self.sink
                .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
            return;
        }
        if self.views.contains_key(&id) {
            eprintln!("view-create: duplicate live tab identity");
            self.sink
                .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
            return;
        }
        let mut event_permit = EventPermit::bound(&event_token);
        event_permit.document = document;
        #[cfg(target_os = "windows")]
        let event_permit = event_permit.with_extensions(
            self.windows_extensions
                .navigation_grants(partition.profile()),
        );
        #[cfg(target_os = "macos")]
        let event_permit =
            event_permit.of_extension(zephium_core::navigation::extension_page(url).map(Arc::from));
        // Restored and explicitly opened tabs need the same live profile grant
        // as native child adoption, before either fresh or spare construction.
        if !event_permit.allows_navigation(url) {
            eprintln!("security: rejected invalid native view target");
            self.sink
                .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
            return;
        }
        // A first address the lists refuse is explained, not loaded: the view
        // is built, or a spare adopted, on a blank page, so no navigation is
        // cancelled while native construction is under way.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let url = {
            let profile = partition.profile();
            let (first, refused) = super::content_styles::first_navigation(
                self.blocker_sites.entry(profile).or_default().clone(),
                self.blocker_navigation.entry(profile).or_default().clone(),
                url,
            );
            if let Some(reason) = refused {
                self.sink.emit_for(
                    event_token.clone(),
                    EngineEvent::NavigationBlocked {
                        id,
                        url: url.to_owned(),
                        reason,
                        request: None,
                        can_continue: true,
                    },
                );
            }
            first
        };
        #[cfg(any(not(all(unix, not(target_os = "macos"))), test))]
        if let Some(mut spare) = self.spare.take_if(|s| {
            if event_permit.document.is_some() {
                return false;
            }
            #[cfg(target_os = "windows")]
            if self.chrome.places(id) {
                return false;
            }
            #[cfg(target_os = "macos")]
            if event_permit.extension().is_some() {
                return false;
            }
            s.partition == partition
        }) {
            if let Err(error) = spare
                .view
                .native_resource
                .as_mut()
                .ok_or(NativeResourceAdmissionError::AccountingInvariant)
                .and_then(|lease| lease.reclassify(NativeResourceClass::Tab))
            {
                if error == NativeResourceAdmissionError::AccountingInvariant {
                    self.native_resource_accounting_failed = true;
                }
                eprintln!("engine: rejected warm-spare resource transfer: {error:?}");
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            }
            // Update the logical id before binding. Neither this Cell write,
            // binding, nor epoch advance enters native code, so a queued
            // bootstrap callback cannot observe a half-adopted state.
            spare.id.set(id);
            if !spare.view.event_permit.bind_once(&event_token) {
                // A spare is a one-shot native generation. Rebinding it would
                // let callbacks retained by its former logical owner acquire
                // a replacement item's token.
                eprintln!("engine: rejected reuse of an already-bound spare view");
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            }
            #[cfg(target_os = "macos")]
            super::webext::bind_auth_flow_view(partition.profile(), id, &event_token, url);
            #[cfg(target_os = "macos")]
            super::webext::bind_auth_cleanup_fence(
                partition.profile(),
                id,
                &spare.view.event_permit,
                &spare.view.navigation,
            );
            let Some(epoch) = spare.view.navigation.begin(url) else {
                eprintln!("engine: could not establish adopted-view navigation epoch");
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            };
            // A spare may have completed its private about:blank bootstrap.
            // Adoption starts a fresh presentation obligation even though
            // the underlying native WebView generation is reused.
            spare.view.presentable = false;
            spare
                .view
                .presentation_permit
                .store(false, Ordering::Release);
            spare.view.presentation_announced = None;
            spare.view.title_ready = None;
            if !spare.view.event_permit.allows_navigation(url) {
                return;
            }
            #[cfg(target_os = "windows")]
            {
                // The spare took the program current when it was built.
                self.ensure_view_scriptlets(
                    partition.profile(),
                    &spare.view.view,
                    &spare.view.scriptlet,
                );
                if !spare.view.event_permit.allows_navigation(url) {
                    return;
                }
            }
            #[cfg(target_os = "macos")]
            {
                // Prepare the real viewport while still hidden, before the first
                // navigation can lay out a document in the spare's zero-sized frame.
                if let Err(error) = spare.view.set_bounds(to_wry(bounds)) {
                    spare.view.navigation.fail_synchronous(epoch);
                    eprintln!("engine: spare viewport preparation failed: {error}");
                    self.sink
                        .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                    return;
                }
                crate::platform::imp::set_warm_spare_layout(&spare.view, false);
                if !spare.view.event_permit.matches_token(&event_token) {
                    return;
                }
            }
            #[cfg(target_os = "macos")]
            self.webext
                .await_extensions(partition, &spare.view.view, &spare.view.event_permit);
            #[cfg(target_os = "macos")]
            let restored = self.restore_discarded_state(
                id,
                partition,
                url,
                &spare.view.view,
                &spare.view.event_permit,
                &spare.view.navigation,
            );
            #[cfg(not(target_os = "macos"))]
            let restored: Option<bool> = None;
            #[cfg(any(windows, target_os = "macos"))]
            if crate::ViewConstruction::current().stopping() {
                return;
            }
            if let Err(error) = match restored {
                Some(true) => Ok(()),
                #[cfg(target_os = "macos")]
                Some(false) => Err(wry::Error::NativeObjectUnavailable(
                    "native session restoration",
                )),
                _ => spare.view.load_url(url),
            } {
                spare.view.navigation.fail_synchronous(epoch);
                eprintln!("engine: spare navigation failed: {error}");
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            }
            if !spare.view.event_permit.matches_token(&event_token) {
                // Navigation may pump native callbacks. Retirement can revoke
                // the outer token while load_url is in progress.
                return;
            }
            #[cfg(target_os = "windows")]
            {
                // Navigation is another WebView2 message-loop pump. Reimport
                // any cleanup obligation it exposed before making this
                // adopted controller reachable as a live tab.
                self.collect_pending_windows_cleanup_debts();
                if self.windows_view_admission_blocked(partition.profile()) {
                    drop(spare);
                    self.collect_pending_windows_cleanup_debts();
                    self.sink
                        .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                    return;
                }
            }
            self.partitions.insert(id, partition);
            self.views.insert(id, spare.view);
            self.finish_new_view_insertion(id, &event_token);
            return;
        }
        let cell = Rc::new(Cell::new(id));
        #[cfg(target_os = "macos")]
        super::webext::bind_auth_flow_view(partition.profile(), id, &event_token, url);
        #[cfg(not(windows))]
        let built = self.build_view(
            cell,
            partition,
            url,
            bounds,
            event_permit,
            NativeViewPurpose::Tab,
        );
        #[cfg(windows)]
        static ASKED: AtomicBool = AtomicBool::new(false);
        #[cfg(windows)]
        let retry = Rc::new(Cell::new(false));
        #[cfg(windows)]
        let built = self.build_view(
            cell.clone(),
            partition,
            url,
            bounds,
            event_permit.clone(),
            if event_permit.document.is_some() {
                NativeViewPurpose::Tab
            } else {
                first_page(&ASKED, &retry)
            },
        );
        #[cfg(windows)]
        let built = if retry.get() {
            event_permit.revoke();
            if !event_token.load(Ordering::Acquire) || crate::ViewConstruction::current().stopping()
            {
                return;
            }
            if self.windows_view_admission_blocked(partition.profile()) {
                self.sink
                    .emit_for(event_token, EngineEvent::ViewCreationFailed { id });
                return;
            }
            eprintln!("engine: first page tried again at={}", clock());
            self.build_view(
                cell,
                partition,
                url,
                bounds,
                EventPermit::bound(&event_token),
                NativeViewPurpose::Tab,
            )
        } else {
            built
        };
        if let Some(view) = built {
            if !event_token.load(Ordering::Acquire)
                || !view.event_permit.matches_token(&event_token)
            {
                return;
            }
            self.partitions.insert(id, partition);
            self.views.insert(id, view);
            self.finish_new_view_insertion(id, &event_token);
        } else {
            eprintln!("view-create: native build returned no view");
        }
    }

    // Rebuilt after adoption from a page-load-finished hook, when the spawn
    // cost hides behind the page render.
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    pub(crate) fn ensure_spare(&mut self, partition: Partition) {
        if self.memory_pressure != zephium_core::ports::engine::MemoryPressure::Normal {
            return;
        }
        // Keep at most one warm renderer process. A load in another profile
        // must not destroy and rebuild an existing spare: profile activity
        // would otherwise churn processes, CPU and private working sets while
        // neither profile opens a tab. The matching profile eventually adopts
        // the spare; a later completed load can then replenish its partition.
        let profile = partition.profile();
        // Page-load completion can queue this optimization immediately before
        // the last real tab closes. Revalidate physical ownership on the host
        // thread so a late task cannot resurrect an otherwise idle native
        // process group solely to hold about:blank.
        if !self.has_live_profile_view(profile) || self.erasure_tombstones.contains(&profile) {
            return;
        }
        if !bind_profile_persistence_class(&mut self.profile_persistence_classes, partition) {
            eprintln!("privacy: rejected spare profile persistence-class mismatch or capacity");
            return;
        }
        if matches!(partition, Partition::Ephemeral(_)) || self.spare.is_some() {
            return;
        }
        if self.applied_content_policy(profile).is_none() {
            return;
        }
        let cell = Rc::new(Cell::new(ItemId::generate()));
        if let Some(view) = self.build_view(
            cell.clone(),
            partition,
            "about:blank",
            Rect::default(),
            EventPermit::inactive(),
            NativeViewPurpose::WarmSpare,
        ) {
            #[cfg(target_os = "macos")]
            crate::platform::imp::set_warm_spare_layout(&view, true);
            self.spare = Some(Spare {
                partition,
                view,
                id: cell,
            });
        }
    }

    // Linux's guarded first-map protocol belongs to a measured Stage. A warm
    // spare has no pane/stage on which to perform that offscreen map, so do not
    // create one until it has a measured, lifecycle-safe implementation.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub(crate) fn ensure_spare(&mut self, partition: Partition) {
        if !self.erasure_tombstones.contains(&partition.profile())
            && !bind_profile_persistence_class(&mut self.profile_persistence_classes, partition)
        {
            eprintln!("privacy: rejected spare profile persistence-class mismatch or capacity");
        }
    }

    pub(super) fn build_view(
        &mut self,
        id: Rc<Cell<ItemId>>,
        partition: Partition,
        url: &str,
        bounds: Rect,
        event_permit: EventPermit,
        purpose: NativeViewPurpose,
    ) -> Option<ObservedView> {
        #[cfg(any(windows, target_os = "macos"))]
        if crate::ViewConstruction::current().stopping() {
            return None;
        }
        let report_failure = purpose.reports_failure();
        #[cfg(target_os = "windows")]
        let event_permit = event_permit.with_extensions(
            self.windows_extensions
                .navigation_grants(partition.profile()),
        );
        let target_resource_class = purpose.resource_class();
        let logical_id = id.get();
        let reservation_failure_permit = event_permit.clone();
        #[cfg(target_os = "windows")]
        {
            // The Wry fallback queue must be empty at an engine construction
            // boundary. Live ObservedViews report their profile directly; any Wry
            // fallback produced inside this call therefore belongs to this exact
            // partition, including errors after controller construction.
            let stale_debts = wry::pending_webview2_cleanup_debts();
            if !stale_debts.is_empty() {
                self.fail_windows_cleanup_invariant();
                for debt in stale_debts {
                    self.retain_unattributed_windows_cleanup_debt(partition.profile(), debt);
                }
            }
            self.collect_pending_windows_cleanup_debts();
        }

        let native_resource = match self
            .native_resources
            .try_acquire(NativeResourceClass::TransientConstruction)
        {
            Ok(resource) => resource,
            Err(NativeResourceAdmissionError::AccountingInvariant) => {
                eprintln!("view-create: native reservation accounting invariant");
                self.native_resource_accounting_failed = true;
                if report_failure {
                    event_permit.emit(
                        &self.sink,
                        EngineEvent::ViewCreationFailed { id: logical_id },
                    );
                }
                return None;
            }
            Err(
                error @ (NativeResourceAdmissionError::ClassExhausted(_)
                | NativeResourceAdmissionError::GlobalExhausted),
            ) => {
                eprintln!("view-create: native reservation refused: {error:?}");
                if report_failure {
                    event_permit.emit(
                        &self.sink,
                        EngineEvent::ViewCreationFailed { id: logical_id },
                    );
                }
                return None;
            }
        };
        if self.native_resource_accounting_failed {
            eprintln!("view-create: prior resource accounting failure");
            if report_failure {
                event_permit.emit(
                    &self.sink,
                    EngineEvent::ViewCreationFailed { id: logical_id },
                );
            }
            return None;
        }
        let mut native_resource = Some(native_resource);
        let mut built = self.build_view_inner(id, partition, url, bounds, event_permit, purpose);
        #[cfg(target_os = "windows")]
        {
            let construction_debts = wry::pending_webview2_cleanup_debts();
            let construction_debt_count = construction_debts.len();
            if !construction_debts.is_empty() {
                if built.is_some() || construction_debts.len() != 1 {
                    self.fail_windows_cleanup_invariant();
                }
                for debt in construction_debts {
                    let resource = if built.is_none() {
                        native_resource.take().or_else(|| {
                            self.native_resources
                                .try_acquire(NativeResourceClass::TeardownDebt)
                                .ok()
                        })
                    } else {
                        self.native_resources
                            .try_acquire(NativeResourceClass::TeardownDebt)
                            .ok()
                    };
                    let debt = super::OwnedWindowsCleanupDebt::new(debt, resource);
                    if !debt.accounted_as_debt() {
                        self.native_resource_accounting_failed = true;
                    }
                    self.retain_windows_cleanup_debt(partition.profile(), debt);
                }
            }
            let cleanup_overflowed = wry::webview2_cleanup_overflowed();
            if cleanup_overflowed {
                self.fail_windows_cleanup_invariant();
            }
            self.collect_pending_windows_cleanup_debts();

            let settlement = WindowsConstructionSettlement {
                built_view_exists: built.is_some(),
                native_cleanup_debts: construction_debt_count,
                native_cleanup_overflowed: cleanup_overflowed,
                host_cleanup_invariant_failed: self.windows_cleanup_invariant_failed,
                native_accounting_failed: self.native_resource_accounting_failed
                    || !self.native_resources.is_healthy(),
                profile_is_quarantined: self.windows_view_admission_blocked(partition.profile()),
            };
            if built.is_some() && !settlement.admits_view() {
                if let Some(view) = built.as_mut() {
                    // This exact transient lease already accounts for the
                    // locally constructed controller. Give it to the view
                    // before dropping so a failed close transfers the same
                    // ownership into teardown debt instead of releasing the
                    // slot around a possibly-live native object.
                    view.native_resource = native_resource.take();
                }
                drop(built.take());
                // ObservedView::drop can enqueue a new exact close debt.
                // Import it before returning so provenance remains attached
                // to this profile and the sticky barriers are visible now.
                self.collect_pending_windows_cleanup_debts();
                if report_failure {
                    reservation_failure_permit.emit(
                        &self.sink,
                        EngineEvent::ViewCreationFailed { id: logical_id },
                    );
                }
                return None;
            }
        }
        if built.is_some() {
            let Some(resource) = native_resource.as_mut() else {
                self.native_resource_accounting_failed = true;
                if report_failure {
                    reservation_failure_permit.emit(
                        &self.sink,
                        EngineEvent::ViewCreationFailed { id: logical_id },
                    );
                }
                return None;
            };
            if let Err(error) = resource.reclassify(target_resource_class) {
                if error == NativeResourceAdmissionError::AccountingInvariant {
                    self.native_resource_accounting_failed = true;
                }
                eprintln!("engine: rejected constructed native-resource transfer: {error:?}");
                if let Some(view) = built.as_mut() {
                    // The native object already exists. Hand it the unchanged
                    // construction lease before dropping it so a failed
                    // WebView2 close can transfer that exact ownership to a
                    // teardown debt instead of releasing capacity early.
                    view.native_resource = native_resource.take();
                }
                if report_failure {
                    reservation_failure_permit.emit(
                        &self.sink,
                        EngineEvent::ViewCreationFailed { id: logical_id },
                    );
                }
                return None;
            }
            if let Some(view) = built.as_mut() {
                view.native_resource = native_resource.take();
            }
        }
        built
    }

    #[cfg(target_os = "windows")]
    fn retain_unattributed_windows_cleanup_debt(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        debt: wry::WebView2CleanupDebt,
    ) {
        let resource = self
            .native_resources
            .try_acquire(NativeResourceClass::TeardownDebt)
            .ok();
        let debt = super::OwnedWindowsCleanupDebt::new(debt, resource);
        if !debt.accounted_as_debt() {
            self.native_resource_accounting_failed = true;
        }
        self.retain_windows_cleanup_debt(profile, debt);
    }

    #[cfg(target_os = "windows")]
    pub(super) fn windows_view_admission_blocked(
        &self,
        profile: zephium_core::ids::ProfileId,
    ) -> bool {
        crate::ViewConstruction::current().stopping()
            || self.exiting_browser_processes.contains(&profile)
            || self.unverifiable_browser_processes.contains(&profile)
            || self.construction_unproven.contains(&profile)
            || self.windows_cleanup_debts.contains_key(&profile)
            || self.windows_cleanup_invariant_failed
            || self.native_resource_accounting_failed
            || !self.native_resources.is_healthy()
    }

    fn build_view_inner(
        &mut self,
        id: Rc<Cell<ItemId>>,
        partition: Partition,
        url: &str,
        bounds: Rect,
        event_permit: EventPermit,
        purpose: NativeViewPurpose,
    ) -> Option<ObservedView> {
        let report_failure = purpose.reports_failure();
        #[cfg(all(
            feature = "agentic-browser",
            any(target_os = "macos", target_os = "windows")
        ))]
        let workflow = matches!(purpose, NativeViewPurpose::Workflow);
        #[cfg(not(all(
            feature = "agentic-browser",
            any(target_os = "macos", target_os = "windows")
        )))]
        let workflow = false;
        #[cfg(feature = "agentic-browser")]
        let public_card =
            matches!(partition,Partition::Ephemeral(id) if self.public_cards.contains(&id));
        #[cfg(not(feature = "agentic-browser"))]
        let public_card = false;
        let local_pdf = event_permit.document.is_some();
        // What lies in a folder is shown there and goes nowhere else.
        let local: Option<Rc<str>> = crate::Local::of(url).map(Into::into);
        let is_local = local.is_some();
        let public_target = move |target: &str| {
            if local_pdf {
                return crate::document::observed(target);
            }
            if let Some(local) = &local {
                return target == "about:blank" || target.starts_with(&**local);
            }
            #[cfg(feature = "agentic-browser")]
            if public_card {
                #[cfg(debug_assertions)]
                if crate::page_reader::CAMERA_REPLAY.get().is_some() {
                    return crate::page_reader::camera_page(target) || target == "about:blank";
                }
                return target == "about:blank" || crate::page_reader::public_target(target);
            }
            let _ = target;
            true
        };
        if !public_target(url) {
            refuse_initial_navigation(&event_permit, &self.sink, id.get());
            return None;
        }
        #[cfg(target_os = "macos")]
        let regular_tab = matches!(purpose, NativeViewPurpose::Tab);
        #[cfg(windows)]
        let retry = match &purpose {
            NativeViewPurpose::FirstTab(retry) => Some(retry.clone()),
            _ => None,
        };
        let popup_opener = match purpose {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            NativeViewPurpose::NativeTab(opener) => Some(opener),
            _ => None::<wry::NewWindowOpener>,
        };
        let native_popup = popup_opener.is_some();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let initial_download = Rc::new(Cell::new(native_popup));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let initial_download_deadline =
            std::time::Instant::now() + std::time::Duration::from_secs(30);
        #[cfg(target_os = "macos")]
        let initial_download_window = popup_opener
            .as_ref()
            .and_then(|opener| crate::platform::imp::home_window(&opener.webview));
        // A download a new tab starts before showing anything is asked about
        // on the tab that opened it.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let opener_download_ask = if native_popup {
            self.native_tab_download_ask.take()
        } else {
            None
        };
        if crate::network::for_profile(partition.profile()).is_err()
            || self.erasure_tombstones.contains(&partition.profile())
        {
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        let Some(content_policy) = self.applied_content_policy(partition.profile()) else {
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        if self
            .linux_unverifiable_data_managers
            .contains(&partition.profile())
        {
            // Sticky native-storage debt is a construction barrier as well as
            // a deletion barrier. Repeated retries must not accumulate one
            // inaccessible manager per failed or malformed WebView.
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        #[cfg(target_os = "windows")]
        if self.windows_view_admission_blocked(partition.profile()) {
            // A ProcessFailed callback is not the process-group release
            // barrier. Do not bind a replacement controller until the
            // Environment5 event retires the exact previous PID.
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        #[cfg(target_os = "windows")]
        if !self.windows_profile_process_group_capacity_allows(partition.profile()) {
            eprintln!(
                "engine: WebView2 native profile process-group ceiling ({MAX_NATIVE_PROFILE_PROCESS_GROUPS}) reached"
            );
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        if !bind_profile_persistence_class(&mut self.profile_persistence_classes, partition) {
            eprintln!("privacy: rejected profile persistence-class mismatch or capacity");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        let title_permit = event_permit.clone();
        let site_preferences = self
            .blocker_sites
            .entry(partition.profile())
            .or_default()
            .clone();
        let navigation = self
            .blocker_navigation
            .entry(partition.profile())
            .or_default()
            .clone();
        let site_scope =
            super::content_styles::ViewSiteScope::new(site_preferences, navigation, url);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let popup_policy = Rc::new(super::popup_sites::ViewPopupPolicy::new(
            self.popup_sites_for(partition.profile()),
        ));
        let replay_safety = Rc::new(super::discard::ReplaySafety::new(
            !report_failure && !native_popup,
            !native_popup,
        ));
        if let Some(counter) = self.blocker_statistics.get(&partition.profile()) {
            site_scope.pause.set_statistics(counter.clone());
        } else if !matches!(partition, Partition::Ephemeral(_)) {
            site_scope.count_locally();
        }
        {
            let (sink, permit, id) = (self.sink.clone(), event_permit.clone(), id.clone());
            site_scope.protection.on_change(move |report| {
                permit.emit(
                    &sink,
                    EngineEvent::ContentProtectionChanged {
                        id: id.get(),
                        degraded: report.degraded,
                        stranded_filters: u32::try_from(report.stranded_filters)
                            .unwrap_or(u32::MAX),
                    },
                );
            });
        }
        let load_site_scope = site_scope.clone();
        #[cfg(target_os = "windows")]
        let navigation_site_scope = site_scope.clone();
        let navigation = NavigationEpochTracker::new();
        #[cfg(all(
            feature = "agentic-browser",
            any(target_os = "macos", target_os = "windows")
        ))]
        let page_reader: super::page_reader::ReaderSlot = Rc::default();
        #[cfg(all(
            feature = "agentic-browser",
            any(target_os = "macos", target_os = "windows")
        ))]
        let load_reader = Rc::downgrade(&page_reader);
        #[cfg(target_os = "macos")]
        super::webext::bind_auth_cleanup_fence(
            partition.profile(),
            id.get(),
            &event_permit,
            &navigation,
        );
        let title_navigation = navigation.clone();
        let on_load = self.sink.clone();
        let load_permit = event_permit.clone();
        let load_navigation = navigation.clone();
        #[cfg(target_os = "macos")]
        let page_permission_pending = self.page_permissions.pending_presence();
        #[cfg(target_os = "macos")]
        let load_page_permission_pending = page_permission_pending.clone();
        let presentation_permit = Arc::new(AtomicBool::new(false));
        let tracks = Rc::new(super::capture::Tracks::default());
        let panels = self.panels.clone().map(|handler| super::panels::Panels {
            item: id.clone(),
            permit: event_permit.clone(),
            navigation: navigation.clone(),
            visible: presentation_permit.clone(),
            handler,
        });
        #[cfg(target_os = "macos")]
        let file_uploads = super::file_uploads::FileUploadBroker::new(
            event_permit.clone(),
            navigation.clone(),
            presentation_permit.clone(),
        );
        #[cfg(target_os = "macos")]
        let load_file_uploads = Rc::downgrade(&file_uploads);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let http_auth = super::http_auth::HttpAuthBroker::new(
            id.clone(),
            event_permit.clone(),
            self.sink.clone(),
        );
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let load_http_auth = Rc::downgrade(&http_auth);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let certificates = Rc::new(super::certificates::CertificateWatch::default());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let load_certificates = Rc::downgrade(&certificates);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let certificate_exceptions = self.certificate_exceptions_for(partition.profile());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let download_surface_intent = Arc::new(AtomicBool::new(false));
        let guard_presentation_permit = presentation_permit.clone();
        let load_presentation_permit = presentation_permit.clone();
        let crash_permit = event_permit.clone();
        let crash_id = id.clone();
        let navigation_permit = event_permit.clone();
        let policy_navigation = navigation.clone();
        #[cfg(target_os = "macos")]
        let (frame_permit, frame_navigation) = (event_permit.clone(), navigation.clone());
        // A page's link for another application never loads; it becomes a
        // request the person answers in chrome. One per second per view, so
        // a page cannot flood it.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let page_asked = Rc::new(std::cell::RefCell::new(
            std::collections::HashSet::<String>::new(),
        ));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let app_link = {
            let permit = event_permit.clone();
            let sink = self.sink.clone();
            let item = id.clone();
            let last = Cell::new(None::<std::time::Instant>);
            let page_asked = page_asked.clone();
            let app_link_navigation = navigation.clone();
            Rc::new(
                move |target: &str,
                      user_gesture: bool,
                      initiator: zephium_core::navigation::AppLinkSource|
                      -> bool {
                    use zephium_core::navigation::{app_link_outcome, AppLinkOutcome};
                    let Some(link) = app_link_target(local_pdf, target) else {
                        return false;
                    };
                    let committed = committed_origin(&app_link_navigation);
                    let Some(initiator) =
                        heard_app_link_source(initiator, committed.as_ref(), user_gesture)
                    else {
                        return true;
                    };
                    // A page acting alone is heard once per kind of link until
                    // the person follows one themselves; checked before the app
                    // lookup so a looping script costs nothing.
                    if user_gesture {
                        page_asked.borrow_mut().clear();
                    } else if !page_asked.borrow_mut().insert(link.scheme().to_owned()) {
                        return true;
                    }
                    let app = crate::platform::imp::external_app_name(target);
                    if app_link_outcome(app.is_some(), user_gesture) == AppLinkOutcome::Silent {
                        return true;
                    }
                    let now = std::time::Instant::now();
                    if last.get().is_none_or(|old| {
                        now.duration_since(old) >= std::time::Duration::from_secs(1)
                    }) {
                        last.set(Some(now));
                        permit.emit(
                            &sink,
                            EngineEvent::ExternalAppRequested {
                                id: item.get(),
                                url: target.to_owned(),
                                app,
                                user_gesture,
                                initiator,
                            },
                        );
                    }
                    true
                },
            )
        };
        // A page the lists refuse is named for chrome to explain; a refused
        // frame is only cancelled.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let navigation_refused: Rc<super::content_styles::NavigationJudge> = {
            let scope = site_scope.clone();
            let permit = event_permit.clone();
            let sink = self.sink.clone();
            let item = id.clone();
            let refused_navigation = navigation.clone();
            Rc::new(move |target: &str, frame: bool| {
                let Some(reason) = scope.blocks_navigation(target, frame) else {
                    return false;
                };
                if !frame {
                    permit.emit(
                        &sink,
                        EngineEvent::NavigationBlocked {
                            id: item.get(),
                            url: target.to_owned(),
                            reason,
                            request: refused_navigation.refused_request(target),
                            can_continue: true,
                        },
                    );
                }
                true
            })
        };
        #[cfg(target_os = "windows")]
        let top_refused = navigation_refused.clone();
        let focus_shuts = {
            let gate = self.focus_gate.clone();
            let focus_profile = partition.profile();
            let permit = event_permit.clone();
            let sink = self.sink.clone();
            let item = id.clone();
            move |target: &str| {
                let shut = super::focus::focus_shuts(&gate, focus_profile, target);
                if shut {
                    permit.emit(
                        &sink,
                        EngineEvent::FocusBlocked {
                            id: item.get(),
                            url: target.to_owned(),
                        },
                    );
                }
                shut
            }
        };
        let (title_id, load_id) = (id.clone(), id.clone());
        // An extension's own page is no site: nothing of ours runs in it.
        #[cfg(target_os = "macos")]
        let extension = event_permit.extension().cloned();
        #[cfg(target_os = "macos")]
        let page_of_site = extension.is_none();
        #[cfg(not(target_os = "macos"))]
        let page_of_site = true;
        let scripts = if page_of_site {
            self.scripts_for(partition)
        } else {
            Vec::new()
        };
        #[cfg(target_os = "windows")]
        let mut cached_environment = self.environments.get(&partition.profile()).cloned();
        #[cfg(target_os = "windows")]
        let construction_environment: Rc<RefCell<Option<ICoreWebView2Environment>>> =
            Rc::new(RefCell::new(None));
        #[cfg(target_os = "windows")]
        let construction_environment_capture_failed = Rc::new(Cell::new(false));

        // A profile owns its network/storage context. This is both the cookie
        // boundary and (on Windows) the WebView2 process-group boundary. The
        // audited Wry patch permits Linux incognito views to share only an
        // explicitly ephemeral supplied context, bounding native managers and
        // giving one private profile coherent in-memory cookie/storage state.
        #[cfg(all(unix, not(target_os = "macos")))]
        let mut pending_web_context: Option<wry::WebContext> = None;
        #[cfg(all(unix, not(target_os = "macos")))]
        let (builder, expected_website_data_directory, untracked_manager_on_build_failure) = {
            let profile = partition.profile();
            let expected_directory = match partition {
                Partition::Ephemeral(_) => None,
                Partition::Default(_) | Partition::Persistent(_) => {
                    match crate::erasure::prepare_profile_directory(&self.profiles_root, profile) {
                        Ok(path) => Some(path),
                        Err(error) => {
                            eprintln!("engine: cannot secure profile data directory: {error}");
                            if report_failure {
                                event_permit.emit(
                                    &self.sink,
                                    EngineEvent::ViewCreationFailed { id: id.get() },
                                );
                            }
                            return None;
                        }
                    }
                }
            };
            // Do not commit a newly-created Wry context to the host map before
            // a native view exposes its exact manager. Wry has no public
            // context->manager accessor; retaining an opaque context after
            // build failure would otherwise let a later empty retry fabricate
            // Verified.
            let context_is_new = !self.web_contexts.contains_key(&profile);
            let builder = if context_is_new {
                let context = match match partition {
                    Partition::Ephemeral(_) => wry::WebContext::new_ephemeral(),
                    Partition::Default(_) | Partition::Persistent(_) => {
                        wry::WebContext::try_new(expected_directory.clone())
                    }
                } {
                    Ok(context) => context,
                    Err(error) => {
                        self.linux_unverifiable_data_managers.insert(profile);
                        eprintln!("security: required WebKitGTK context policy failed: {error}");
                        if report_failure {
                            event_permit
                                .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                        }
                        return None;
                    }
                };
                pending_web_context = Some(context);
                let Some(context) = pending_web_context.as_mut() else {
                    self.linux_unverifiable_data_managers.insert(profile);
                    return None;
                };
                WebViewBuilder::new_with_web_context(context)
            } else {
                let Some(context) = self.web_contexts.get_mut(&profile) else {
                    self.linux_unverifiable_data_managers.insert(profile);
                    return None;
                };
                WebViewBuilder::new_with_web_context(context)
            };
            (builder, expected_directory, context_is_new)
        };
        #[cfg(target_os = "windows")]
        let in_private = !crate::store_allows_extensions(partition);
        #[cfg(target_os = "windows")]
        let mut extension_startup = None;
        #[cfg(target_os = "windows")]
        let mut environment_bootstrap = None;
        #[cfg(target_os = "windows")]
        let mut joinable_browser = None;
        #[cfg(target_os = "windows")]
        let (builder, expected_user_data_folder) = {
            let profile = partition.profile();
            let root = match partition {
                Partition::Ephemeral(_) => self.private_runtime.root(),
                _ => self.profile_root(profile),
            };
            let path = match crate::erasure::prepare_profile_directory(root, profile) {
                Ok(path) => path,
                Err(error) => {
                    eprintln!("engine: cannot secure profile data directory: {error}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            };
            if !in_private {
                match self.ensure_windows_profile_environment_at_path(
                    profile,
                    std::time::Instant::now() + std::time::Duration::from_secs(5),
                    path.clone(),
                    true,
                ) {
                    Ok(bootstrap) => environment_bootstrap = bootstrap,
                    Err(error) => {
                        if request_retry(
                            retry.as_deref(),
                            error == WindowsProfileEnvironmentFailure::Retryable,
                        ) {
                            return None;
                        }
                        eprintln!("extensions: profile startup refused: {error:?}");
                        if report_failure {
                            event_permit
                                .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                        }
                        return None;
                    }
                }
                extension_startup = self.windows_extension_startup(profile, &path).ok();
                extension_startup.as_ref()?;
                cached_environment = self.environments.get(&profile).cloned();
            }
            let api_path = match crate::platform::windows::webview2_user_data_path(&path) {
                Ok(api_path) => api_path,
                Err(error) => {
                    eprintln!("engine: native user-data path projection refused: {error}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            };
            // With its last page closed a profile's browser may be ending, so
            // this page may start another one or still join it.
            if cached_environment.is_some() && !self.windows_profile_has_views(profile) {
                joinable_browser = self
                    .browser_process_exit_observers
                    .get(&profile)
                    .map(|observer| observer.generation());
            }
            if (cached_environment.is_none() || joinable_browser.is_some())
                && !super::profiles::expect_private_browser(&self.private_runtime, &path)
            {
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let builder = WebViewBuilder::new_with_web_context(
                self.web_contexts
                    .entry(profile)
                    .or_insert_with(|| wry::WebContext::new(Some(api_path))),
            );
            (builder, path)
        };
        #[cfg(target_os = "macos")]
        let (builder, expected_ephemeral_data_store) = {
            let builder = WebViewBuilder::new();
            match partition {
                Partition::Ephemeral(profile) => {
                    if self.macos_ephemeral_data_stores.len() >= MAX_PROFILE_PERSISTENCE_BINDINGS
                        && !self.macos_ephemeral_data_stores.contains_key(&profile)
                    {
                        eprintln!("privacy: macOS private data-store capacity exceeded");
                        if report_failure {
                            event_permit
                                .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                        }
                        return None;
                    }
                    let store = match profile_scoped_value(
                        &mut self.macos_ephemeral_data_stores,
                        profile,
                        crate::platform::imp::new_ephemeral_data_store,
                    ) {
                        Ok(store) => store,
                        Err(error) => {
                            eprintln!(
                                "privacy: cannot allocate private WKWebsiteDataStore: {error}"
                            );
                            if report_failure {
                                event_permit.emit(
                                    &self.sink,
                                    EngineEvent::ViewCreationFailed { id: id.get() },
                                );
                            }
                            return None;
                        }
                    };
                    if !profile_value_is_isolated(
                        &self.macos_ephemeral_data_stores,
                        profile,
                        &store,
                        |left, right| Retained::as_ptr(left) == Retained::as_ptr(right),
                    ) {
                        // Do not permit an unexpected framework singleton to
                        // collapse two private profiles into one cookie jar.
                        // The other profile still owns the shared native
                        // handle, so removing this duplicate map entry loses no
                        // erasure obligation.
                        self.macos_ephemeral_data_stores.remove(&profile);
                        eprintln!("privacy: WKWebsiteDataStore crossed private profiles");
                        if report_failure {
                            event_permit
                                .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                        }
                        return None;
                    }
                    let configuration =
                        match crate::platform::imp::new_configuration_with_data_store(
                            &store,
                            Some(profile),
                        ) {
                            Ok(configuration) => configuration,
                            Err(error) => {
                                // Keep the newly-created store in the host map.
                                // It is now a native privacy obligation even
                                // though no view was successfully constructed.
                                eprintln!("privacy: cannot configure private WKWebView: {error}");
                                if report_failure {
                                    event_permit.emit(
                                        &self.sink,
                                        EngineEvent::ViewCreationFailed { id: id.get() },
                                    );
                                }
                                return None;
                            }
                        };
                    if local_pdf {
                        crate::platform::imp::document::install(&configuration);
                    } else if crate::store_allows_extensions(partition) {
                        self.webext.attach_check(profile, &store, &configuration)?;
                    } else {
                        self.scriptlets.attach_private(profile, &configuration);
                    }
                    self.refresh_profile_scriptlets(profile);
                    use wry::WebViewBuilderExtMacos;
                    (
                        builder.with_webview_configuration(configuration),
                        Some(store),
                    )
                }
                Partition::Default(profile) | Partition::Persistent(profile) => {
                    use wry::WebViewBuilderExtMacos;
                    let configuration = self.webext.configuration(profile, &self.sink);
                    self.refresh_profile_scriptlets(profile);
                    if crate::platform::imp::proxy::apply(
                        &configuration,
                        crate::network::for_profile(profile).ok()?.as_ref(),
                    )
                    .is_err()
                    {
                        eprintln!("network: the proxy could not be applied; no view was made");
                        if report_failure {
                            event_permit
                                .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                        }
                        return None;
                    }
                    (builder.with_webview_configuration(configuration), None)
                }
            }
        };

        // Website backgrounds remain native. Exact URL acknowledgement gates
        // reveal; macOS briefly covers the attributed page until its first frame.
        #[cfg(target_os = "macos")]
        let builder = if let Some(opener) = popup_opener.as_ref() {
            use wry::WebViewBuilderExtMacos;
            let config = opener.target_configuration.clone();
            let mtm = objc2_foundation::MainThreadMarker::new()?;
            unsafe {
                config.setUserContentController(&objc2_web_kit::WKUserContentController::new(mtm));
            }
            builder.with_webview_configuration(config)
        } else if let Some(extension) = &extension {
            use wry::WebViewBuilderExtMacos;
            let configuration = self
                .webext
                .page_configuration(partition.profile(), extension)
                .filter(|_| crate::store_allows_extensions(partition))
                .filter(|configuration| {
                    matches!(partition, Partition::Ephemeral(_))
                        || crate::network::for_profile(partition.profile()).is_ok_and(|route| {
                            crate::platform::imp::proxy::apply(configuration, route.as_ref())
                                .is_ok()
                        })
                });
            let Some(configuration) = configuration else {
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            };
            builder.with_webview_configuration(configuration)
        } else {
            builder
        };
        #[cfg(target_os = "windows")]
        let builder = if let Some(opener) = popup_opener.as_ref() {
            use wry::WebViewBuilderExtWindows;
            builder.with_environment(opener.environment.clone())
        } else {
            builder
        };

        #[cfg(target_os = "windows")]
        let permission_presentation = presentation_permit.clone();
        #[cfg(target_os = "windows")]
        let permission_source = event_permit.clone();
        #[cfg(windows)]
        let card_location = panels.is_some() && !public_card && !workflow;
        #[cfg(windows)]
        let notice_installed = std::rc::Rc::new(std::cell::Cell::new(false));
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let voice_check = std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("voice");
        #[cfg(target_os = "windows")]
        let navigation_app_link = app_link.clone();
        let may_show = public_target.clone();
        let mut builder = builder
            .with_bounds(to_wry(bounds))
            // Construction itself may enter a native message loop. On
            // WKWebView/WebView2 start hidden so their default white backing
            // store cannot paint before the host installs the view in its
            // presentation-gated stage. Linux retains a visible intent, but
            // the guarded Wry adapter keeps the GTK child unmapped until its
            // Stage performs the validated offscreen first map.
            .with_visible(cfg!(all(unix, not(target_os = "macos"))))
            // Native construction must never steal keyboard focus from the
            // privileged chrome. This is especially important for hidden
            // WebView2 warm spares; focus is granted only by explicit user
            // interaction with a presented content view.
            .with_focused(false)
            // Pages a person reads can be inspected, as in any browser; the
            // privileged chrome and agent views never can.
            .with_devtools(true)
            .with_autoplay(false)
            // A tab a person reads may take the screen for its video, as in
            // any browser; the host observes every transition and the shell
            // exits it whenever the tab stops being the one on screen. Other
            // views (extensions, agents, Work) keep it off per view: Cargo
            // feature unification makes compile-time support no page grant.
            .with_fullscreen_enabled(true)
            // A playing video may float above other apps; pages that play
            // are not suspended, so it keeps going while its tab sleeps.
            .with_picture_in_picture_enabled(true)
            // Two-finger swipes move through history, as in Safari.
            .with_back_forward_navigation_gestures(true)
            // WebView2 otherwise enables its address/contact suggestions by
            // default. Raw content should not silently inherit ambient form
            // data before Zephium has an explicit, profile-scoped autofill
            // policy. Wry currently ignores this setting on WebKit platforms.
            .with_general_autofill_enabled(false)
            .with_navigation_handler(move |target| {
                if !may_show(&target)
                    || (workflow && !zephium_core::navigation::is_allowed_str(&target))
                {
                    return false;
                }
                // WebKitGTK asks here for every frame, WebView2 only for the
                // top (its frames count in FrameNavigationStarting); macOS
                // asks the Apple handler below instead.
                zephium_core::blocker::PageActivity::shared().note_navigation();
                let admitted = navigation_permit.allows_navigation(&target)
                    && policy_navigation.admits_target(&target);
                // WebView2 may ask here before LaunchingExternalUriScheme; the
                // shared one-per-second limit keeps that to one request.
                #[cfg(target_os = "windows")]
                if !admitted && !local_pdf {
                    navigation_app_link(
                        &target,
                        false,
                        zephium_core::navigation::AppLinkSource::Page,
                    );
                }
                // WebView2 asks only about top-level loads here; WebKit asks
                // about frames too, so focus is checked for it below, where
                // the main frame is known.
                #[cfg(target_os = "windows")]
                if admitted && focus_shuts(target.as_str()) {
                    return false;
                }
                #[cfg(target_os = "windows")]
                if admitted && top_refused(target.as_str(), false) {
                    return false;
                }
                #[cfg(target_os = "windows")]
                if admitted {
                    navigation_site_scope.navigating(&target);
                }
                admitted
            })
            // Raw content starts with no device or ambient capabilities. On
            // Windows, a foreground tab's requests go to WebView2's own
            // origin-labelled prompt unless the card handles it below.
            // macOS replaces this handler with the browser-owned broker.
            .with_permission_handler(move |kind| {
                #[cfg(all(debug_assertions, feature = "check-app"))]
                if voice_check {
                    println!("FAIL voice page permission requested");
                    return wry::PermissionResponse::Deny;
                }
                #[cfg(windows)]
                let permission_window =
                    super::dispatch::permission_window(&permission_source).unwrap_or_default();
                #[cfg(target_os = "windows")]
                if matches!(
                    kind,
                    wry::PermissionKind::Notifications
                        | wry::PermissionKind::Camera
                        | wry::PermissionKind::Microphone
                ) || (card_location && matches!(kind, wry::PermissionKind::Geolocation))
                    || matches!(partition, Partition::Ephemeral(_))
                    || !permission_presentation.load(Ordering::Acquire)
                    || !crate::platform::imp::permission_window_is_foreground(permission_window)
                {
                    return wry::PermissionResponse::Deny;
                }
                raw_content_permission(kind)
            })
            // This is a construction-time native policy, not a callback that
            // first materializes attacker-controlled URL/path metadata. Wry
            // installs the cancel handler before initial navigation on every
            // shipped desktop engine, and denial dominates callback settings.
            .with_download_policy(DownloadPolicy::DenyWithoutMetadata)
            // Browser chrome is the only authority for logical tab closure;
            // DOM close requests must not destroy a native child behind the
            // host's view/controller accounting.
            .with_page_close_policy(wry::PageClosePolicy::Ignore)
            // Wry hides at the native commit boundary before invoking the
            // identity callback. Host/stage readiness then remains the only
            // path that can reveal the exact URL-acknowledged document.
            .with_navigation_presentation_guard(move || {
                guard_presentation_permit.store(false, Ordering::Release);
            })
            .with_document_title_changed_handler(move |_title| {
                // Title callbacks carry no navigation identifier. Do not let
                // an inactive spare, transitional document, or callback
                // queued by the prior document publish directly into chrome.
                if let Some(epoch) = title_navigation.current_committed()
                    && title_navigation.is_current(epoch)
                {
                    let id = title_id.get();
                    let queued_permit = title_permit.clone();
                    let queued_navigation = title_navigation.clone();
                    with_title_observation(id, move |host| {
                        host.emit_title_observation(id, &queued_permit, &queued_navigation, epoch);
                    });
                }
            });

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let native_url_refusal_clock = Rc::new([Cell::new(None), Cell::new(None)]);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let refused_permit = event_permit.clone();
            let refused_id = id.clone();
            let refused_sink = self.sink.clone();
            let last_refusal = native_url_refusal_clock.clone();
            builder = builder.with_native_url_refused_handler(move |target| {
                if !admit_native_url_refusal(target, &last_refusal, std::time::Instant::now()) {
                    return;
                }
                match target {
                    wry::NativeUrlTarget::MainFrame => refused_permit.emit(
                        &refused_sink,
                        EngineEvent::NativeNavigationRefused {
                            id: refused_id.get(),
                            embedded: false,
                        },
                    ),
                    wry::NativeUrlTarget::NewWindow => refused_permit.emit(
                        &refused_sink,
                        EngineEvent::PageOpenBlocked {
                            id: refused_id.get(),
                            url: None,
                        },
                    ),
                    // A failed child frame must not replace the whole tab's
                    // failure state or be presented as a blocked popup.
                    wry::NativeUrlTarget::Subframe => refused_permit.emit(
                        &refused_sink,
                        EngineEvent::NativeNavigationRefused {
                            id: refused_id.get(),
                            embedded: true,
                        },
                    ),
                }
            });
        }

        // WebKit consults this in place of the plain handler above and says
        // which frame is loading, so focus shuts only top-level documents.
        #[cfg(target_os = "macos")]
        {
            let replay = replay_safety.clone();
            #[cfg(feature = "agentic-browser")]
            let action_reader = Rc::downgrade(&page_reader);
            let auth_tab = id.clone();
            let action_app_link = app_link.clone();
            let action_refused = navigation_refused.clone();
            let beside = extension.clone();
            let link_sink = self.sink.clone();
            let link_visible = presentation_permit.clone();
            builder = builder.with_apple_navigation_action_handler(move |target, action| {
                if local_pdf && !frame_permit.allows_navigation(&target) {
                    if action.target_is_main_frame == Some(true)
                        && matches!(
                            action.navigation_type,
                            wry::AppleNavigationType::LinkActivated
                        )
                        && link_visible.load(Ordering::Acquire)
                        && let Some(url) = zephium_core::navigation::external_target(&target)
                    {
                        frame_permit.emit(
                            &link_sink,
                            EngineEvent::NewWindowRequested {
                                id: auth_tab.get(),
                                url: url.into(),
                            },
                        );
                    }
                    return false;
                }

                if action.target_is_main_frame == Some(true) && !frame_permit.is_home_of(&target) {
                    if let Some(extension) = &beside
                        && frame_permit.active_token().is_some()
                    {
                        open_beside(partition.profile(), extension.clone(), target);
                    }
                    return false;
                }
                if action.target_is_main_frame != Some(false)
                    && (!public_target(&target)
                        || (workflow && !zephium_core::navigation::is_allowed_str(&target)))
                {
                    return false;
                }
                // Wry calls only this handler when it is set, for every frame.
                zephium_core::blocker::PageActivity::shared().note_navigation();
                // A page's own srcdoc, data: and blob: frames (challenge and
                // payment widgets, editors) load under WebKit's origin rules;
                // browser policy governs what a tab itself may show.
                if action.target_is_main_frame == Some(false)
                    && zephium_core::navigation::is_subframe_document(&target)
                {
                    return frame_permit.allows_navigation("about:blank")
                        && frame_navigation.admits_target("about:blank");
                }
                let admitted = frame_permit.allows_navigation(&target)
                    && frame_navigation.admits_target(&target);
                let gesture = matches!(
                    action.navigation_type,
                    wry::AppleNavigationType::LinkActivated
                );
                if !admitted {
                    let handled = match apple_app_link_source(action.source.as_ref()) {
                        Some(initiator) => action_app_link(&target, gesture, initiator),
                        // A frame whose site cannot be named never opens an
                        // application, so no site's answer stands in for it.
                        None => zephium_core::navigation::external_app_link(&target).is_some(),
                    };
                    if handled {
                        return false;
                    }
                }
                if admitted
                    && super::webext::intercept_auth_redirect(
                        partition.profile(),
                        auth_tab.get(),
                        &frame_permit,
                        &frame_navigation,
                        action.target_is_main_frame,
                        &target,
                    )
                {
                    return false;
                }
                if admitted {
                    super::webext::note_auth_native_navigation(&frame_navigation, action.clone());
                }
                if admitted && action.target_is_main_frame == Some(true) && focus_shuts(&target) {
                    return false;
                }
                // A new-window action (no target frame) is judged by the tab it
                // opens, which shows the explanation; the opener stays as it is.
                if admitted
                    && action.target_is_main_frame.is_some()
                    && action_refused(&target, action.target_is_main_frame == Some(false))
                {
                    return false;
                }
                #[cfg(feature = "agentic-browser")]
                if admitted && action.target_is_main_frame == Some(true) {
                    super::page_reader::back_forward(
                        &action_reader,
                        action.navigation_type == wry::AppleNavigationType::BackForward,
                    );
                }
                if admitted {
                    replay.observe(&target, action.clone());
                    if action.navigation_type == wry::AppleNavigationType::BackForward
                        && action.target_is_main_frame == Some(true)
                        && frame_navigation.current_committed().is_some()
                    {
                        crate::haptic(crate::Haptic::Level);
                    }
                }
                admitted
            });
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        let _ = focus_shuts;

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if native_popup || !page_of_site || cfg!(target_os = "windows") {
                let closing_item = id.clone();
                let closing_permit = event_permit.clone();
                let closing_sink = self.sink.clone();
                #[cfg(target_os = "windows")]
                let closing_navigation = navigation.clone();
                builder = builder.with_page_close_handler(move || {
                    #[cfg(target_os = "windows")]
                    if !native_popup
                        && !closing_navigation
                            .committed_snapshot()
                            .is_some_and(|(_, url)| {
                                closing_permit.allows_extension_document_close(&url)
                            })
                    {
                        return;
                    }
                    closing_permit.emit(
                        &closing_sink,
                        EngineEvent::NativeTabCloseRequested {
                            id: closing_item.get(),
                        },
                    )
                });
            }
        }
        // Windows PDF requests must spend input in native event order.
        // Installing the generic popup handler would defer them.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if !(cfg!(windows) && local_pdf) {
            let source = id.clone();
            let permit = event_permit.clone();
            let tracker = navigation.clone();
            let burst = Cell::new((std::time::Instant::now(), 0u8));
            let last_blocked = Cell::new(None::<std::time::Instant>);
            let popup_sink = self.sink.clone();
            let popup_app_link = app_link.clone();
            let popup_policy = popup_policy.clone();
            #[cfg(target_os = "macos")]
            let from_extension = extension.clone();
            #[cfg(target_os = "macos")]
            let popup_visible = presentation_permit.clone();
            builder = builder.with_new_window_req_handler(move |url, mut features| {
                #[cfg(target_os = "macos")]
                if local_pdf {
                    if features.user_initiated
                        && popup_visible.load(Ordering::Acquire)
                        && let Some(url) = zephium_core::navigation::external_target(&url)
                    {
                        permit.emit(
                            &popup_sink,
                            EngineEvent::NewWindowRequested {
                                id: source.get(),
                                url: url.into(),
                            },
                        );
                    }
                    return wry::NewWindowResponse::Deny;
                }

                if workflow || public_card || is_local {
                    return wry::NewWindowResponse::Deny;
                }
                #[cfg(target_os = "macos")]
                if let Some(extension) = &from_extension {
                    if permit.active_token().is_some() {
                        open_beside(partition.profile(), extension.clone(), url);
                    }
                    return wry::NewWindowResponse::Deny;
                }
                let url = super::popup_sites::new_window_target(url);
                let clicked = popup_policy.clicked(features.user_initiated);
                #[cfg(target_os = "windows")]
                if permit.active_token().is_some() {
                    // Settle the hint even if admission or a reentrant host
                    // borrow later refuses the request.
                    popup_policy.apply_click_disposition(clicked, &mut features);
                }
                features.user_initiated = popup_policy.admits(
                    features.user_initiated,
                    tracker
                        .committed_snapshot()
                        .as_ref()
                        .map(|(_, committed)| committed.as_str()),
                );
                // A new window does not say which frame asked, so no kept
                // answer opens it.
                if features.user_initiated
                    && popup_app_link(&url, true, zephium_core::navigation::AppLinkSource::Unknown)
                {
                    return wry::NewWindowResponse::Deny;
                }
                // Bound script-triggered bursts without delaying ordinary rapid
                // modifier-clicks. Physical controllers have a separate cap.
                let now = std::time::Instant::now();
                let report_blocked = || {
                    if last_blocked.get().is_none_or(|old| {
                        now.duration_since(old) >= std::time::Duration::from_secs(1)
                    }) {
                        last_blocked.set(Some(now));
                        permit.emit(
                            &popup_sink,
                            EngineEvent::PageOpenBlocked {
                                id: source.get(),
                                url: Some(url.clone()),
                            },
                        );
                    }
                };
                let (started, count) = burst.get();
                let (started, count) =
                    if now.duration_since(started) >= std::time::Duration::from_secs(1) {
                        (now, 0)
                    } else {
                        (started, count)
                    };
                if !features.user_initiated || count >= 8 {
                    report_blocked();
                    return wry::NewWindowResponse::Deny;
                }
                burst.set((started, count + 1));
                let Some(activity) = tracker.activity_snapshot() else {
                    report_blocked();
                    return wry::NewWindowResponse::Deny;
                };
                let response = super::dispatch::try_open_native_tab(
                    source.get(),
                    &permit,
                    activity,
                    &url,
                    features,
                    clicked,
                );
                if matches!(response, wry::NewWindowResponse::Deny) {
                    report_blocked();
                }
                response
            });
        }

        // `scripts_for` prepends the protected host-owned registrations. Keep
        // that exact ordering so their captured intrinsics and observers are
        // installed before any caller-owned page content.
        #[cfg(target_os = "macos")]
        {
            let scope = site_scope.clone();
            #[cfg(feature = "agentic-browser")]
            let attempt_reader = Rc::downgrade(&page_reader);
            builder = builder.with_main_frame_navigation_attempt_handler(move |target| {
                scope.navigating(&target);
                #[cfg(feature = "agentic-browser")]
                super::page_reader::attempt(&attempt_reader, &target);
            });
        }
        if !workflow && !local_pdf {
            builder =
                builder.with_initialization_script_for_main_only(include_str!("scroll.js"), true);
        }
        if panels.is_some() && page_of_site && !workflow && !public_card && !local_pdf {
            builder = builder
                .with_initialization_script_for_main_only(crate::PAGE_PRINT_ASK_SCRIPT, false);
        }
        for script in wry_document_start_scripts(&scripts) {
            builder = builder.with_initialization_script_for_main_only(
                script.source.as_ref(),
                !script.all_frames,
            );
        }
        #[cfg(windows)]
        if !workflow {
            builder = builder.with_initialization_script_for_main_only(
                crate::platform::imp::escape_script(),
                false,
            );
        }
        #[cfg(all(
            feature = "blocker-bench",
            any(target_os = "macos", target_os = "windows")
        ))]
        for source in super::blocker_bench::preloads() {
            builder = builder.with_initialization_script_for_main_only(source, true);
        }
        #[cfg(target_os = "macos")]
        if page_of_site {
            builder = builder.with_user_agent(crate::platform::imp::safari_user_agent());
        }

        #[cfg(target_os = "windows")]
        let clicks = super::downloads::Click::default();
        #[cfg(windows)]
        let download_gate = self
            .downloads
            .as_ref()
            .filter(|_| !workflow)
            .map(Rc::downgrade);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let capture = super::page_open::SelectionMenu::new(
            partition,
            id.clone(),
            self.sink.clone(),
            event_permit.clone(),
            navigation.clone(),
            presentation_permit.clone(),
        );
        #[cfg(windows)]
        let starting = cached_environment.is_none().then(|| {
            crate::platform::imp::StartingBrowser::new(super::profiles::profile_exit_handler(
                partition.profile(),
            ))
        });
        #[cfg(windows)]
        let step = Rc::new(Cell::new("environment"));
        #[cfg(windows)]
        {
            use wry::WebViewBuilderExtWindows;
            let observed_environment = construction_environment.clone();
            let capture_failed = construction_environment_capture_failed.clone();
            let early = starting.clone();
            let controller_step = step.clone();
            builder = builder
                // Wry disables SmartScreen in its default argument set. Keep
                // only the browser-UI suppressions so content protection stays
                // enabled in the WebView2 runtime.
                .with_additional_browser_args(crate::network::profile_arguments(
                    partition.profile(),
                )?)
                .with_browser_accelerator_keys(false)
                // A page's bars are Windows 11's own thin overlay ones, as in
                // Edge with them on, not the classic gutter and arrows. Every
                // environment of a profile asks for the same: WebView2 refuses
                // a second one with other options on that data directory.
                .with_scroll_bar_style(wry::ScrollBarStyle::FluentOverlay)
                // Ctrl and the wheel zoom a person's page; the zoom listener
                // brings what they do into the site's remembered level. Keys
                // stay Zephium's own: browser accelerators are off above.
                .with_hotkeys_zoom(true)
                // A person's answer to WebView2's own permission prompt is
                // kept in their profile, as in Edge; a private tab's lasts
                // only for that request. Agent and extension views never
                // reach this builder and keep denying every request.
                .with_permission_decisions_saved(!matches!(partition, Partition::Ephemeral(_)))
                // The first browser may be gone by the time the builder returns.
                .with_environment_created_handler(move |environment| {
                    let Ok(mut observed) = observed_environment.try_borrow_mut() else {
                        capture_failed.set(true);
                        return;
                    };
                    if observed.is_some() {
                        // The hook is an exactly-once construction stage. A
                        // duplicate callback cannot silently replace the
                        // environment whose process provenance was retained.
                        capture_failed.set(true);
                        return;
                    }
                    *observed = Some(environment.clone());
                    drop(observed);
                    controller_step.set("controller");
                    if let Some(early) = &early {
                        early.watch(environment);
                    }
                });
            // Route every permission through the check's synchronous denial.
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let card_location = card_location && !voice_check;
            if let Some(location) = panels.clone().filter(|_| card_location) {
                builder = builder
                    .with_notification_permission_handler(super::panels::notifications(
                        location.clone(),
                        notice_installed.clone(),
                    ))
                    .with_device_permission_handler(super::panels::device(
                        location.clone(),
                        tracks.clone(),
                    ))
                    .with_geolocation_handler(super::panels::location(location));
            }
            let observe_clicks = download_gate.is_some();
            let resource_save = Rc::new(super::page_open::ResourceSave::default());
            {
                let menu_permit = event_permit.clone();
                let menu_navigation = navigation.clone();
                let menu_presentation = presentation_permit.clone();
                let menu_save = resource_save.clone();
                builder = builder.with_native_context_menu_handler(move |controller, args| {
                    let admitted = super::page_open::filter_windows_context_menu(
                        &menu_permit,
                        &menu_navigation,
                        &menu_presentation,
                        controller,
                        args,
                    );
                    if admitted && let Some(capture) = &capture {
                        let _ = capture.windows_item(controller, args);
                    }
                    menu_save.menu(&menu_navigation, args, admitted);
                    admitted
                });
            }
            if let Some(downloads) = download_gate.clone() {
                let click = clicks.clone();
                let save = resource_save.clone();
                let save_permit = event_permit.clone();
                let save_navigation = navigation.clone();
                let save_presentation = presentation_permit.clone();
                let save_intent = download_surface_intent.clone();
                builder = builder.with_native_resource_save_handler(move |controller| {
                    let foreground = save_intent.load(Ordering::Acquire)
                        && super::page_open::windows_context_foreground(
                            &save_permit,
                            &save_presentation,
                            controller,
                        );
                    save.authorize(&save_navigation, foreground)
                });
                let download_permit = event_permit.clone();
                let download_intent = download_surface_intent.clone();
                let download_navigation = navigation.clone();
                let initial_download = initial_download.clone();
                let download_item = id.clone();
                let download_sink = self.sink.clone();
                builder = builder
                    .with_download_policy(DownloadPolicy::UseHandlers)
                    .with_native_download_handler(move |controller, event| {
                        if let Some(manager) = downloads.upgrade() {
                            let initial = initial_download.replace(false)
                                && std::time::Instant::now() <= initial_download_deadline;
                            let started = initial.then(|| {
                                let item = download_item.get();
                                let permit = download_permit.clone();
                                let sink = download_sink.clone();
                                Box::new(move || {
                                    permit.emit(
                                        &sink,
                                        EngineEvent::LinkedDownloadStarted { id: item },
                                    )
                                }) as Box<dyn FnOnce()>
                            });
                            let menu = resource_save.take_download(&download_navigation);
                            let ask = (!menu).then(|| {
                                download_ask(
                                    initial,
                                    &opener_download_ask,
                                    &download_item,
                                    &download_permit,
                                    &download_sink,
                                    &download_navigation,
                                )
                            });
                            manager.admit(
                                partition,
                                download_permit.clone(),
                                download_intent.clone(),
                                download_navigation.clone(),
                                (controller, event, ask, &click),
                                started.map(|on_started| super::downloads::InitialDownload {
                                    on_started: Some(on_started),
                                }),
                            );
                        }
                    });
            }
            if let Some(environment) = cached_environment {
                builder = builder.with_environment(environment);
            }
            let observed = clicks.clone();
            let early = starting.clone();
            let init_step = step.clone();
            builder = builder.with_controller_initialization_hook(move |environment, core| {
                if let Some(early) = &early {
                    early.controller(environment, core);
                }
                init_step.set("protection");
                crate::reputation::configure(core)?;
                if observe_clicks {
                    init_step.set("download");
                    observed.observe(core)?;
                }
                init_step.set("view-init");
                Ok(())
            });
            if let Some(startup) = extension_startup {
                let startup_step = step.clone();
                builder = builder.with_browser_extension_startup_gate(move |environment, core| {
                    startup_step.set("extension-policy");
                    startup.authenticate(environment, core)
                });
            }
        }

        #[cfg(target_os = "macos")]
        {
            use wry::{WebViewBuilderExtDarwin, WebViewBuilderExtMacos};
            let permit = crash_permit.clone();
            let upload_broker = Rc::downgrade(&file_uploads);
            let files = panels.clone();
            let auth_broker = Rc::downgrade(&http_auth);
            let refused_watch = Rc::downgrade(&certificates);
            let covers_exceptions = certificate_exceptions.clone();
            let allows_exceptions = certificate_exceptions.clone();
            let crash_upload_broker = Rc::downgrade(&file_uploads);
            let drop_permit = event_permit.clone();
            let drop_navigation = navigation.clone();
            let drop_presentation = presentation_permit.clone();
            let drop_epoch = std::cell::Cell::new(None);
            let page_permission_item = id.clone();
            let autofill_item = id.clone();
            let page_permission_permit = event_permit.clone();
            let page_permission_navigation = navigation.clone();
            let page_permission_presence = page_permission_pending.clone();
            let media_item = id.clone();
            let media_permit = event_permit.clone();
            let media_sink = self.sink.clone();
            let profile = partition.profile();
            builder = builder
                // Link preview is a native WebKit UI/network surface outside
                // the popup broker. Keep it disabled until chrome can label
                // the origin and verify the initiating gesture.
                .with_allow_link_preview(false)
                // Every top-level http page is tried over https first and
                // loads over http only when that fails.
                .with_https_upgrade(wry::AppleHttpsUpgrade::AutomaticFallback)
                .with_drag_drop_handler(move |event| {
                    let permitted = drop_permit.active_token().is_some()
                        && drop_presentation.load(Ordering::Acquire);
                    match event {
                        wry::DragDropEvent::Enter { .. } => {
                            let epoch = drop_navigation
                                .current_committed()
                                .filter(|epoch| permitted && drop_navigation.is_current(*epoch));
                            drop_epoch.set(epoch);
                            epoch.is_none()
                        }
                        wry::DragDropEvent::Drop { .. } => !drop_epoch
                            .take()
                            .is_some_and(|epoch| permitted && drop_navigation.is_current(epoch)),
                        wry::DragDropEvent::Over { .. } => !drop_epoch
                            .get()
                            .is_some_and(|epoch| permitted && drop_navigation.is_current(epoch)),
                        wry::DragDropEvent::Leave => {
                            drop_epoch.set(None);
                            false
                        }
                        _ => true,
                    }
                })
                .with_file_upload_handler(move |view, request, responder| {
                    if let Some(files) = &files {
                        let broker = upload_broker.clone();
                        let view: Retained<objc2_web_kit::WKWebView> = view.into();
                        files.files(request, move |request| {
                            if let Some(broker) = broker.upgrade() {
                                broker.present(&view, request, responder)
                            }
                        });
                    } else if let Some(broker) = upload_broker.upgrade() {
                        broker.present(view, request, responder);
                    }
                })
                .with_certificate_failure_handler(move |refused| {
                    if let Some(watch) = refused_watch.upgrade() {
                        watch.refused(&refused.url, refused.leaf_sha256);
                    }
                })
                .with_server_trust_exceptions(
                    move |scheme, host, port| {
                        covers_exceptions
                            .try_borrow()
                            .is_ok_and(|exceptions| exceptions.covers(scheme, host, port))
                    },
                    move |scheme, host, port, leaf| {
                        allows_exceptions
                            .try_borrow()
                            .is_ok_and(|exceptions| exceptions.allows(scheme, host, port, leaf))
                    },
                )
                .with_http_auth_handler(move |request, responder| {
                    if let (Some(broker), Some(challenge)) = (
                        auth_broker.upgrade(),
                        super::http_auth::native_challenge(&request),
                    ) {
                        broker.challenge(challenge, request.main_frame_url.as_deref(), responder);
                    }
                })
                // Only views in `views` answer: agent pages never do.
                .with_autofill_button_handler(move || {
                    let id = autofill_item.get();
                    let _ = super::try_with(move |host| host.passwords_requested(id));
                })
                .with_permission_request_handler(move |request| {
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if voice_check {
                        println!("FAIL voice page permission requested");
                        return wry::PermissionRequestDisposition::Deny;
                    }
                    super::page_permissions::admit_native_request(
                        profile,
                        page_permission_item.clone(),
                        page_permission_permit.clone(),
                        page_permission_navigation.clone(),
                        page_permission_presence.clone(),
                        request,
                    )
                })
                .with_media_return_handler(move || {
                    media_permit.emit(
                        &media_sink,
                        EngineEvent::MediaReturnRequested {
                            id: media_item.get(),
                        },
                    )
                })
                .with_on_web_content_process_terminate_handler(move || {
                    if let Some(broker) = crash_upload_broker.upgrade() {
                        broker.cancel();
                    }
                    let id = crash_id.get();
                    let queued_permit = permit.clone();
                    with_renderer_exit(id, move |host| {
                        host.on_renderer_process_exit(id, &queued_permit)
                    });
                });
            if let Some(downloads) = self.downloads.as_ref().filter(|_| !workflow) {
                let downloads = Rc::downgrade(downloads);
                let download_permit = event_permit.clone();
                let download_intent = download_surface_intent.clone();
                let download_navigation = navigation.clone();
                let initial_download = initial_download.clone();
                let download_item = id.clone();
                let download_sink = self.sink.clone();
                builder = builder
                    .with_download_policy(DownloadPolicy::UseHandlers)
                    .with_native_download_handler(move |native| {
                        if let Some(downloads) = downloads.upgrade() {
                            let initial = initial_download.replace(false)
                                && std::time::Instant::now() <= initial_download_deadline;
                            let started = initial.then(|| {
                                let item = download_item.get();
                                let permit = download_permit.clone();
                                let sink = download_sink.clone();
                                Box::new(move || {
                                    permit.emit(
                                        &sink,
                                        EngineEvent::LinkedDownloadStarted { id: item },
                                    )
                                }) as Box<dyn FnOnce()>
                            });
                            // The person chose WebKit's own menu item.
                            let ask = (!wry::context_menu_download_in_progress()).then(|| {
                                download_ask(
                                    initial,
                                    &opener_download_ask,
                                    &download_item,
                                    &download_permit,
                                    &download_sink,
                                    &download_navigation,
                                )
                            });
                            downloads.admit(
                                partition,
                                download_permit.clone(),
                                download_intent.clone(),
                                download_navigation.clone(),
                                (native, ask),
                                started.and_then(|on_started| {
                                    initial_download_window.clone().map(|window| {
                                        super::downloads::InitialDownload {
                                            window,
                                            on_started: Some(on_started),
                                        }
                                    })
                                }),
                            );
                        } else {
                            unsafe { native.cancel(None) };
                        }
                    });
            }
        }

        builder = match partition {
            Partition::Default(profile) | Partition::Persistent(profile) => {
                #[cfg(target_os = "macos")]
                {
                    use wry::WebViewBuilderExtDarwin;
                    builder.with_data_store_identifier(profile.bytes())
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = profile;
                    builder
                }
            }
            // The check uses WebView2's extension-capable controller in the
            // run's disposable user-data folder. InPrivate cannot load it.
            #[cfg(target_os = "windows")]
            Partition::Ephemeral(_) if !in_private => builder,
            Partition::Ephemeral(_) => builder.with_incognito(true),
        };

        #[cfg(target_os = "macos")]
        let load_replay = replay_safety.clone();
        // The engine says why a navigation failed just before its Failed
        // event; chrome uses it to explain a failed address the person asked
        // for, in place of WebKit's blank or WebView2's own error page.
        // WebView2 can put its error document in place of the shown page;
        // keep the reason and replacement tied to the same native event.
        let reported_failure = Rc::new(Cell::new(None));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let failure_permit = load_permit.clone();
            let failure_sink = on_load.clone();
            let failure_id = load_id.clone();
            let failure_certificates = Rc::downgrade(&certificates);
            let reported = reported_failure.clone();
            let failure_navigation = navigation.clone();
            builder =
                builder.with_navigation_failure_handler(move |navigation, reason, document| {
                    let reason = failure_reason(reason);
                    // WebKit's content rules refused the page the view was
                    // navigating to; chrome explains it as the lists' own
                    // refusals are, under the refused address the error
                    // names. The rule stays installed, so an allowance cannot
                    // open it: there is no way past.
                    if let (
                        NavigationFailureReason::Blocked(block),
                        wry::FailedDocument::Refused { url },
                    ) = (reason, &document)
                    {
                        failure_permit.emit(
                            &failure_sink,
                            EngineEvent::NavigationBlocked {
                                id: failure_id.get(),
                                url: url.clone(),
                                reason: block,
                                // A redirect of the person's navigation is
                                // still theirs, so the explanation shows.
                                request: failure_navigation.request_in_flight(navigation),
                                can_continue: false,
                            },
                        );
                        return;
                    }
                    // A refusal that names no address is explained as any
                    // other failure, never under the previous page's host.
                    let reason = match reason {
                        NavigationFailureReason::Blocked(_) => NavigationFailureReason::Other,
                        reason => reason,
                    };
                    let replaced = match document {
                        wry::FailedDocument::Replaced { url } => Some(url),
                        wry::FailedDocument::Kept | wry::FailedDocument::Refused { .. } => None,
                    };
                    let replaced_page = replaced.is_some();
                    reported.set(Some((navigation, replaced_page, reason)));
                    let url = matches!(reason, NavigationFailureReason::Certificate(_))
                        .then(|| failure_certificates.upgrade()?.refused_url())
                        .flatten()
                        .or(replaced);
                    failure_permit.emit(
                        &failure_sink,
                        EngineEvent::NavigationFailureReported {
                            id: failure_id.get(),
                            reason,
                            url,
                            replaced_page,
                        },
                    );
                });
        }
        // Held while this view's main frame loads; list updates wait for quiet.
        let page_load = Cell::new(None::<zephium_core::blocker::ActivePageLoad>);
        #[cfg(windows)]
        let load_tracks = tracks.clone();
        builder = builder.with_navigation_event_handler(move |event| {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if event.phase == wry::NavigationEventPhase::Committed && event.url != "about:blank" {
                initial_download.set(false);
            }
            let id = load_id.get();
            if event.phase == wry::NavigationEventPhase::Committed {
                // Wry already revoked this permit before its native hide. Do
                // it again at the public identity boundary so a future port
                // cannot accidentally weaken the stage-side invariant.
                load_presentation_permit.store(false, Ordering::Release);
            }
            let Some(transition) = load_navigation.observe_navigation(&event) else {
                return;
            };
            match transition {
                NavigationTransition::Started(epoch) => {
                    #[cfg(windows)]
                    load_tracks.pending.clear();
                    #[cfg(target_os = "macos")]
                    if let Some(broker) = load_file_uploads.upgrade() {
                        broker.cancel();
                    }
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(broker) = load_http_auth.upgrade() {
                        broker.navigation_started(&event.url);
                    }
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(watch) = load_certificates.upgrade() {
                        watch.navigating(&event.url);
                    }
                    #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
                    super::page_reader::begin_load(&load_reader);
                    #[cfg(target_os = "macos")]
                    super::page_permissions::queue_navigation_revocation(
                        id,
                        &load_permit,
                        &load_navigation,
                        &load_page_permission_pending,
                    );
                    if load_navigation.is_current(epoch) {
                        page_load.set(Some(
                            zephium_core::blocker::PageActivity::shared().begin_load(),
                        ));
                        load_permit
                            .emit(&on_load, EngineEvent::LoadingChanged { id, loading: true });
                    }
                }
                NavigationTransition::Redirected(_) => {
                    load_site_scope.navigating(&event.url);
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(broker) = load_http_auth.upgrade() {
                        broker.navigation_redirected(&event.url);
                    }
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(watch) = load_certificates.upgrade() {
                        watch.navigating(&event.url);
                    }
                }
                NavigationTransition::Committed(epoch) => {
                    #[cfg(windows)]
                    load_tracks.commit(epoch);
                    #[cfg(target_os = "macos")]
                    load_replay.commit();
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(broker) = load_http_auth.upgrade() {
                        broker.navigation_committed(&event.url);
                    }
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(watch) = load_certificates.upgrade() {
                        watch.committed();
                    }
                    load_site_scope.navigating(&event.url);
                    load_site_scope.committed(&event.url);
                    load_site_scope.protection.retry();
                    // This identity-bearing native commit, not URL equality or
                    // SourceChanged ordering, authorizes rendered-content
                    // attribution to the final redirect destination.
                    if load_navigation.is_current(epoch) {
                        #[cfg(all(
                            feature = "agentic-browser",
                            any(target_os = "macos", target_os = "windows")
                        ))]
                        super::page_reader::commit(
                            &load_reader,
                            epoch.presentation_id().into_raw(),
                            &event.url,
                        );
                        queue_navigation_commit(id, &load_permit, &load_navigation, epoch);
                    }
                }
                NavigationTransition::Finished(epoch) => {
                    if load_navigation.is_current(epoch) {
                        page_load.set(None);
                        load_permit
                            .emit(&on_load, EngineEvent::LoadingChanged { id, loading: false });
                        // Completion is a presentation signal, but it is not
                        // an attribution shortcut: the queued host task emits
                        // or verifies the exact committed URL before reveal.
                        queue_navigation_completion(id, &load_permit, &load_navigation, epoch);
                    }
                }
                NavigationTransition::Failed {
                    failed,
                    restored,
                    request,
                } => {
                    #[cfg(target_os = "macos")]
                    load_replay.abandon();
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    let mut declined = false;
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if let Some(broker) = load_http_auth.upgrade() {
                        declined = broker.take_declined() && cfg!(target_os = "macos");
                        broker.navigation_failed();
                    }
                    if let Some((_, url)) = load_navigation.committed_snapshot() {
                        load_site_scope.navigating(&url);
                    }
                    // The transition was current when accepted. End its
                    // loading state even when a provisional failure restored
                    // the still-visible previous committed document.
                    page_load.set(None);
                    load_permit.emit(&on_load, EngineEvent::LoadingChanged { id, loading: false });
                    if let Some(request) = request {
                        load_permit.emit(&on_load, EngineEvent::NavigationFailed { id, request });
                    }
                    let (_, replaced, reason) = reported_failure
                        .take()
                        .filter(|(id, _, _)| *id == event.id)
                        .unwrap_or((event.id, false, NavigationFailureReason::Other));
                    // WebKit stops a load whose sign-in was turned down
                    // without saying why; the page says it, as on Windows.
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if declined {
                        load_permit.emit(
                            &on_load,
                            EngineEvent::NavigationFailureReported {
                                id,
                                reason: NavigationFailureReason::SignIn,
                                url: None,
                                replaced_page: false,
                            },
                        );
                    }
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    let declined = false;
                    let ending = if event.phase == wry::NavigationEventPhase::Cancelled && !declined
                    {
                        super::navigation::FailedNavigationEnd::Cancelled
                    } else {
                        super::navigation::FailedNavigationEnd::Failed { replaced, reason }
                    };
                    queue_navigation_failure(
                        id,
                        &load_permit,
                        &load_navigation,
                        failed,
                        restored,
                        ending,
                    );
                }
            }
        });

        #[cfg(target_os = "windows")]
        {
            use wry::WebViewBuilderExtWindows;
            builder =
                builder.with_deferred_controller_hide(crate::platform::imp::preview::after_conceal);
            let Ok(host) = self.chrome.host(id.get(), native_popup) else {
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            };
            if let Some(host) = host {
                builder = builder.with_composition_host(host);
            }
            clicks.hear(self.chrome.press(id.get()));
        }
        #[cfg(any(windows, target_os = "macos"))]
        let _construction = crate::ViewConstruction::begin()?;
        #[cfg(windows)]
        if !self.construction_unproven.insert(partition.profile()) {
            eprintln!("engine: concurrent WebView2 construction debt for one profile");
            return None;
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        let built = {
            use wry::WebViewBuilderExtUnix;
            match crate::platform::imp::container() {
                Some(container) => builder.build_gtk(&container),
                None => {
                    eprintln!("engine: gtk container not installed");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            }
        };
        // Held until the view has it, see `durable_data_store`.
        #[cfg(target_os = "macos")]
        let _store = match partition {
            Partition::Default(profile) | Partition::Persistent(profile) => {
                Some(crate::platform::imp::durable_data_store(
                    &objc2_foundation::NSUUID::from_bytes(profile.bytes()),
                    objc2_foundation::MainThreadMarker::new()?,
                ))
            }
            Partition::Ephemeral(_) => None,
        };
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let built = builder.build_as_child(&self.parent);
        #[cfg(windows)]
        let transient = built
            .as_ref()
            .is_err_and(|error| native_failure("view", step.get(), error));
        #[cfg(not(windows))]
        if let Err(error) = &built {
            eprintln!("engine: native view build failed: {error}");
        }

        #[cfg(target_os = "windows")]
        let captured_process = {
            use wry::WebViewExtWindows;
            let profile = partition.profile();
            let observed_environment = construction_environment
                .try_borrow_mut()
                .map(|mut environment| environment.take())
                .unwrap_or_else(|_| {
                    construction_environment_capture_failed.set(true);
                    None
                })
                // Defensive fallback for a future Wry refactor that returns a
                // view without invoking the pre-controller hook. A successful
                // build must still never escape native obligation capture.
                .or_else(|| built.as_ref().ok().map(|view| view.environment()));
            if construction_environment_capture_failed.get() {
                self.quarantine_unverifiable_windows_profile(profile);
                eprintln!("engine: WebView2 environment construction hook was not exactly once");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let Some(environment) = observed_environment else {
                // The environment-completion hook is before controller
                // construction. If it did not run, Wry never returned an
                // environment and its construction guard owns any HWND cleanup.
                // No browser-process identity existed for Zephium to retain.
                if built.is_err() {
                    self.construction_unproven.remove(&profile);
                } else {
                    self.quarantine_unverifiable_windows_profile(profile);
                }
                if request_retry(retry.as_deref(), transient) {
                    return None;
                }
                eprintln!("engine: WebView2 construction exposed no environment obligation");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            };
            // The profile's last page may just have closed. This page then
            // started a new browser process while the old one was ending, so
            // wait for the old one's exact exit instead of refusing the page.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            if let Some(ended) = self.settle_failed_start(
                profile,
                built.as_ref().err(),
                starting.as_ref(),
                &environment,
                &expected_user_data_folder,
                deadline,
            ) {
                if report_failure && !request_retry(retry.as_deref(), transient && ended) {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let captured = self.capture_windows_environment_impl(
                profile,
                environment,
                Some(deadline),
                starting.as_deref(),
            );
            // From this point, successful capture is represented by the exact
            // environment/process/observer maps; failed capture is represented
            // by sticky unproven/unverifiable obligations. The temporary marker
            // is no longer needed in either case.
            self.construction_unproven.remove(&profile);
            match captured {
                Ok(captured) => {
                    if joinable_browser == Some(captured.1) {
                        super::profiles::withdraw_private_browser(
                            &self.private_runtime,
                            &expected_user_data_folder,
                        );
                    }
                    captured
                }
                Err(error) => {
                    self.quarantine_unverifiable_windows_profile(profile);
                    eprintln!(
                        "engine: view failed step=process-capture quit={} hr={:?}",
                        crate::ViewConstruction::current().stopping(),
                        error.code()
                    );
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            }
        };

        let view = match built {
            Ok(view) => view,
            Err(e) => {
                #[cfg(all(unix, not(target_os = "macos")))]
                if untracked_manager_on_build_failure {
                    // An incognito build owns an inaccessible per-view
                    // context; a first durable build owns the still-local
                    // context. Wry may fail after native construction, so no
                    // later retry may infer manager absence from this error.
                    self.linux_unverifiable_data_managers
                        .insert(partition.profile());
                }
                #[cfg(windows)]
                {
                    drop(e);
                    if request_retry(retry.as_deref(), transient) {
                        return None;
                    }
                }
                #[cfg(not(windows))]
                eprintln!("engine: build_view failed: {e}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        };
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        popup_policy.bind(&view);
        #[cfg(target_os = "macos")]
        if let Some(capture) = capture {
            crate::platform::imp::install_capture_menu(&view, move || capture.action());
        }
        // Lets Safari's Web Inspector reach tab pages and the content scripts
        // running in them while diagnosing extensions.
        #[cfg(target_os = "macos")]
        if zephium_webext_macos::tracing() {
            unsafe { crate::platform::imp::native_webview(&view).setInspectable(true) };
        }
        #[cfg(all(feature = "agentic-browser", target_os = "macos"))]
        let reader_enabled = super::page_reader::enabled();
        #[cfg(all(feature = "agentic-browser", target_os = "macos"))]
        if self
            .temporary_reader
            .allows(partition, url, public_card, workflow, reader_enabled)
        {
            let committed = navigation.clone();
            let settled = navigation.clone();
            // An extension's own page is never read.
            if page_of_site {
                *page_reader.borrow_mut() =
                    crate::platform::macos::browse_reader::BrowseReader::new(
                        &crate::platform::imp::native_webview(&view),
                        id.clone(),
                        reader_enabled,
                        Rc::new(move || {
                            committed
                                .shareable()
                                .map(|epoch| epoch.presentation_id().into_raw())
                        }),
                        Rc::new(move || settled.current() == settled.current_committed()),
                    );
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            // Capture before every fallible post-build step. In particular,
            // storage attestation, observer installation, and initial load
            // are not allowed to discard the only native erasure handle.
            let obligation = crate::platform::imp::website_data_manager_obligation(&view);
            self.retain_linux_data_manager_obligation(partition.profile(), obligation);
            if let Some(context) = pending_web_context.take() {
                match self.web_contexts.entry(partition.profile()) {
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(context);
                    }
                    std::collections::hash_map::Entry::Occupied(_) => {
                        self.linux_unverifiable_data_managers
                            .insert(partition.profile());
                        eprintln!(
                            "privacy: Linux profile context changed during native construction"
                        );
                        return None;
                    }
                }
            }
        }
        // Cross-check the controller's process identity against the environment
        // captured before controller construction. A mismatched value is a
        // terminal provenance failure, never a new generation to adopt.
        #[cfg(target_os = "windows")]
        let (browser_process_id, browser_process_generation) = {
            let profile = partition.profile();
            let controller_process = match crate::platform::imp::browser_process(&view) {
                Ok(process) => process,
                Err(error) => {
                    self.quarantine_unverifiable_windows_profile(profile);
                    eprintln!("engine: cannot cross-check WebView2 controller process: {error}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            };
            if controller_process.id() != captured_process.0 {
                self.unproven_browser_processes
                    .entry(profile)
                    .or_insert(controller_process);
                self.quarantine_unverifiable_windows_profile(profile);
                eprintln!("engine: controller process did not match its captured environment");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            captured_process
        };
        // A new browser keeps its bootstrap controller until this first real
        // controller is built and proven; every earlier return drops it.
        #[cfg(target_os = "windows")]
        drop(environment_bootstrap);
        #[cfg(target_os = "windows")]
        if let Err(error) = self
            .environments
            .get(&partition.profile())
            .ok_or_else(|| {
                windows_core::Error::new(
                    windows::Win32::Foundation::E_UNEXPECTED,
                    "captured WebView2 environment disappeared before attestation",
                )
            })
            .and_then(|environment| {
                crate::platform::imp::attest_environment(environment, &expected_user_data_folder)
            })
        {
            self.quarantine_unverifiable_windows_profile(partition.profile());
            eprintln!("security: content WebView2 environment attestation failed: {error}");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        #[cfg(windows)]
        if crate::ViewConstruction::current().stopping() {
            return None;
        }
        #[cfg(target_os = "windows")]
        let mut security_policy = match crate::platform::imp::configure(
            &view,
            12.0,
            in_private,
            &expected_user_data_folder,
        ) {
            Ok(policy) => policy,
            Err(error) => {
                // The exact environment was already attested above. Failures
                // from here are scoped to this new controller
                // (settings/handlers/profile postconditions); dropping Wry's
                // construction result closes it. A transient registration
                // failure must not poison healthy sibling controllers.
                eprintln!("security: content WebView2 controller hardening failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        };
        #[cfg(target_os = "windows")]
        {
            let link = app_link.clone();
            if let Err(error) =
                security_policy.route_external_uris(move |uri, user_gesture, initiator| {
                    link(uri, user_gesture, webview2_app_link_source(initiator));
                })
            {
                eprintln!("security: content WebView2 app-link routing failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let extension_frame_permit = event_permit.clone();
            security_policy.admit_extension_frames(move |uri| {
                extension_frame_permit.allows_extension_frame(uri)
            });
            let frame_site_scope = site_scope.clone();
            let frame_refused_permit = event_permit.clone();
            let frame_refused_id = id.clone();
            let frame_refused_sink = self.sink.clone();
            let frame_refused_clock = native_url_refusal_clock.clone();
            if let Err(error) = security_policy.judge_frame_navigations(
                move |uri| frame_site_scope.blocks_navigation(uri, true).is_some(),
                move || {
                    if admit_native_url_refusal(
                        wry::NativeUrlTarget::Subframe,
                        &frame_refused_clock,
                        std::time::Instant::now(),
                    ) {
                        frame_refused_permit.emit(
                            &frame_refused_sink,
                            EngineEvent::NativeNavigationRefused {
                                id: frame_refused_id.get(),
                                embedded: true,
                            },
                        );
                    }
                },
            ) {
                eprintln!("content blocker: frame navigation check failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let refused_watch = Rc::downgrade(&certificates);
            let exceptions = certificate_exceptions.clone();
            if let Err(error) = security_policy.route_certificate_errors(move |uri, leaf| {
                let excepted = url::Url::parse(uri).ok().is_some_and(|url| {
                    let (Some(host), Some(port), Some(leaf)) =
                        (url.host_str(), url.port_or_known_default(), leaf)
                    else {
                        return false;
                    };
                    exceptions
                        .try_borrow()
                        .is_ok_and(|exceptions| exceptions.allows(url.scheme(), host, port, &leaf))
                });
                if !excepted && let Some(watch) = refused_watch.upgrade() {
                    watch.refused_request(uri, leaf);
                }
                excepted
            }) {
                eprintln!("security: content WebView2 certificate routing failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            let auth_broker = Rc::downgrade(&http_auth);
            let profile = partition.profile();
            if let Err(error) = security_policy.route_basic_authentication(move |uri, responder| {
                if let (Some(broker), Some(challenge)) = (
                    auth_broker.upgrade(),
                    super::http_auth::native_challenge(uri, profile),
                ) {
                    broker.challenge(challenge, None, responder);
                }
            }) {
                eprintln!("security: content WebView2 sign-in routing failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        }
        #[cfg(target_os = "windows")]
        {
            use wry::WebViewExtWindows;
            // configure() deliberately denies menus for generic/agent views.
            // Only this human-view constructor installed both the bounded
            // ContextMenuRequested filter and the SaveAsUIShowing gate, which
            // lets through only a Save As the browser asked for.
            // Tabs a person reads also get WebView2's own page dialogs, which
            // name the origin that asks; agent views keep them denied.
            // A failed load shows Zephium's explanation, never Edge's page:
            // with the built-in one off, WebView2 commits a blank document.
            if unsafe { view.webview().Settings() }
                .and_then(|settings| unsafe {
                    // Wry has installed both the default denial and DownloadStarting.
                    // Only a controller with that gate may pass the native limiter.
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    let download_gate = download_gate.filter(|_| !voice_check);
                    if let Some(gate) = download_gate {
                        let permit = event_permit.clone();
                        super::site_permissions::route_downloads(&view.webview(), move || {
                            gate.upgrade().is_some() && permit.active_token().is_some()
                        })?;
                    }
                    super::panels::screen(
                        &view.webview(),
                        panels.clone().filter(|_| card_location),
                        tracks.clone(),
                    )?;
                    settings.SetAreDefaultContextMenusEnabled(true)?;
                    if let Some(panels) = panels {
                        super::panels::install(&view.webview(), panels)?;
                        settings.SetAreDefaultScriptDialogsEnabled(false)?;
                    } else {
                        settings.SetAreDefaultScriptDialogsEnabled(true)?;
                    }
                    // Wry hides WebView2's link preview. Keep it inside the page
                    // view and let a tab load even if the preview is unavailable.
                    let _ = settings.SetIsStatusBarEnabled(true);
                    settings.SetIsBuiltInErrorPageEnabled(false)
                })
                .is_err()
            {
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
            // Both settings are profile-wide. Leave existing password suggestions
            // alone, but never let a second view turn saving back on.
            let [allowed, forms] = self.windows_extensions.autofill(partition.profile());
            let password = allowed && !crate::platform::sign_in::keeps(partition.profile());
            if !matches!(partition, Partition::Ephemeral(_))
                && unsafe { view.webview().Settings() }
                    .and_then(|settings| {
                        windows_core::Interface::cast::<
                            webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings4,
                        >(&settings)
                    })
                    .and_then(|settings| unsafe {
                        settings.SetIsPasswordAutosaveEnabled(password)?;
                        settings.SetIsGeneralAutofillEnabled(forms)
                    })
                    .is_err()
            {
                // Both switches were already disabled and verified before construction.
                eprintln!("engine: WebView2 autofill could not be enabled");
            }
            debug_assert!(!self.construction_unproven.contains(&partition.profile()));
        }
        #[cfg(target_os = "macos")]
        if let Err(error) = crate::platform::imp::configure(
            &view,
            12.0,
            partition,
            expected_ephemeral_data_store.as_ref(),
        ) {
            eprintln!("security: content WKWebView storage attestation failed: {error}");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        #[cfg(target_os = "macos")]
        if !workflow && !public_card && page_of_site {
            crate::platform::macos::autofill::show_key_in_sign_in_fields(
                &crate::platform::imp::native_webview(&view),
                partition.profile(),
            );
        }
        #[cfg(target_os = "macos")]
        if !workflow {
            crate::platform::macos::escape::install(&crate::platform::imp::native_webview(&view));
        }
        #[cfg(any(target_os = "macos", windows))]
        let sign_in = (!workflow
            && !public_card
            && page_of_site
            && crate::platform::sign_in::keeps(partition.profile()))
        .then(|| {
            let tab = id.clone();
            let permit = event_permit.clone();
            crate::platform::imp::sign_in::SignInForms::install(
                #[cfg(windows)]
                &view,
                #[cfg(windows)]
                navigation.clone(),
                #[cfg(target_os = "macos")]
                &crate::platform::imp::native_webview(&view),
                partition.profile(),
                move |message| {
                    let tab = tab.get();
                    let permit = permit.clone();
                    let _ = super::try_with(move |host| {
                        if host
                            .views
                            .get(&tab)
                            .is_some_and(|v| v.event_permit.same_generation(&permit))
                        {
                            host.sign_in_message(tab, message);
                        }
                    });
                },
            )
        })
        .flatten();
        #[cfg(any(target_os = "macos", windows))]
        let notices = (!workflow && !public_card)
            .then(|| super::notices::Slot::install(&view, id.clone(), navigation.clone()))
            .flatten();
        #[cfg(windows)]
        notice_installed.set(notices.is_some());
        // Private windows run no extensions, so their pages carry no button.
        #[cfg(target_os = "macos")]
        let store_button = if !crate::store_allows_extensions(partition) || !page_of_site {
            super::store_button::StoreButtonSlot::default()
        } else {
            let tab = id.clone();
            super::store_button::StoreButtonSlot::native(
                crate::platform::macos::store_button::StoreButton::install(
                    &crate::platform::imp::native_webview(&view),
                    move |message| {
                        let tab = tab.get();
                        let _ =
                            super::try_with(move |host| host.store_button_message(tab, message));
                    },
                ),
            )
        };
        #[cfg(target_os = "windows")]
        let request_witness = crate::platform::imp::RequestWitness::install(
            wry::WebViewExtWindows::webview(&view),
            !report_failure && !native_popup,
        )
        .ok();
        #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
        let reader_enabled = super::page_reader::enabled();
        #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
        if self
            .temporary_reader
            .allows(partition, url, public_card, workflow, reader_enabled)
        {
            let committed = navigation.clone();
            *page_reader.borrow_mut() = crate::platform::windows::browse_reader::BrowseReader::new(
                wry::WebViewExtWindows::webview(&view),
                id.clone(),
                reader_enabled,
                Rc::new(move || {
                    committed
                        .current_committed()
                        .map(|epoch| epoch.presentation_id().into_raw())
                }),
            );
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Err(error) = crate::platform::imp::configure(
            &view,
            12.0,
            partition,
            expected_website_data_directory.as_deref(),
        ) {
            // The retained manager did not prove its persistence mode and
            // direct owned path. Keep its handle, but permanently deny disk
            // deletion for this profile rather than clearing an unknown
            // manager or allowing a later valid view to erase the debt.
            self.linux_unverifiable_data_managers
                .insert(partition.profile());
            eprintln!("security: content WebKitGTK storage attestation failed: {error}");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        // Native hardening and profile-storage attestation must precede
        // content-policy registration, while registration must precede every
        // observer and the first network-producing load. This ordering is the
        // first-navigation protection boundary.
        let content_policy_registration =
            match crate::platform::imp::install_scoped_content_policy_on_view(
                &view,
                &content_policy,
                &site_scope.pause,
                &site_scope.protection,
                &site_scope.top_document,
            ) {
                Ok(registration) => registration,
                Err(error) => {
                    eprintln!("content blocker: native view policy installation failed: {error:?}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            };
        #[cfg(target_os = "windows")]
        let preview = crate::platform::imp::preview::Preview::attach(&view);
        #[cfg(windows)]
        let process_failure_permit = crash_permit.clone();
        #[cfg(target_os = "windows")]
        let (responsiveness_permit, responsiveness_id, responsiveness_sink) =
            (crash_permit.clone(), crash_id.clone(), self.sink.clone());
        #[cfg(target_os = "windows")]
        let crash_observer = match crate::platform::imp::install_crash_handler_with_responsiveness(
            &view,
            move |failure| match failure {
                crate::platform::imp::ProcessFailure::Renderer => {
                    let id = crash_id.get();
                    let queued_permit = process_failure_permit.clone();
                    with_renderer_exit(id, move |host| {
                        host.on_renderer_process_exit(id, &queued_permit)
                    });
                }
                crate::platform::imp::ProcessFailure::Browser => {
                    let profile = partition.profile();
                    with_profile_exit(profile, browser_process_generation, move |host| {
                        host.on_profile_process_exit(
                            profile,
                            browser_process_id,
                            browser_process_generation,
                        );
                    });
                }
            },
            move |responding| {
                responsiveness_permit.emit(
                    &responsiveness_sink,
                    EngineEvent::PageResponsiveness {
                        id: responsiveness_id.get(),
                        responding,
                    },
                );
            },
        ) {
            Ok(observer) => observer,
            Err(error) => {
                eprintln!("engine: required WebView2 process-failure handler failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        };
        // A dead web process must surface as an event, never as a silently
        // blank pane; the shell decides whether to relaunch.
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use webkit2gtk::WebViewExt;
            use wry::WebViewExtUnix;
            let permit = crash_permit.clone();
            view.webview()
                .connect_web_process_terminated(move |_, reason| {
                    eprintln!("engine: web process terminated: {reason:?}");
                    let id = crash_id.get();
                    let queued_permit = permit.clone();
                    with_renderer_exit(id, move |host| {
                        host.on_renderer_process_exit(id, &queued_permit)
                    });
                });
        }
        #[cfg(target_os = "windows")]
        let shortcut_item = id.clone();
        #[cfg(target_os = "windows")]
        let accelerator_permit = event_permit.clone();
        #[cfg(target_os = "windows")]
        let accelerator_sink = self.sink.clone();
        #[cfg(target_os = "windows")]
        let accelerator_registration = match crate::platform::imp::install_accelerators(
            &view,
            self.shortcuts.clone(),
            Arc::new(move |event| accelerator_permit.emit(&accelerator_sink, event)),
            move || shortcut_item.get(),
        ) {
            Ok(registration) => registration,
            Err(error) => {
                eprintln!("engine: required accelerator registration failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        };
        let applied_zoom = Rc::new(Cell::new(1.0));
        #[cfg(target_os = "windows")]
        let zoom_registration = {
            let zoom_item = id.clone();
            let zoom_permit = event_permit.clone();
            let zoom_sink = self.sink.clone();
            match crate::platform::imp::install_zoom_listener(
                &view,
                applied_zoom.clone(),
                Arc::new(move |event| zoom_permit.emit(&zoom_sink, event)),
                move || zoom_item.get(),
            ) {
                Ok(registration) => registration,
                Err(error) => {
                    eprintln!("engine: required zoom registration failed: {error}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            }
        };
        #[cfg(any(target_os = "macos", all(unix, not(target_os = "macos"))))]
        for script in scripts
            .iter()
            .filter(|s| !(s.world == World::Page && s.run_at == RunAt::DocumentStart))
        {
            if let Err(error) = crate::platform::imp::add_user_script(&view, script) {
                eprintln!(
                    "engine: required user script {} was refused: {error}",
                    script.id
                );
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        }

        let observation_id = id.clone();
        #[cfg(target_os = "macos")]
        let capture_observer = {
            let capture_id = id.clone();
            let capture_permit = event_permit.clone();
            let capture_navigation = navigation.clone();
            let capture_sink = self.sink.clone();
            let tracks = tracks.clone();
            crate::platform::macos::capture::CaptureObserver::install(&view, move |state| {
                let state = tracks.with_screen(state);
                if let Some(epoch) = capture_navigation.resident_media_epoch() {
                    capture_permit.emit(
                        &capture_sink,
                        EngineEvent::MediaCaptureChanged {
                            id: capture_id.get(),
                            navigation: epoch.presentation_id(),
                            state,
                        },
                    );
                }
            })
        };
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let fullscreen_observer = {
            let fullscreen_id = id.clone();
            let fullscreen_permit = event_permit.clone();
            let changed = move || {
                if fullscreen_permit.active_token().is_none() {
                    return;
                }
                let id = fullscreen_id.get();
                let queued_permit = fullscreen_permit.clone();
                with_fullscreen_observation(id, move |host| {
                    host.native_fullscreen_changed(id, &queued_permit);
                });
            };
            #[cfg(target_os = "macos")]
            {
                crate::platform::macos::fullscreen::FullscreenObserver::install(&view, changed)
            }
            #[cfg(target_os = "windows")]
            match crate::platform::imp::install_fullscreen_observer(&view, changed) {
                Ok(observer) => observer,
                Err(error) => {
                    eprintln!("engine: required fullscreen observer failed: {error}");
                    if report_failure {
                        event_permit
                            .emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                    }
                    return None;
                }
            }
        };
        // The icon WebView2 chose for the page, when this runtime reports it;
        // the declared icon addresses back it up otherwise.
        #[cfg(target_os = "windows")]
        let favicon_observer = {
            let page_navigation = navigation.clone();
            let page = move || page_navigation.committed_snapshot();
            let favicon_id = id.clone();
            let favicon_permit = event_permit.clone();
            let favicon_sink = self.sink.clone();
            crate::platform::imp::install_favicon_observer(&view, page, move |page_url, png| {
                if favicon_permit.active_token().is_some() {
                    favicon_permit.emit(
                        &favicon_sink,
                        EngineEvent::FaviconImage {
                            id: favicon_id.get(),
                            page_url,
                            png,
                        },
                    );
                }
            })
        };
        // Whether the page makes sound, from the engine's own notification.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let audio_observer = {
            let audio_id = id.clone();
            let audio_permit = event_permit.clone();
            let audio_sink = self.sink.clone();
            let changed = move |audible| {
                if audio_permit.active_token().is_some() {
                    audio_permit.emit(
                        &audio_sink,
                        EngineEvent::AudioChanged {
                            id: audio_id.get(),
                            audible,
                        },
                    );
                }
            };
            #[cfg(target_os = "macos")]
            {
                crate::platform::macos::audio::AudioObserver::install(&view, changed)
            }
            #[cfg(target_os = "windows")]
            {
                crate::platform::imp::install_audio_observer(&view, changed)
            }
        };
        let observation_permit = event_permit.clone();
        let observation_navigation = navigation.clone();
        let observer = match crate::platform::imp::install_navigation_observer(
            &view,
            move |#[cfg(target_os = "macos")] _| {
                if observation_permit.active_token().is_none() {
                    return;
                }
                let Some(epoch) = observation_navigation.current() else {
                    return;
                };
                let id = observation_id.get();
                let queued_permit = observation_permit.clone();
                let queued_navigation = observation_navigation.clone();
                with_source_observation(id, move |host| {
                    host.emit_navigation_observation(id, &queued_permit, &queued_navigation, epoch);
                });
            },
        ) {
            Ok(observer) => observer,
            Err(error) => {
                eprintln!("engine: required native navigation observer failed: {error}");
                if report_failure {
                    event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                }
                return None;
            }
        };
        // Linux uses a stronger native mapping barrier than Wry's generic
        // visibility API: the Stage performs its first offscreen map and is
        // the only component allowed to restore paint and input. This is also
        // why an unstaged Linux warm spare remains disabled.
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        if view.set_visible(false).is_err() && workflow {
            return None;
        }
        #[cfg(target_os = "windows")]
        let scriptlet = super::scriptlets::ViewScriptlet::default();
        #[cfg(target_os = "windows")]
        self.ensure_view_scriptlets(partition.profile(), &view, &scriptlet);
        #[cfg(any(windows, target_os = "macos"))]
        if crate::ViewConstruction::current().stopping() {
            return None;
        }
        if !event_permit.allows_navigation(url) {
            // WebView construction can pump WebView2 messages. Do not perform
            // the first content load after the outer generation was retired.
            return None;
        }
        #[cfg(all(feature = "agentic-browser", target_os = "macos"))]
        if workflow && !crate::platform::macos::audio::set_muted(&view, true) {
            return None;
        }
        #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
        if workflow && !audio_observer.as_ref()?.mute_background() {
            return None;
        }
        let initial = if native_popup {
            navigation.begin_adopted(url)
        } else {
            navigation.begin(url)
        };
        let Some(epoch) = initial else {
            eprintln!("engine: could not establish initial navigation epoch");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        };
        #[cfg(target_os = "macos")]
        if regular_tab {
            self.webext
                .await_extensions(partition, &view, &event_permit);
        }
        // A document is opened by the request that may read it, never from a
        // kept session.
        #[cfg(target_os = "macos")]
        let restored = (!local_pdf)
            .then(|| {
                self.restore_discarded_state(
                    id.get(),
                    partition,
                    url,
                    &view,
                    &event_permit,
                    &navigation,
                )
            })
            .flatten();
        #[cfg(not(target_os = "macos"))]
        let restored: Option<bool> = None;
        #[cfg(any(windows, target_os = "macos"))]
        if crate::ViewConstruction::current().stopping() {
            return None;
        }
        #[cfg(windows)]
        if local_pdf {
            let permit = event_permit.clone();
            let sink = self.sink.clone();
            let visible = presentation_permit.clone();
            let item = id.get();
            let take = self.chrome.pdf_press(item);
            let link = move |loaded_at, target: Option<&str>| {
                if let Some(url) = crate::platform::imp::document::link_target(
                    take(loaded_at),
                    visible.load(Ordering::Acquire),
                    target,
                ) {
                    permit.emit(
                        &sink,
                        EngineEvent::NewWindowRequested {
                            id: item,
                            url: url.into(),
                        },
                    );
                }
            };
            if let Err(error) =
                crate::platform::imp::document::open(&view, url, event_permit.clone(), link)
            {
                navigation.fail_synchronous(epoch);
                eprintln!(
                    "view-create: document setup failed hr={:#x}",
                    error.code().0
                );
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
                return None;
            }
        }
        // The Windows viewer already issued its marked request above.
        if let Err(error) = if native_popup || (cfg!(windows) && local_pdf) {
            Ok(())
        } else {
            match restored {
                Some(true) => Ok(()),
                #[cfg(target_os = "macos")]
                Some(false) => Err(wry::Error::NativeObjectUnavailable(
                    "native session restoration",
                )),
                _ => view.load_url(url),
            }
        } {
            navigation.fail_synchronous(epoch);
            eprintln!("engine: initial navigation failed: {error}");
            if report_failure {
                event_permit.emit(&self.sink, EngineEvent::ViewCreationFailed { id: id.get() });
            }
            return None;
        }
        if !event_permit.allows_navigation(url) {
            // load_url itself may pump. Dropping here removes the controller
            // before it can be inserted into the live host maps.
            return None;
        }
        #[cfg(target_os = "macos")]
        let delegate = panels.and_then(|panels| super::panels::Delegate::install(&view, panels));
        Some(ObservedView {
            #[cfg(target_os = "macos")]
            _panels: delegate,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            automatic_pip_sequence: Rc::new(Cell::new(0)),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            automatic_pip_after_fullscreen: std::cell::RefCell::new(None),
            favicon_watch: Cell::new(0),
            #[cfg(any(target_os = "macos", windows))]
            position_read: Cell::new(false),
            restore_cover: None,
            #[cfg(target_os = "macos")]
            insecure_autofill: Cell::new(None),
            media_watch: Cell::new((0, false)),
            tracks,
            #[cfg(target_os = "windows")]
            _favicon_observer: favicon_observer,
            #[cfg(target_os = "macos")]
            _capture_observer: capture_observer,
            #[cfg(target_os = "macos")]
            _audio_observer: audio_observer,
            #[cfg(target_os = "windows")]
            audio_observer,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            _fullscreen_observer: fullscreen_observer,
            replay_safety,
            discard_probe_lease: std::cell::RefCell::new(None),
            #[cfg(target_os = "macos")]
            final_discard: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            discard_settle_timer: std::cell::RefCell::new(None),
            #[cfg(target_os = "windows")]
            request_witness,
            #[cfg(target_os = "windows")]
            scriptlet,
            #[cfg(target_os = "windows")]
            extension_window: Cell::new(None),
            #[cfg(target_os = "windows")]
            windows_final_discard: None,
            #[cfg(target_os = "windows")]
            discard_deadline: None,
            #[cfg(target_os = "windows")]
            suspend_deadline: None,
            #[cfg(target_os = "windows")]
            suspend_attempt: None,
            #[cfg(windows)]
            preview,
            #[cfg(all(windows, debug_assertions, feature = "measure"))]
            last_show: Rc::default(),
            #[cfg(all(windows, debug_assertions, feature = "measure"))]
            last_suspend: Cell::new(None),
            #[cfg(target_os = "windows")]
            results_capture: None,
            site_scope,
            #[cfg(target_os = "macos")]
            popup_policy,
            content_styles: Arc::new(super::content_styles::DocumentStyleState::default()),
            #[cfg(target_os = "macos")]
            file_uploads,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            http_auth,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            certificates,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            download_surface_intent,
            event_permit,
            navigation,
            presentation_permit,
            applied_zoom,
            #[cfg(target_os = "macos")]
            surface_scale: 1.,
            presentable: false,
            presentation_announced: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            paint_cover: None,
            title_ready: None,
            nonpresentable_bootstrap: (!report_failure && !native_popup).then_some(epoch),
            #[cfg(target_os = "windows")]
            _crash_observer: crash_observer,
            #[cfg(target_os = "windows")]
            _accelerator_registration: accelerator_registration,
            #[cfg(target_os = "windows")]
            _zoom_registration: zoom_registration,
            #[cfg(target_os = "windows")]
            _security_policy: security_policy,
            content_policy_registration: Some(content_policy_registration),
            _observer: observer,
            #[cfg(target_os = "windows")]
            cleanup_profile: partition.profile(),
            #[cfg(target_os = "windows")]
            native_close_attempted: false,
            #[cfg(target_os = "windows")]
            native_terminal_failure: self.native_terminal_failure.clone(),
            find: None,
            #[cfg(any(target_os = "macos", windows))]
            notices,
            #[cfg(target_os = "macos")]
            store_button,
            #[cfg(any(target_os = "macos", windows))]
            sign_in,
            #[cfg(target_os = "windows")]
            store_button: Default::default(),
            #[cfg(all(
                feature = "agentic-browser",
                any(target_os = "macos", target_os = "windows")
            ))]
            page_reader,
            #[cfg(all(
                feature = "agentic-browser",
                any(target_os = "macos", target_os = "windows")
            ))]
            workflow,
            view,
            native_resource: None,
        })
    }
}

/// Why a profile's WebView2 environment could not be established.
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WindowsProfileEnvironmentFailure {
    /// Admission is closed or another construction holds the profile.
    Busy,
    /// The retained environment belongs to a different storage root.
    Mismatch,
    /// The page-inert bootstrap controller failed to build or close.
    Construction,
    /// The same failure, where one more try is safe.
    Retryable,
}

/// A page-inert, counted native owner that bridges environment bootstrap
/// into the first real controller of a new environment. It never loads a
/// site. A new browser process left with no controller starts shutting down,
/// and a controller that attaches meanwhile can find the profile's cookie
/// store empty, so the caller keeps this until its first controller is built
/// and cross-checked. A Work site page may also borrow it, while no tab of
/// the profile is open, as the person's own profile for one bounded cookie
/// sync. Dropping it closes it; failed close retains the exact native debt.
#[cfg(target_os = "windows")]
#[must_use = "a new browser must keep a controller until its first real one attaches"]
pub(super) struct WindowsEnvironmentBootstrap {
    view: wry::WebView,
    profile: zephium_core::ids::ProfileId,
    resource: Option<super::resources::NativeResourceLease>,
}
#[cfg(all(target_os = "windows", feature = "agentic-browser"))]
impl WindowsEnvironmentBootstrap {
    /// The person's own profile cookies, through this controller of that
    /// profile in the exact expected environment.
    pub(super) fn profile_cookie_manager(
        &self,
        expected_environment: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
    ) -> Result<
        webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CookieManager,
        zephium_agentic::ContextCookieTransferFailure,
    > {
        crate::platform::imp::selected_profile_cookie_manager(&self.view, expected_environment)
    }
    pub(super) const fn profile(&self) -> zephium_core::ids::ProfileId {
        self.profile
    }
}
#[cfg(target_os = "windows")]
impl Drop for WindowsEnvironmentBootstrap {
    fn drop(&mut self) {
        if let Err(debt) = wry::WebViewExtWindows::close(&mut self.view) {
            super::queue_windows_cleanup_debt(
                self.profile,
                super::OwnedWindowsCleanupDebt::new(debt, self.resource.take()),
            );
        }
    }
}

#[cfg(target_os = "windows")]
impl EngineHost {
    /// Establishes or rejoins a profile's environment at one exact
    /// already-authorized storage root. Without a live environment, one
    /// page-inert controller is created solely to obtain it and handed back:
    /// the caller drops it once its own first controller is built.
    pub(super) fn ensure_windows_profile_environment_at_path(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        deadline: std::time::Instant,
        path: std::path::PathBuf,
        extensions_enabled: bool,
    ) -> Result<Option<WindowsEnvironmentBootstrap>, WindowsProfileEnvironmentFailure> {
        self.ensure_windows_profile_environment_impl(
            profile,
            deadline,
            path,
            extensions_enabled,
            false,
        )
    }

    /// Keep the exact bootstrap generation alive until a Work controller owns
    /// the same environment, starting a new bootstrap even when the
    /// environment is already live.
    #[cfg_attr(
        all(target_os = "windows", not(feature = "agentic-browser")),
        allow(dead_code)
    )]
    pub(super) fn begin_windows_work_profile_environment(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        deadline: std::time::Instant,
        path: std::path::PathBuf,
        extensions_enabled: bool,
    ) -> Result<Option<WindowsEnvironmentBootstrap>, WindowsProfileEnvironmentFailure> {
        self.ensure_windows_profile_environment_impl(
            profile,
            deadline,
            path,
            extensions_enabled,
            true,
        )
    }

    fn ensure_windows_profile_environment_impl(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        deadline: std::time::Instant,
        path: std::path::PathBuf,
        extensions_enabled: bool,
        retain_bootstrap: bool,
    ) -> Result<Option<WindowsEnvironmentBootstrap>, WindowsProfileEnvironmentFailure> {
        #[cfg(feature = "agentic-browser")]
        let route = self
            .anonymous_work_environments
            .values()
            .find(|entry| entry.native_profile == profile)
            .map_or(profile, |entry| entry.profile);
        #[cfg(not(feature = "agentic-browser"))]
        let route = profile;
        let arguments = crate::network::profile_arguments(route)
            .ok_or(WindowsProfileEnvironmentFailure::Mismatch)?;
        self.collect_pending_windows_cleanup_debts();
        if std::time::Instant::now() >= deadline
            || self.windows_view_admission_blocked(profile)
            || !self.windows_profile_process_group_capacity_allows(profile)
        {
            return Err(WindowsProfileEnvironmentFailure::Busy);
        }
        let startup = if extensions_enabled {
            Some(
                self.windows_extension_startup(profile, &path)
                    .map_err(|_| WindowsProfileEnvironmentFailure::Mismatch)?,
            )
        } else {
            None
        };
        let existing_environment = self.environments.get(&profile).cloned();
        let mut browser_running = false;
        if let Some(environment) = &existing_environment {
            if extensions_enabled
                && startup
                    .as_ref()
                    .is_none_or(|startup| !startup.initialized.get())
            {
                return Err(WindowsProfileEnvironmentFailure::Mismatch);
            }
            crate::platform::imp::attest_environment(environment, &path)
                .map_err(|_| WindowsProfileEnvironmentFailure::Mismatch)?;
            if !retain_bootstrap {
                return Ok(None);
            }
            let prior_exit_settled =
                self.settle_idle_windows_work_generation(profile, environment, None, deadline);
            // An empty controller cohort need not appear in GetProcessInfos.
            // Rejoin only the retained running HANDLE and exact pending exit
            // generation; the new bootstrap must then recapture that identity.
            let current = self.browser_processes.get(&profile).is_some_and(|process| {
                self.browser_process_exit_observers
                    .get(&profile)
                    .is_some_and(|observer| {
                        process.is_running()
                            && observer.is_pending()
                            && observer.expected_process_id() == process.id()
                            && self.browser_version_observers.contains_key(&profile)
                    })
            });
            if !current && !prior_exit_settled {
                return Err(WindowsProfileEnvironmentFailure::Busy);
            }
            browser_running = current;
        }
        if super::profiles::bootstrap_starts_browser(
            existing_environment.is_some(),
            browser_running,
        ) && !super::profiles::expect_private_browser(&self.private_runtime, &path)
        {
            return Err(WindowsProfileEnvironmentFailure::Construction);
        }
        let mut construction_resource = Some(
            self.native_resources
                .try_acquire(NativeResourceClass::TransientConstruction)
                .map_err(|error| {
                    if error == NativeResourceAdmissionError::AccountingInvariant {
                        self.native_resource_accounting_failed = true;
                    }
                    WindowsProfileEnvironmentFailure::Busy
                })?,
        );
        let observed_environment: Rc<RefCell<Option<ICoreWebView2Environment>>> =
            Rc::new(RefCell::new(None));
        let capture_failed = Rc::new(Cell::new(false));
        let parent = super::ParentHandle(self.parent.0);

        let api_path = crate::platform::windows::webview2_user_data_path(&path)
            .map_err(|_| WindowsProfileEnvironmentFailure::Mismatch)?;
        let step = Rc::new(Cell::new("environment"));
        let starting = existing_environment.is_none().then(|| {
            crate::platform::imp::StartingBrowser::new(super::profiles::profile_exit_handler(
                profile,
            ))
        });
        let builder = {
            let early = starting.clone();
            let controller_step = step.clone();
            let observed = observed_environment.clone();
            let capture_failed = capture_failed.clone();
            let context = self
                .web_contexts
                .entry(profile)
                .or_insert_with(|| wry::WebContext::new(Some(api_path)));
            let builder = WebViewBuilder::new_with_web_context(context)
                .with_bounds(wry::Rect {
                    position: Position::Logical(LogicalPosition::new(0.0, 0.0)),
                    size: Size::Logical(LogicalSize::new(1.0, 1.0)),
                })
                .with_visible(false)
                .with_focused(false)
                .with_devtools(false)
                .with_autoplay(false)
                .with_fullscreen_enabled(false)
                .with_picture_in_picture_enabled(false)
                .with_general_autofill_enabled(false)
                .with_navigation_handler(|target| target == "about:blank")
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .with_permission_handler(|_| wry::PermissionResponse::Deny)
                .with_download_policy(DownloadPolicy::DenyWithoutMetadata)
                .with_page_close_policy(wry::PageClosePolicy::Ignore);
            use wry::WebViewBuilderExtWindows;
            let builder = builder
                .with_additional_browser_args(arguments)
                .with_browser_accelerator_keys(false)
                // The same as a page's, or this profile's pages are refused.
                .with_scroll_bar_style(wry::ScrollBarStyle::FluentOverlay)
                .with_environment_created_handler(move |environment| {
                    let Ok(mut slot) = observed.try_borrow_mut() else {
                        capture_failed.set(true);
                        return;
                    };
                    if slot.is_some() {
                        capture_failed.set(true);
                        return;
                    }
                    *slot = Some(environment.clone());
                    drop(slot);
                    controller_step.set("controller");
                    if let Some(early) = &early {
                        early.watch(environment);
                    }
                });
            let builder = if let Some(environment) = existing_environment {
                builder.with_environment(environment)
            } else {
                builder
            };
            let early = starting.clone();
            let init_step = step.clone();
            let builder = builder.with_controller_initialization_hook(move |environment, core| {
                if let Some(early) = &early {
                    early.controller(environment, core);
                }
                init_step.set("protection");
                crate::reputation::configure(core)?;
                init_step.set("view-init");
                Ok(())
            });
            if let Some(startup) = startup {
                let startup_step = step.clone();
                builder.with_browser_extension_startup_gate(move |environment, core| {
                    startup_step.set("extension-policy");
                    startup.authenticate(environment, core)
                })
            } else {
                builder
            }
        };

        let _construction =
            crate::ViewConstruction::begin().ok_or(WindowsProfileEnvironmentFailure::Busy)?;
        if !self.construction_unproven.insert(profile) {
            return Err(WindowsProfileEnvironmentFailure::Busy);
        }
        let mut built = builder.build_as_child(&parent);
        #[cfg(feature = "native-agentic-work-lifetime-diagnostic")]
        {
            use wry::WebViewExtWindows;
            let mut bootstrap_pid = 0;
            let bootstrap_pid = built.as_ref().ok().and_then(|view| {
                // SAFETY: this diagnostic reads the exact live bootstrap core
                // on its owning apartment; no process authority is changed.
                unsafe { view.webview().BrowserProcessId(&mut bootstrap_pid) }
                    .ok()
                    .map(|()| bootstrap_pid)
            });
            let live_work_views = self
                .work_resources
                .values()
                .filter(|resource| {
                    resource
                        .view
                        .as_ref()
                        .is_some_and(|view| view.work_native_profile() == Some(profile))
                })
                .count();
            eprintln!("windows-work-construction: stage=bootstrap_process bootstrap_pid={bootstrap_pid:?} retained_pid={:?} live_work_views={live_work_views}; content=redacted", self.browser_processes.get(&profile).map(|process| process.id()));
        }
        let transient = built
            .as_ref()
            .is_err_and(|error| native_failure("bootstrap", step.get(), error));
        let environment = observed_environment
            .try_borrow_mut()
            .map(|mut environment| environment.take())
            .unwrap_or_else(|_| {
                capture_failed.set(true);
                None
            })
            .or_else(|| built.as_ref().ok().map(wry::WebViewExtWindows::environment));
        if capture_failed.get() {
            self.quarantine_unverifiable_windows_profile(profile);
        }
        let mut failure = environment
            .ok_or(WindowsProfileEnvironmentFailure::Construction)
            .and_then(|environment| {
                if self
                    .settle_failed_start(
                        profile,
                        built.as_ref().err(),
                        starting.as_ref(),
                        &environment,
                        &path,
                        deadline.min(std::time::Instant::now() + std::time::Duration::from_secs(2)),
                    )
                    .is_some()
                {
                    return Err(WindowsProfileEnvironmentFailure::Construction);
                }
                if crate::platform::imp::attest_environment(&environment, &path).is_err() {
                    self.quarantine_unverifiable_windows_profile(profile);
                    return Err(WindowsProfileEnvironmentFailure::Mismatch);
                }
                self.capture_windows_environment_impl(
                    profile,
                    environment,
                    retain_bootstrap.then_some(deadline),
                    starting.as_deref(),
                )
                .map_err(|_| WindowsProfileEnvironmentFailure::Construction)?;
                Ok(())
            })
            .err();
        if !self.failed_starts.contains_key(&profile) {
            self.construction_unproven.remove(&profile);
        }

        let construction_debts = wry::pending_webview2_cleanup_debts();
        if !construction_debts.is_empty() {
            if built.is_ok() || construction_debts.len() != 1 {
                self.fail_windows_cleanup_invariant();
            }
            for debt in construction_debts {
                let resource = construction_resource.take().or_else(|| {
                    self.native_resources
                        .try_acquire(NativeResourceClass::TeardownDebt)
                        .ok()
                });
                let debt = super::OwnedWindowsCleanupDebt::new(debt, resource);
                if !debt.accounted_as_debt() {
                    self.native_resource_accounting_failed = true;
                }
                self.retain_windows_cleanup_debt(profile, debt);
            }
        }
        if wry::webview2_cleanup_overflowed() {
            self.fail_windows_cleanup_invariant();
        }
        self.collect_pending_windows_cleanup_debts();

        if let Ok(view) = built.as_mut() {
            if failure.is_none()
                && let Err(error) = crate::platform::imp::configure(view, 0.0, false, &path)
            {
                eprintln!("extensions: native bootstrap hardening failed: {error:?}");
                failure = Some(WindowsProfileEnvironmentFailure::Construction);
            }
            if failure.is_none() && std::time::Instant::now() < deadline {
                let view = built.map_err(|_| WindowsProfileEnvironmentFailure::Construction)?;
                return Ok(Some(WindowsEnvironmentBootstrap {
                    view,
                    profile,
                    resource: construction_resource.take(),
                }));
            }
            if let Err(debt) = wry::WebViewExtWindows::close(view) {
                let debt = super::OwnedWindowsCleanupDebt::new(debt, construction_resource.take());
                if !debt.accounted_as_debt() {
                    self.native_resource_accounting_failed = true;
                }
                self.retain_windows_cleanup_debt(profile, debt);
                failure = Some(WindowsProfileEnvironmentFailure::Construction);
            }
        } else {
            failure.get_or_insert(WindowsProfileEnvironmentFailure::Construction);
        }
        drop(built);
        drop(construction_resource.take());
        if transient && !self.windows_view_admission_blocked(profile) {
            return Err(WindowsProfileEnvironmentFailure::Retryable);
        }
        if let Some(failure) = failure {
            return Err(failure);
        }
        if std::time::Instant::now() >= deadline {
            return Err(WindowsProfileEnvironmentFailure::Busy);
        }
        Ok(None)
    }
}

/// Asked from inside WebKit's callback, so it runs once the host is free.
#[cfg(target_os = "macos")]
fn open_beside(profile: zephium_core::ids::ProfileId, extension: Arc<str>, url: String) {
    super::dispatch::best_effort_with(move |host| {
        host.webext.open_beside(profile, extension, &url);
    });
}

fn wry_document_start_scripts(scripts: &[UserScript]) -> impl Iterator<Item = &UserScript> {
    scripts
        .iter()
        .filter(|script| script.world == World::Page && script.run_at == RunAt::DocumentStart)
}

fn to_wry(r: Rect) -> wry::Rect {
    wry::Rect {
        position: Position::Logical(LogicalPosition::new(r.x, r.y)),
        size: Size::Logical(LogicalSize::new(r.width, r.height)),
    }
}

/// Where a page's download is asked about: the tab itself, or, for a new tab
/// whose first load is the download, the tab that opened it.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn download_ask(
    initial: bool,
    opener: &Option<super::downloads::SiteAsk>,
    item: &Rc<Cell<ItemId>>,
    permit: &EventPermit,
    sink: &super::permits::Sink,
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
) -> super::downloads::SiteAsk {
    if let Some(opener) = opener.as_ref().filter(|_| initial) {
        return opener.clone();
    }
    super::downloads::SiteAsk {
        item: item.clone(),
        permit: permit.clone(),
        sink: sink.clone(),
        site: committed_origin(navigation),
        opened_by_click: false,
    }
}

/// What the shell hears about an app link's source, or None when it is not
/// heard at all: a frame from another site, such as an ad, only when the
/// person clicked in it. A frame of the tab's own site speaks for the tab.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn heard_app_link_source(
    source: zephium_core::navigation::AppLinkSource,
    committed: Option<&zephium_core::permissions::PageOrigin>,
    user_gesture: bool,
) -> Option<zephium_core::navigation::AppLinkSource> {
    use zephium_core::navigation::AppLinkSource;
    match source {
        AppLinkSource::Frame(origin) if committed == Some(&origin) => Some(AppLinkSource::Page),
        AppLinkSource::Frame(_) if !user_gesture => None,
        source => Some(source),
    }
}

/// Who asked, from WebKit's source frame. None for a frame other than the
/// main one whose site cannot be named.
#[cfg(target_os = "macos")]
fn apple_app_link_source(
    source: Option<&wry::AppleNavigationSource>,
) -> Option<zephium_core::navigation::AppLinkSource> {
    use zephium_core::navigation::AppLinkSource;
    let Some(source) = source else {
        return Some(AppLinkSource::Unknown);
    };
    match zephium_core::permissions::PageOrigin::from_native_components(
        &source.scheme,
        &source.host,
        (source.port != 0).then_some(source.port),
    ) {
        Ok(origin) => Some(AppLinkSource::Frame(origin)),
        Err(_) if source.is_main_frame => Some(AppLinkSource::Page),
        Err(_) => None,
    }
}

/// Who asked, from WebView2's `InitiatingOrigin`. It names the top document
/// and frames alike, so an origin that is no site cannot be told apart from
/// the tab's own and is treated as unknown; empty means the browser itself
/// navigated.
#[cfg(any(target_os = "windows", test))]
fn webview2_app_link_source(origin: Option<&str>) -> zephium_core::navigation::AppLinkSource {
    use zephium_core::navigation::AppLinkSource;
    origin
        .and_then(|origin| url::Url::parse(origin).ok())
        .and_then(|origin| zephium_core::permissions::PageOrigin::from_url(&origin).ok())
        .map_or(AppLinkSource::Unknown, AppLinkSource::Frame)
}

/// The origin of the document the view has committed, if any.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn committed_origin(
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
) -> Option<zephium_core::permissions::PageOrigin> {
    navigation
        .committed_snapshot()
        .and_then(|(_, url)| url::Url::parse(&url).ok())
        .and_then(|url| zephium_core::permissions::PageOrigin::from_url(&url).ok())
}

pub(super) fn raw_content_permission(kind: wry::PermissionKind) -> wry::PermissionResponse {
    raw_content_permission_on(kind, cfg!(windows))
}

/// What a human tab answers for each kind; `windows` asks WebView2 to show
/// its own prompt for the kinds a browser asks about.
pub(super) fn raw_content_permission_on(
    kind: wry::PermissionKind,
    windows: bool,
) -> wry::PermissionResponse {
    use wry::PermissionKind as Kind;
    match kind {
        Kind::Camera
        | Kind::Microphone
        | Kind::Geolocation
        | Kind::Notifications
        | Kind::ClipboardRead
        | Kind::Midi
        | Kind::Sensors
        | Kind::LocalFonts
            if windows =>
        {
            wry::PermissionResponse::Prompt
        }
        _ => wry::PermissionResponse::Deny,
    }
}

#[cfg(test)]
mod tests;

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn failure_reason(failure: wry::NavigationFailure) -> NavigationFailureReason {
    match failure {
        wry::NavigationFailure::Offline => NavigationFailureReason::Offline,
        wry::NavigationFailure::HostNotFound => NavigationFailureReason::HostNotFound,
        wry::NavigationFailure::Unreachable => NavigationFailureReason::Unreachable,
        wry::NavigationFailure::TimedOut => NavigationFailureReason::TimedOut,
        wry::NavigationFailure::Insecure => NavigationFailureReason::Insecure,
        wry::NavigationFailure::Certificate(problem) => {
            use zephium_core::certificates::CertificateProblem as Problem;
            NavigationFailureReason::Certificate(match problem {
                wry::CertificateProblem::Expired => Problem::Expired,
                wry::CertificateProblem::Untrusted => Problem::Untrusted,
                wry::CertificateProblem::NameMismatch => Problem::NameMismatch,
                wry::CertificateProblem::Revoked => Problem::Revoked,
                wry::CertificateProblem::Other => Problem::Other,
            })
        }
        wry::NavigationFailure::Blocked => NavigationFailureReason::Blocked(
            zephium_core::ports::engine::NavigationBlockReason::FilterLists,
        ),
        wry::NavigationFailure::SignIn => NavigationFailureReason::SignIn,
        wry::NavigationFailure::Other => NavigationFailureReason::Other,
    }
}
