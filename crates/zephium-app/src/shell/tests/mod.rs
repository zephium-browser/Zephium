use super::*;
use crate::reply::block_on;
use std::sync::Mutex;
use zephium_core::blocker::{
    BlockerConfig, BlockerConfigRevision, ContentPolicyFailure, ContentPolicyGeneration,
    ContentRuleCoverage, ContentRuleDigest, ContentRules, NetworkDecision, NetworkRequest,
    NetworkRequestPolicy, ProfileBlockerConfig,
};
use zephium_core::extensions::ExtensionActionRequest;
use zephium_core::ids::WindowId;
use zephium_core::ports::blocker::{
    BlockerCatalog, BlockerCatalogPhase, BlockerCatalogRefreshDispatch, BlockerCatalogSnapshot,
    BlockerCompileOutcome, BlockerCompiler, BlockerDispatch, BlockerRetirementDispatch,
    BlockerShutdownOutcome,
};
use zephium_core::ports::engine::{
    ContentScope, HistoryRequestId, NavigationRequestId, UserContent, UserContentGeneration,
    ZoomRequestId,
};
use zephium_core::ports::store::{BlockerConfigLoadOutcome, BlockerConfigUpdateOutcome};
use zephium_core::ports::store::{
    PagePermissionCatalogLoadOutcome, PagePermissionCatalogMutationOutcome,
};
use zephium_core::session::{
    PersistedItem, PersistedKind, PersistedProfile, PersistedSpace, SessionState,
};
use zephium_core::zoom::SavedLevel;

type HeldTabPreview = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

type HeldErasure = (ProfileId, Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>);
type HeldBlockerUpdate = (
    ProfileId,
    BlockerConfigRevision,
    BlockerConfig,
    Box<dyn FnOnce(BlockerConfigUpdateOutcome) + Send>,
);
type HeldBlockerLoad = (ProfileId, Box<dyn FnOnce(BlockerConfigLoadOutcome) + Send>);
pub(crate) struct ImmediateAllowAllCompiler;

pub(super) fn test_catalog_snapshot() -> BlockerCatalogSnapshot {
    BlockerCatalogSnapshot {
        revision: 1,
        phase: BlockerCatalogPhase::Fresh,
        enabled_policy_terminal: false,
        package_revision: Some(1),
        package_manifest_sha256: Some([1; 32]),
        package_provenance: Some(
            zephium_core::ports::blocker::BlockerCatalogProvenance::TufRepository,
        ),
        package_created_unix: Some(1),
        package_expires_unix: Some(u64::MAX),
        package_stale: Some(false),
        source_refresh_due: false,
        source_count: Some(1),
        source_bytes: Some(1),
        candidate_revision: None,
        candidate_manifest_sha256: None,
        candidate_provenance: None,
        candidate_created_unix: None,
        candidate_expires_unix: None,
        candidate_source_count: None,
        candidate_source_bytes: None,
        installed_revision: Some(1),
        installed_manifest_sha256: Some([1; 32]),
        installed_provenance: Some(
            zephium_core::ports::blocker::BlockerCatalogProvenance::TufRepository,
        ),
        refresh_supported: true,
        source_material_epoch: 0,
        source_material_repair_pending: false,
        source_material_repair_retry_pending: false,
        activation_pending: false,
        repair_retry_pending: false,
        last_refresh_attempt_unix: Some(1),
        refresh_operation: None,
    }
}

struct ImmediateNetworkPolicy;

impl NetworkRequestPolicy for ImmediateNetworkPolicy {
    fn decide(&self, _request: &NetworkRequest<'_>) -> NetworkDecision {
        NetworkDecision::Allow
    }
}

impl BlockerCompiler for ImmediateAllowAllCompiler {
    fn validate_personal_selector(&self, selector: &str) -> Option<String> {
        (selector == ".banner").then(|| selector.to_owned())
    }
    fn prepare_site_preferences(
        &self,
        preferences: &zephium_core::blocker::BlockerSitePreferences,
    ) -> Option<Arc<zephium_core::blocker::PreparedBlockerSites>> {
        if preferences
            .hides()
            .iter()
            .any(|h| self.validate_personal_selector(&h.selector).is_none())
        {
            return None;
        }
        zephium_core::blocker::PreparedBlockerSites::new(
            preferences.revision(),
            preferences
                .paused_sites()
                .map(|site| (site.clone(), true, Arc::from(""))),
        )
    }

    fn compile(
        &self,
        _profile: ProfileId,
        _generation: ContentPolicyGeneration,
        config: BlockerConfig,
        done: Box<dyn FnOnce(BlockerCompileOutcome) + Send>,
    ) -> BlockerDispatch {
        let rules = if config.enabled {
            ContentRules::runtime(
                ContentRuleDigest::from_bytes([1; 32]),
                ContentRuleCoverage {
                    source_rules: 1,
                    accepted_rules: 1,
                    blocking_rule_entries: 1,
                    ..ContentRuleCoverage::default()
                },
                Arc::new(ImmediateNetworkPolicy),
            )
            .expect("test policy must be valid")
        } else {
            ContentRules::allow_all(ContentRuleDigest::from_bytes([0; 32]))
        };
        done(BlockerCompileOutcome::Compiled(rules));
        BlockerDispatch::Scheduled
    }

    fn retire_profile(
        &self,
        _profile: ProfileId,
        done: Box<dyn FnOnce() + Send>,
    ) -> BlockerRetirementDispatch {
        done();
        BlockerRetirementDispatch::Quiesced
    }

    fn shutdown_until(&self, _deadline: std::time::Instant) -> BlockerShutdownOutcome {
        BlockerShutdownOutcome::Clean
    }
}

impl BlockerCatalog for ImmediateAllowAllCompiler {
    fn maintain(&self) -> BlockerCatalogSnapshot {
        test_catalog_snapshot()
    }

    fn request_refresh(&self) -> BlockerCatalogRefreshDispatch {
        BlockerCatalogRefreshDispatch::Busy
    }
}

#[cfg(feature = "agentic-browser")]
#[derive(Default)]
pub(super) struct FakeAgentLifecycleState {
    pub(super) shutdown_calls: std::sync::atomic::AtomicUsize,
    pub(super) panic_on_shutdown: std::sync::atomic::AtomicBool,
    pub(super) dropped_without_shutdown: std::sync::atomic::AtomicBool,
    pub(super) clean: std::sync::atomic::AtomicBool,
    pub(super) shutdown_order: Mutex<Option<Arc<Mutex<Vec<&'static str>>>>>,
    pub(super) deadlines: Mutex<Vec<std::time::Instant>>,
}

#[cfg(feature = "agentic-browser")]
struct FakeAgentLifecycle {
    state: Arc<FakeAgentLifecycleState>,
}

#[cfg(feature = "agentic-browser")]
impl Drop for FakeAgentLifecycle {
    fn drop(&mut self) {
        if self
            .state
            .shutdown_calls
            .load(std::sync::atomic::Ordering::Acquire)
            == 0
        {
            self.state
                .dropped_without_shutdown
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

#[cfg(feature = "agentic-browser")]
impl zephium_agentic::AgentBrowserLifecycle for FakeAgentLifecycle {
    fn shutdown_until(
        self: Box<Self>,
        deadline: std::time::Instant,
    ) -> zephium_agentic::AgentBrowserShutdownOutcome {
        self.state
            .shutdown_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.state.deadlines.lock().unwrap().push(deadline);
        if let Some(order) = self.state.shutdown_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("agent");
        }
        assert!(
            !self
                .state
                .panic_on_shutdown
                .load(std::sync::atomic::Ordering::Acquire),
            "injected agent shutdown panic"
        );
        if self.state.clean.load(std::sync::atomic::Ordering::Acquire) {
            zephium_agentic::AgentBrowserShutdownOutcome::Clean(test_agent_native_shutdown_proof())
        } else {
            zephium_agentic::AgentBrowserShutdownOutcome::Unclean
        }
    }
}

#[cfg(feature = "agentic-browser")]
fn test_agent_native_shutdown_proof() -> zephium_agentic::AgentNativeShutdownProof {
    use zephium_agentic::{
        AgentNativeShutdownCoordinator, AgentNativeShutdownResources,
        ContextCookieTransferRegistry, ContextNativeResourceCounts, ContextNativeResourceSnapshot,
        ContextProfileLeaseRegistry, ContextRegistry, ContextResourceAuditId,
        ContextShutdownAuditSettlement, ContextShutdownDispatch,
        SemanticActionExecutionCoordinator, SemanticActionSettlementCoordinator,
        SemanticScreenshotCoordinator,
    };

    let mut contexts = ContextRegistry::new();
    contexts.seal_for_shutdown().expect("context seal");
    let mut profile_leases = ContextProfileLeaseRegistry::new();
    profile_leases
        .seal_for_shutdown()
        .expect("profile lease seal");
    let mut cookie_transfers = ContextCookieTransferRegistry::new();
    cookie_transfers
        .seal_for_shutdown()
        .expect("cookie transfer seal");
    let mut action_executions = SemanticActionExecutionCoordinator::new();
    action_executions.seal();
    let mut action_settlements = SemanticActionSettlementCoordinator::new();
    action_settlements.seal();
    let mut screenshots = SemanticScreenshotCoordinator::new();
    screenshots.seal_for_shutdown();
    let resources = AgentNativeShutdownResources::new(
        contexts,
        profile_leases,
        cookie_transfers,
        action_executions,
        action_settlements,
        screenshots,
    );
    let mut coordinator =
        AgentNativeShutdownCoordinator::try_new(resources).expect("logical drain");
    let audit = ContextResourceAuditId::new(1).expect("audit id");
    coordinator.begin_port_seal(audit).expect("begin seal");
    coordinator
        .account_port_seal(audit, ContextShutdownDispatch::AuditScheduled)
        .expect("account seal");
    let snapshot = ContextNativeResourceSnapshot::try_new(ContextNativeResourceCounts {
        known_bindings: 0,
        resident_views: 0,
        owned_reservations: 0,
        borrowed_leases: 0,
        visible_surfaces: 0,
        suspended_views: 0,
        pending_operations: 0,
        pending_captures: 0,
        queued_tasks: 0,
    })
    .expect("zero snapshot");
    coordinator
        .settle_shutdown_audit(ContextShutdownAuditSettlement::new(audit, Ok(snapshot)))
        .expect("zero settlement");
    coordinator.finish().expect("native zero proof")
}

#[cfg(feature = "agentic-browser")]
pub(super) fn agent_lifecycle_with_clean(
    clean: bool,
) -> (AgentLifecycle, Arc<FakeAgentLifecycleState>) {
    let state = Arc::new(FakeAgentLifecycleState::default());
    state
        .clean
        .store(clean, std::sync::atomic::Ordering::Release);
    (
        Box::new(FakeAgentLifecycle {
            state: Arc::clone(&state),
        }),
        state,
    )
}

type FirstUrlAfterReply = Option<(Arc<str>, NavigationRequestId)>;

thread_local! {
    static SUSPENDS_HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `test` with engines that suspend hidden views as WebView2 does, so a
/// shared shell test pins the Windows path as well as the macOS one.
pub(super) fn suspending(test: fn()) {
    SUSPENDS_HIDDEN.set(true);
    test();
}

#[derive(Default)]
pub(crate) struct FakeEngine {
    /// Hidden views are really suspended: the desired set is kept, and a
    /// suspended page cannot answer a discard probe.
    suspends_hidden: std::sync::atomic::AtomicBool,
    suspended: Mutex<std::collections::HashSet<ItemId>>,
    automatic_pip: Mutex<Vec<(Option<ItemId>, bool)>>,
    picker_result: Mutex<Option<zephium_core::blocker::ElementPickerResult>>,
    hold_picker: std::sync::atomic::AtomicBool,
    held_picker: Mutex<Option<zephium_core::blocker::ElementPickerCompletion>>,
    calls: Mutex<Vec<String>>,
    chrome_raises: Mutex<Vec<ChromeRaise>>,
    proxies: Mutex<Vec<Option<String>>>,
    previews: Mutex<Vec<Option<zephium_core::ports::engine::DropPreview>>>,
    extension_browser_surfaces: Mutex<Vec<ExtensionBrowserSurface>>,
    extension_action_requests: Mutex<Vec<(ProfileId, ItemId, ExtensionBrowserSurfaceGeneration)>>,
    extension_action_invocations: Mutex<Vec<ExtensionActionRequest>>,
    extension_browser_settlements: Mutex<
        Vec<(
            ProfileId,
            ExtensionBrowserRequestId,
            ExtensionBrowserRequestSettlement,
        )>,
    >,
    extension_browser_first_urls: Mutex<Vec<FirstUrlAfterReply>>,
    page_permission_settlements: Mutex<
        Vec<(
            ProfileId,
            ItemId,
            zephium_core::permissions::PagePermissionRequestId,
            zephium_core::permissions::PagePermissionRequestSettlement,
        )>,
    >,
    pub(crate) popup_sites: Mutex<Vec<(ProfileId, Vec<String>)>>,
    pub(crate) download_sites: Mutex<Vec<DownloadSitesPushed>>,
    warm_spare_calls: std::sync::atomic::AtomicUsize,
    release_spare_calls: std::sync::atomic::AtomicUsize,
    media_capture_stops: Mutex<Vec<(ItemId, NavigationPresentationId)>>,
    navigation_requests: Mutex<Vec<NavigationRequestId>>,
    zoom_requests: Mutex<Vec<(ItemId, f64, ZoomRequestId)>>,
    shutdown_result: Mutex<Option<bool>>,
    shutdown_calls: std::sync::atomic::AtomicUsize,
    shutdown_order: Mutex<Option<Arc<Mutex<Vec<&'static str>>>>>,
    panic_on_shutdown: std::sync::atomic::AtomicBool,
    skip_shutdown_callback: std::sync::atomic::AtomicBool,
    reject_create_dispatch: std::sync::atomic::AtomicBool,
    reject_navigation_dispatch: std::sync::atomic::AtomicBool,
    reject_discard_dispatch: std::sync::atomic::AtomicBool,
    reject_native_dispatch: std::sync::atomic::AtomicBool,
    unsupported_chrome_raise: std::sync::atomic::AtomicBool,
    native_favicons: std::sync::atomic::AtomicBool,
    cannot_mute: std::sync::atomic::AtomicBool,
    unsupported_presentation: std::sync::atomic::AtomicBool,
    runtime_restart_required: std::sync::atomic::AtomicBool,
    runtime_security_advisories: Mutex<zephium_core::runtime_security::RuntimeSecurityAdvisories>,
    erasure_outcomes: Mutex<VecDeque<ProfileDataErasureOutcome>>,
    erasure_requests: Mutex<Vec<ProfileId>>,
    held_erasures: Mutex<Vec<HeldErasure>>,
    hold_erasures: std::sync::atomic::AtomicBool,
    fills_window_for_fullscreen: std::sync::atomic::AtomicBool,
    fullscreen_exits: Mutex<Vec<ItemId>>,
    layout_regions: Mutex<Vec<Option<Rect>>>,
    layout_actives: Mutex<Vec<Option<ItemId>>>,
    tab_preview_completions: Mutex<Vec<HeldTabPreview>>,
    /// Pages read as covered by a consent banner or dialog when a frame is taken.
    pub(crate) veiled_pages: std::sync::atomic::AtomicBool,
    site_permission_reply: Mutex<Option<Option<Vec<zephium_core::permissions::SitePermission>>>>,
    data_calls: Mutex<Vec<(Partition, zephium_core::browsing_data::EngineDataCall)>>,
    data_reply: Mutex<Option<zephium_core::browsing_data::EngineDataReply>>,
    download_calls: Mutex<Vec<(Partition, zephium_core::downloads::DownloadCall)>>,
    pub(crate) extension_data_answers: Mutex<
        Vec<(
            ProfileId,
            u64,
            zephium_core::extension_data::ExtensionDataReply,
        )>,
    >,
    pub(crate) extension_data_changes:
        Mutex<Vec<(ProfileId, zephium_core::extension_data::ExtensionDataChange)>>,
    hosts_mini_windows: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ChromeRaise {
    window: WindowId,
    raised: bool,
    card: Rect,
    slide: bool,
    dispatch: NativeDispatch,
}

impl FakeEngine {
    pub(super) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn proxies(&self) -> Vec<Option<String>> {
        self.proxies.lock().unwrap().clone()
    }
    fn previews(&self) -> Vec<Option<zephium_core::ports::engine::DropPreview>> {
        self.previews.lock().unwrap().clone()
    }
    fn log(&self, s: String) {
        self.calls.lock().unwrap().push(s);
    }
    fn release_spare_calls(&self) -> usize {
        self.release_spare_calls
            .load(std::sync::atomic::Ordering::Acquire)
    }
    fn warm_spare_calls(&self) -> usize {
        self.warm_spare_calls
            .load(std::sync::atomic::Ordering::Acquire)
    }
    fn last_layout(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|c| {
                c.split_once(' ')
                    .filter(|(head, _)| head.starts_with("layout@"))
                    .map(|(_, rest)| rest)
            })
            .map(|s| {
                s.split(',')
                    .filter(|x| !x.is_empty())
                    .map(Into::into)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn last_navigation_request(&self) -> NavigationRequestId {
        *self
            .navigation_requests
            .lock()
            .unwrap()
            .last()
            .expect("a navigation request must have been admitted")
    }

    fn last_zoom_request(&self) -> (ItemId, f64, ZoomRequestId) {
        *self
            .zoom_requests
            .lock()
            .unwrap()
            .last()
            .expect("a zoom request must have been admitted")
    }

    fn native_admission(&self) -> NativeDispatch {
        if self
            .reject_native_dispatch
            .load(std::sync::atomic::Ordering::Acquire)
        {
            NativeDispatch::Rejected
        } else {
            NativeDispatch::Scheduled
        }
    }

    fn extension_browser_surfaces(&self) -> Vec<ExtensionBrowserSurface> {
        self.extension_browser_surfaces.lock().unwrap().clone()
    }

    fn extension_action_requests(
        &self,
    ) -> Vec<(ProfileId, ItemId, ExtensionBrowserSurfaceGeneration)> {
        self.extension_action_requests.lock().unwrap().clone()
    }

    fn extension_action_invocations(&self) -> Vec<ExtensionActionRequest> {
        self.extension_action_invocations.lock().unwrap().clone()
    }

    fn extension_browser_settlements(
        &self,
    ) -> Vec<(
        ProfileId,
        ExtensionBrowserRequestId,
        ExtensionBrowserRequestSettlement,
    )> {
        self.extension_browser_settlements.lock().unwrap().clone()
    }

    fn extension_browser_first_urls(&self) -> Vec<FirstUrlAfterReply> {
        self.extension_browser_first_urls.lock().unwrap().clone()
    }

    fn page_permission_settlements(
        &self,
    ) -> Vec<(
        ProfileId,
        ItemId,
        zephium_core::permissions::PagePermissionRequestId,
        zephium_core::permissions::PagePermissionRequestSettlement,
    )> {
        self.page_permission_settlements.lock().unwrap().clone()
    }

    fn push_erasure_outcomes(&self, outcomes: impl IntoIterator<Item = ProfileDataErasureOutcome>) {
        self.erasure_outcomes.lock().unwrap().extend(outcomes);
    }

    fn erasure_requests(&self) -> Vec<ProfileId> {
        self.erasure_requests.lock().unwrap().clone()
    }

    fn complete_held_erasure(&self, outcome: ProfileDataErasureOutcome) {
        let (_, done) = self.held_erasures.lock().unwrap().remove(0);
        done(outcome);
    }
}

impl Engine for FakeEngine {
    fn site_permissions(
        &self,
        _profile: ProfileId,
        done: zephium_core::permissions::SitePermissionsDone,
    ) {
        done(
            self.site_permission_reply
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| Some(Vec::new())),
        );
    }
    fn site_permission_snapshot(
        &self,
        profile: ProfileId,
        done: zephium_core::permissions::SitePermissionsDone,
    ) {
        self.site_permissions(profile, done);
    }
    fn restore_map_scroll(
        &self,
        id: ItemId,
        _url: String,
        navigation: NavigationPresentationId,
        scroll: i32,
    ) {
        self.log(format!(
            "restore-scroll {id} {} {scroll}",
            navigation.into_raw()
        ));
    }
    fn read_page_frame(
        &self,
        target: zephium_core::ports::engine::TabPreviewTarget,
        done: Box<dyn FnOnce(zephium_core::ports::engine::PageFrameRead) + Send>,
    ) {
        self.log(format!("read-frame {}", target.id));
        done(zephium_core::ports::engine::PageFrameRead {
            scroll: None,
            veiled: self.veiled_pages.load(std::sync::atomic::Ordering::Relaxed),
        });
    }
    fn capture_tab_preview(
        &self,
        target: zephium_core::ports::engine::TabPreviewTarget,
        done: HeldTabPreview,
    ) {
        let id = target.id;
        self.log(format!("capture-preview {id}"));
        self.tab_preview_completions.lock().unwrap().push(done);
    }

    fn browsing_data_call(
        &self,
        partition: Partition,
        call: zephium_core::browsing_data::EngineDataCall,
        completion: zephium_core::browsing_data::EngineDataCompletion,
    ) {
        self.data_calls.lock().unwrap().push((partition, call));
        let reply = self
            .data_reply
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(zephium_core::browsing_data::EngineDataReply::Cleared);
        completion.finish(reply);
    }
    fn download_call(
        &self,
        partition: Partition,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.download_calls.lock().unwrap().push((partition, call));
        done.finish(zephium_core::downloads::DownloadResponse::Applied);
        true
    }
    fn set_popup_sites(
        &self,
        profile: ProfileId,
        origins: Vec<zephium_core::permissions::PageOrigin>,
    ) {
        self.popup_sites
            .lock()
            .unwrap()
            .push((profile, origins.iter().map(ToString::to_string).collect()));
    }
    fn set_download_sites(
        &self,
        profile: ProfileId,
        sites: Vec<(zephium_core::permissions::PageOrigin, bool)>,
    ) {
        self.download_sites.lock().unwrap().push((
            profile,
            sites
                .iter()
                .map(|(origin, allowed)| (origin.to_string(), *allowed))
                .collect(),
        ));
    }
    fn automatic_pip(&self, id: ItemId, background: bool) -> NativeDispatch {
        self.automatic_pip
            .lock()
            .unwrap()
            .push((Some(id), background));
        NativeDispatch::Scheduled
    }
    fn cancel_automatic_pip(&self) {
        self.automatic_pip.lock().unwrap().push((None, false));
    }
    fn set_focus_gate(&self, gate: Option<zephium_core::time::FocusGate>) {
        self.log(match gate {
            Some(gate) => format!("focus-gate {}", gate.shut.join(",")),
            None => "focus-gate open".to_owned(),
        });
    }
    fn set_media_suspended(&self, id: ItemId, suspended: bool) {
        self.log(format!(
            "media {id} {}",
            if suspended { "still" } else { "free" }
        ));
    }
    fn load_web_extension(
        &self,
        profile: ProfileId,
        load: zephium_core::ports::engine::WebExtensionLoad,
    ) -> NativeDispatch {
        self.log(format!("extension-load {profile} {}", load.install));
        NativeDispatch::Scheduled
    }
    fn unload_web_extension(
        &self,
        profile: ProfileId,
        install: zephium_core::ids::ExtensionInstallId,
    ) -> NativeDispatch {
        self.log(format!("extension-unload {profile} {install}"));
        NativeDispatch::Scheduled
    }
    fn remove_web_extension(
        &self,
        profile: ProfileId,
        load: zephium_core::ports::engine::WebExtensionLoad,
    ) -> NativeDispatch {
        self.log(format!("extension-remove {profile} {}", load.install));
        NativeDispatch::Scheduled
    }

    fn element_picker(
        &self,
        _profile: ProfileId,
        _id: ItemId,
        _site: zephium_core::blocker::BlockerSite,
        _request: zephium_core::blocker::ElementPickerRequest,
        completion: zephium_core::blocker::ElementPickerCompletion,
    ) {
        if self.hold_picker.load(std::sync::atomic::Ordering::Relaxed) {
            *self.held_picker.lock().unwrap() = Some(completion);
        } else {
            completion.finish(self.picker_result.lock().unwrap().clone());
        }
    }

    fn set_blocker_site_preferences(
        &self,
        _profile: ProfileId,
        _preferences: Arc<zephium_core::blocker::PreparedBlockerSites>,
        completion: zephium_core::ports::engine::BlockerSiteCompletion,
    ) {
        completion.finish(true);
    }
    fn runtime_restart_required(&self) -> bool {
        self.runtime_restart_required
            .load(std::sync::atomic::Ordering::Acquire)
    }

    fn runtime_security_advisories(
        &self,
    ) -> zephium_core::runtime_security::RuntimeSecurityAdvisories {
        *self.runtime_security_advisories.lock().unwrap()
    }

    fn create_view(&self, id: ItemId, partition: Partition, url: &str, _bounds: Rect) -> bool {
        if self
            .reject_create_dispatch
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        let kind = match partition {
            Partition::Default(_) => "default",
            Partition::Persistent(_) => "persistent",
            Partition::Ephemeral(_) => "ephemeral",
        };
        self.log(format!("create {id} {url} [{kind}]"));
        true
    }
    fn set_extension_browser_surface(&self, surface: ExtensionBrowserSurface) -> NativeDispatch {
        let admission = self.native_admission();
        if admission == NativeDispatch::Scheduled {
            self.log(format!(
                "extension-surface {} {}",
                surface.profile(),
                surface.generation().get()
            ));
            self.extension_browser_surfaces
                .lock()
                .unwrap()
                .push(surface);
        }
        admission
    }
    fn request_extension_actions(
        &self,
        profile: ProfileId,
        tab: ItemId,
        generation: ExtensionBrowserSurfaceGeneration,
    ) -> NativeDispatch {
        let admission = self.native_admission();
        if admission == NativeDispatch::Scheduled {
            self.log(format!("extension-actions {profile} {tab}"));
            self.extension_action_requests
                .lock()
                .unwrap()
                .push((profile, tab, generation));
        }
        admission
    }
    fn invoke_extension_action(&self, request: ExtensionActionRequest) -> NativeDispatch {
        let admission = self.native_admission();
        if admission == NativeDispatch::Scheduled {
            self.extension_action_invocations
                .lock()
                .unwrap()
                .push(request);
        }
        admission
    }
    fn answer_web_extension_data(
        &self,
        profile: ProfileId,
        request: u64,
        reply: zephium_core::extension_data::ExtensionDataReply,
    ) -> NativeDispatch {
        self.extension_data_answers
            .lock()
            .unwrap()
            .push((profile, request, reply));
        NativeDispatch::Scheduled
    }
    fn web_extension_data_changed(
        &self,
        profile: ProfileId,
        change: zephium_core::extension_data::ExtensionDataChange,
    ) -> NativeDispatch {
        self.extension_data_changes
            .lock()
            .unwrap()
            .push((profile, change));
        NativeDispatch::Scheduled
    }
    fn settle_extension_browser_request(
        &self,
        profile: ProfileId,
        request: ExtensionBrowserRequestId,
        settlement: ExtensionBrowserRequestSettlement,
        first_url_after_reply: Option<(
            std::sync::Arc<str>,
            zephium_core::ports::engine::NavigationRequestId,
        )>,
    ) -> NativeDispatch {
        self.extension_browser_settlements
            .lock()
            .unwrap()
            .push((profile, request, settlement));
        self.extension_browser_first_urls
            .lock()
            .unwrap()
            .push(first_url_after_reply);
        self.native_admission()
    }
    fn settle_page_permission_request(
        &self,
        profile: ProfileId,
        item: ItemId,
        request: zephium_core::permissions::PagePermissionRequestId,
        settlement: zephium_core::permissions::PagePermissionRequestSettlement,
    ) -> NativeDispatch {
        self.page_permission_settlements
            .lock()
            .unwrap()
            .push((profile, item, request, settlement));
        self.native_admission()
    }
    fn fullscreen_presentation(&self) -> zephium_core::ports::engine::FullscreenPresentation {
        if self
            .fills_window_for_fullscreen
            .load(std::sync::atomic::Ordering::Acquire)
        {
            zephium_core::ports::engine::FullscreenPresentation::FillHostWindow
        } else {
            zephium_core::ports::engine::FullscreenPresentation::OwnWindow
        }
    }
    fn exit_fullscreen(&self, id: ItemId) -> NativeDispatch {
        self.fullscreen_exits.lock().unwrap().push(id);
        self.native_admission()
    }
    fn stop_media_capture(
        &self,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) -> NativeDispatch {
        self.media_capture_stops
            .lock()
            .unwrap()
            .push((item, navigation));
        self.native_admission()
    }
    fn navigate(&self, id: ItemId, url: &str, request: NavigationRequestId) -> bool {
        if self
            .reject_navigation_dispatch
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        self.navigation_requests.lock().unwrap().push(request);
        self.log(format!("navigate {id} {url}"));
        true
    }
    fn present_navigation(
        &self,
        id: ItemId,
        navigation: NavigationPresentationId,
    ) -> NativeDispatch {
        self.log(format!("present {id} {}", navigation.into_raw()));
        if self
            .unsupported_presentation
            .load(std::sync::atomic::Ordering::Acquire)
        {
            NativeDispatch::Unsupported
        } else {
            self.native_admission()
        }
    }
    fn reload(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("reload {id}"));
        self.native_admission()
    }
    fn set_proxy(&self, proxy: Option<zephium_core::proxy::ProxyServer>) {
        self.proxies
            .lock()
            .unwrap()
            .push(proxy.map(|proxy| proxy.browser_argument()));
    }
    fn hard_reload(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("hard-reload {id}"));
        self.native_admission()
    }
    fn stop(&self, _id: ItemId) -> NativeDispatch {
        self.native_admission()
    }
    fn go_back(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("back {id}"));
        self.native_admission()
    }
    fn go_forward(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("forward {id}"));
        self.native_admission()
    }
    fn history_entries(&self, id: ItemId, request: HistoryRequestId) -> NativeDispatch {
        self.log(format!("history-list {id} {}", request.0));
        self.native_admission()
    }
    fn go_to_history_entry(&self, id: ItemId, offset: i32, url: &str) -> NativeDispatch {
        self.log(format!("history-go {id} {offset} {url}"));
        self.native_admission()
    }
    fn close(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("close {id}"));
        self.native_admission()
    }
    fn set_content(
        &self,
        window: WindowId,
        tree: Option<Pane>,
        region: Option<Rect>,
        active: Option<ItemId>,
    ) -> NativeDispatch {
        self.layout_regions.lock().unwrap().push(region);
        self.layout_actives.lock().unwrap().push(active);
        let ids: Vec<String> = match (tree, region) {
            (Some(t), Some(_)) => t.tabs().iter().map(|id| id.to_string()).collect(),
            _ => Vec::new(),
        };
        self.log(format!("layout@{window} {}", ids.join(",")));
        self.native_admission()
    }
    fn set_drop_indicator(
        &self,
        _window: WindowId,
        preview: Option<zephium_core::ports::engine::DropPreview>,
    ) -> NativeDispatch {
        self.previews.lock().unwrap().push(preview);
        self.native_admission()
    }
    fn hosts_mini_windows(&self) -> bool {
        self.hosts_mini_windows
            .load(std::sync::atomic::Ordering::Acquire)
    }
    fn release_window(&self, window: WindowId) -> NativeDispatch {
        self.log(format!("release@{window}"));
        self.native_admission()
    }
    fn focus_page(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("focus {id}"));
        NativeDispatch::Scheduled
    }
    fn raise_chrome(
        &self,
        window: WindowId,
        raised: bool,
        card: Rect,
        slide: bool,
    ) -> NativeDispatch {
        self.log(format!("raise@{window} {raised}"));
        let dispatch = if self
            .unsupported_chrome_raise
            .load(std::sync::atomic::Ordering::Acquire)
        {
            NativeDispatch::Unsupported
        } else {
            self.native_admission()
        };
        self.chrome_raises.lock().unwrap().push(ChromeRaise {
            window,
            raised,
            card,
            slide,
            dispatch,
        });
        dispatch
    }
    fn hint_stage_motion(
        &self,
        window: WindowId,
        motion: zephium_core::ports::engine::StageMotion,
    ) -> NativeDispatch {
        self.log(format!("motion@{window} {motion:?}"));
        self.native_admission()
    }
    fn zoom(&self, id: ItemId, scale: f64, request: ZoomRequestId) -> NativeDispatch {
        self.log(format!("zoom {id} {scale}"));
        let admission = self.native_admission();
        if admission == NativeDispatch::Scheduled {
            self.zoom_requests
                .lock()
                .unwrap()
                .push((id, scale, request));
        }
        admission
    }
    fn set_muted(&self, id: ItemId, muted: bool) -> NativeDispatch {
        if !self.can_mute() {
            return NativeDispatch::Unsupported;
        }
        self.log(format!("mute {id} {muted}"));
        self.native_admission()
    }
    fn can_mute(&self) -> bool {
        !self.cannot_mute.load(std::sync::atomic::Ordering::Acquire)
    }
    fn watch_media(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("media watch {id}"));
        self.native_admission()
    }
    fn media_action(
        &self,
        id: ItemId,
        action: zephium_core::ports::engine::MediaAction,
    ) -> NativeDispatch {
        self.log(format!("media {id} {action:?}"));
        self.native_admission()
    }
    fn find(
        &self,
        id: ItemId,
        request: Option<zephium_core::ports::engine::FindRequest>,
    ) -> NativeDispatch {
        match request {
            Some(request) => self.log(format!(
                "find {id} {} {}",
                request.query,
                if request.forward { "next" } else { "previous" }
            )),
            None => self.log(format!("find {id} end")),
        }
        self.native_admission()
    }
    fn show_store_button(&self, id: ItemId, button: zephium_core::ports::engine::StoreButton) {
        self.log(format!(
            "store-button {id} {} {:?}",
            button.extension, button.state
        ));
    }
    fn capture(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }
    fn extract_html(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("extract {id}"));
        self.native_admission()
    }
    fn read_document(
        &self,
        id: ItemId,
        read: zephium_core::ports::engine::DocumentReadId,
    ) -> NativeDispatch {
        self.log(format!("read {id} {}", read.0));
        self.native_admission()
    }
    fn save_page(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("save {id}"));
        self.native_admission()
    }
    fn autofill_password(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("autofill {id}"));
        self.native_admission()
    }
    fn autofill_insecure_password(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("autofill-insecure {id}"));
        self.native_admission()
    }
    fn discover_favicon(&self, id: ItemId) -> NativeDispatch {
        self.log(format!("discover {id}"));
        self.native_admission()
    }
    fn rasterize_favicon(&self, id: ItemId, url: &str) -> NativeDispatch {
        self.log(format!("rasterize {id} {url}"));
        self.native_admission()
    }
    fn native_favicons(&self) -> bool {
        self.native_favicons
            .load(std::sync::atomic::Ordering::Acquire)
    }
    fn probe_discard_safety(&self, id: ItemId, probe: DiscardProbeId) -> bool {
        // A suspended WebView2 does not run the probe's script.
        assert!(
            !self.suspended.lock().unwrap().contains(&id),
            "{id} was probed while still suspended"
        );
        self.log(format!("probe-discard {id} {}", probe.0));
        true
    }
    fn discard_view(&self, id: ItemId, probe: DiscardProbeId) -> bool {
        self.log(format!("discard {id} {}", probe.0));
        !self
            .reject_discard_dispatch
            .load(std::sync::atomic::Ordering::Acquire)
    }
    fn cancel_discard(&self, id: ItemId, probe: DiscardProbeId) {
        self.log(format!("cancel-discard {id} {}", probe.0));
    }
    fn forget_discarded_state(&self, profile: ProfileId, item: Option<ItemId>) {
        self.log(format!(
            "forget-discarded {profile} {}",
            item.map_or_else(|| "all".into(), |id| id.to_string())
        ));
    }
    fn set_dormant(&self, ids: Vec<ItemId>, _request: u64) {
        if self
            .suspends_hidden
            .load(std::sync::atomic::Ordering::Acquire)
        {
            *self.suspended.lock().unwrap() = ids.iter().copied().collect();
        }
        let mut ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        ids.sort();
        self.log(format!("dormant {}", ids.join(",")));
    }
    fn set_resize_guide(&self, window: WindowId, zone: Option<Rect>) -> NativeDispatch {
        self.log(format!("resize-guide@{window} {zone:?}"));
        self.native_admission()
    }
    fn print(&self, _id: ItemId) -> NativeDispatch {
        self.native_admission()
    }
    fn open_external_app(&self, url: &str) -> NativeDispatch {
        self.log(format!("open-app {url}"));
        self.native_admission()
    }
    fn allow_blocked_navigation(&self, item: ItemId, url: String) -> NativeDispatch {
        self.log(format!("allow-blocked {item} {url}"));
        self.native_admission()
    }
    fn allow_certificate_exception(&self, item: ItemId, url: String) -> NativeDispatch {
        self.log(format!("allow-certificate {item} {url}"));
        self.native_admission()
    }
    fn end_unresponsive_page(&self, item: ItemId) -> NativeDispatch {
        self.log(format!("end-unresponsive {item}"));
        self.native_admission()
    }
    fn answer_http_auth(
        &self,
        item: ItemId,
        request: u32,
        credentials: Option<zephium_core::http_auth::HttpCredentials>,
    ) -> NativeDispatch {
        let answer = credentials.map_or("cancel".to_owned(), |credentials| {
            format!("sign-in as {}", credentials.username())
        });
        self.log(format!("http-auth {item} {request} {answer}"));
        self.native_admission()
    }
    fn answer_download_permission(
        &self,
        item: ItemId,
        request: u32,
        allow: bool,
    ) -> NativeDispatch {
        let answer = if allow { "allow" } else { "refuse" };
        self.log(format!("download-permission {item} {request} {answer}"));
        self.native_admission()
    }
    fn set_user_content(
        &self,
        _scope: ContentScope,
        _generation: UserContentGeneration,
        _content: UserContent,
    ) -> NativeDispatch {
        self.native_admission()
    }
    fn set_shortcuts(&self, _shortcuts: Vec<zephium_core::ports::engine::Shortcut>) {}
    fn warm_spare(&self, _partition: Partition) {
        self.warm_spare_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    fn release_spare(&self) {
        self.release_spare_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    fn prepare_profile(&self, partition: Partition) {
        let kind = match partition {
            Partition::Default(_) => "default",
            Partition::Persistent(_) => "persistent",
            Partition::Ephemeral(_) => "ephemeral",
        };
        self.log(format!("prepare-profile {kind} {}", partition.profile()));
    }
    fn install_content_rules(
        &self,
        profile: ProfileId,
        generation: ContentPolicyGeneration,
        _rules: Arc<ContentRules>,
    ) -> NativeDispatch {
        self.log(format!(
            "install-content-rules {profile} {}",
            generation.get()
        ));
        self.native_admission()
    }
    fn erase_profile_data(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(zephium_core::ports::engine::ProfileDataErasureOutcome) + Send>,
    ) {
        self.log(format!("erase-profile {profile}"));
        self.erasure_requests.lock().unwrap().push(profile);
        if self
            .hold_erasures
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.held_erasures.lock().unwrap().push((profile, done));
            return;
        }
        let outcome = self
            .erasure_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(ProfileDataErasureOutcome::Failed);
        done(outcome);
    }
    fn shutdown(&self, done: Box<dyn FnOnce(bool) + Send>) {
        self.shutdown_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(order) = self.shutdown_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("engine");
        }
        assert!(
            !self
                .panic_on_shutdown
                .load(std::sync::atomic::Ordering::Acquire),
            "injected engine shutdown panic"
        );
        if !self
            .skip_shutdown_callback
            .load(std::sync::atomic::Ordering::Acquire)
        {
            done(self.shutdown_result.lock().unwrap().unwrap_or(true));
        }
    }
}

type BackupClearCallback = Box<dyn FnOnce(bool) + Send>;

type SiteUpdateCallback =
    Box<dyn FnOnce(zephium_core::ports::store::BlockerSiteUpdateOutcome) + Send>;

#[derive(Default)]
pub(crate) struct FakeStore {
    /// What a site's history names; none refuses the scan.
    /// The origin scan's answer and whether it finished; none answers an
    /// empty, finished scan. `site_origins_refused` refuses the scan.
    pub(crate) site_origins: Mutex<Option<(Vec<String>, bool)>>,
    pub(crate) site_origins_refused: std::sync::atomic::AtomicBool,
    backup_clears: Mutex<Vec<ProfileId>>,
    backup_clear_result: Mutex<Option<bool>>,
    held_backup_clears: Mutex<Option<Vec<BackupClearCallback>>>,
    reject_backup_clears: std::sync::atomic::AtomicBool,
    reject_time_clears: std::sync::atomic::AtomicBool,
    reject_focus_records: std::sync::atomic::AtomicBool,
    reject_area_disposal: std::sync::atomic::AtomicBool,
    recorded_focus: Mutex<Vec<zephium_core::time::FocusRecord>>,
    pub(crate) statistics:
        Mutex<std::collections::HashMap<ProfileId, zephium_core::blocker::BlockerStatistics>>,
    pub(crate) statistics_writes: std::sync::atomic::AtomicUsize,
    saved: Mutex<Option<SessionState>>,
    events: Mutex<Vec<&'static str>>,
    flush_result: Mutex<Option<bool>>,
    shutdown_outcome: Mutex<Option<StoreShutdownOutcome>>,
    shutdown_calls: std::sync::atomic::AtomicUsize,
    shutdown_order: Mutex<Option<Arc<Mutex<Vec<&'static str>>>>>,
    barrier_order: Mutex<Option<Arc<Mutex<Vec<&'static str>>>>>,
    panic_on_save: std::sync::atomic::AtomicBool,
    panic_on_flush: std::sync::atomic::AtomicBool,
    panic_on_shutdown: std::sync::atomic::AtomicBool,
    load_failed: Mutex<bool>,
    recovery_reason: Mutex<Option<String>>,
    /// What `set_aside_session` restarts with; `None` cannot set aside.
    pub(crate) set_aside: Mutex<Option<SessionState>>,
    degraded_profiles: Mutex<Vec<ProfileId>>,
    desk_startup_erasure: Mutex<Vec<ProfileId>>,
    desk_selection_absent: bool,
    desk_startup_claims_available: bool,
    desk_delegate_session: bool,
    desk_delegate: Option<crate::SharedStore>,
    desk_delegate_profiles: Mutex<Vec<ProfileId>>,
    desk_store_without_live_tab: Option<(crate::SharedStore, ItemId)>,
    desk_delete_refusal: Mutex<Option<zephium_core::work::WorkError>>,
    site_preferences: Mutex<Arc<zephium_core::blocker::BlockerSitePreferences>>,
    site_store_calls: std::sync::atomic::AtomicUsize,
    site_updates_held: std::sync::atomic::AtomicBool,
    site_update_callbacks: Mutex<VecDeque<SiteUpdateCallback>>,
    blocker_configs: Mutex<Option<Vec<ProfileBlockerConfig>>>,
    blocker_update_outcomes: Mutex<VecDeque<BlockerConfigUpdateOutcome>>,
    blocker_load_outcomes: Mutex<VecDeque<BlockerConfigLoadOutcome>>,
    blocker_update_on_shutdown: Mutex<Option<BlockerConfigUpdateOutcome>>,
    blocker_load_calls: std::sync::atomic::AtomicUsize,
    blocker_load_after_shutdown_calls: std::sync::atomic::AtomicUsize,
    shutdown_entered: std::sync::atomic::AtomicBool,
    held_blocker_updates: Mutex<VecDeque<HeldBlockerUpdate>>,
    held_blocker_loads: Mutex<VecDeque<HeldBlockerLoad>>,
    hold_blocker_updates: std::sync::atomic::AtomicBool,
    hold_blocker_loads: std::sync::atomic::AtomicBool,
    reject_blocker_updates: std::sync::atomic::AtomicBool,
    reject_blocker_loads: std::sync::atomic::AtomicBool,
    panic_on_load: std::sync::atomic::AtomicBool,
    load_session_calls: std::sync::atomic::AtomicUsize,
    pending_deletion_load_calls: std::sync::atomic::AtomicUsize,
    history: Vec<zephium_core::ports::store::HistoryHit>,
    /// Saved pages `bookmarks` answers a search with, as (title, address).
    saved_pages: Vec<(&'static str, &'static str)>,
    history_delay_ms: std::sync::atomic::AtomicU64,
    history_started: std::sync::atomic::AtomicBool,
    visits: Mutex<Vec<String>>,
    recorded_visits: Mutex<Vec<zephium_core::ports::store::HistoryVisit>>,
    amended_titles: Mutex<Vec<(String, String)>>,
    amend_title_fails: std::sync::atomic::AtomicBool,
    pub(super) recorded_time: Mutex<Vec<(ProfileId, Vec<zephium_core::time::HourTally>)>>,
    icon_ages: Mutex<std::collections::HashMap<String, i64>>,
    icons: Mutex<Vec<(String, Vec<u8>)>>,
    pub(super) reject_settings: std::sync::atomic::AtomicBool,
    settings: Mutex<std::collections::HashMap<String, String>>,
    work_disabled: std::sync::atomic::AtomicBool,
    pending_deletions: Mutex<Vec<PendingProfileDeletion>>,
    pending_load_failures: std::sync::atomic::AtomicUsize,
    authorize_outcomes: Mutex<VecDeque<ProfileDeletionAuthorizeOutcome>>,
    authorize_unknown_commits: std::sync::atomic::AtomicBool,
    authorized_sessions: Mutex<Vec<(ProfileId, SessionState)>>,
    finalize_outcomes: Mutex<VecDeque<ProfileDeletionFinalizeOutcome>>,
    finalize_unknown_completes: std::sync::atomic::AtomicBool,
    pub(crate) popup_sites:
        Mutex<std::collections::HashMap<ProfileId, Vec<zephium_core::permissions::PageOrigin>>>,
    pub(crate) download_sites: Mutex<
        std::collections::HashMap<ProfileId, Vec<(zephium_core::permissions::PageOrigin, bool)>>,
    >,
    pub(crate) app_link_sites: Mutex<
        std::collections::HashMap<ProfileId, Vec<(zephium_core::permissions::PageOrigin, String)>>,
    >,
    /// Every durable read of a pop-up, download or app-link list, by list.
    pub(crate) site_list_reads: Mutex<Vec<(&'static str, ProfileId)>>,
    /// Application link writes report failure, as a store that timed out.
    pub(crate) app_link_writes_fail: std::sync::atomic::AtomicBool,
    page_permission_load_outcomes: Mutex<VecDeque<PagePermissionCatalogLoadOutcome>>,
    page_permission_mutation_outcomes: Mutex<VecDeque<PagePermissionCatalogMutationOutcome>>,
    page_permission_load_calls: Mutex<Vec<ProfileId>>,
    page_permission_mutation_calls: Mutex<
        Vec<(
            ProfileId,
            zephium_core::permissions::PagePermissionCatalogRevision,
            zephium_core::permissions::PagePermissionPatch,
        )>,
    >,
    pub(super) avatars: Mutex<Vec<AvatarWrite>>,
    pub(crate) chat_clears: Mutex<Vec<(ProfileId, Option<i64>)>>,
    /// Saved page zoom per profile, and how many times each profile was loaded.
    pub(crate) zoom_saved: Mutex<std::collections::HashMap<ProfileId, Vec<SavedLevel>>>,
    pub(crate) zoom_loads: std::sync::atomic::AtomicUsize,
    zoom_save_fails: std::sync::atomic::AtomicBool,
    zoom_save_fail_site: Mutex<Option<String>>,
    /// Tasks `resource_call` lists, and the searches it was asked for.
    pub(super) task_rows: Mutex<Vec<zephium_core::tasks::TaskRow>>,
    pub(super) task_searches: Mutex<Vec<String>>,
}

/// The serial of the request the tab shows, as its card would answer.
pub(crate) fn shown_serial(shell: &Shell, id: ItemId) -> u32 {
    shell.items.tab(id).map_or(0, |tab| tab.page_request_serial)
}

/// One list of download decisions the shell handed the engine.
type DownloadSitesPushed = (ProfileId, Vec<(String, bool)>);

type AvatarWrite = (
    ProfileId,
    zephium_core::profiles::ProfileAvatar,
    Option<Arc<Vec<u8>>>,
);

impl FakeStore {
    fn complete_blocker_update(&self, outcome: BlockerConfigUpdateOutcome) {
        let (_, _, _, done) = self
            .held_blocker_updates
            .lock()
            .unwrap()
            .pop_front()
            .expect("one blocker update must be pending");
        done(outcome);
    }

    fn complete_blocker_load(&self, outcome: BlockerConfigLoadOutcome) {
        let (_, done) = self
            .held_blocker_loads
            .lock()
            .unwrap()
            .pop_front()
            .expect("one blocker reconciliation must be pending");
        done(outcome);
    }
}

impl Store for FakeStore {
    fn work_document(
        &self,
        profile: ProfileId,
        request: zephium_core::work::port::WorkRequest,
        completion: zephium_core::work::port::WorkCompletion,
    ) -> Result<(), zephium_core::work::WorkError> {
        use zephium_core::work::{desk::DeskCall, port::WorkRequest, WorkError};
        if let Some(store) = &self.desk_delegate {
            self.desk_delegate_profiles.lock().unwrap().push(profile);
            return store.work_document(profile, request, completion);
        }
        if let Some((store, hidden)) = &self.desk_store_without_live_tab {
            if matches!(
                &request,
                WorkRequest::Desk {
                    call: DeskCall::TabPages { .. } | DeskCall::ReconcileTabClaims { .. },
                    ..
                }
            ) {
                let hidden = *hidden;
                return store.work_document(
                    profile,
                    request,
                    Box::new(move |mut reply| {
                        use zephium_core::work::{desk::DeskReply, port::WorkReply};
                        if let Ok(WorkReply::Desk(DeskReply::TabPages(roster))) = &mut reply {
                            roster
                                .pages
                                .retain(|record| record.page.tab != Some(hidden));
                        }
                        if let Ok(WorkReply::Desk(DeskReply::TabClaims(roster))) = &mut reply {
                            roster.agreements.retain(|(tab, _)| *tab != hidden);
                        }
                        completion(reply);
                    }),
                );
            }
            return store.work_document(profile, request, completion);
        }
        if self.desk_startup_claims_available {
            use zephium_core::work::{desk::DeskReply, port::WorkReply};
            let reply = match &request {
                WorkRequest::Desk {
                    call: DeskCall::TabPages { .. },
                    ..
                } => Some(DeskReply::TabPages(Default::default())),
                WorkRequest::Desk {
                    call: DeskCall::ReconcileTabClaims { .. },
                    ..
                } => Some(DeskReply::TabClaims(Default::default())),
                _ => None,
            };
            if let Some(reply) = reply {
                completion(Ok(WorkReply::Desk(reply)));
                return Ok(());
            }
        }
        if self.desk_selection_absent
            && matches!(
                &request,
                WorkRequest::Environment {
                    call: zephium_core::work::environment::WorkEnvironmentCall::List { .. },
                    ..
                }
            )
        {
            use zephium_core::work::{environment::WorkEnvironmentReply, port::WorkReply};
            completion(Ok(WorkReply::Environment(WorkEnvironmentReply::Page {
                works: Vec::new(),
                next: None,
                selected: None,
                held: 0,
            })));
            return Ok(());
        }
        if matches!(
            request,
            WorkRequest::Desk {
                call: DeskCall::ForgetMissingSpaces | DeskCall::RemoveUntouched { .. },
                ..
            }
        ) {
            self.desk_startup_erasure.lock().unwrap().push(profile);
        }
        if matches!(
            request,
            WorkRequest::Desk {
                call: DeskCall::Delete { .. } | DeskCall::HeldDelete { .. },
                ..
            }
        ) {
            if let Some(error) = self.desk_delete_refusal.lock().unwrap().take() {
                completion(Err(error));
                return Ok(());
            }
        }
        Err(WorkError::Unavailable)
    }

    fn popup_sites(
        &self,
        profile: ProfileId,
    ) -> Option<Vec<zephium_core::permissions::PageOrigin>> {
        self.site_list_reads
            .lock()
            .unwrap()
            .push(("popup_sites", profile));
        Some(
            self.popup_sites
                .lock()
                .unwrap()
                .get(&profile)
                .cloned()
                .unwrap_or_default(),
        )
    }
    fn set_popup_site(
        &self,
        profile: ProfileId,
        origin: zephium_core::permissions::PageOrigin,
        allowed: bool,
    ) -> bool {
        let mut sites = self.popup_sites.lock().unwrap();
        let list = sites.entry(profile).or_default();
        list.retain(|site| *site != origin);
        if allowed {
            list.push(origin);
        }
        true
    }
    fn app_link_sites(
        &self,
        profile: ProfileId,
    ) -> Option<Vec<(zephium_core::permissions::PageOrigin, String)>> {
        self.site_list_reads
            .lock()
            .unwrap()
            .push(("app_link_sites", profile));
        Some(
            self.app_link_sites
                .lock()
                .unwrap()
                .get(&profile)
                .cloned()
                .unwrap_or_default(),
        )
    }
    fn set_app_link_site(
        &self,
        profile: ProfileId,
        origin: zephium_core::permissions::PageOrigin,
        scheme: String,
        allowed: bool,
    ) -> bool {
        if self
            .app_link_writes_fail
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return false;
        }
        let mut sites = self.app_link_sites.lock().unwrap();
        let list = sites.entry(profile).or_default();
        list.retain(|site| *site != (origin.clone(), scheme.clone()));
        if allowed {
            list.push((origin, scheme));
        }
        true
    }
    fn download_sites(
        &self,
        profile: ProfileId,
    ) -> Option<Vec<(zephium_core::permissions::PageOrigin, bool)>> {
        self.site_list_reads
            .lock()
            .unwrap()
            .push(("download_sites", profile));
        Some(
            self.download_sites
                .lock()
                .unwrap()
                .get(&profile)
                .cloned()
                .unwrap_or_default(),
        )
    }
    fn set_download_site(
        &self,
        profile: ProfileId,
        origin: zephium_core::permissions::PageOrigin,
        allowed: Option<bool>,
    ) -> bool {
        let mut sites = self.download_sites.lock().unwrap();
        let list = sites.entry(profile).or_default();
        list.retain(|(site, _)| *site != origin);
        if let Some(allowed) = allowed {
            list.push((origin, allowed));
        }
        true
    }
    fn system_call(
        &self,
        _profile: ProfileId,
        call: zephium_core::ports::store::SystemStoreCall,
        done: zephium_core::ports::store::SystemStoreDone,
    ) {
        use zephium_core::ports::store::{SystemStoreCall as C, SystemStoreReply as R};
        done(match call {
            C::DisposeArea { .. }
                if self
                    .reject_area_disposal
                    .load(std::sync::atomic::Ordering::Relaxed) =>
            {
                R::Error(zephium_core::resources::ResourceError::Unavailable)
            }
            C::DisposeArea { .. } | C::Adopt { .. } => R::Applied,
            _ => R::Error(zephium_core::resources::ResourceError::Unavailable),
        })
    }

    fn resource_call(
        &self,
        _profile: ProfileId,
        call: zephium_core::resources::ResourceCall,
        done: zephium_core::resources::ResourceDone,
    ) {
        use zephium_core::resources::{ResourceCall, ResourceError, ResourceResponse};
        let ResourceCall::ListTasks { query } = call else {
            return done(ResourceResponse::Error {
                error: ResourceError::Unavailable,
            });
        };
        self.task_searches
            .lock()
            .unwrap()
            .push(query.search.clone());
        use zephium_core::tasks::{SectionKey, TaskPage, TaskSection};
        let rows: Vec<_> = self
            .task_rows
            .lock()
            .unwrap()
            .iter()
            .filter(|t| t.title.to_lowercase().contains(&query.search))
            .take(usize::from(query.limit))
            .cloned()
            .collect();
        done(ResourceResponse::TaskPage(TaskPage {
            sections: vec![TaskSection {
                key: SectionKey::Loose,
                total: rows.len() as u32,
                rows,
            }],
            next: None,
            counts: Default::default(),
        }));
    }

    fn save_profile_avatar(
        &self,
        profile: ProfileId,
        avatar: zephium_core::profiles::ProfileAvatar,
        photo: Option<Arc<Vec<u8>>>,
        done: Box<dyn FnOnce(bool) + Send>,
    ) {
        self.avatars.lock().unwrap().push((profile, avatar, photo));
        done(true);
    }

    fn profile_avatar_photo(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>,
    ) {
        let photo = self
            .avatars
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(owner, _, _)| *owner == profile)
            .and_then(|(_, _, photo)| photo.as_deref().cloned());
        done(photo);
    }

    fn load_page_permission_catalog(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(PagePermissionCatalogLoadOutcome) + Send>,
    ) -> bool {
        self.page_permission_load_calls
            .lock()
            .unwrap()
            .push(profile);
        let outcome = self
            .page_permission_load_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(PagePermissionCatalogLoadOutcome::Failed);
        done(outcome);
        true
    }

    fn mutate_page_permission_catalog(
        &self,
        profile: ProfileId,
        expected: zephium_core::permissions::PagePermissionCatalogRevision,
        patch: zephium_core::permissions::PagePermissionPatch,
        done: Box<dyn FnOnce(PagePermissionCatalogMutationOutcome) + Send>,
    ) -> bool {
        self.page_permission_mutation_calls
            .lock()
            .unwrap()
            .push((profile, expected, patch));
        let outcome = self
            .page_permission_mutation_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(PagePermissionCatalogMutationOutcome::Failed);
        done(outcome);
        true
    }

    fn save_session(&self, session: SessionState) {
        if let Some(order) = self.barrier_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("persist");
        }
        assert!(
            !self
                .panic_on_save
                .load(std::sync::atomic::Ordering::Acquire),
            "injected store save panic"
        );
        if self.desk_delegate_session {
            if let Some(store) = &self.desk_delegate {
                store.save_session(session.clone());
            }
        }
        *self.saved.lock().unwrap() = Some(session);
        self.events.lock().unwrap().push("save");
    }
    fn flush(&self) -> bool {
        if let Some(order) = self.barrier_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("store-preflight");
        }
        assert!(
            !self
                .panic_on_flush
                .load(std::sync::atomic::Ordering::Acquire),
            "injected store flush panic"
        );
        self.events.lock().unwrap().push("flush");
        self.flush_result.lock().unwrap().unwrap_or(true)
            && (!self.desk_delegate_session
                || self
                    .desk_delegate
                    .as_ref()
                    .is_none_or(|store| store.flush()))
    }
    fn shutdown_until(&self, deadline: std::time::Instant) -> StoreShutdownOutcome {
        self.shutdown_entered
            .store(true, std::sync::atomic::Ordering::Release);
        self.shutdown_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(order) = self.barrier_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("store-final");
        }
        if let Some(order) = self.shutdown_order.lock().unwrap().as_ref() {
            order.lock().unwrap().push("store");
        }
        assert!(
            !self
                .panic_on_shutdown
                .load(std::sync::atomic::Ordering::Acquire),
            "injected store shutdown panic"
        );
        let late_blocker_update = self.blocker_update_on_shutdown.lock().unwrap().take();
        if let Some(outcome) = late_blocker_update {
            self.complete_blocker_update(outcome);
        }
        self.shutdown_outcome.lock().unwrap().unwrap_or_else(|| {
            if self.flush_until(deadline) {
                StoreShutdownOutcome::Clean
            } else {
                StoreShutdownOutcome::RetryableFailure
            }
        })
    }
    fn set_aside_session(&self) -> Option<(SessionLoad, Option<std::path::PathBuf>)> {
        let state = self.set_aside.lock().unwrap().take()?;
        *self.recovery_reason.lock().unwrap() = None;
        *self.saved.lock().unwrap() = Some(state);
        Some((self.load_session(), None))
    }

    fn load_session(&self) -> SessionLoad {
        self.load_session_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        assert!(
            !self
                .panic_on_load
                .load(std::sync::atomic::Ordering::Acquire),
            "injected store panic"
        );
        if *self.load_failed.lock().unwrap() {
            return SessionLoad::Failed;
        }
        if let Some(reason) = self.recovery_reason.lock().unwrap().clone() {
            return SessionLoad::RecoveryRequired { reason };
        }
        let Some(state) = self.saved.lock().unwrap().clone() else {
            return SessionLoad::Absent;
        };
        let profiles = self.degraded_profiles.lock().unwrap().clone();
        let blocker_configs = self
            .blocker_configs
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| {
                state
                    .profiles
                    .iter()
                    .map(|profile| ProfileBlockerConfig {
                        profile: profile.id,
                        revision: BlockerConfigRevision::INITIAL,
                        config: BlockerConfig::default(),
                    })
                    .collect()
            });
        if profiles.is_empty() {
            use zephium_core::ports::store::SessionRestore;
            let restore = if session::canonicalize(state.clone()) == state {
                SessionRestore::Complete
            } else {
                SessionRestore::Repaired
            };
            SessionLoad::Loaded {
                state,
                restore,
                blocker_configs,
            }
        } else {
            SessionLoad::LoadedWithDegradedProfiles {
                state,
                profiles,
                blocker_configs,
            }
        }
    }
    fn update_profile_blocker_config(
        &self,
        profile: ProfileId,
        expected: BlockerConfigRevision,
        next: BlockerConfig,
        done: Box<dyn FnOnce(BlockerConfigUpdateOutcome) + Send>,
    ) -> bool {
        if self
            .reject_blocker_updates
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        if self
            .hold_blocker_updates
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.held_blocker_updates
                .lock()
                .unwrap()
                .push_back((profile, expected, next, done));
            return true;
        }
        let outcome = self
            .blocker_update_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                BlockerConfigUpdateOutcome::Updated(ProfileBlockerConfig {
                    profile,
                    revision: expected.next().expect("test revision must advance"),
                    config: next,
                })
            });
        done(outcome);
        true
    }
    fn load_profile_blocker_config(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(BlockerConfigLoadOutcome) + Send>,
    ) -> bool {
        self.blocker_load_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if self
            .shutdown_entered
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.blocker_load_after_shutdown_calls
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        if self
            .reject_blocker_loads
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        if self
            .hold_blocker_loads
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.held_blocker_loads
                .lock()
                .unwrap()
                .push_back((profile, done));
            return true;
        }
        let outcome = self
            .blocker_load_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(BlockerConfigLoadOutcome::Failed);
        done(outcome);
        true
    }
    fn load_profile_blocker_sites(
        &self,
        _profile: ProfileId,
        done: Box<dyn FnOnce(zephium_core::ports::store::BlockerSiteLoadOutcome) + Send>,
    ) -> bool {
        self.site_store_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        done(zephium_core::ports::store::BlockerSiteLoadOutcome::Loaded(
            self.site_preferences.lock().unwrap().clone(),
        ));
        true
    }
    fn update_profile_blocker_sites(
        &self,
        _profile: ProfileId,
        revision: u64,
        next: Arc<zephium_core::blocker::BlockerSitePreferences>,
        done: Box<dyn FnOnce(zephium_core::ports::store::BlockerSiteUpdateOutcome) + Send>,
    ) -> bool {
        use zephium_core::ports::store::BlockerSiteUpdateOutcome;
        self.site_store_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut stored = self.site_preferences.lock().unwrap();
        let result = if stored.revision() == revision {
            *stored = next.clone();
            BlockerSiteUpdateOutcome::Updated(next)
        } else {
            BlockerSiteUpdateOutcome::Conflict(stored.clone())
        };
        drop(stored);
        if self
            .site_updates_held
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.site_update_callbacks.lock().unwrap().push_back(done);
        } else {
            done(result);
        }
        true
    }
    fn record_time(
        &self,
        profile: ProfileId,
        tallies: Vec<zephium_core::time::HourTally>,
        _keep_from_hour: i64,
    ) -> bool {
        self.recorded_time.lock().unwrap().push((profile, tallies));
        true
    }

    fn clear_time(&self, _profile: ProfileId, _since_hour: Option<i64>) -> bool {
        !self
            .reject_time_clears
            .load(std::sync::atomic::Ordering::Acquire)
    }

    fn record_focus(&self, record: zephium_core::time::FocusRecord, _day: i64) -> bool {
        if self
            .reject_focus_records
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        self.recorded_focus.lock().unwrap().push(record);
        true
    }

    fn record_visit(&self, _profile: ProfileId, url: String, title: String) {
        let mut visits = self.recorded_visits.lock().unwrap();
        let id = i64::try_from(visits.len()).unwrap_or(i64::MAX) + 1;
        visits.push(zephium_core::ports::store::HistoryVisit {
            id,
            url: url.clone(),
            title,
            visited_at: id,
        });
        self.visits.lock().unwrap().push(url);
    }
    fn app_setting(&self, key: &str) -> Option<String> {
        if key == "work.enabled"
            && self
                .work_disabled
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Some("false".into());
        }
        self.settings.lock().unwrap().get(key).cloned()
    }
    fn set_app_setting(&self, key: String, value: String) -> bool {
        if self
            .reject_settings
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        self.settings.lock().unwrap().insert(key, value);
        true
    }
    fn search_history(
        &self,
        _profile: ProfileId,
        _query: &str,
        _limit: u32,
    ) -> Vec<zephium_core::ports::store::HistoryHit> {
        self.history_started
            .store(true, std::sync::atomic::Ordering::Release);
        let delay = self
            .history_delay_ms
            .load(std::sync::atomic::Ordering::Acquire);
        if delay != 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        self.history.clone()
    }
    fn bookmarks(
        &self,
        _profile: ProfileId,
        request: zephium_core::bookmarks::BookmarkRequest,
    ) -> zephium_core::bookmarks::BookmarkReply {
        use zephium_core::bookmarks::{BookmarkNode, BookmarkReply, BookmarkRequest};
        let BookmarkRequest::Search { query } = request else {
            return BookmarkReply::Done;
        };
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        BookmarkReply::Nodes(
            self.saved_pages
                .iter()
                .enumerate()
                .filter(|(_, (title, url))| {
                    words.iter().all(|word| {
                        title.to_lowercase().contains(word) || url.to_lowercase().contains(word)
                    })
                })
                .map(|(at, (title, url))| BookmarkNode {
                    id: at as i64 + 1,
                    parent: None,
                    url: Some((*url).into()),
                    title: (*title).into(),
                    children: 0,
                })
                .collect(),
        )
    }
    fn extension_history(
        &self,
        _profile: ProfileId,
        request: zephium_core::extension_data::HistoryRequest,
    ) -> zephium_core::extension_data::HistoryReply {
        use zephium_core::extension_data::{HistoryEntry, HistoryReply, HistoryRequest};
        let visits = self.recorded_visits.lock().unwrap();
        let entry = |url: &str| {
            let of: Vec<_> = visits.iter().filter(|visit| visit.url == url).collect();
            of.first().map(|first| HistoryEntry {
                id: first.id,
                url: url.to_owned(),
                title: of.last().map(|last| last.title.clone()).unwrap_or_default(),
                last_visit: of
                    .iter()
                    .map(|visit| visit.visited_at)
                    .max()
                    .unwrap_or_default(),
                visits: of.len() as u32,
            })
        };
        match request {
            HistoryRequest::Address { url } => {
                HistoryReply::Entries(entry(&url).into_iter().collect())
            }
            HistoryRequest::Search { text, .. } => {
                let mut urls: Vec<&str> = visits
                    .iter()
                    .rev()
                    .map(|visit| visit.url.as_str())
                    .filter(|url| url.contains(text.as_str()))
                    .collect();
                urls.dedup();
                HistoryReply::Entries(urls.into_iter().filter_map(entry).collect())
            }
            _ => HistoryReply::Failed,
        }
    }
    fn history_page(
        &self,
        _profile: ProfileId,
        query: &str,
        since: Option<i64>,
        before: Option<i64>,
        limit: u32,
    ) -> Vec<zephium_core::ports::store::HistoryVisit> {
        let needle = query.trim().to_lowercase();
        self.recorded_visits
            .lock()
            .unwrap()
            .iter()
            .rev()
            .filter(|visit| before.is_none_or(|cursor| visit.id < cursor))
            .filter(|visit| since.is_none_or(|floor| visit.visited_at >= floor))
            .filter(|visit| {
                needle.is_empty()
                    || visit.title.to_lowercase().contains(&needle)
                    || visit.url.to_lowercase().contains(&needle)
            })
            .take(limit as usize)
            .cloned()
            .collect()
    }

    fn forget_history_urls(&self, _profile: ProfileId, urls: &[String]) -> u32 {
        let mut visits = self.recorded_visits.lock().unwrap();
        let before = visits.len();
        visits.retain(|visit| !urls.contains(&visit.url));
        u32::try_from(before - visits.len()).unwrap_or(u32::MAX)
    }

    fn load_blocker_statistics(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(Option<zephium_core::blocker::BlockerStatistics>) + Send>,
    ) -> bool {
        done(Some(
            self.statistics
                .lock()
                .unwrap()
                .get(&profile)
                .cloned()
                .unwrap_or_default(),
        ));
        true
    }
    fn save_blocker_statistics(
        &self,
        profile: ProfileId,
        statistics: zephium_core::blocker::BlockerStatistics,
        done: Box<dyn FnOnce(bool) + Send>,
    ) -> bool {
        self.statistics_writes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.statistics.lock().unwrap().insert(profile, statistics);
        done(true);
        true
    }
    fn clear_history(&self, _profile: ProfileId, since: Option<i64>) -> u32 {
        let mut visits = self.recorded_visits.lock().unwrap();
        let before = visits.len();
        match since {
            Some(since) => visits.retain(|visit| visit.visited_at < since),
            None => visits.clear(),
        }
        u32::try_from(before - visits.len()).unwrap_or(u32::MAX)
    }

    fn site_origins(
        &self,
        _profile: ProfileId,
        _site: String,
        done: Box<dyn FnOnce(Vec<String>, bool) + Send>,
    ) -> bool {
        if self
            .site_origins_refused
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        let (origins, complete) = self
            .site_origins
            .lock()
            .unwrap()
            .clone()
            .unwrap_or((Vec::new(), true));
        done(origins, complete);
        true
    }
    fn discard_session_backup(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(bool) + Send>,
    ) -> bool {
        if self
            .reject_backup_clears
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return false;
        }
        self.backup_clears.lock().unwrap().push(profile);
        if let Some(held) = &mut *self.held_backup_clears.lock().unwrap() {
            held.push(done);
        } else {
            done(self.backup_clear_result.lock().unwrap().unwrap_or(true));
        }
        true
    }

    fn clear_chats(&self, profile: ProfileId, since: Option<i64>) -> u32 {
        self.chat_clears.lock().unwrap().push((profile, since));
        0
    }

    fn zoom_levels(&self, profile: ProfileId) -> Vec<SavedLevel> {
        self.zoom_loads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.zoom_saved
            .lock()
            .unwrap()
            .get(&profile)
            .cloned()
            .unwrap_or_default()
    }

    fn save_zoom_level(
        &self,
        profile: ProfileId,
        site: String,
        percent: Option<u16>,
        set_at: i64,
    ) -> bool {
        if self
            .zoom_save_fails
            .load(std::sync::atomic::Ordering::Relaxed)
            || self.zoom_save_fail_site.lock().unwrap().as_ref() == Some(&site)
        {
            return false;
        }
        let mut saved = self.zoom_saved.lock().unwrap();
        let levels = saved.entry(profile).or_default();
        levels.retain(|level| level.site != site);
        if let Some(percent) = percent {
            levels.push(SavedLevel {
                site,
                percent,
                set_at,
            });
        }
        true
    }

    fn amend_visit_title(&self, _profile: ProfileId, url: String, title: String) -> bool {
        if self
            .amend_title_fails
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return false;
        }
        self.amended_titles
            .lock()
            .unwrap()
            .push((url.clone(), title.clone()));
        let mut visits = self.recorded_visits.lock().unwrap();
        if let Some(visit) = visits.iter_mut().rev().find(|visit| visit.url == url) {
            visit.title = title;
        }
        true
    }

    fn favicon_age(&self, _profile: ProfileId, origin: &str) -> Option<i64> {
        self.icon_ages.lock().unwrap().get(origin).copied()
    }
    fn save_favicon(
        &self,
        _profile: ProfileId,
        origin: String,
        _content_type: Option<String>,
        bytes: Vec<u8>,
    ) {
        self.icons.lock().unwrap().push((origin, bytes));
    }
    fn favicon_bytes(
        &self,
        _profile: ProfileId,
        origin: &str,
    ) -> Option<(Option<String>, Vec<u8>)> {
        self.icons
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(stored_origin, _)| stored_origin == origin)
            .map(|(_, bytes)| {
                (
                    Some(zephium_core::icon::RGBA32_MIME.to_owned()),
                    bytes.clone(),
                )
            })
    }
    fn forget_page_favicon(&self, _profile: ProfileId, page: String) {
        self.icons.lock().unwrap().retain(|(key, _)| key != &page);
    }
    fn favicon_raster_with_age(&self, profile: ProfileId, origin: &str) -> Option<(Vec<u8>, i64)> {
        let age = self.favicon_age(profile, origin)?;
        self.favicon_bytes(profile, origin)
            .map(|(_, bytes)| (bytes, age))
    }
    fn pending_profile_deletions(&self) -> ProfileDeletionLoad {
        self.pending_deletion_load_calls
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if self
            .pending_load_failures
            .try_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |remaining| remaining.checked_sub(1),
            )
            .is_ok()
        {
            return ProfileDeletionLoad::Failed;
        }
        ProfileDeletionLoad::Loaded(self.pending_deletions.lock().unwrap().clone())
    }
    fn authorize_profile_deletion(
        &self,
        profile: ProfileId,
        filtered_session: SessionState,
        _deadline: std::time::Instant,
    ) -> ProfileDeletionAuthorizeOutcome {
        self.events.lock().unwrap().push("authorize-delete");
        self.authorized_sessions
            .lock()
            .unwrap()
            .push((profile, filtered_session.clone()));
        let outcome = self
            .authorize_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(ProfileDeletionAuthorizeOutcome::NotRegistered);
        if matches!(
            outcome,
            ProfileDeletionAuthorizeOutcome::Authorized
                | ProfileDeletionAuthorizeOutcome::AlreadyAuthorized
        ) || (outcome == ProfileDeletionAuthorizeOutcome::OutcomeUnknown
            && self
                .authorize_unknown_commits
                .load(std::sync::atomic::Ordering::Acquire))
        {
            *self.saved.lock().unwrap() = Some(filtered_session);
            let mut pending = self.pending_deletions.lock().unwrap();
            if !pending.iter().any(|deletion| deletion.profile == profile) {
                pending.push(PendingProfileDeletion {
                    profile,
                    native_erasure_verified: false,
                });
            }
        }
        outcome
    }
    fn finalize_profile_deletion(
        &self,
        profile: ProfileId,
        _deadline: std::time::Instant,
    ) -> ProfileDeletionFinalizeOutcome {
        self.events.lock().unwrap().push("finalize-delete");
        let outcome = self
            .finalize_outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(ProfileDeletionFinalizeOutcome::NotAuthorized);
        if outcome == ProfileDeletionFinalizeOutcome::Completed
            || (outcome == ProfileDeletionFinalizeOutcome::OutcomeUnknown
                && self
                    .finalize_unknown_completes
                    .load(std::sync::atomic::Ordering::Acquire))
        {
            self.pending_deletions
                .lock()
                .unwrap()
                .retain(|deletion| deletion.profile != profile);
        } else if let Some(deletion) = self
            .pending_deletions
            .lock()
            .unwrap()
            .iter_mut()
            .find(|deletion| deletion.profile == profile)
        {
            // A finalize attempt durably records native proof before its
            // local purge can fail.
            deletion.native_erasure_verified = true;
        }
        outcome
    }
}

pub(crate) struct FakeChrome;
impl GeometryChrome for FakeChrome {
    fn position(&self, _frame: ChromeFrame) -> bool {
        true
    }
}
impl PresentationChrome for FakeChrome {
    fn restore_browser_chrome(
        &self,
        _revision: u64,
        _items: ItemsState,
        _done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        ChromePresentationDispatch::Applied
    }

    fn apply_tab_for_presentation(
        &self,
        _presentation: ChromePresentation,
        _done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        ChromePresentationDispatch::Applied
    }
}

#[derive(Default)]
struct AsyncChrome {
    pending: Mutex<VecDeque<(ChromePresentation, ChromePresentationCallback)>>,
    browser_returns: Mutex<VecDeque<(u64, ItemsState, ChromePresentationCallback)>>,
    reject_admission: std::sync::atomic::AtomicBool,
    frames: Mutex<Vec<ChromeFrame>>,
}

impl AsyncChrome {
    fn last_frame(&self) -> Option<ChromeFrame> {
        self.frames.lock().unwrap().last().cloned()
    }
}

impl GeometryChrome for AsyncChrome {
    fn position(&self, frame: ChromeFrame) -> bool {
        self.frames.lock().unwrap().push(frame);
        true
    }
}

impl PresentationChrome for AsyncChrome {
    fn restore_browser_chrome(
        &self,
        revision: u64,
        items: ItemsState,
        done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        self.browser_returns
            .lock()
            .unwrap()
            .push_back((revision, items, done));
        ChromePresentationDispatch::Scheduled
    }

    fn apply_tab_for_presentation(
        &self,
        presentation: ChromePresentation,
        done: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        if self
            .reject_admission
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return ChromePresentationDispatch::Rejected;
        }
        self.pending.lock().unwrap().push_back((presentation, done));
        ChromePresentationDispatch::Scheduled
    }
}

impl AsyncChrome {
    fn complete_browser_return(&self, applied: bool) -> (u64, ItemsState) {
        let (revision, items, done) = self
            .browser_returns
            .lock()
            .unwrap()
            .pop_front()
            .expect("an exact browser return must be pending");
        done(applied);
        (revision, items)
    }

    fn presentations(&self) -> Vec<ChromePresentation> {
        self.pending
            .lock()
            .unwrap()
            .iter()
            .map(|(presentation, _)| presentation.clone())
            .collect()
    }

    fn complete_next(&self, applied: bool) -> ChromePresentation {
        let (presentation, done) = self
            .pending
            .lock()
            .unwrap()
            .pop_front()
            .expect("an exact privileged presentation must be pending");
        done(applied);
        presentation
    }
}

// Materializes projections the way the frontend store does: snapshots
// replace, deltas patch one row.
type Screen = Arc<Mutex<ItemsState>>;

fn apply_projection(view: &mut ItemsState, p: Projection) {
    match p {
        Projection::WorkChanged(_)
        | Projection::WorkEnvironmentChanged(_)
        | Projection::DeskAgentsChanged(_)
        | Projection::WorkWaiting { .. } => {}
        Projection::Items(s) => *view = s,
        Projection::Tab(t) => {
            if let Some(slot) = view.tabs.iter_mut().find(|x| x.id == t.id) {
                *slot = t;
            }
        }
        Projection::ExtensionActions(_) => {}
        Projection::ExtensionActionFailed(_) => {}
        Projection::ExtensionActionShortcut(_) => {}
        Projection::PagePermissionPrompt(_) => {}
        Projection::WebExtensionAccessRequest(_) => {}
        Projection::WebExtensionAccessRemoved(_) => {}
        Projection::WebExtensionStoreClick(_) => {}
        Projection::Favicons(_) => {}
        Projection::PanelOwner(_) | Projection::TabSwitcher { .. } => {}
        Projection::UiCommand(_) => {}
        Projection::FindResult(_) => {}
        Projection::Search(_) => {}
        Projection::Layout(_) => {}
        Projection::MapPage(_) => {}
        Projection::HostFullscreen(_) => {}
        Projection::RaiseWindow => {}
        Projection::RuntimeStatus(_) => {}
        Projection::BlockerStatus(_) => {}
        Projection::Focus(_) => {}
        Projection::OperationProcessed(_) => {}
        Projection::Profiles(..) => {}
        Projection::RecentlyClosed(_) => {}
        Projection::MediaPlayer(_) => {}
        Projection::ReminderActivated(_) | Projection::OpenNote { .. } => {}
        Projection::MiniOpened(_)
        | Projection::Mini(_)
        | Projection::MiniClosed(_)
        | Projection::ExternalTabsOpened => {}
        Projection::HomeChanged { .. }
        | Projection::HomeShow { .. }
        | Projection::DeskErased { .. } => {}
    }
}

pub(super) struct SuccessfulProfileCleanup;
impl crate::profile_cleanup::ProfileCleanup for SuccessfulProfileCleanup {
    fn release(&self, _: ProfileId, done: crate::profile_cleanup::CleanupDone) -> bool {
        done(true);
        true
    }
}

fn setup_with(store: Arc<FakeStore>) -> (Shell, Arc<FakeEngine>, Screen) {
    let engine = Arc::new(FakeEngine::default());
    engine
        .suspends_hidden
        .store(SUSPENDS_HIDDEN.get(), std::sync::atomic::Ordering::Release);
    let screen: Screen = Arc::new(Mutex::new(ItemsState {
        projection_revision: String::new(),
        profile: None,
        spaces: Vec::new(),
        active_space_id: None,
        selected_desk_id: None,
        nodes: Vec::new(),
        tabs: Vec::new(),
        active: None,
        split_group: None,
        home: false,
    }));
    let sink = screen.clone();
    let mut shell = Shell::new_with_failure(
        engine.clone(),
        store,
        Arc::new(ImmediateAllowAllCompiler),
        Box::new(|_| {}),
        Arc::new(FakeChrome),
        Box::new(move |p| apply_projection(&mut sink.lock().unwrap(), p)),
    );
    shell.profile_cleanup = Some(Arc::new(SuccessfulProfileCleanup));
    // Same shell path on every platform; tests opt into the native source.
    shell.disable_native_notification_source_for_test();
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    (shell, engine, screen)
}

fn setup() -> (Shell, Arc<FakeEngine>, Screen) {
    setup_with(Arc::new(FakeStore::default()))
}

/// A running actor with its first window shown: the handle and the profile,
/// space and tab it opened with.
pub(super) fn started(store: Arc<FakeStore>) -> (Handle, ProfileId, SpaceId, ItemId) {
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = spawn(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(ImmediateAllowAllCompiler),
        Box::new(|_| {}),
        Arc::new(FakeChrome),
        Box::new(move |projection| {
            let _ = tx.send(projection);
        }),
    )
    .expect("spawn test shell");
    assert!(handle.dispatch(Command::SetWindowSize(Size::new(1200.0, 800.0))));
    assert!(handle.dispatch(Command::Bootstrap));
    let state = std::iter::from_fn(|| rx.recv_timeout(std::time::Duration::from_secs(2)).ok())
        .find_map(|projection| match projection {
            Projection::Items(state) if state.profile.is_some() => Some(state),
            _ => None,
        })
        .expect("bootstrap snapshot");
    (
        handle,
        ProfileId::parse(&state.profile.unwrap().id).unwrap(),
        SpaceId::parse(state.active_space_id.as_deref().unwrap()).unwrap(),
        ItemId::parse(state.active.as_deref().unwrap()).unwrap(),
    )
}

type IconLog = Arc<Mutex<Vec<zephium_ipc::FaviconsView>>>;

/// Records the raster deltas chrome would receive alongside the usual screen.
fn setup_with_icon_log(store: Arc<FakeStore>) -> (Shell, Arc<FakeEngine>, Screen, IconLog) {
    let engine = Arc::new(FakeEngine::default());
    let screen: Screen = Arc::new(Mutex::new(ItemsState {
        projection_revision: String::new(),
        profile: None,
        spaces: Vec::new(),
        active_space_id: None,
        selected_desk_id: None,
        nodes: Vec::new(),
        tabs: Vec::new(),
        active: None,
        split_group: None,
        home: false,
    }));
    let icons: IconLog = Arc::new(Mutex::new(Vec::new()));
    let sink = screen.clone();
    let icon_sink = icons.clone();
    let mut shell = Shell::new_with_failure(
        engine.clone(),
        store,
        Arc::new(ImmediateAllowAllCompiler),
        Box::new(|_| {}),
        Arc::new(FakeChrome),
        Box::new(move |p| {
            if let Projection::Favicons(view) = &p {
                icon_sink.lock().unwrap().push(view.clone());
            }
            apply_projection(&mut sink.lock().unwrap(), p);
        }),
    );
    shell.profile_cleanup = Some(Arc::new(SuccessfulProfileCleanup));
    // Same shell path on every platform; tests opt into the native source.
    shell.disable_native_notification_source_for_test();
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    (shell, engine, screen, icons)
}

fn setup_with_async_chrome() -> (Shell, Arc<FakeEngine>, Arc<AsyncChrome>, Screen) {
    let engine = Arc::new(FakeEngine::default());
    let chrome = Arc::new(AsyncChrome::default());
    let screen: Screen = Arc::new(Mutex::new(ItemsState {
        projection_revision: String::new(),
        profile: None,
        spaces: Vec::new(),
        active_space_id: None,
        selected_desk_id: None,
        nodes: Vec::new(),
        tabs: Vec::new(),
        active: None,
        split_group: None,
        home: false,
    }));
    let sink = screen.clone();
    let mut shell = Shell::new(
        engine.clone(),
        Arc::new(FakeStore::default()),
        chrome.clone(),
        Box::new(move |projection| apply_projection(&mut sink.lock().unwrap(), projection)),
    );
    shell.profile_cleanup = Some(Arc::new(SuccessfulProfileCleanup));
    // Same shell path on every platform; tests opt into the native source.
    shell.disable_native_notification_source_for_test();
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    (shell, engine, chrome, screen)
}

type OperationLog = Arc<Mutex<Vec<OperationDisposition>>>;

fn setup_with_operation_log(
    store: Arc<FakeStore>,
) -> (Shell, Arc<FakeEngine>, Screen, OperationLog) {
    setup_with_operation_log_and_failure(store, Box::new(|_| {}))
}

pub(super) fn setup_with_operation_log_and_failure(
    store: Arc<FakeStore>,
    terminal_failure: ShellTerminalFailureCallback,
) -> (Shell, Arc<FakeEngine>, Screen, OperationLog) {
    let engine = Arc::new(FakeEngine::default());
    let screen: Screen = Arc::new(Mutex::new(ItemsState {
        projection_revision: String::new(),
        profile: None,
        spaces: Vec::new(),
        active_space_id: None,
        selected_desk_id: None,
        nodes: Vec::new(),
        tabs: Vec::new(),
        active: None,
        split_group: None,
        home: false,
    }));
    let operations: OperationLog = Arc::new(Mutex::new(Vec::new()));
    let sink = screen.clone();
    let operation_sink = operations.clone();
    let mut shell = Shell::new_with_failure(
        engine.clone(),
        store,
        Arc::new(ImmediateAllowAllCompiler),
        terminal_failure,
        Arc::new(FakeChrome),
        Box::new(move |projection| {
            if let Projection::OperationProcessed(completion) = &projection {
                operation_sink.lock().unwrap().push(completion.clone());
            }
            apply_projection(&mut sink.lock().unwrap(), projection);
        }),
    );
    shell.profile_cleanup = Some(Arc::new(SuccessfulProfileCleanup));
    // Same shell path on every platform; tests opt into the native source.
    shell.disable_native_notification_source_for_test();
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    (shell, engine, screen, operations)
}

fn add_inactive_named_profile(shell: &mut Shell, seed: u128) -> ProfileId {
    let profile = ProfileId::from(seed);
    let space = SpaceId::from(seed + 1);
    assert!(shell.profiles.insert(Profile {
        id: profile,
        name: "Deletable".into(),
        kind: ProfileKind::Named,
    }));
    assert!(shell.initialize_new_blocker_profile(profile));
    assert!(shell.spaces.insert(Space {
        id: space,
        profile,
        name: "Deletable".into(),
        look: Default::default(),
    }));
    profile
}

fn delete_operation(operation_id: &str, profile: ProfileId) -> Command {
    Command::Operation {
        operation_id: operation_id.into(),
        command: Box::new(Command::DeleteProfile(profile)),
    }
}

fn test_shutdown_deadline() -> std::time::Instant {
    std::time::Instant::now() + END_TO_END_SHUTDOWN_TIMEOUT
}

fn last(screen: &Screen) -> ItemsState {
    screen.lock().unwrap().clone()
}

fn active_id(screen: &Screen) -> ItemId {
    ItemId::parse(&last(screen).active.unwrap()).unwrap()
}

fn persisted_zoom(store: &FakeStore, id: ItemId) -> f64 {
    let saved = store.saved.lock().unwrap().clone().unwrap();
    let item = saved.items.iter().find(|item| item.id == id).unwrap();
    let PersistedKind::Tab { zoom, .. } = &item.kind else {
        panic!("expected persisted tab")
    };
    *zoom
}

fn navigate_and_commit(shell: &mut Shell, id: ItemId, input: &str) {
    let url = navigation::classify(input)
        .expect("test navigation must be valid")
        .to_string();
    shell.handle(Command::Navigate {
        id,
        input: input.into(),
    });
    shell.handle(Command::Engine(EngineEvent::UrlChanged {
        id,
        url: url.clone(),
    }));
    present_committed(shell, id, &url);
}

fn present_committed(shell: &mut Shell, id: ItemId, url: &str) {
    static NEXT_PRESENTATION: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(10_000);
    let navigation = NEXT_PRESENTATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    shell.handle(Command::Engine(presentation_pending(
        id,
        NavigationPresentationId::from_raw(navigation),
        url,
    )));
}

fn commit_url(shell: &mut Shell, id: ItemId, url: &str) {
    shell.handle(Command::Engine(EngineEvent::UrlChanged {
        id,
        url: url.into(),
    }));
}

fn presentation_pending(
    id: ItemId,
    navigation: NavigationPresentationId,
    url: &str,
) -> EngineEvent {
    EngineEvent::PresentationPending {
        id,
        navigation,
        url: url.into(),
    }
}

fn presentation_ready(id: ItemId, navigation: NavigationPresentationId, url: &str) -> EngineEvent {
    EngineEvent::PresentationReady {
        id,
        navigation,
        url: url.into(),
    }
}

fn first_probing_discard(shell: &Shell) -> (ItemId, DiscardProbeId) {
    shell
        .residency
        .discard_probes
        .iter()
        .find_map(|(id, state)| match state {
            PendingDiscardProbe::Probing { probe, .. } => Some((*id, *probe)),
            PendingDiscardProbe::Closing { .. } => None,
        })
        .expect("a discard probe must be in flight")
}

fn acknowledge_safe_discard(shell: &mut Shell, id: ItemId, probe: DiscardProbeId) {
    let profile = shell.profile_of_item(id).unwrap();
    shell.handle(Command::Engine(EngineEvent::DiscardSafety {
        id,
        probe,
        can_discard: true,
    }));
    assert!(matches!(
        shell.residency.discard_probes.get(&id),
        Some(PendingDiscardProbe::Closing { probe: pending, .. }) if *pending == probe
    ));
    shell.handle(Command::Engine(EngineEvent::ViewDiscarded {
        id,
        profile,
        probe,
    }));
}

mod actor_integration;
mod audio;
mod blocker;
mod bootstrap;
mod browsing_data;
mod engine_events;
mod export;
mod extension_actions;
mod extension_browser_requests;
mod extension_browser_surface;
mod extension_data;
mod favicons;
mod fullscreen;
mod history;
mod history_list;
pub(super) mod home;
mod lookup;
mod media;
mod mini;
#[path = "navigation.rs"]
mod navigation_tests;
mod notes;
mod onboarding;
mod operations;
mod page_permissions;
mod page_source;
mod persistence;
mod presentation;
mod private;
mod profile_deletion;
mod profiles;
mod projections;
mod search;
mod shutdown;
mod sidebar_card;
mod site_permissions;
mod spaces;
mod tab_preview_tests;
mod tabs;
mod time;
mod view_lifecycle;
mod window_layout;
mod work_pane;
mod zoom;

mod blocker_sites;

mod webext;

mod recent_tabs;
#[cfg(target_os = "windows")]
mod webext_windows;

pub(super) fn deferred_control_shell() -> (Shell, ItemId, Arc<FakeEngine>) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let tab = active_id(&screen);
    navigate_and_commit(&mut shell, tab, "example.com");
    shell.handle(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));
    shell.chrome = Arc::new(AsyncChrome::default());
    (shell, tab, engine)
}

pub(super) fn control_shell() -> Shell {
    let (mut shell, _, _) = setup();
    shell.store = Arc::new(zephium_store::SqliteStore::in_memory().unwrap());
    shell.handle(Command::Bootstrap);
    shell.publish_current_session();
    assert!(shell
        .store
        .flush_until(std::time::Instant::now() + std::time::Duration::from_secs(2)));
    shell
}
