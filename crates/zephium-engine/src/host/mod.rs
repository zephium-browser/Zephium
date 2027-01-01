#[cfg(feature = "agentic-browser")]
mod agent_context;
#[cfg(all(feature = "agentic-browser", target_os = "windows"))]
mod agent_cookie_source;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod automatic_pip;
#[cfg(all(
    feature = "blocker-bench",
    any(target_os = "macos", target_os = "windows")
))]
mod blocker_bench;
mod blocker_statistics;
#[cfg(all(test, target_os = "windows"))]
mod browser_windows_qualification;
mod browsing_data;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod certificates;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod chrome;
#[cfg(target_os = "macos")]
mod closing;
mod construction;
mod content_rules;
mod content_styles;
mod discard;
mod dispatch;
pub mod panels;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub mod workflow;
#[cfg(windows)]
pub use dispatch::release_main_thread_host;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use dispatch::stage_screen_bounds;
mod capture;
#[cfg(target_os = "macos")]
pub(crate) mod download_files;
#[cfg(target_os = "windows")]
#[path = "download_files_windows.rs"]
mod download_files;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod downloads;
mod element_picker;
#[cfg(target_os = "macos")]
mod extension_action;
mod extension_browser_surface;
mod favicon;
#[cfg(target_os = "macos")]
mod file_uploads;
mod focus;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod fullscreen;
mod generic_styles;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod http_auth;
mod lifecycle;
mod media;
mod navigation;
#[cfg(any(target_os = "macos", windows))]
mod notices;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod page_open;
mod page_ops;
#[cfg(target_os = "macos")]
mod page_permissions;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) mod page_reader;
pub(crate) mod permits;
mod popup_sites;
mod profiles;
mod resources;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod scriptlet_source;
#[cfg(target_os = "macos")]
mod scriptlets;
#[cfg(target_os = "windows")]
#[path = "scriptlets_windows.rs"]
mod scriptlets;
mod scripts;
#[cfg(any(target_os = "macos", windows))]
mod scroll;
#[cfg(all(test, windows))]
pub(crate) const DISCARD_BOOTSTRAP: &str = scripts::DISCARD_SAFETY_BOOTSTRAP_JS;
mod site_permissions;
mod stages;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod store_button;
mod style_worker;
#[cfg(target_os = "macos")]
mod webext;
#[cfg(target_os = "macos")]
pub use webext::{extension_appearance, extension_window};
#[cfg(target_os = "macos")]
mod webext_downloads;
#[cfg(target_os = "windows")]
mod webext_windows;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) mod work_frames;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
mod work_resource;
#[cfg(feature = "agentic-browser")]
pub(crate) use work_resource::visual_store::{FreshNativeStore, FreshStoreLoss};
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod work_session_presence;
#[cfg(all(feature = "agentic-browser", target_os = "windows"))]
mod work_windows;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) use work_resource::notify_work_resource;

#[cfg(test)]
pub(crate) use dispatch::make_unavailable_for_test;
#[cfg(target_os = "macos")]
pub(crate) use dispatch::try_perform_extension_command;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) use dispatch::try_with_agent_context_terminal;
pub(crate) use dispatch::try_with_discard_state_erasure;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) use dispatch::try_with_window_release;
#[cfg(target_os = "macos")]
pub(crate) use dispatch::with_extension_browser_request_terminal;
#[cfg(target_os = "macos")]
pub(crate) use dispatch::with_page_permission_terminal;
#[cfg(feature = "agentic-browser")]
pub(crate) use dispatch::{agent_context_terminal_depth_for_audit, try_with_agent_context};
pub(crate) use dispatch::{
    best_effort_with, install, shutdown, try_with, try_with_close, try_with_profile_erasure,
};
#[cfg(windows)]
pub(crate) use dispatch::{private_browser, register_surface, running_downloads, surface_busy};
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use profiles::release_linux_erasure_obligations;
#[cfg(target_os = "macos")]
pub(crate) use profiles::release_macos_erasure_obligation;
#[cfg(all(target_os = "macos", feature = "agentic-browser-qa"))]
pub(crate) use scripts::protected_script_specs_for_native_probe;

#[cfg(target_os = "windows")]
use dispatch::queue_windows_cleanup_debt;
#[cfg(target_os = "windows")]
pub(crate) use dispatch::with_discard_terminal;
use permits::{EventPermit, Sink};
use profiles::ProfilePersistenceClass;
pub(crate) use resources::NativeResourceLease;
use resources::NativeResourceLedger;
#[cfg(target_os = "macos")]
pub(crate) use scriptlets::{prepare_private_scriptlets, remove_child};

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use wry::WebView;

use crate::navigation_epoch::{NavigationEpoch, NavigationEpochTracker};
use zephium_core::blocker::ContentPolicyGeneration;
use zephium_core::extensions::ExtensionBrowserSurface;
use zephium_core::ids::{ItemId, ProfileId, WindowId};
use zephium_core::ports::engine::{Partition, Shortcut};
#[cfg(target_os = "macos")]
use {crate::platform::imp::ContentStage, objc2::rc::Retained};

#[cfg(target_os = "windows")]
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;

#[cfg(target_os = "windows")]
const MAX_WINDOWS_CLEANUP_DEBTS: usize = resources::MAX_NATIVE_TEARDOWN_DEBTS;
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct ParentHandle(RawWindowHandle);

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl HasWindowHandle for ParentHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the parent is the app window, which outlives every child
        // content webview created from it.
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

// A prebuilt hidden webview: renderer spawn costs hundreds of ms on weak
// machines, so the next navigation adopts this one and rebinds its id.
struct Spare {
    partition: Partition,
    view: ObservedView,
    id: Rc<Cell<ItemId>>,
}

// Keep native observer registrations adjacent to their WebView and drop them
// first. Platform observers never strongly capture this wrapper or WebView.
struct ObservedView {
    #[cfg(target_os = "macos")]
    _panels: Option<objc2::rc::Retained<panels::Delegate>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    automatic_pip_sequence: Rc<Cell<u64>>,
    // A tab left while its page was still leaving element fullscreen offers
    // its video once the page is out.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    automatic_pip_after_fullscreen: std::cell::RefCell<Option<Rc<dyn Fn() -> bool>>>,
    #[cfg(target_os = "macos")]
    _capture_observer: objc2::rc::Retained<crate::platform::macos::capture::CaptureObserver>,
    #[cfg(target_os = "macos")]
    _audio_observer: Option<objc2::rc::Retained<crate::platform::macos::audio::AudioObserver>>,
    #[cfg(target_os = "windows")]
    audio_observer: Option<crate::platform::imp::AudioObserver>,
    #[cfg(target_os = "macos")]
    _fullscreen_observer:
        objc2::rc::Retained<crate::platform::macos::fullscreen::FullscreenObserver>,
    #[cfg(target_os = "windows")]
    _fullscreen_observer: crate::platform::imp::FullscreenObserver,
    #[cfg(target_os = "windows")]
    _favicon_observer: Option<crate::platform::imp::FaviconObserver>,
    // Which icon watch of this view's document is current; an older watch's
    // reports are ignored.
    favicon_watch: Cell<u64>,
    #[cfg(any(target_os = "macos", windows))]
    position_read: Cell<bool>,
    restore_cover: Option<(
        NavigationEpoch,
        zephium_core::ports::engine::TabRestoreCover,
    )>,
    // The document an AutoFill warning was shown for; an approval fills only
    // that document.
    #[cfg(target_os = "macos")]
    insecure_autofill: Cell<Option<crate::navigation_epoch::NavigationEpoch>>,
    // The media watch's generation, and whether it is running.
    media_watch: Cell<(u64, bool)>,
    tracks: Rc<capture::Tracks>,
    replay_safety: Rc<discard::ReplaySafety>,
    discard_probe_lease: std::cell::RefCell<Option<discard::ProbeLease>>,
    #[cfg(target_os = "macos")]
    final_discard: Option<Rc<discard::FinalDiscard>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    discard_settle_timer: std::cell::RefCell<Option<crate::platform::imp::ContentPolicyTimeout>>,
    #[cfg(target_os = "windows")]
    request_witness: Option<crate::platform::imp::RequestWitness>,
    #[cfg(target_os = "windows")]
    scriptlet: scriptlets::ViewScriptlet,
    // The DevTools window id of this exact controller, which never changes:
    // asked once instead of on every extension toolbar refresh.
    #[cfg(target_os = "windows")]
    extension_window: Cell<Option<i64>>,
    #[cfg(target_os = "windows")]
    windows_final_discard: Option<Arc<discard::WindowsFinalDiscard>>,
    #[cfg(target_os = "windows")]
    discard_deadline: Option<crate::platform::imp::ContentPolicyTimeout>,
    #[cfg(target_os = "windows")]
    suspend_deadline: Option<crate::platform::imp::ContentPolicyTimeout>,
    #[cfg(target_os = "windows")]
    suspend_attempt: Option<Arc<discard::SuspendAttempt>>,
    #[cfg(windows)]
    preview: Rc<crate::platform::imp::preview::Preview>,
    #[cfg(all(windows, debug_assertions, feature = "measure"))]
    last_show: Rc<Cell<Option<&'static str>>>,
    #[cfg(all(windows, debug_assertions, feature = "measure"))]
    last_suspend: Cell<Option<(bool, bool)>>,
    #[cfg(target_os = "windows")]
    results_capture: Option<Rc<crate::platform::imp::tab_preview::ResultsCapture>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    paint_cover: Option<crate::platform::imp::PaintCover>,
    site_scope: Rc<content_styles::ViewSiteScope>,
    #[cfg(target_os = "macos")]
    popup_policy: Rc<popup_sites::ViewPopupPolicy>,
    content_styles: Arc<content_styles::DocumentStyleState>,
    #[cfg(target_os = "macos")]
    file_uploads: Rc<file_uploads::FileUploadBroker>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    http_auth: Rc<http_auth::HttpAuthBroker>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    certificates: Rc<certificates::CertificateWatch>,
    // A current layout may request a view before its first document commits
    // (for example a download URL entered in a new tab). This permits only a
    // native download decision, never document presentation or file access.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    download_surface_intent: Arc<AtomicBool>,
    event_permit: EventPermit,
    navigation: NavigationEpochTracker,
    // Shared with every stage that can reveal this exact physical view.
    // Wry's commit guard flips it false synchronously before any native hide
    // can re-enter layout; verified exact privileged-chrome application is
    // the sole true transition for this generation.
    presentation_permit: Arc<AtomicBool>,
    // Native page zoom is per-view state. This is advanced only after Wry's
    // platform call succeeds and is returned with every settlement, making a
    // newest-per-item result authoritative even if intermediate results are
    // coalesced before the shell processes them.
    //
    // Shared with the Windows zoom listener, which tells a zoom made in the
    // page from one this engine applied by comparing against it.
    applied_zoom: Rc<Cell<f64>>,
    #[cfg(target_os = "macos")]
    surface_scale: f64,
    // False until privileged chrome has applied and verified this exact
    // committed main-frame URL/revision and the shell returns the same opaque
    // epoch. It is reset
    // when a warm spare is adopted, so the spare's old about:blank surface
    // can never be revealed.
    presentable: bool,
    // Emitted at most once for the initially hidden navigation. Native finish
    // may idempotently re-drive the same fact if queue coalescing replaced the
    // original commit notification.
    presentation_announced: Option<NavigationEpoch>,
    // Page titles have no portable native navigation identifier. They become
    // admissible only after this exact identity-bearing navigation finished;
    // transitional callbacks are discarded and the finished document's
    // current native title is queried under URL/epoch revalidation instead.
    title_ready: Option<NavigationEpoch>,
    // A warm spare's private about:blank commit predates logical ownership
    // and can never be used as a recovery surface for its adopted tab.
    nonpresentable_bootstrap: Option<NavigationEpoch>,
    #[cfg(target_os = "windows")]
    _crash_observer: crate::platform::imp::CrashObserver,
    #[cfg(target_os = "windows")]
    _accelerator_registration: Option<crate::platform::imp::AcceleratorRegistration>,
    #[cfg(target_os = "windows")]
    _zoom_registration: crate::platform::imp::ZoomRegistration,
    #[cfg(target_os = "windows")]
    _security_policy: crate::platform::imp::SecurityPolicy,
    // `AllowAll` also has an explicit no-op registration. An absent field is
    // never used to authorize browsing. `Option` exists solely so teardown
    // can retire it before closing the native controller.
    content_policy_registration: Option<crate::platform::imp::ContentPolicyRegistration>,
    _observer: crate::platform::imp::InstalledNavigationObserver,
    #[cfg(target_os = "windows")]
    cleanup_profile: ProfileId,
    #[cfg(target_os = "windows")]
    native_close_attempted: bool,
    #[cfg(target_os = "windows")]
    native_terminal_failure: Arc<dyn Fn(&'static str) + Send + Sync>,
    // Before `view`, so a running search is stopped while its view lives.
    find: Option<crate::platform::imp::FindSession>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    notices: Option<notices::Slot>,
    #[cfg(any(target_os = "macos", windows))]
    store_button: store_button::StoreButtonSlot,
    #[cfg(any(target_os = "macos", windows))]
    sign_in: Option<crate::platform::imp::sign_in::SignInForms>,
    // Before `view`: the Ask panel's reader removes its scripts and
    // handlers from the view's controller while the view lives.
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    page_reader: page_reader::ReaderSlot,
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    workflow: bool,
    view: WebView,
    // Keep this after `view`: fields drop in declaration order, so the native
    // WebView wrapper completes its teardown path before capacity can be
    // reissued. On Windows a failed explicit close takes and transfers the
    // lease to the retained cleanup debt instead.
    native_resource: Option<NativeResourceLease>,
}

/// A failed WebView2 close keeps the exact resource lease until every native
/// teardown step succeeds. A refused class transfer also retains the original
/// lease and is marked unaccounted so the host can quarantine construction;
/// it never releases capacity for a native object that may still exist.
#[cfg(target_os = "windows")]
struct OwnedWindowsCleanupDebt {
    debt: wry::WebView2CleanupDebt,
    _native_resource: Option<NativeResourceLease>,
    accounted_as_debt: bool,
    native_parent: Option<Box<dyn std::any::Any>>,
}

#[cfg(target_os = "windows")]
impl OwnedWindowsCleanupDebt {
    fn new(
        debt: wry::WebView2CleanupDebt,
        mut native_resource: Option<NativeResourceLease>,
    ) -> Self {
        let accounted_as_debt = native_resource
            .as_mut()
            .is_some_and(|resource| resource.mark_as_teardown_debt().is_ok());
        Self {
            debt,
            _native_resource: native_resource,
            accounted_as_debt,
            native_parent: None,
        }
    }

    fn with_parent(mut self, parent: impl std::any::Any) -> Self {
        self.native_parent = Some(Box::new(parent));
        self
    }

    fn retry(&mut self) -> Result<(), wry::WebView2CleanupFailure> {
        self.debt.retry()
    }

    fn accounted_as_debt(&self) -> bool {
        self.accounted_as_debt
    }
}

#[cfg(target_os = "windows")]
impl Drop for OwnedWindowsCleanupDebt {
    fn drop(&mut self) {
        if !self.debt.is_complete() {
            // Wry's debt destructor retains the apartment-bound native
            // obligation in its fallback registry. There is no channel for
            // carrying our lease with that raw fallback entry, so leak only
            // the accounting lease as a permanent fail-closed reservation.
            // Releasing it here could authorize a replacement around an
            // unproven controller/HWND teardown.
            if let Some(parent) = self.native_parent.take() {
                std::mem::forget(parent);
            }
            if let Some(native_resource) = self._native_resource.take() {
                std::mem::forget(native_resource);
            }
        }
    }
}

impl Drop for ObservedView {
    fn drop(&mut self) {
        // Revoke before native observers and the WebView are dropped. Any
        // callback already queued elsewhere still carries this permit and is
        // rejected even if the shell reuses the same logical ItemId.
        #[cfg(all(feature = "agentic-browser", target_os = "macos"))]
        if self.workflow {
            crate::platform::macos::passive_page::unregister(
                &crate::platform::imp::native_webview(&self.view),
            );
        }
        #[cfg(windows)]
        self.preview.close();
        self.event_permit.revoke();
        self.navigation.revoke();
        #[cfg(windows)]
        self.tracks.pending.clear();
        #[cfg(target_os = "windows")]
        self.results_capture.take();
        #[cfg(target_os = "macos")]
        self.file_uploads.cancel();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.http_auth.cancel();
        let policy_cleanup_failed = self
            .content_policy_registration
            .take()
            .is_some_and(|registration| registration.retire().is_err());
        #[cfg(target_os = "windows")]
        {
            if policy_cleanup_failed {
                (self.native_terminal_failure)(
                    "content-policy registration could not be retired before controller close",
                );
            }
            use wry::WebViewExtWindows;
            if !self.native_close_attempted {
                crate::platform::imp::middle_click::forget_view(self.view.hwnd());
                self.native_close_attempted = true;
                if let Err(debt) = self.view.close() {
                    let debt = OwnedWindowsCleanupDebt::new(debt, self.native_resource.take());
                    if !debt.accounted_as_debt() {
                        (self.native_terminal_failure)(
                            "WebView2 cleanup debt exceeded native resource accounting",
                        );
                    }
                    queue_windows_cleanup_debt(self.cleanup_profile, debt);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        if policy_cleanup_failed {
            eprintln!("content blocker: native registration retirement failed during view drop");
        }
    }
}

impl ObservedView {
    #[cfg(target_os = "windows")]
    fn close_explicit(mut self) -> (Option<OwnedWindowsCleanupDebt>, bool) {
        use wry::WebViewExtWindows;
        self.preview.close();
        self.event_permit.revoke();
        self.navigation.revoke();
        self.tracks.pending.clear();
        let policy_cleanup_failed = self
            .content_policy_registration
            .take()
            .is_some_and(|registration| registration.retire().is_err());
        crate::platform::imp::middle_click::forget_view(self.view.hwnd());
        self.native_close_attempted = true;
        let debt = self
            .view
            .close()
            .err()
            .map(|debt| OwnedWindowsCleanupDebt::new(debt, self.native_resource.take()));
        (debt, policy_cleanup_failed)
    }
}

impl Deref for ObservedView {
    type Target = WebView;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NavigationSnapshot {
    url: Option<String>,
    history: Option<(bool, bool)>,
}

struct AppliedContentPolicy {
    generation: ContentPolicyGeneration,
    cosmetics: Option<Arc<dyn zephium_core::blocker::DocumentStyleProvider>>,
    native: Rc<crate::platform::imp::NativeContentPolicy>,
    #[cfg(not(target_os = "windows"))]
    digest: Option<[u8; 32]>,
}

struct CompilingContentPolicy {
    generation: ContentPolicyGeneration,
    cosmetics: Option<Arc<dyn zephium_core::blocker::DocumentStyleProvider>>,
    navigation: Option<Arc<dyn zephium_core::blocker::NetworkRequestPolicy>>,
    lists: Option<Arc<dyn zephium_core::blocker::NetworkRequestPolicy>>,
    superseded: bool,
}

struct QueuedContentPolicy {
    generation: ContentPolicyGeneration,
    rules: Arc<zephium_core::blocker::ContentRules>,
}

#[cfg(not(target_os = "windows"))]
struct DeclarativeContentPolicyJob {
    digest: [u8; 32],
    encoded: Arc<dyn zephium_core::blocker::DeclarativeRuleText>,
    encoded_bytes: usize,
}

#[cfg(not(target_os = "windows"))]
struct DeclarativeContentPolicyAttempt {
    id: u64,
    digest: [u8; 32],
    encoded_bytes: usize,
    timed_out: bool,
    watchdog: Option<crate::platform::imp::ContentPolicyTimeout>,
    cancellation: Option<crate::platform::imp::ContentPolicyCompilationCancellation>,
}

#[cfg(not(target_os = "windows"))]
#[derive(Clone, Debug, PartialEq, Eq)]
enum ContentRuleCacheGcPhase {
    Enumerating,
    Removing { operation: u16, digest: [u8; 32] },
}

#[cfg(not(target_os = "windows"))]
struct ContentRuleCacheGcAttempt {
    id: u64,
    phase: ContentRuleCacheGcPhase,
    candidates: std::collections::VecDeque<[u8; 32]>,
    next_cursor: usize,
    scan_complete: bool,
    removed_any: bool,
    timed_out: bool,
    watchdog: Option<crate::platform::imp::ContentPolicyTimeout>,
    cancellation: Option<crate::platform::imp::ContentPolicyCacheMaintenanceCancellation>,
}

#[cfg(not(target_os = "windows"))]
enum DeclarativeContentPolicyMaintenance {
    Compilation(DeclarativeContentPolicyAttempt),
    CacheGc(ContentRuleCacheGcAttempt),
}

#[derive(Default)]
struct ProfileContentPolicy {
    applied: Option<AppliedContentPolicy>,
    compiling: Option<CompilingContentPolicy>,
    queued: Option<QueuedContentPolicy>,
    #[cfg(not(target_os = "windows"))]
    previous_known_good_digest: Option<[u8; 32]>,
}

pub(crate) struct EngineHost {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    parent: ParentHandle,
    #[cfg(target_os = "macos")]
    parent_view: Option<objc2::rc::Retained<objc2_app_kit::NSView>>,
    // Content web data never shares a directory or WebContext with the
    // privileged Tauri chrome. A context is further partitioned per profile.
    #[cfg(not(target_os = "macos"))]
    profiles_root: PathBuf,
    #[cfg(not(target_os = "windows"))]
    content_rule_cache: PathBuf,
    #[cfg(target_os = "windows")]
    private_runtime: zephium_core::webview2::RuntimeGeneration,
    #[cfg(feature = "agentic-browser")]
    pub(crate) public_cards: std::collections::HashSet<ProfileId>,
    #[cfg(all(feature = "agentic-browser", any(target_os = "macos", windows)))]
    pub(crate) temporary_reader: page_reader::TemporaryReader,
    views: HashMap<ItemId, ObservedView>,
    // Run-owned agent pages are intentionally absent from ordinary tab,
    // session, stage, navigation-snapshot, and extension-principal maps. The
    // feature-gated private owner is the only native identity projection.
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    agent_contexts: HashMap<zephium_agentic::ContextId, agent_context::AgentOwnedContext>,
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    work_resources: HashMap<zephium_agentic::ContextId, work_resource::WorkNativeResource>,
    // Native cookie callbacks retain their exact port task and deadline owner
    // outside the context map. At most two exist and each destination context
    // carries the matching id, so navigation/lifecycle cannot race mutation.
    #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
    agent_cookie_transfers: HashMap<
        zephium_agentic::ContextCookieTransferId,
        agent_context::AgentPendingCookieTransfer,
    >,
    // An unproven cleanup quarantines only the stable automation subprofile;
    // ordinary Browse/extension principals for the logical profile continue
    // to use their existing environment and default WebView2 profile.
    #[cfg(all(feature = "agentic-browser", target_os = "windows"))]
    agent_cookie_quarantined_profiles: HashSet<ProfileId>,
    native_resources: NativeResourceLedger,
    // Allocates only after an explicit Shell publication. Ordinary inert
    // startup retains the empty map and creates no native delegate graph.
    extension_browser_surfaces: HashMap<ProfileId, ExtensionBrowserSurface>,
    #[cfg(target_os = "macos")]
    page_permissions: page_permissions::PagePermissionBroker,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) downloads: Option<Rc<downloads::Downloads>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_open_authority: Arc<crate::NativeOpenAuthority>,
    native_resource_accounting_failed: bool,
    navigation_snapshots: HashMap<ItemId, NavigationSnapshot>,
    partitions: HashMap<ItemId, Partition>,
    // A ProfileId can never change between disk-backed and ephemeral native
    // storage in one process. Closing, crashing, or erasing a profile does not
    // relax this binding and therefore cannot resurrect a UDF in private mode.
    profile_persistence_classes: HashMap<ProfileId, ProfilePersistenceClass>,
    content_policies: HashMap<ProfileId, ProfileContentPolicy>,
    style_worker: Option<style_worker::StyleWorker>,
    main_dispatch: crate::MainThreadDispatch,
    #[cfg(not(target_os = "windows"))]
    content_rule_preflight: Option<(
        [u8; 32],
        zephium_core::ports::engine::ContentRuleValidationCompletion,
    )>,
    #[cfg(not(target_os = "windows"))]
    preflight_cache_digests: std::collections::VecDeque<[u8; 32]>,
    /// Compiled lists the blocker's own cache still names, such as a list
    /// update checked in an earlier run, kept through cache collection.
    #[cfg(not(target_os = "windows"))]
    retained_cache_digests: Vec<[u8; 32]>,
    blocker_statistics: HashMap<ProfileId, zephium_core::blocker::BlockedLoadCounter>,
    /// Read by every view's navigation policy, so a focus change reaches
    /// views already open without touching them.
    focus_gate: focus::SharedFocusGate,
    blocker_sites: HashMap<ProfileId, content_styles::SitePreferencesSlot>,
    blocker_navigation: HashMap<ProfileId, content_styles::NavigationSlot>,
    popup_sites: HashMap<ProfileId, Rc<popup_sites::PopupSites>>,
    /// Handed from a native new-tab request to the view it builds, so a
    /// download that tab starts at once is asked about on its opener.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_tab_download_ask: Option<downloads::SiteAsk>,
    /// Certificates people chose to continue past, per profile, until quit.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    certificate_exceptions: HashMap<ProfileId, certificates::SharedExceptions>,
    /// Ask panel page styles: validated CSS per registrable site.
    page_styles: HashMap<ProfileId, HashMap<String, Arc<str>>>,
    picker: Option<Arc<element_picker::PickerSession>>,
    next_picker: u64,
    // Declarative native objects are content-addressed by the SHA-256 of the
    // exact encoded JSON. Weak entries let identical policy generations and
    // profiles share one compiled 10–30 MiB object without pinning stale
    // artifacts after the last profile replaces them.
    declarative_content_policy_cache:
        HashMap<[u8; 32], std::rc::Weak<crate::platform::imp::NativeContentPolicy>>,
    // At most one native WebKit operation exists process-wide. Compilation
    // and namespace-owned cache maintenance share this typed slot, so an
    // asynchronous cleanup can never overlap a lookup/save/compile.
    declarative_content_policy_compilations:
        HashMap<[u8; 32], Vec<(ProfileId, ContentPolicyGeneration)>>,
    #[cfg(not(target_os = "windows"))]
    declarative_content_policy_queue: std::collections::VecDeque<DeclarativeContentPolicyJob>,
    #[cfg(not(target_os = "windows"))]
    active_declarative_content_policy_maintenance: Option<DeclarativeContentPolicyMaintenance>,
    #[cfg(not(target_os = "windows"))]
    declarative_content_policy_bytes: usize,
    #[cfg(not(target_os = "windows"))]
    next_declarative_content_policy_maintenance_attempt: u64,
    #[cfg(not(target_os = "windows"))]
    content_rule_cache_gc_pending: bool,
    #[cfg(not(target_os = "windows"))]
    content_rule_cache_gc_cursor: usize,
    #[cfg(not(target_os = "windows"))]
    content_rule_cache_gc_removed_in_cycle: bool,
    spare: Option<Spare>,
    panels: Option<panels::Handler>,
    memory_pressure: zephium_core::ports::engine::MemoryPressure,
    #[cfg(target_os = "macos")]
    discarded_states: HashMap<ItemId, discard::DiscardedState>,
    #[cfg(target_os = "macos")]
    prepared_discard_states: HashMap<ItemId, discard::DiscardedState>,
    #[cfg(target_os = "macos")]
    discarded_state_revision: u64,
    // A restored tab's last frame and the URL it shows, awaiting that
    // document's first commit. A redirect elsewhere discards it unseen.
    #[cfg(target_os = "macos")]
    restore_snapshots: HashMap<
        ItemId,
        (
            zephium_core::ports::engine::Partition,
            String,
            crate::platform::imp::PageSnapshot,
        ),
    >,
    user_content: scripts::UserContentRegistry,
    /// Shared with every live view's key handler, so a rebinding reaches
    /// open pages without rebuilding them.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    shortcuts: Arc<std::sync::RwLock<Vec<Shortcut>>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fullscreen: crate::fullscreen::FullscreenLedger,
    #[cfg(target_os = "macos")]
    fullscreen_retiring: HashMap<u64, fullscreen::RetiringView>,
    #[cfg(target_os = "macos")]
    closing: closing::ClosingViews<ObservedView, crate::platform::imp::ContentPolicyTimeout>,
    #[cfg(target_os = "macos")]
    next_fullscreen_retirement: u64,
    #[cfg(target_os = "macos")]
    stages: HashMap<WindowId, Retained<ContentStage>>,
    // Windows other than the main one, such as a mini window, host their
    // stage in their own native window. A missing entry is the main window;
    // `None` is a window that was released and may not have a stage again.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    chrome: chrome::Composed,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    window_parents: HashMap<WindowId, Option<ParentHandle>>,
    #[cfg(not(target_os = "macos"))]
    stages: HashMap<WindowId, crate::platform::imp::Stage>,
    // Native callback admission failure, exhausted stage retries, or
    // unverifiable teardown must seal outer lifecycle/event authority before
    // the mandatory fatal path.
    native_terminal_failure: Arc<dyn Fn(&'static str) + Send + Sync>,
    // WebKit rule-list compilation/cache maintenance has no synchronous,
    // proven cancellation barrier. Non-Windows shutdown therefore retains
    // its one completion until the exact physical callback releases the
    // final native attempt, while the application-owned end-to-end deadline
    // remains the outer bound.
    #[cfg(not(target_os = "windows"))]
    shutdown_completion: Option<Box<dyn FnOnce(bool) + Send>>,
    // A private profile owns exactly one non-persistent WKWebsiteDataStore for
    // its entire host lifetime. Each tab gets a fresh configuration pointing
    // at this retained store; distinct profile ids can never share one.
    #[cfg(target_os = "macos")]
    macos_ephemeral_data_stores: HashMap<ProfileId, crate::platform::imp::WebsiteDataStore>,
    #[cfg(all(target_os = "macos", feature = "agentic-browser"))]
    anonymous_work_stores:
        HashMap<zephium_agentic::ContextRunId, work_resource::AnonymousWorkStore>,
    /// Work's own persistent store per durable profile, shared by every Work
    /// page that opens without the person's session. Never removed on page
    /// teardown; profile erasure and clearing own its data.
    #[cfg(all(target_os = "macos", feature = "agentic-browser"))]
    work_data_stores: HashMap<ProfileId, crate::platform::imp::WebsiteDataStore>,
    /// Finished page loads per profile and host in ordinary tabs: a count,
    /// never a URL, path or page fact.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    work_site_loads: HashMap<(ProfileId, String), u64>,
    #[cfg(target_os = "macos")]
    webext: webext::WebextHost,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    scriptlets: scriptlets::Scriptlets,
    #[cfg(target_os = "windows")]
    windows_extensions: webext_windows::WindowsExtensions,
    // Off-screen views, and the subset the shell's idle policy asked WebView2
    // to suspend.
    #[cfg(target_os = "windows")]
    hidden: std::collections::HashSet<ItemId>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    dormant: std::collections::HashSet<ItemId>,
    #[cfg(target_os = "windows")]
    desired_dormant: std::collections::HashSet<ItemId>,
    /// The shell's number for the desired set above, echoed by a refusal.
    #[cfg(target_os = "windows")]
    dormant_request: u64,
    /// The request under which each desired page last entered that set: its
    /// dormancy cycle. Only an attempt of the current cycle counts a refusal.
    #[cfg(target_os = "windows")]
    dormant_cycles: std::collections::HashMap<ItemId, u64>,
    /// The warm page `reach_durable_profile` opened for calls still running,
    /// and how many of them use it.
    #[cfg(target_os = "windows")]
    temporary_page: Option<(ProfileId, std::sync::Arc<std::sync::atomic::AtomicUsize>)>,
    #[cfg(target_os = "windows")]
    suspending: std::collections::HashSet<ItemId>,
    #[cfg(target_os = "windows")]
    suspend_failed: std::collections::HashSet<ItemId>,
    // At most one retry timer per hidden view.
    #[cfg(target_os = "windows")]
    suspend_retries: HashMap<ItemId, discard::SuspendRetry>,
    #[cfg(target_os = "windows")]
    suspend_uncertain: std::collections::HashSet<ItemId>,
    // Dormant views that skipped a cosmetic refresh, owed one when they wake.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    styles_missed: std::collections::HashSet<ItemId>,
    #[cfg(not(target_os = "macos"))]
    web_contexts: HashMap<ProfileId, wry::WebContext>,
    // Native managers outlive every associated view/context until a profile
    // erasure has both cleared+fetched each manager and verified disk absence.
    // This closes the last-tab and failed-post-build proof gaps.
    #[cfg(all(unix, not(target_os = "macos")))]
    linux_data_managers: HashMap<ProfileId, Vec<webkit2gtk::WebsiteDataManager>>,
    #[cfg(all(unix, not(target_os = "macos")))]
    linux_unverifiable_data_managers: HashSet<ProfileId>,
    // Wry's WebContext is only a data-path holder on Windows. Reusing the
    // actual environment is what keeps one browser/network process group per
    // profile instead of creating one per tab.
    #[cfg(target_os = "windows")]
    browser_version_observers: HashMap<ProfileId, crate::platform::imp::BrowserVersionObserver>,
    #[cfg(target_os = "windows")]
    environments: HashMap<ProfileId, ICoreWebView2Environment>,
    #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
    work_site_stores:
        HashMap<(ProfileId, String), std::rc::Rc<crate::platform::windows::WorkStoreSeed>>,
    /// The person's own profile, borrowed by a Work site page's cookie sync
    /// while no tab of that profile is open; released when the sync ends.
    #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
    work_profile_cookie_sources:
        HashMap<zephium_agentic::ContextId, construction::WindowsEnvironmentBootstrap>,
    #[cfg(all(target_os = "windows", feature = "agentic-browser"))]
    anonymous_work_environments:
        HashMap<zephium_agentic::ContextRunId, work_windows::AnonymousWorkEnvironment>,
    #[cfg(target_os = "windows")]
    browser_processes: HashMap<ProfileId, crate::platform::imp::BrowserProcess>,
    #[cfg(target_os = "windows")]
    browser_process_exit_observers:
        HashMap<ProfileId, crate::platform::imp::BrowserProcessExitObserver>,
    // Exact process/proof pairs have moved to the one shutdown worker. Native
    // observers still record their proofs; late UI bookkeeping cannot retake
    // or poison those already-transferred obligations.
    #[cfg(target_os = "windows")]
    windows_process_shutdown_started: bool,
    // ProcessFailed retires controllers, but only the exact Environment5
    // BrowserProcessExited proof authorizes replacements. Retain every logical
    // id across that gap and emit it after the construction gate is reopened.
    #[cfg(target_os = "windows")]
    pending_profile_recovery: HashMap<ProfileId, Vec<ItemId>>,
    #[cfg(target_os = "windows")]
    exiting_browser_processes: HashSet<ProfileId>,
    #[cfg(target_os = "windows")]
    unverifiable_browser_processes: HashSet<ProfileId>,
    // Set before Wry begins a fallible controller build and cleared only once
    // the resulting environment, exact process HANDLE and Environment5 proof
    // are installed/revalidated. Empty process maps are not proof of absence
    // while this marker exists.
    #[cfg(target_os = "windows")]
    construction_unproven: HashSet<ProfileId>,
    #[cfg(windows)]
    failed_starts: HashMap<
        ProfileId,
        (
            Rc<crate::platform::imp::StartingBrowser>,
            ICoreWebView2Environment,
        ),
    >,
    // Unexpected or partially captured groups remain retained even though
    // their missing Environment5 proof makes erasure/shutdown fail closed.
    #[cfg(target_os = "windows")]
    unproven_browser_processes: HashMap<ProfileId, crate::platform::imp::BrowserProcess>,
    #[cfg(target_os = "windows")]
    unproven_environments: HashMap<ProfileId, ICoreWebView2Environment>,
    // A failed Controller::Close, parent-subclass removal, or Wry container
    // destruction remains an owned native obligation. It is never converted
    // into successful close/erasure merely because Rust released other COM
    // references.
    #[cfg(target_os = "windows")]
    windows_cleanup_debts: HashMap<ProfileId, Vec<OwnedWindowsCleanupDebt>>,
    #[cfg(target_os = "windows")]
    windows_cleanup_invariant_failed: bool,
    // A tombstone is process-lifetime state: no failed/partial deletion may
    // silently make the profile usable again. Attempts are separate so a
    // settled failure can be retried, while a caller-visible timeout remains
    // in flight until native work reaches a terminal state.
    erasure_tombstones: HashSet<ProfileId>,
    erasure_attempts: HashMap<ProfileId, Arc<std::sync::atomic::AtomicBool>>,
    sink: Sink,
    // Dropped after the native controllers and their environments.
    shared_stores: std::sync::Arc<std::sync::OnceLock<crate::SharedStores>>,
}

#[cfg(test)]
mod tests;

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
pub(crate) mod anonymous_session_probe;

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod tab_preview;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use tab_preview::{PagePicture, ResultsFrame, ResultsRegion};
