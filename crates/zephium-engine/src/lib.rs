#[cfg(feature = "agentic-browser")]
mod agent_context_port;
#[cfg(any(target_os = "macos", test))]
mod background_groups;
#[cfg(feature = "agentic-browser")]
pub use agent_context_port::{
    last_action_timeout_stage, AgentBrowserLifetimeFactory, MAX_AGENT_BROWSER_LIFETIMES,
};
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub use agent_context_port::{work_browser_monotonic_deadline, work_browser_monotonic_now};
#[cfg(any(target_os = "windows", test))]
mod caption_keys;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
mod data_kinds;
#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
mod diagnostics;
mod erasure;
#[cfg(windows)]
mod private_close;
#[cfg(windows)]
pub use private_close::PrivateClose;
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub mod erasure_check;
#[cfg(target_os = "macos")]
pub use platform::macos::content_filter::{
    compile_piped_rules, prepare_rule_list, use_rule_helper, RULE_HELPER,
};
#[cfg(any(target_os = "windows", test))]
mod extension_navigation;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod fullscreen;
mod haptics;
#[cfg(any(target_os = "windows", test))]
mod history_list;
mod host;
pub use host::panels;
#[cfg(windows)]
pub use host::release_main_thread_host;
mod view_construction;
#[cfg(target_os = "macos")]
pub use host::{extension_appearance, extension_window};
pub use view_construction::ViewConstruction;
/// Stop the preview worker on the STA before hiding the windows.
#[cfg(windows)]
pub fn stop_previews() {
    #[cfg(feature = "agentic-browser")]
    platform::windows::tab_preview::stop_previews();
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use host::{stage_screen_bounds, PagePicture, ResultsFrame, ResultsRegion};

#[cfg(all(windows, debug_assertions, feature = "measure"))]
pub struct MeasuredSleep {
    #[cfg(feature = "check-app")]
    pub trace: Vec<(u64, u64, &'static str, &'static str)>,
    #[cfg(feature = "check-app")]
    pub capture: Option<(&'static str, u64)>,
    pub state: &'static str,
    pub suspended: Option<bool>,
    pub retry_seconds: Option<u64>,
    pub visible: Option<bool>,
    pub visible_before_try: Option<bool>,
    pub last_try: Option<bool>,
    pub last_show: Option<&'static str>,
}

#[cfg(windows)]
pub use platform::windows::preview::defer_controller_placement;
#[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
pub use platform::windows::preview::measure_controller_write;
#[cfg(target_os = "windows")]
pub use wry::WebView2CompositionHost;

/// Input belongs to the individual visual. Several visuals share one HWND.
#[cfg(windows)]
pub trait PageVisual: WebView2CompositionHost {
    /// Only input that began after the first successful load (system ticks).
    fn take_pdf_press(&self, loaded_at: Option<u64>) -> bool;
    /// The last thing pressed in this page, handed out once.
    fn take_press(&self) -> Option<PagePress>;
}

/// A finished click or tap, or Return or Space, that came from a device and
/// was given to this page. System milliseconds. Nothing a page says makes one.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagePress {
    pub began: u64,
    pub ended: u64,
}

mod document;
mod layout_queue;
#[cfg(any(target_os = "windows", test))]
mod motion_curve;
mod navigation_epoch;
pub use document::{Document, Local, PdfInput};
mod network;
pub use network::recognise_system_proxy;
#[cfg(any(target_os = "windows", test))]
mod replay_witness;
#[cfg(any(target_os = "windows", test))]
mod reputation;
#[cfg(target_os = "windows")]
pub use reputation::{
    configure as configure_windows_reputation_checking,
    initialize as initialize_windows_reputation_checking, managed as windows_reputation_managed,
    on_managed as on_windows_reputation_managed,
};

#[cfg(feature = "agentic-browser")]
pub mod page_reader;
#[cfg(all(
    feature = "agentic-browser",
    any(target_os = "macos", target_os = "windows")
))]
pub use host::workflow;
#[cfg(all(target_os = "macos", feature = "blocker-bench"))]
pub use platform::macos::qa_capture::capture_window_png;
mod pane_geometry;
mod platform;
#[cfg(target_os = "macos")]
pub use platform::macos::still::Still;
#[cfg(target_os = "windows")]
pub use platform::windows::{
    bridge_caption_keys, forget_window_caption_offset, record_middle_click,
    set_window_caption_offset, watch_middle_clicks, CompositionQueue, VoiceChord,
    WindowlessRelease,
};
#[cfg(all(feature = "agentic-browser", any(target_os = "windows", test)))]
mod work_site_session;
// Shared store validation also checks the Work folder without active Work views.
#[cfg(any(target_os = "macos", windows, test))]
mod work_website_data;

pub use haptics::{haptic, Haptic};

#[cfg(all(target_os = "windows", feature = "agentic-browser"))]
pub use platform::windows::{install_work_rendering_backing, remove_work_rendering_backing};

#[cfg(all(feature = "agentic-browser-qa", not(debug_assertions)))]
compile_error!("agent browser QA is forbidden in optimized builds");

#[cfg(all(
    feature = "blocker-bench",
    not(any(debug_assertions, zephium_protection_qa_profile))
))]
compile_error!(
    "the blocker benchmark driver is forbidden in optimized builds outside protection-qa"
);

#[cfg(all(target_os = "macos", feature = "agentic-browser-qa"))]
pub use platform::macos::agentic_liveness_probe::{
    run_interactive_government_probe, run_interactive_liveness_probe, run_liveness_probe,
    LivenessSite, LivenessStage,
};

#[cfg(all(
    target_os = "macos",
    feature = "agentic-browser-qa",
    feature = "native-agentic-semantic-probe"
))]
pub use platform::macos::agentic_liveness_probe::{
    run_construction_liveness_probe, run_human_takeover_probe,
};

#[cfg(all(
    feature = "native-agentic-work-lifetime-diagnostic",
    not(debug_assertions)
))]
compile_error!("native Work lifetime diagnostics are forbidden in optimized builds");

#[cfg(all(
    any(target_os = "macos", target_os = "windows"),
    feature = "native-agentic-work-lifetime-diagnostic"
))]
#[doc(hidden)]
pub use agent_context_port::work_resource_failure_diagnostic::{
    WorkNativeGuardFailureSource, WorkObservationPresentationFailure, WorkResourceDeadlineStage,
    WorkResourceFailureCause, WorkSuccessorNavigationFailure, WorkUrlObservationFailure,
};

#[cfg(all(
    any(target_os = "macos", target_os = "windows"),
    feature = "native-agentic-work-lifetime-diagnostic"
))]
impl WebviewEngine {
    /// Descriptive only, for the exact retained qualifier resource. No native
    /// getters, replacement authority, page data, or lifetime acquisition.
    #[doc(hidden)]
    pub fn work_resource_failure_cause(
        &self,
        resource: &zephium_agentic::WorkBrowserResourceJoin,
    ) -> Option<WorkResourceFailureCause> {
        self.agent_context_port
            .work_resource_failure_cause(resource)
    }
    /// Content-free sample of the original capture flag; no native authority.
    #[cfg(target_os = "windows")]
    #[doc(hidden)]
    pub fn work_resource_frame_capture_pending(
        &self,
        resource: &zephium_agentic::WorkBrowserResourceJoin,
    ) -> Option<bool> {
        self.agent_context_port
            .work_resource_frame_capture_pending(resource)
    }
    /// One diagnostic notification after the original native capture accepts
    /// dispatch, while its original debt flag is still set. The callback must
    /// not wait on the native UI thread; no new cancellation authority is given.
    #[cfg(target_os = "windows")]
    #[doc(hidden)]
    pub fn work_resource_on_frame_capture_dispatched(
        &self,
        resource: &zephium_agentic::WorkBrowserResourceJoin,
        callback: Box<dyn FnOnce() + Send>,
    ) -> bool {
        self.agent_context_port
            .work_resource_on_frame_capture_dispatched(resource, callback)
    }
}

#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
#[doc(hidden)]
pub use agent_context_port::resource_witness::ConstructionEvidence as WorkResourceConstructionEvidence;
#[cfg(all(target_os = "macos", feature = "native-agentic-foreground-probe"))]
#[doc(hidden)]
pub use platform::macos::agentic_foreground_driver::{
    cancel_foreground_rendering_witness, capture_foreground_rendering_admission,
    foreground_rendering_native_drain, foreground_rendering_native_failures,
    foreground_rendering_policy_event, schedule_foreground_admission_wake,
    start_foreground_rendering_witness, ForegroundAdmissionWake, ForegroundFailurePhase,
    ForegroundFailurePredicate, ForegroundNativeFailure, ForegroundNativeFailures,
    ForegroundRenderingAdmission, ForegroundRenderingWitnessReport,
};
#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
#[doc(hidden)]
pub use platform::macos::agentic_resource_composition_probe::{
    retained_resource_rendering_drain, retained_resource_rendering_failures,
    WorkResourceRenderingProbe,
};
#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
#[doc(hidden)]
pub use platform::macos::agentic_resource_driver::{
    cancel_work_resource_witness, start_work_resource_witness, work_resource_native_drain,
    work_resource_native_failures, work_resource_policy_event,
};

#[cfg(all(feature = "native-agentic-input-probe", not(debug_assertions)))]
compile_error!("the native agentic input probe is forbidden in optimized builds");

#[cfg(all(feature = "native-agentic-semantic-probe", not(debug_assertions)))]
compile_error!("the native agentic semantic probe is forbidden in optimized builds");

#[cfg(target_os = "macos")]
pub use platform::macos::private_api::missing as missing_private_webkit_api;

/// Runs the extension command a key press in the browser window is the
/// shortcut of; true when one took it. Call it for keys no browser shortcut
/// claimed, before the page sees them. Unmodified keys return at once.
#[cfg(target_os = "macos")]
pub fn perform_extension_command(event: &objc2_app_kit::NSEvent) -> bool {
    use objc2_app_kit::NSEventModifierFlags as Flags;
    event
        .modifierFlags()
        .intersects(Flags::Command | Flags::Control | Flags::Option)
        && host::try_perform_extension_command(event)
}
#[cfg(target_os = "macos")]
pub use platform::macos::{
    keep_page_keys, passkey_authorization_state as macos_passkey_authorization_state,
    request_passkey_authorization as request_macos_passkey_authorization,
    MacosPasskeyAuthorizationRequestFailure, MacosPasskeyAuthorizationState,
};

#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
macro_rules! diagnostic {
    ($($argument:tt)*) => {{
        crate::diagnostics::write(format_args!($($argument)*));
    }};
}

#[cfg(all(target_os = "macos", feature = "native-agentic-work-resource-probe"))]
pub(crate) use diagnostic;

/// Runs one bounded macOS native-input matrix on the process main thread.
///
/// This diagnostic API is absent from ordinary and optimized builds. It
/// accepts only the closed probe vocabulary and never configures page IPC,
/// extensions, userscripts, a persistent profile, or arbitrary evaluation.
#[cfg(all(target_os = "macos", feature = "native-agentic-input-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_input_matrix(
    request_id: u64,
    matrix: &zephium_agentic::RunMatrixRequest,
    permit: &zephium_agentic::ProbeRunPermit,
    poll_control: impl FnMut(),
) -> Result<zephium_agentic::RunEvidence, zephium_agentic::ProbeFailure> {
    platform::macos::run_agentic_input_matrix(request_id, matrix, permit, false, poll_control)
}

/// Fixed local input experiment beneath a focus-owning native overlay.
/// No production input authority or external navigation is exposed.
#[cfg(all(target_os = "macos", feature = "native-agentic-input-probe"))]
#[doc(hidden)]
pub fn run_macos_owned_input_matrix(
    request_id: u64,
    matrix: &zephium_agentic::RunMatrixRequest,
    permit: &zephium_agentic::ProbeRunPermit,
    poll_control: impl FnMut(),
) -> Result<zephium_agentic::RunEvidence, zephium_agentic::ProbeFailure> {
    platform::macos::run_agentic_input_matrix(request_id, matrix, permit, true, poll_control)
}

/// Runs the fixed loopback production semantic-runtime qualification.
///
/// This diagnostic API is absent from ordinary and optimized builds. It uses
/// one hidden owned view and ephemeral profile, performs no OS-wide input, and
/// returns no page content or native trace.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_semantic_probe() -> Result<(), &'static str> {
    platform::macos::run_agentic_semantic_probe()
}

/// Release-excluded macOS 26 native history/runtime lifecycle witness.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_history_runtime_probe(
) -> Result<MacosAgenticHistoryRuntimeProbeReport, &'static str> {
    platform::macos::run_agentic_history_runtime_probe()
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticHistoryRuntimeProbeReport;

/// Provider-free fixed loopback diagnostic under the unchanged hidden,
/// throttled owned-view policy. Returns content-free observations only after
/// original native teardown, never success/failure of a public Work task.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_rendering_probe() -> Result<MacosAgenticRenderingProbeReport, &'static str>
{
    platform::macos::run_agentic_rendering_probe()
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticRenderingProbeReport;

/// Fixed synthetic on-screen rendering proof, structurally unable to take key/input control.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_presented_rendering_probe(
) -> Result<MacosAgenticPresentedRenderingReport, MacosAgenticPresentedRenderingFailure> {
    platform::macos::run_agentic_rendering_presented_probe()
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::{
    MacosAgenticPresentedRenderingFailure, MacosAgenticPresentedRenderingReport,
};

/// Closed provider-free public-native rendering comparison; no production policy.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_rendering_opportunity_probe(
    opportunity: RenderingOpportunity,
) -> Result<MacosAgenticRenderingOpportunityReport, &'static str> {
    platform::macos::run_agentic_rendering_opportunity_probe(opportunity)
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::{MacosAgenticRenderingOpportunityReport, RenderingOpportunity};

/// Runs one fixed-fixture semantic session using a caller-supplied model action.
///
/// The callback receives the initial production semantic observation and must
/// return one already-bound native action request. The hidden engine session
/// executes that request, captures an adjacent fresh snapshot, tears down all
/// native owners, and returns the move-only terminal for caller verification.
/// This diagnostic API is absent from ordinary and optimized builds.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_semantic_model_click_probe(
    prepare: impl FnMut(
        &zephium_agentic::SemanticObservation,
        MacosAgenticSemanticProbeAuthority,
    ) -> Result<zephium_agentic::SemanticActionNativeRequest, ()>,
) -> Result<MacosAgenticSemanticModelClickTerminal, &'static str> {
    platform::macos::run_agentic_semantic_model_click_probe(prepare)
}

/// Runs one allowlisted public-site semantic fill using a model action.
///
/// The URL is compiled into the release-excluded engine probe; callers cannot
/// supply or redirect its authority to another origin. The hidden ephemeral
/// context captures one production semantic observation, executes one bound
/// fill, captures adjacent state, and returns a move-only terminal for
/// independent verification without returning raw page content.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_semantic_model_public_fill_probe(
    prepare: impl FnMut(
        &zephium_agentic::SemanticObservation,
        MacosAgenticSemanticProbeAuthority,
    ) -> Result<zephium_agentic::SemanticActionNativeRequest, ()>,
) -> Result<MacosAgenticSemanticModelActionTerminal, &'static str> {
    platform::macos::run_agentic_semantic_model_public_fill_probe(prepare)
}

/// Runs one closed two-action model continuation session.
///
/// The first callback receives the initial observation and run authority. The
/// second receives the exact first native terminal plus its adjacent fresh
/// observation and must return another already-bound request. The final
/// callback consumes the second terminal for independent verification before
/// the hidden engine context is destroyed. This release-excluded API exposes
/// no page-world bridge, selector, or arbitrary evaluation capability.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_semantic_model_two_action_probe(
    scenario: MacosAgenticSemanticTwoActionScenario,
    prepare_initial: impl FnMut(
        &zephium_agentic::SemanticObservation,
        MacosAgenticSemanticProbeAuthority,
    ) -> Result<zephium_agentic::SemanticActionNativeRequest, ()>,
    prepare_continuation: impl FnMut(
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticActionNativeSettlement,
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticSettleInstant,
    ) -> Result<zephium_agentic::SemanticActionNativeRequest, ()>,
    verify_final: impl FnMut(
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticActionNativeSettlement,
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticSettleInstant,
    ) -> Result<(), ()>,
) -> Result<(), &'static str> {
    platform::macos::run_agentic_semantic_model_two_action_probe(
        scenario,
        prepare_initial,
        prepare_continuation,
        verify_final,
    )
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticSemanticModelClickTerminal;

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticSemanticModelActionTerminal;

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticSemanticProbeAuthority;

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub use platform::macos::MacosAgenticSemanticTwoActionScenario;

/// Release-excluded main-thread observer of a real product runtime actor.
#[cfg(all(
    any(target_os = "macos", target_os = "windows"),
    feature = "native-agentic-semantic-probe"
))]
#[doc(hidden)]
pub type MacosAgentWorkProbePoll = Box<dyn FnMut(bool) -> Option<Result<(), &'static str>>>;

#[cfg(all(
    target_os = "macos",
    feature = "native-agentic-semantic-probe",
    feature = "agentic-browser-qa"
))]
#[doc(hidden)]
pub use platform::macos::agentic_decision_probe::DecisionObservationSite;

/// Records a fixed public anonymous page through the Work observation lifecycle.
#[cfg(all(
    target_os = "macos",
    feature = "native-agentic-semantic-probe",
    feature = "agentic-browser-qa"
))]
#[doc(hidden)]
pub fn run_macos_decision_observation_probe(
    site: DecisionObservationSite,
    capture: impl FnMut(zephium_agentic::SemanticObservation) -> Result<(), &'static str> + 'static,
) -> Result<(), &'static str> {
    platform::macos::agentic_decision_probe::run(site, capture)
}

/// Records the next decision observation under these content rules instead of none.
#[cfg(all(
    target_os = "macos",
    feature = "native-agentic-semantic-probe",
    feature = "agentic-browser-qa"
))]
#[doc(hidden)]
pub fn use_macos_decision_observation_content_rules(
    rules: std::sync::Arc<zephium_core::blocker::ContentRules>,
) -> bool {
    platform::macos::agentic_decision_probe::use_content_rules(rules)
}

/// Pumps the actual production EngineHost port for an excluded public qualifier.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_work_actor_probe(
    profile: zephium_core::ids::ProfileId,
    sink: impl Fn(zephium_agentic::ContextNativeEvent) + Send + Sync + 'static,
    start: impl FnOnce(
        std::sync::Arc<dyn zephium_agentic::AgentBrowserPort>,
    ) -> Result<MacosAgentWorkProbePoll, &'static str>,
) -> Result<(), &'static str> {
    platform::macos::run_agentic_work_actor_probe(profile, sink, start)
}

/// Excluded host: supplies the actual engine without pre-taking native authority.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_work_application_probe(
    profile: zephium_core::ids::ProfileId,
    start: impl FnOnce(std::sync::Arc<WebviewEngine>) -> Result<MacosAgentWorkProbePoll, &'static str>,
) -> Result<(), &'static str> {
    platform::macos::run_agentic_work_application_probe(profile, start)
}

#[cfg(all(
    any(target_os = "macos", target_os = "windows"),
    feature = "native-agentic-semantic-probe"
))]
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum MacosWorkProbeInput {
    LifecycleOnly,
    Human,
}

/// Full application qualification: forwards actual Engine events to the Shell
/// and lets ordinary profile-policy compilation perform native admission.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_work_application_with_events_probe(
    profile: zephium_core::ids::ProfileId,
    timeout: std::time::Duration,
    events: impl Fn(EngineEvent) + Send + Sync + 'static,
    start: impl FnOnce(std::sync::Arc<WebviewEngine>) -> Result<MacosAgentWorkProbePoll, &'static str>,
) -> Result<(), &'static str> {
    run_macos_work_application_with_input_probe(
        profile,
        MacosWorkProbeInput::LifecycleOnly,
        timeout,
        events,
        start,
    )
}

#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_work_application_with_input_probe(
    profile: zephium_core::ids::ProfileId,
    input: MacosWorkProbeInput,
    timeout: std::time::Duration,
    events: impl Fn(EngineEvent) + Send + Sync + 'static,
    start: impl FnOnce(std::sync::Arc<WebviewEngine>) -> Result<MacosAgentWorkProbePoll, &'static str>,
) -> Result<(), &'static str> {
    platform::macos::run_work_application_with_events_probe(profile, input, timeout, events, start)
}

/// Hosts one bounded variable-length public workflow through the production native adapter.
/// The exact registry projection is supplied at each decision; all requests
/// must already carry policy authority, and each callback must independently
/// verify its preceding terminal. This qualifier is excluded from release.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_agentic_semantic_model_workflow_probe(
    initial: impl FnMut(
        &zephium_agentic::SemanticObservation,
        MacosAgenticSemanticProbeAuthority,
        zephium_agentic::ContextAutomationState,
    ) -> Result<zephium_agentic::SemanticActionNativeRequest, ()>,
    next: impl FnMut(
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticActionNativeSettlement,
        &zephium_agentic::SemanticObservation,
        zephium_agentic::SemanticSettleInstant,
        zephium_agentic::ContextAutomationState,
    ) -> Result<Option<zephium_agentic::SemanticActionNativeRequest>, ()>,
) -> Result<(), &'static str> {
    platform::macos::run_agentic_semantic_model_workflow_probe(initial, next)
}

/// Runs one bounded Windows native-input matrix on the owning STA thread.
///
/// This diagnostic API is absent from ordinary and optimized builds. It owns
/// one ephemeral WebView2 user-data folder, accepts only the closed probe
/// vocabulary, and exposes no page IPC, selector, script, or native bridge.
#[cfg(all(target_os = "windows", feature = "native-agentic-input-probe"))]
#[doc(hidden)]
pub fn run_windows_agentic_input_matrix(
    request_id: u64,
    matrix: &zephium_agentic::RunMatrixRequest,
    permit: &zephium_agentic::ProbeRunPermit,
    poll_control: impl FnMut(),
) -> Result<zephium_agentic::RunEvidence, zephium_agentic::ProbeFailure> {
    platform::windows::run_agentic_input_matrix(request_id, matrix, permit, poll_control)
}

/// Runs one closed physical-Windows semantic-runtime qualification.
///
/// This diagnostic API is absent from ordinary and optimized builds. It uses
/// the production owned-view and semantic adapters with only fixed loopback
/// fixtures, an ephemeral InPrivate profile, and content-free evidence.
#[cfg(all(target_os = "windows", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_windows_agentic_semantic_probe(
    request_id: u64,
    mode: zephium_agentic::WindowsSemanticProbeMode,
) -> Result<
    zephium_agentic::WindowsSemanticProbeEvidence,
    zephium_agentic::WindowsSemanticProbeFailure,
> {
    platform::windows::run_agentic_semantic_probe(request_id, mode)
}

#[cfg(target_os = "windows")]
pub use platform::windows::{
    browser_process_record, detach_privileged_environment_update,
    finalize_privileged_environment_registrations, generation_report_lines,
    install_privileged_environment_registration, privileged_environment_process,
    WindowsLeftoverProcesses,
};

/// Runs the isolated-principal native WebKit probe on the process main thread.
///
/// This is exposed only to the feature-gated CI executable; it is absent from
/// ordinary product builds and is not an extension capability.
#[cfg(all(target_os = "macos", feature = "native-isolation-probes"))]
#[doc(hidden)]
pub fn run_macos_principal_isolation_probe() -> Result<(), String> {
    platform::macos::run_principal_isolation_probe()
}

/// Runs the headless loopback qualification of the Ask panel's Browse
/// reader, or with `--measure` its cost. Absent from ordinary builds.
#[cfg(all(target_os = "macos", feature = "page-reader-probe"))]
#[doc(hidden)]
pub fn run_macos_page_reader_probe(arguments: &[String]) -> Result<(), String> {
    platform::macos::run_page_reader_probe(arguments)
}

/// Runs the local-origin WKWebView page-permission denial/deferral gate.
///
/// The fixture is served only from an ephemeral loopback listener. The probe
/// observes one combined camera-and-microphone request, resolves it as Deny,
/// and verifies exactly-once settlement and JavaScript rejection. It never
/// resolves native Allow or grants device authority and is absent from
/// ordinary product builds.
#[cfg(all(target_os = "macos", feature = "native-page-permission-probes"))]
#[doc(hidden)]
pub fn run_macos_page_permission_probe() -> Result<(), String> {
    platform::macos::run_page_permission_probe()
}

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
mod website_data;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
pub use website_data::{SharedStores, WebsiteData};

#[cfg(any(target_os = "macos", target_os = "windows"))]
use raw_window_handle::RawWindowHandle;
use zephium_core::blocker::{ContentPolicyGeneration, ContentRules};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::extensions::{
    ExtensionActionRejection, ExtensionActionSettlement, ExtensionActionSnapshotSettlement,
};
use zephium_core::extensions::{
    ExtensionActionRequest, ExtensionBrowserRequestId, ExtensionBrowserRequestSettlement,
    ExtensionBrowserSurface, ExtensionBrowserSurfaceGeneration,
};
use zephium_core::geometry::Rect;
use zephium_core::ids::{ItemId, ProfileId, WindowId};
use zephium_core::permissions::{PagePermissionRequestId, PagePermissionRequestSettlement};
use zephium_core::ports::engine::{
    ContentScope, DiscardProbeId, DocumentReadId, Engine, EngineEvent, HistoryRequestId,
    NativeDispatch, NavigationPresentationId, NavigationRequestId, Partition,
    ProfileDataErasureOutcome, Shortcut, StageMotion, TabPreviewTarget, TabPreviewTiming,
    UserContent, UserContentGeneration, ZoomRequestId,
};
use zephium_core::runtime_security::RuntimeSecurityAdvisories;
use zephium_core::split::Pane;

/// Runs a closure on the main thread (where the webviews live). Provided by the
/// composition root over the event loop, so this crate stays Tauri-free.
pub type MainThreadDispatch = Arc<dyn Fn(Box<dyn FnOnce() + Send + 'static>) -> bool + Send + Sync>;

// Use identical non-configurable descriptors and single command coercion
// in both worlds. Only a human page gets the prompt callback.
macro_rules! print_guard {
    ($callback:expr) => {concat!(r#"(function(){
  'use strict';
  try {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
    var string = String;
    var trim = String.prototype.trim;
    var toLowerCase = String.prototype.toLowerCase;
    "#,$callback,r#"
    var descriptor = {value: deny, writable: false, configurable: false, enumerable: false};
    try { apply(defineProperty, Object, [Window.prototype, 'print', descriptor]); } catch (_) {}
    try { apply(defineProperty, Object, [globalThis, 'print', descriptor]); } catch (_) {}

    var execDescriptor = apply(getOwnPropertyDescriptor, Object, [Document.prototype, 'execCommand']);
    var execCommand = execDescriptor && execDescriptor.value;
    var guardedExecCommand = function(command) {
      var primitive;
      var normalized;
      try {
        primitive = apply(string, undefined, [command]);
        normalized = apply(toLowerCase, apply(trim, primitive, []), []);
      } catch (_) {
        return false;
      }
      if (normalized === 'print') { deny(); return false; }
      if (typeof execCommand !== 'function') return false;
      switch (arguments.length) {
        case 0: return apply(execCommand, this, []);
        case 1: return apply(execCommand, this, [primitive]);
        case 2: return apply(execCommand, this, [primitive, arguments[1]]);
        default: return apply(execCommand, this, [primitive, arguments[1], arguments[2]]);
      }
    };
    var execGuard = {
      value: guardedExecCommand,
      writable: false,
      configurable: false,
      enumerable: !!(execDescriptor && execDescriptor.enumerable)
    };
    try { apply(defineProperty, Object, [Document.prototype, 'execCommand', execGuard]); } catch (_) {}
    try { apply(defineProperty, Object, [document, 'execCommand', execGuard]); } catch (_) {}
  } catch (_) {}
})()"#)};
}

/// Renderer-layer guard for WebView2's currently un-interceptable
/// page-initiated print surface. Install as the first document-start script
/// in every raw and privileged WebView, including subframes. This does not
/// replace packaged hostile testing or a future native cancellation API.
pub const PAGE_PRINT_DENY_SCRIPT: &str = print_guard!("var deny = function() {};");
macro_rules! print_question {
    () => {
        "Open the system print dialog for this page?"
    };
}
pub const PRINT_QUESTION: &str = print_question!();
const PAGE_PRINT_ASK_SCRIPT: &str = print_guard!(concat!(
    "var ask = globalThis.confirm; var deny = function() { try { apply(ask,globalThis,['",
    print_question!(),
    "']); } catch (_) {} };"
));

const MAX_TRACKED_ITEMS: usize = zephium_core::session::MAX_SESSION_ITEMS;
// Deleting more profiles than there can be live items in one process is not a
// normal browser workload. Saturation must still fail closed: switching to a
// global retirement bit preserves every tombstone without unbounded memory.
const MAX_RETIRED_PROFILE_TOMBSTONES: usize = zephium_core::session::MAX_SESSION_PROFILES;

thread_local! {
    static EVENT_DELIVERY_DEPTH: Cell<usize> = const { Cell::new(0) };
}

#[derive(Default)]
struct DeliveryState {
    active_deliveries: usize,
    waiting_transitions: usize,
    transition_active: bool,
    sealed: bool,
}

#[derive(Default)]
struct EventDeliveryGate {
    state: Mutex<DeliveryState>,
    changed: Condvar,
}

impl EventDeliveryGate {
    fn begin_delivery(self: &Arc<Self>) -> Option<EventDeliveryGuard> {
        let nested = EVENT_DELIVERY_DEPTH.with(|depth| depth.get() != 0);
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Once a lifecycle writer declares intent, new native facts cannot
        // overtake it. They wait and are filtered against the lifecycle state
        // installed by that writer; dropping an unrelated crash would leave
        // the shell logically attached to a physically missing view.
        while !nested
            && !state.sealed
            && (state.transition_active || state.waiting_transitions != 0)
        {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        if state.sealed {
            return None;
        }
        // A same-thread nested callback is already inside the finite reader
        // cohort a writer is waiting on. Let it join that cohort rather than
        // waiting on itself or losing a terminal native fact.
        let Some(next_active_deliveries) = state.active_deliveries.checked_add(1) else {
            state.sealed = true;
            self.changed.notify_all();
            return None;
        };
        let Some(next_depth) = EVENT_DELIVERY_DEPTH.with(|depth| depth.get().checked_add(1)) else {
            state.sealed = true;
            self.changed.notify_all();
            return None;
        };
        state.active_deliveries = next_active_deliveries;
        EVENT_DELIVERY_DEPTH.with(|depth| depth.set(next_depth));
        Some(EventDeliveryGuard { gate: self.clone() })
    }

    fn begin_transition(self: &Arc<Self>) -> Option<EventTransitionGuard> {
        if EVENT_DELIVERY_DEPTH.with(|depth| depth.get() != 0) {
            self.seal();
            return None;
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.sealed {
            return None;
        }
        let Some(waiting_transitions) = state.waiting_transitions.checked_add(1) else {
            state.sealed = true;
            self.changed.notify_all();
            return None;
        };
        state.waiting_transitions = waiting_transitions;
        while state.transition_active || state.active_deliveries != 0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        if state.sealed {
            state.waiting_transitions = state.waiting_transitions.saturating_sub(1);
            self.changed.notify_all();
            return None;
        }
        let Some(waiting_transitions) = state.waiting_transitions.checked_sub(1) else {
            state.sealed = true;
            self.changed.notify_all();
            return None;
        };
        state.waiting_transitions = waiting_transitions;
        state.transition_active = true;
        Some(EventTransitionGuard { gate: self.clone() })
    }

    fn seal(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.sealed = true;
        self.changed.notify_all();
    }
}

struct EventDeliveryGuard {
    gate: Arc<EventDeliveryGate>,
}

impl Drop for EventDeliveryGuard {
    fn drop(&mut self) {
        let depth_valid = EVENT_DELIVERY_DEPTH.with(|depth| {
            let Some(next) = depth.get().checked_sub(1) else {
                depth.set(0);
                return false;
            };
            depth.set(next);
            true
        });
        let mut state = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !depth_valid {
            state.sealed = true;
        }
        let Some(active_deliveries) = state.active_deliveries.checked_sub(1) else {
            state.sealed = true;
            self.gate.changed.notify_all();
            return;
        };
        state.active_deliveries = active_deliveries;
        self.gate.changed.notify_all();
    }
}

struct EventTransitionGuard {
    gate: Arc<EventDeliveryGate>,
}

impl Drop for EventTransitionGuard {
    fn drop(&mut self) {
        let mut state = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.transition_active = false;
        self.gate.changed.notify_all();
    }
}

#[derive(Clone)]
struct ItemBinding {
    profile: ProfileId,
    active: Arc<AtomicBool>,
    pending_discard: Option<DiscardProbeId>,
}

pub(crate) struct EngineEventIngress {
    pub(crate) event: EngineEvent,
    pub(crate) item_token: Option<Arc<AtomicBool>>,
}

impl EngineEventIngress {
    pub(crate) fn for_item(event: EngineEvent, item_token: Arc<AtomicBool>) -> Self {
        Self {
            event,
            item_token: Some(item_token),
        }
    }

    pub(crate) fn global(event: EngineEvent) -> Self {
        Self {
            event,
            item_token: None,
        }
    }
}

pub(crate) type EngineEventIngressSink = Arc<dyn Fn(EngineEventIngress) + Send + Sync>;

#[derive(Default)]
struct RetirementGate {
    retired_profiles: HashSet<ProfileId>,
    tracked_items: HashMap<ItemId, ItemBinding>,
    closing_items: HashSet<ItemId>,
    erasure_attempts: HashMap<ProfileId, Arc<AtomicBool>>,
    retire_all_profiles: bool,
    runtime_restart_required: bool,
}

enum ErasureAdmission {
    Admitted(Arc<AtomicBool>),
    Duplicate,
    TerminalCapacity,
}

impl RetirementGate {
    fn retire(&mut self, profile: ProfileId) {
        if !self.retire_all_profiles
            && !self.retired_profiles.contains(&profile)
            && self.retired_profiles.len() >= MAX_RETIRED_PROFILE_TOMBSTONES
        {
            self.retire_all_profiles = true;
            self.retired_profiles.clear();
        }
        if !self.retire_all_profiles {
            self.retired_profiles.insert(profile);
        }
        // Unknown item ids are rejected by `allows_item`, so removing these
        // bindings cannot make a retired native view reachable again.
        self.tracked_items.retain(|_, binding| {
            let keep = binding.profile != profile;
            if !keep {
                binding.active.store(false, Ordering::Release);
            }
            keep
        });
    }

    fn seal_all_profiles(&mut self) {
        self.retire_all_profiles = true;
        self.retired_profiles.clear();
        for binding in self.tracked_items.values() {
            binding.active.store(false, Ordering::Release);
        }
        self.tracked_items.clear();
        self.closing_items.clear();
    }

    fn profile_is_active(&self, profile: ProfileId) -> bool {
        !self.retire_all_profiles && !self.retired_profiles.contains(&profile)
    }

    fn has_retired_profiles(&self) -> bool {
        self.retire_all_profiles || !self.retired_profiles.is_empty()
    }

    fn reserve_item(&mut self, id: ItemId, profile: ProfileId) -> Option<Arc<AtomicBool>> {
        if !self.profile_is_active(profile)
            || self.tracked_items.contains_key(&id)
            || self.closing_items.contains(&id)
            || self.tracked_items.len() >= MAX_TRACKED_ITEMS
        {
            return None;
        }
        let active = Arc::new(AtomicBool::new(true));
        self.tracked_items.insert(
            id,
            ItemBinding {
                profile,
                active: active.clone(),
                pending_discard: None,
            },
        );
        Some(active)
    }

    fn allows_reserved_item(
        &self,
        id: ItemId,
        profile: ProfileId,
        active: &Arc<AtomicBool>,
    ) -> bool {
        self.profile_is_active(profile)
            && active.load(Ordering::Acquire)
            && self.tracked_items.get(&id).is_some_and(|binding| {
                binding.profile == profile && Arc::ptr_eq(&binding.active, active)
            })
    }

    fn allows_item(&self, id: ItemId) -> bool {
        self.tracked_items.get(&id).is_some_and(|binding| {
            binding.active.load(Ordering::Acquire) && self.profile_is_active(binding.profile)
        })
    }

    fn active_item(&self, id: ItemId) -> Option<Arc<AtomicBool>> {
        let binding = self.tracked_items.get(&id)?;
        (binding.active.load(Ordering::Acquire) && self.profile_is_active(binding.profile))
            .then(|| binding.active.clone())
    }

    fn active_profile(&self, id: ItemId) -> Option<ProfileId> {
        self.tracked_items
            .get(&id)
            .filter(|binding| {
                binding.active.load(Ordering::Acquire) && self.profile_is_active(binding.profile)
            })
            .map(|binding| binding.profile)
    }

    fn allows_item_token(&self, id: ItemId, active: &Arc<AtomicBool>) -> bool {
        active.load(Ordering::Acquire)
            && self.tracked_items.get(&id).is_some_and(|binding| {
                Arc::ptr_eq(&binding.active, active) && self.profile_is_active(binding.profile)
            })
    }

    fn begin_discard(
        &mut self,
        id: ItemId,
        probe: DiscardProbeId,
    ) -> Option<(ProfileId, Arc<AtomicBool>)> {
        let profile = self.active_profile(id)?;
        let binding = self.tracked_items.get_mut(&id)?;
        if binding.pending_discard.is_some() {
            return None;
        }
        binding.pending_discard = Some(probe);
        Some((profile, binding.active.clone()))
    }

    fn discard_is_current(
        &self,
        id: ItemId,
        probe: DiscardProbeId,
        active: &Arc<AtomicBool>,
    ) -> bool {
        self.allows_item_token(id, active)
            && self
                .tracked_items
                .get(&id)
                .is_some_and(|binding| binding.pending_discard == Some(probe))
    }

    fn cancel_discard(&mut self, id: ItemId, probe: DiscardProbeId) {
        if let Some(binding) = self.tracked_items.get_mut(&id)
            && binding.pending_discard == Some(probe)
        {
            binding.pending_discard = None;
        }
    }

    fn allows_items(&self, ids: &[ItemId]) -> bool {
        ids.len() <= MAX_TRACKED_ITEMS && ids.iter().all(|id| self.allows_item(*id))
    }

    fn active_item_tokens(&self, ids: &[ItemId]) -> Option<Vec<(ItemId, Arc<AtomicBool>)>> {
        if self.retire_all_profiles || ids.len() > MAX_TRACKED_ITEMS {
            return None;
        }
        ids.iter()
            .map(|id| self.active_item(*id).map(|token| (*id, token)))
            .collect()
    }

    fn allows_item_tokens(&self, items: &[(ItemId, Arc<AtomicBool>)]) -> bool {
        !self.retire_all_profiles
            && items.len() <= MAX_TRACKED_ITEMS
            && items
                .iter()
                .all(|(id, token)| self.allows_item_token(*id, token))
    }

    fn allows_scope(&self, scope: ContentScope) -> bool {
        match scope {
            ContentScope::Global => !self.retire_all_profiles,
            ContentScope::Profile(profile) => self.profile_is_active(profile),
        }
    }

    fn forget_item(&mut self, id: ItemId) {
        if let Some(binding) = self.tracked_items.remove(&id) {
            binding.active.store(false, Ordering::Release);
        }
    }

    fn forget_item_if_token(&mut self, id: ItemId, active: &Arc<AtomicBool>) {
        if self
            .tracked_items
            .get(&id)
            .is_some_and(|binding| Arc::ptr_eq(&binding.active, active))
        {
            self.forget_item(id);
        }
    }

    /// Marks an ordinary live item as closing before native-thread dispatch.
    /// Unknown/terminal ids remain cleanup-capable without poisoning same-id
    /// crash recovery; their native object was already retired by the host.
    fn begin_close(&mut self, id: ItemId) {
        if let Some(binding) = self.tracked_items.remove(&id) {
            binding.active.store(false, Ordering::Release);
            self.closing_items.insert(id);
        }
    }

    fn finish_close(&mut self, id: ItemId) {
        self.closing_items.remove(&id);
    }

    fn admit_erasure_attempt(&mut self, profile: ProfileId) -> ErasureAdmission {
        if self
            .erasure_attempts
            .get(&profile)
            .is_some_and(|active| active.load(Ordering::Acquire))
        {
            return ErasureAdmission::Duplicate;
        }
        if !self.erasure_attempts.contains_key(&profile)
            && self.erasure_attempts.len() >= zephium_core::session::MAX_SESSION_PROFILES
        {
            self.seal_all_profiles();
            return ErasureAdmission::TerminalCapacity;
        }
        let active = Arc::new(AtomicBool::new(true));
        self.erasure_attempts.insert(profile, active.clone());
        ErasureAdmission::Admitted(active)
    }

    fn filter_event(&mut self, ingress: EngineEventIngress) -> Option<EngineEvent> {
        let EngineEventIngress { event, item_token } = ingress;
        match event {
            EngineEvent::RuntimeRestartRequired => {
                if self.runtime_restart_required {
                    None
                } else {
                    self.runtime_restart_required = true;
                    Some(EngineEvent::RuntimeRestartRequired)
                }
            }
            event @ EngineEvent::ProfileRestartRequired { .. } => Some(event),
            event @ EngineEvent::ContentRulesSettled { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ EngineEvent::UserContentSettled { scope, .. } => {
                self.allows_scope(scope).then_some(event)
            }
            event @ EngineEvent::ExtensionActionsSnapshotSettled { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ (EngineEvent::ExtensionActionSettled { profile, .. }
            | EngineEvent::ExtensionActionMenuSelected { profile, .. }) => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ EngineEvent::ExtensionActionsInvalidated { profile } => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ EngineEvent::WorkPageFavicon { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ EngineEvent::ExtensionActionShortcutRequested { runtime, .. } => {
                self.profile_is_active(runtime.profile()).then_some(event)
            }
            event @ EngineEvent::ExtensionCreatedTabReplied { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            // This is an untrusted request, not a native-state fact. Deliver
            // it after profile retirement so Shell can explicitly reject the
            // retained native completion instead of waiting for its timeout.
            event @ EngineEvent::ExtensionBrowserRequested { .. }
            | event @ EngineEvent::PermissionRequested { .. }
            | event @ EngineEvent::WebExtensionAccessRequested(_)
            | event @ EngineEvent::WebExtensionAccessRemoved(_)
            | event @ EngineEvent::WebExtensionDataRequested(_) => Some(event),
            event @ EngineEvent::WebExtensionDataInterest { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            EngineEvent::WebExtensionSettled {
                profile,
                install,
                result,
            } => self
                .profile_is_active(profile)
                .then_some(EngineEvent::WebExtensionSettled {
                    profile,
                    install,
                    result,
                }),
            event @ EngineEvent::ExtensionStopped { profile, .. } => {
                self.profile_is_active(profile).then_some(event)
            }
            event @ EngineEvent::TitleChanged { id, .. }
            | event @ EngineEvent::UrlChanged { id, .. }
            | event @ EngineEvent::PresentationPending { id, .. }
            | event @ EngineEvent::PresentationReady { id, .. }
            | event @ EngineEvent::NavigationFailed { id, .. }
            | event @ EngineEvent::NavigationFailureReported { id, .. }
            | event @ EngineEvent::NativeNavigationRefused { id, .. }
            | event @ EngineEvent::PageScroll { id, .. }
            | event @ EngineEvent::ZoomSettled { id, .. }
            | event @ EngineEvent::ZoomGesture { id, .. }
            | event @ EngineEvent::NativeActionFailed { id, .. }
            | event @ EngineEvent::LoadingChanged { id, .. }
            | event @ EngineEvent::ContentProtectionChanged { id, .. }
            | event @ EngineEvent::MediaCaptureChanged { id, .. }
            | event @ EngineEvent::AudioChanged { id, .. }
            | event @ EngineEvent::MediaChanged { id, .. }
            | event @ EngineEvent::PageResponsiveness { id, .. }
            | event @ EngineEvent::FullscreenChanged { id, .. }
            | event @ EngineEvent::FaviconPixels { id, .. }
            | event @ EngineEvent::FaviconRasterFailed { id, .. }
            | event @ EngineEvent::FaviconCandidates { id, .. }
            | event @ EngineEvent::FaviconImage { id, .. }
            | event @ EngineEvent::DiscardSafety { id, .. }
            | event @ EngineEvent::NavState { id, .. }
            | event @ EngineEvent::HistoryEntries { id, .. }
            | event @ EngineEvent::NativeTabCloseRequested { id }
            | event @ EngineEvent::MediaReturnRequested { id }
            | event @ EngineEvent::PageOpenBlocked { id, .. }
            | event @ EngineEvent::ExternalAppRequested { id, .. }
            | event @ EngineEvent::HttpAuthRequested { id, .. }
            | event @ EngineEvent::HttpAuthEnded { id, .. }
            | event @ EngineEvent::DownloadPermissionRequested { id, .. }
            | event @ EngineEvent::DownloadPermissionEnded { id, .. }
            | event @ EngineEvent::InsecureAutofillRequested { id }
            | event @ EngineEvent::SignInSent { id, .. }
            | event @ EngineEvent::SignInGone { id }
            | event @ EngineEvent::PasswordsRequested { id }
            | event @ EngineEvent::FocusBlocked { id, .. }
            | event @ EngineEvent::NavigationBlocked { id, .. }
            | event @ EngineEvent::NativeTabOpened { id, .. }
            | event @ EngineEvent::LinkedDownloadStarted { id }
            | event @ EngineEvent::NewWindowRequested { id, .. }
            | event @ EngineEvent::DownloadRequested { id, .. }
            | event @ EngineEvent::Captured { id, .. }
            | event @ EngineEvent::HtmlExtracted { id, .. }
            | event @ EngineEvent::DocumentRead { id, .. }
            | event @ EngineEvent::FindResult { id, .. }
            | event @ EngineEvent::PageNotification { id, .. }
            | event @ EngineEvent::StoreButtonClicked { id, .. }
            | event @ EngineEvent::CaptureSelection { id, .. }
            | event @ EngineEvent::ShortcutPressed { item: id, .. }
            | event @ EngineEvent::ShortcutReleased { item: id, .. } => item_token
                .as_ref()
                .is_some_and(|active| self.allows_item_token(id, active))
                .then_some(event),
            EngineEvent::ViewCreationFailed { id } => {
                // Decide before forgetting: the failure is the terminal event
                // for a currently tracked create, but a late failure from a
                // synchronously retired profile must not re-enter the shell.
                let allowed = item_token
                    .as_ref()
                    .is_some_and(|active| self.allows_item_token(id, active));
                if allowed {
                    self.forget_item(id);
                }
                allowed.then_some(EngineEvent::ViewCreationFailed { id })
            }
            EngineEvent::Crashed { id } => {
                // A renderer crash is terminal for that native object. Decide
                // before forgetting so late retired events stay suppressed;
                // releasing an active binding lets the shell queue close then
                // recreate the same logical item without a false duplicate.
                let allowed = item_token
                    .as_ref()
                    .is_some_and(|active| self.allows_item_token(id, active));
                if allowed {
                    self.forget_item(id);
                }
                allowed.then_some(EngineEvent::Crashed { id })
            }
            EngineEvent::ProfileProcessExited { profile, ids } => {
                if !self.profile_is_active(profile) {
                    return None;
                }
                let mut active_ids: Vec<ItemId> = ids
                    .into_iter()
                    .filter(|id| {
                        self.tracked_items
                            .get(id)
                            .is_some_and(|binding| binding.profile == profile)
                    })
                    .collect();
                active_ids.sort();
                active_ids.dedup();
                for id in &active_ids {
                    self.forget_item(*id);
                }
                (!active_ids.is_empty()).then_some(EngineEvent::ProfileProcessExited {
                    profile,
                    ids: active_ids,
                })
            }
            EngineEvent::SplitChanged { window, tree } => self
                .allows_items(&tree.tabs())
                .then_some(EngineEvent::SplitChanged { window, tree }),
            EngineEvent::ViewDiscarded { id, profile, probe } => self
                .profile_is_active(profile)
                .then_some(EngineEvent::ViewDiscarded { id, profile, probe }),
            EngineEvent::ViewDiscardRefused { id, profile, probe } => self
                .profile_is_active(profile)
                .then_some(EngineEvent::ViewDiscardRefused { id, profile, probe }),
            EngineEvent::DormancyRefused {
                id,
                profile,
                request,
            } => self
                .profile_is_active(profile)
                .then_some(EngineEvent::DormancyRefused {
                    id,
                    profile,
                    request,
                }),
            EngineEvent::PageMemory { id, profile, bytes } => self
                .profile_is_active(profile)
                .then_some(EngineEvent::PageMemory { id, profile, bytes }),
        }
    }
}

fn lock_retirement_gate(gate: &Mutex<RetirementGate>) -> MutexGuard<'_, RetirementGate> {
    gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn mutate_lifecycle_gate<T>(
    event_delivery: &Arc<EventDeliveryGate>,
    retirement: &Mutex<RetirementGate>,
    mutate: impl FnOnce(&mut RetirementGate) -> T,
) -> Option<T> {
    // Writers wait for every caller-sink delivery that linearized earlier to
    // finish, then exclude new deliveries until the tombstone is visible.
    let _transition = event_delivery.begin_transition()?;
    Some(mutate(&mut lock_retirement_gate(retirement)))
}

fn seal_lifecycle_gate_terminally(
    event_delivery: &EventDeliveryGate,
    retirement: &Mutex<RetirementGate>,
) {
    event_delivery.seal();
    lock_retirement_gate(retirement).seal_all_profiles();
}

fn fail_native_host_admission(
    event_delivery: &Arc<EventDeliveryGate>,
    retirement: &Arc<Mutex<RetirementGate>>,
    fatal: &Arc<dyn Fn(&'static str) + Send + Sync>,
    reason: &'static str,
) {
    // Main-loop admission and EngineHost admission are separate on Windows:
    // WebView2 construction can pump a nested native message loop while the
    // host is mutably borrowed. Losing an already-accepted task at the second
    // queue would let logical and native state diverge. Once that bounded
    // queue refuses work, make all content authority terminal before invoking
    // the composition root's mandatory fatal path.
    if mutate_lifecycle_gate(event_delivery, retirement, |gate| gate.seal_all_profiles()).is_none()
    {
        seal_lifecycle_gate_terminally(event_delivery, retirement);
    }
    fatal(reason);
}

fn require_native_layout_application(
    applied: bool,
    event_delivery: &Arc<EventDeliveryGate>,
    retirement: &Arc<Mutex<RetirementGate>>,
    fatal: &Arc<dyn Fn(&'static str) + Send + Sync>,
) -> bool {
    if !applied {
        fail_native_host_admission(
            event_delivery,
            retirement,
            fatal,
            "content layout could not establish its native stage",
        );
    }
    applied
}

fn dispatch_layout_turn(
    dispatch: MainThreadDispatch,
    updates: Arc<layout_queue::LatestLayouts<PendingLayout>>,
    motion: StageMotionHints,
    retirement: Arc<Mutex<RetirementGate>>,
    event_delivery: Arc<EventDeliveryGate>,
    fatal: Arc<dyn Fn(&'static str) + Send + Sync>,
) -> bool {
    let next_dispatch = dispatch.clone();
    dispatch(Box::new(move || {
        let rejected = (
            updates.clone(),
            retirement.clone(),
            event_delivery.clone(),
            fatal.clone(),
        );
        if !host::try_with(move |host| {
            // Leave the batch visible to preview admission until the host owns placement.
            for update in updates.take_batch() {
                if !lock_retirement_gate(&retirement).allows_item_tokens(&update.item_tokens) {
                    continue;
                }
                let applied = update.apply(
                    host,
                    |host, window, tree, region, active, focus| {
                        let hint = motion
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .remove(&window);
                        let applied = host.set_content(window, tree, region, active, hint);
                        #[cfg(any(target_os = "macos", target_os = "windows"))]
                        if let Some(id) = focus.filter(|_| applied)
                            && !host.focus_page(id)
                        {
                            eprintln!("engine: a page was in no window to take the keyboard");
                        }
                        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                        let _ = focus;
                        applied
                    },
                    TabPreviewRequest::capture,
                );
                if !require_native_layout_application(applied, &event_delivery, &retirement, &fatal)
                {
                    updates.reject_scheduled();
                    return;
                }
            }
            if updates.finish_batch()
                && !dispatch_layout_turn(
                    next_dispatch,
                    updates.clone(),
                    motion,
                    retirement.clone(),
                    event_delivery.clone(),
                    fatal.clone(),
                )
            {
                updates.reject_scheduled();
                fail_native_host_admission(
                    &event_delivery,
                    &retirement,
                    &fatal,
                    "coalesced content layout was rejected by the main event loop",
                );
            }
        }) {
            let (updates, retirement, event_delivery, fatal) = rejected;
            let rejected = updates.reject_scheduled();
            let applicable = rejected.values().any(|update| {
                lock_retirement_gate(&retirement).allows_item_tokens(&update.item_tokens)
            });
            if applicable {
                fail_native_host_admission(
                    &event_delivery,
                    &retirement,
                    &fatal,
                    "content layout was not admitted by the engine host",
                );
            }
        }
    }))
}

fn invoke_fatal_once(invoked: &AtomicBool, fatal: &dyn Fn(&'static str), reason: &'static str) {
    if !invoked.swap(true, Ordering::AcqRel) {
        fatal(reason);
    }
}

fn dispatch_erasure_done(
    done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
    outcome: ProfileDataErasureOutcome,
) {
    let _ = std::thread::Builder::new()
        .name("zephium-erasure-caller".into())
        .spawn(move || done(outcome));
}

fn retirement_filtering_sink(
    retirement: Arc<Mutex<RetirementGate>>,
    event_delivery: Arc<EventDeliveryGate>,
    caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync>,
) -> EngineEventIngressSink {
    Arc::new(move |event| {
        // Keep the read side across external delivery. A retirement/close
        // that returns has therefore waited for all earlier deliveries, and
        // every later delivery observes the lifecycle mutation.
        let Some(_delivery) = event_delivery.begin_delivery() else {
            return;
        };
        let event = lock_retirement_gate(&retirement).filter_event(event);
        if let Some(event) = event {
            // Never invoke external code while holding the retirement mutex.
            // The sink may synchronously use ordinary engine operations, but
            // lifecycle reentry (`close`/`erase_profile_data`) is forbidden by
            // `install`'s enqueue-only callback contract.
            caller_sink(event);
        }
    })
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) struct NativeOpenAuthority {
    retirement: Arc<Mutex<RetirementGate>>,
    dispatch: MainThreadDispatch,
    fatal: Arc<dyn Fn(&'static str) + Send + Sync>,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl NativeOpenAuthority {
    pub(crate) fn reserve(
        &self,
        source: ItemId,
        source_token: &Arc<AtomicBool>,
        child: ItemId,
        profile: ProfileId,
    ) -> Option<Arc<AtomicBool>> {
        let mut gate = lock_retirement_gate(&self.retirement);
        if !gate.allows_item_token(source, source_token)
            || gate.active_profile(source) != Some(profile)
        {
            return None;
        }
        gate.reserve_item(child, profile)
    }
    pub(crate) fn release_failed(&self, child: ItemId, token: &Arc<AtomicBool>) {
        lock_retirement_gate(&self.retirement).forget_item_if_token(child, token);
    }
    pub(crate) fn adoption(
        &self,
        child: ItemId,
        token: Arc<AtomicBool>,
    ) -> zephium_core::ports::engine::NativeTabAdoption {
        let retirement = self.retirement.clone();
        let dispatch = self.dispatch.clone();
        let fatal = self.fatal.clone();
        zephium_core::ports::engine::NativeTabAdoption::new(move |accepted| {
            if !token.load(Ordering::Acquire) {
                return;
            }
            if !accepted {
                token.store(false, Ordering::Release);
            }
            let inner_fatal = fatal.clone();
            if !dispatch(Box::new(move || {
                if !host::try_with(move |host| {
                    if accepted {
                        host.finish_native_tab_adoption(child, &token);
                    } else {
                        host.close(child);
                        lock_retirement_gate(&retirement).forget_item_if_token(child, &token);
                    }
                }) {
                    inner_fatal("native tab adoption cleanup was rejected");
                }
            })) {
                fatal("native tab adoption cleanup dispatch was rejected");
            }
        })
    }
}

static CAPTURE_MENU_LABEL: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn configure_capture_menu(label: Option<String>) {
    *CAPTURE_MENU_LABEL.write().unwrap() = label;
}

#[cfg(all(debug_assertions, feature = "check-app"))]
static CHECK_EXTENSIONS: std::sync::OnceLock<Option<ProfileId>> = std::sync::OnceLock::new();

/// Called once by the services check before the engine prepares its first store.
#[cfg(all(debug_assertions, feature = "check-app"))]
pub fn check_extension_profile(profile: ProfileId) -> bool {
    CHECK_EXTENSIONS.set(Some(profile)).is_ok()
}

/// The registry and the native controller must agree about the same store.
pub fn store_allows_extensions(partition: Partition) -> bool {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    if let Partition::Ephemeral(id) = partition {
        return CHECK_EXTENSIONS.get() == Some(&Some(id));
    }
    !matches!(partition, Partition::Ephemeral(_))
}

#[test]
fn private_stores_never_share_the_extension_runtime() {
    let private = Partition::Ephemeral(ProfileId::generate());
    assert!(store_allows_extensions(Partition::Persistent(
        ProfileId::generate()
    )));
    assert!(!store_allows_extensions(private));
    #[cfg(all(debug_assertions, feature = "check-app"))]
    {
        let nominated = ProfileId::generate();
        assert!(check_extension_profile(nominated));
        assert!(store_allows_extensions(Partition::Ephemeral(nominated)));
        assert!(!check_extension_profile(private.profile()));
        assert!(!store_allows_extensions(private));
    }
}

pub struct WebviewEngine {
    dispatch: MainThreadDispatch,
    sink: EngineEventIngressSink,
    retirement: Arc<Mutex<RetirementGate>>,
    event_delivery: Arc<EventDeliveryGate>,
    fatal_security_failure: Arc<dyn Fn(&'static str) + Send + Sync>,
    runtime_security_advisories: RuntimeSecurityAdvisories,
    layout_updates: Arc<layout_queue::LatestLayouts<PendingLayout>>,
    tab_preview: TabPreviewSlot,
    stage_motion: StageMotionHints,
    user_content_dispatch: Arc<UserContentDispatchGate>,
    #[cfg(feature = "agentic-browser")]
    agent_context_port: agent_context_port::AgentContextPortSlot,
}

const MAX_IN_FLIGHT_USER_CONTENT_REQUESTS: usize = 4;
const MAX_IN_FLIGHT_USER_CONTENT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct UserContentDispatchState {
    active: HashMap<ContentScope, (UserContentGeneration, usize)>,
    // Persistent admission bounds every scope that can later produce a
    // settlement key. The host keeps its independent cap as defense in depth.
    known_profile_scopes: HashSet<ProfileId>,
    retained_bytes: usize,
    sealed: bool,
}

#[derive(Default)]
struct UserContentDispatchGate {
    state: Mutex<UserContentDispatchState>,
}

impl UserContentDispatchGate {
    fn reserve(
        self: &Arc<Self>,
        scope: ContentScope,
        generation: UserContentGeneration,
        retained_bytes: usize,
    ) -> Option<UserContentDispatchPermit> {
        let ContentScope::Profile(profile) = scope else {
            return None;
        };
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let new_profile_scope = !state.known_profile_scopes.contains(&profile);
        if state.sealed
            || state.active.contains_key(&scope)
            || state.active.len() >= MAX_IN_FLIGHT_USER_CONTENT_REQUESTS
            || (new_profile_scope
                && state.known_profile_scopes.len() >= zephium_core::session::MAX_SESSION_PROFILES)
            || retained_bytes > MAX_IN_FLIGHT_USER_CONTENT_BYTES
            || state
                .retained_bytes
                .checked_add(retained_bytes)
                .is_none_or(|bytes| bytes > MAX_IN_FLIGHT_USER_CONTENT_BYTES)
        {
            return None;
        }
        if new_profile_scope {
            state.known_profile_scopes.insert(profile);
        }
        state.retained_bytes += retained_bytes;
        state.active.insert(scope, (generation, retained_bytes));
        Some(UserContentDispatchPermit {
            gate: self.clone(),
            scope,
            generation,
            provisional_profile: new_profile_scope.then_some(profile),
            scope_committed: false,
        })
    }

    fn retire_profile(&self, profile: ProfileId) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.known_profile_scopes.remove(&profile);
    }
}

struct UserContentDispatchPermit {
    gate: Arc<UserContentDispatchGate>,
    scope: ContentScope,
    generation: UserContentGeneration,
    provisional_profile: Option<ProfileId>,
    scope_committed: bool,
}

impl UserContentDispatchPermit {
    fn commit_scope(&mut self) {
        self.scope_committed = true;
    }
}

impl Drop for UserContentDispatchPermit {
    fn drop(&mut self) {
        let mut state = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some((generation, bytes)) = state.active.get(&self.scope).copied() else {
            state.sealed = true;
            return;
        };
        if generation != self.generation {
            state.sealed = true;
            return;
        }
        state.active.remove(&self.scope);
        let Some(retained_bytes) = state.retained_bytes.checked_sub(bytes) else {
            state.sealed = true;
            return;
        };
        state.retained_bytes = retained_bytes;
        if !self.scope_committed
            && let Some(profile) = self.provisional_profile
        {
            state.known_profile_scopes.remove(&profile);
        }
    }
}

// Layout is a replaceable native fact, not an ordered user mutation. Keep at
// most one newest frame per bounded window and one main-loop task in flight so
// live resize/divider bursts cannot build an arbitrarily stale Tauri queue.
const MAX_PENDING_LAYOUT_WINDOWS: usize = 64;
const MIN_PAGE_ZOOM: f64 = 0.3;
const MAX_PAGE_ZOOM: f64 = 3.0;

fn valid_page_zoom(scale: f64) -> bool {
    scale.is_finite() && (MIN_PAGE_ZOOM..=MAX_PAGE_ZOOM).contains(&scale)
}

/// Motion requested for the next applied layout of each window.
type StageMotionHints = Arc<Mutex<HashMap<WindowId, StageMotion>>>;

type TabPreviewCompletion = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;
type TabPreviewCapture = (TabPreviewTarget, TabPreviewCompletion);
type TabPreviewSlot = Arc<Mutex<Option<Arc<TabPreviewRequest>>>>;

struct TabPreviewRequest(Mutex<Option<TabPreviewCapture>>);

impl TabPreviewRequest {
    fn schedule(
        target: TabPreviewTarget,
        done: TabPreviewCompletion,
        departures: &TabPreviewSlot,
    ) -> Arc<Self> {
        let departing = target.timing == TabPreviewTiming::BeforeLayout;
        let request = Arc::new(Self(Mutex::new(Some((target, done)))));
        if departing {
            let previous = departures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(request.clone());
            drop(previous);
        }
        request
    }

    fn take(&self) -> Option<TabPreviewCapture> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn capture(&self, host: &mut host::EngineHost) {
        if let Some((target, done)) = self.take() {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            host.capture_tab_preview(target, done);
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                let _ = (host, target);
                done(None);
            }
        }
    }

    fn refuse(&self) {
        if let Some((_, done)) = self.take() {
            done(None);
        }
    }
}

impl Drop for TabPreviewRequest {
    fn drop(&mut self) {
        self.refuse();
    }
}

/// A replacement keeps the focus of the layout it replaces while it still
/// shows that page; one that hides or removes it drops the focus.
fn carry_layout_work(replaced: &PendingLayout, replacement: &mut PendingLayout) {
    replacement.focus = replacement.focus.or(replaced.focus.filter(|id| {
        replacement.region.is_some()
            && replacement
                .tree
                .as_ref()
                .is_some_and(|tree| tree.tabs().contains(id))
    }));
    replacement
        .preview_after
        .clone_from(&replaced.preview_after);
}

struct PendingLayout {
    window: WindowId,
    tree: Option<Pane>,
    region: Option<Rect>,
    /// The shell-selected active leaf in `tree` for focus handoff.
    active: Option<ItemId>,
    item_tokens: Vec<(ItemId, Arc<AtomicBool>)>,
    tab_preview: TabPreviewSlot,
    preview_after: Option<(ItemId, Arc<TabPreviewRequest>)>,
    /// A page that takes the keyboard once this layout has placed it.
    focus: Option<ItemId>,
}

fn defer_preview_to_placement(
    updates: &layout_queue::LatestLayouts<PendingLayout>,
    window: WindowId,
    id: ItemId,
    request: &Arc<TabPreviewRequest>,
) -> bool {
    let mut previous = None;
    let deferred = updates.amend(|layout| {
        if layout.window != window {
            return false;
        }
        previous = layout.preview_after.replace((id, request.clone()));
        true
    });
    drop(previous);
    deferred
}

impl PendingLayout {
    fn apply<H>(
        self,
        host: &mut H,
        place: impl FnOnce(
            &mut H,
            WindowId,
            Option<Pane>,
            Option<Rect>,
            Option<ItemId>,
            Option<ItemId>,
        ) -> bool,
        capture: impl Fn(&TabPreviewRequest, &mut H),
    ) -> bool {
        let departed = {
            let mut slot = self.tab_preview.lock().unwrap_or_else(|e| e.into_inner());
            let matches_window = slot.as_ref().is_some_and(|request| {
                request
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .is_some_and(|(target, _)| {
                        target.timing == TabPreviewTiming::BeforeLayout
                            && target.window == self.window
                    })
            });
            matches_window.then(|| slot.take()).flatten()
        };
        if let Some(departed) = departed {
            capture(&departed, host);
        }
        if self
            .item_tokens
            .iter()
            .any(|(_, token)| !token.load(Ordering::Acquire))
        {
            return true;
        }
        let applied = place(
            host,
            self.window,
            self.tree,
            self.region,
            self.active,
            self.focus,
        );
        if let Some((id, request)) = self.preview_after
            && applied
            && self
                .item_tokens
                .iter()
                .any(|(item, token)| *item == id && token.load(Ordering::Acquire))
        {
            capture(&request, host);
        }
        applied
    }
}

/// Install on the main thread at startup. macOS and Windows attach child
/// content views to `parent`; Linux uses the previously installed GTK
/// composition container and deliberately has no raw-window-handle input.
pub struct InitialUserContent {
    generation: UserContentGeneration,
    content: UserContent,
}

impl InitialUserContent {
    pub fn new(generation: UserContentGeneration, content: UserContent) -> Self {
        Self {
            generation,
            content,
        }
    }
}

/// Owned by one launch. Prepare before opening the first desktop window,
/// then transfer the same generation (including its lease) to the page host.
pub struct EngineStorage {
    website_data: WebsiteData,
    #[cfg(windows)]
    private_runtime: zephium_core::webview2::RuntimeGeneration,
    #[cfg(target_os = "macos")]
    private_root: std::path::PathBuf,
    cleanup_pending: bool,
}

#[cfg(any(windows, target_os = "macos"))]
mod private_scratch;
#[cfg(any(windows, target_os = "macos"))]
pub use private_scratch::PrivateScratch;

impl EngineStorage {
    pub fn prepare(data: impl Into<WebsiteData>) -> std::io::Result<Self> {
        let website_data = data.into();
        #[cfg(any(windows, target_os = "macos"))]
        let bound = std::time::Duration::from_secs(2);
        #[cfg(windows)]
        let private_runtime = zephium_core::webview2::RuntimeGeneration::prepare_private(
            &website_data.root.join("private-runtime"),
            platform::imp::WindowsLeftoverProcesses,
            bound,
        )?;
        #[cfg(windows)]
        let cleanup_pending = private_runtime.report().overdue.is_some();
        #[cfg(target_os = "macos")]
        let (private_root, cleanup_pending) =
            host::prepare_private_scriptlets(&website_data.root, bound)?;
        #[cfg(not(any(windows, target_os = "macos")))]
        let cleanup_pending = false;
        Ok(Self {
            website_data,
            #[cfg(windows)]
            private_runtime,
            #[cfg(target_os = "macos")]
            private_root,
            cleanup_pending,
        })
    }

    /// The profile registry opens after private recovery. Bind it without
    /// changing the root or preparing another runtime generation.
    pub fn with_shared_stores(mut self, shared: Arc<std::sync::OnceLock<SharedStores>>) -> Self {
        self.website_data.shared = shared;
        self
    }

    pub fn take_cleanup_notice(&mut self) -> Option<&'static str> {
        std::mem::take(&mut self.cleanup_pending).then_some(
            "Some private data could not be erased yet. Zephium will try again at the next start.",
        )
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn private_root(&self) -> &std::path::Path {
        #[cfg(windows)]
        {
            self.private_runtime.root()
        }
        #[cfg(target_os = "macos")]
        {
            &self.private_root
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn private_cleanup_notice_is_shown_once_per_affected_launch() {
    let temp = tempfile::tempdir().unwrap();
    let launch = || EngineStorage::prepare(temp.path().to_owned()).unwrap();
    let mut first = launch();
    assert!(first.take_cleanup_notice().is_none());
    let blocked = first.private_root().parent().unwrap().join("unowned");
    drop(first);
    std::fs::write(&blocked, b"unknown").unwrap();
    for _ in 0..2 {
        let mut next = launch();
        assert_eq!(next.take_cleanup_notice(), Some("Some private data could not be erased yet. Zephium will try again at the next start."));
        assert!(next.take_cleanup_notice().is_none());
        assert!(blocked.is_file());
    }
    std::fs::remove_file(blocked).unwrap();
    assert!(launch().take_cleanup_notice().is_none());
}

pub fn install(
    #[cfg(any(target_os = "macos", target_os = "windows"))] parent: RawWindowHandle,
    dispatch: MainThreadDispatch,
    data_root: impl Into<WebsiteData>,
    runtime_security_advisories: RuntimeSecurityAdvisories,
    initial_user_content: InitialUserContent,
    sink: impl Fn(EngineEvent) + Send + Sync + 'static,
    fatal_security_failure: impl Fn(&'static str) + Send + Sync + 'static,
) -> Result<WebviewEngine, String> {
    install_prepared(
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        parent,
        dispatch,
        EngineStorage::prepare(data_root).map_err(|_| "cannot prepare private storage")?,
        runtime_security_advisories,
        initial_user_content,
        sink,
        fatal_security_failure,
    )
}

pub fn install_prepared(
    #[cfg(any(target_os = "macos", target_os = "windows"))] parent: RawWindowHandle,
    dispatch: MainThreadDispatch,
    storage: EngineStorage,
    runtime_security_advisories: RuntimeSecurityAdvisories,
    initial_user_content: InitialUserContent,
    sink: impl Fn(EngineEvent) + Send + Sync + 'static,
    fatal_security_failure: impl Fn(&'static str) + Send + Sync + 'static,
) -> Result<WebviewEngine, String> {
    // No store can gain extensions once native setup has started.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    CHECK_EXTENSIONS.get_or_init(|| None);
    let retirement = Arc::new(Mutex::new(RetirementGate::default()));
    let event_delivery = Arc::new(EventDeliveryGate::default());
    let fatal_security_failure: Arc<dyn Fn(&'static str) + Send + Sync> =
        Arc::new(fatal_security_failure);
    let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = Arc::new(sink);
    let sink = retirement_filtering_sink(retirement.clone(), event_delivery.clone(), caller_sink);
    let native_terminal_failure = {
        let retirement = retirement.clone();
        let event_delivery = event_delivery.clone();
        let fatal = fatal_security_failure.clone();
        Arc::new(move |reason| {
            fail_native_host_admission(&event_delivery, &retirement, &fatal, reason)
        }) as Arc<dyn Fn(&'static str) + Send + Sync>
    };
    #[cfg(feature = "agentic-browser")]
    let agent_context_port = agent_context_port::AgentContextPortSlot::new(
        dispatch.clone(),
        fatal_security_failure.clone(),
    );
    let cleanup_advisory = host::install(
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        parent,
        storage,
        dispatch.clone(),
        initial_user_content.generation,
        initial_user_content.content,
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        Arc::new(NativeOpenAuthority {
            retirement: retirement.clone(),
            dispatch: dispatch.clone(),
            fatal: native_terminal_failure.clone(),
        }),
        sink.clone(),
        native_terminal_failure,
    )?;
    Ok(WebviewEngine {
        dispatch,
        sink,
        retirement,
        event_delivery,
        fatal_security_failure,
        runtime_security_advisories: runtime_security_advisories.with_optional(cleanup_advisory),
        layout_updates: Arc::new(layout_queue::LatestLayouts::new(MAX_PENDING_LAYOUT_WINDOWS)),
        tab_preview: TabPreviewSlot::default(),
        stage_motion: StageMotionHints::default(),
        user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
        #[cfg(feature = "agentic-browser")]
        agent_context_port,
    })
}

/// Linux only: wry positions child webviews only inside a gtk::Fixed, so the
/// composition root hands one over before any view is created.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn install_container(fixed: gtk::Fixed) -> Result<(), String> {
    platform::imp::install_container(fixed)
}

/// Reject an obsolete dynamically supplied WebKitGTK before any privileged
/// or untrusted WebView is constructed.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn enforce_runtime_security_floor() -> Result<RuntimeSecurityAdvisories, String> {
    platform::imp::enforce_runtime_security_floor()
}

/// Reports active downloads across all profiles. Call on the native main thread;
/// false means the host could not admit the query and will not call `done`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn downloads_in_progress(done: impl FnOnce(bool) + 'static) -> bool {
    host::try_with(move |host| {
        done(
            host.downloads
                .as_ref()
                .is_some_and(|downloads| downloads.in_progress()),
        );
    })
}

impl WebviewEngine {
    /// Main thread only. None means a native callback owns the snapshot.
    #[cfg(windows)]
    pub fn running_downloads(&self) -> Option<Vec<(ProfileId, zephium_core::ids::DownloadId)>> {
        host::running_downloads()
    }

    /// The desktop owns this hidden parent for the entire engine lifetime.
    #[cfg(windows)]
    pub fn background_downloads(&self, parent: isize, changed: impl Fn() + Send + 'static) -> bool {
        self.run(move || {
            host::try_with(move |host| {
                if let Some(downloads) = &host.downloads {
                    downloads.download_parent.set(Some(parent));
                    downloads.set_watch(Box::new(move |_| changed()));
                }
            });
        })
    }

    pub fn set_profile_focus(
        &self,
        id: zephium_core::ids::ProfileId,
        gate: Option<zephium_core::time::FocusGate>,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_profile_focus(id, gate));
        });
    }

    /// A frame inside a WebView2 callback must retry before creating or moving
    /// a view. Its native stage and visual must both register synchronously.
    #[cfg(windows)]
    pub fn surface_busy(&self) -> bool {
        host::surface_busy()
    }

    /// Register the page's visual on its STA before requesting creation.
    #[cfg(target_os = "windows")]
    pub fn attach_visual(&self, id: ItemId, page: std::rc::Rc<dyn PageVisual>) -> bool {
        let attached = std::rc::Rc::new(std::cell::Cell::new(false));
        let result = attached.clone();
        host::register_surface(move |host| result.set(host.attach_visual(id, page)));
        attached.get()
    }

    /// Only a page opened by the person may start using devices.
    pub fn capture_surface(
        &self,
        id: ItemId,
        nav: zephium_core::ports::engine::NavigationPresentationId,
        access: Option<std::sync::Weak<()>>,
    ) {
        let _ = self.run_for_active_item(id, move |host| host.capture_surface(id, nav, access));
    }

    /// The browser window came back in front.
    #[cfg(target_os = "windows")]
    pub fn window_foreground(&self) {
        let _ = self.run(|| {
            let _ = host::try_with(|host| host.store_buttons_foreground());
        });
    }

    /// Gives `window` its own native window, such as a mini window, on the
    /// main thread before its first layout. `false` leaves it without one.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn attach_window(&self, window: WindowId, handle: RawWindowHandle) -> bool {
        #[cfg(target_os = "macos")]
        if objc2_foundation::MainThreadMarker::new().is_none() {
            return false;
        }
        let attached = std::rc::Rc::new(std::cell::Cell::new(false));
        let result = attached.clone();
        let register =
            move |host: &mut host::EngineHost| result.set(host.attach_window(window, handle));
        #[cfg(windows)]
        host::register_surface(register);
        #[cfg(target_os = "macos")]
        host::try_with(register);
        attached.get()
    }

    #[cfg(feature = "agentic-browser")]
    fn register_network(
        &self,
        id: ProfileId,
        public: ProfileId,
        owner: Option<ProfileId>,
        proxy: Option<zephium_core::proxy::ProxyServer>,
    ) -> bool {
        let registered = network::register(id, public, owner, proxy);
        #[cfg(target_os = "macos")]
        if registered
            && !network::for_profile(id).is_ok_and(|route| {
                route.is_none_or(|proxy| platform::imp::proxy::configuration_for(&proxy).is_some())
            })
        {
            network::retire(id, public);
            return false;
        }
        registered
    }

    /// New views only. Pages can read the preferred language but have no
    /// channel back into the host. Existing documents keep their own state.
    #[cfg(any(target_os = "macos", windows))]
    pub fn page_languages(&self, profile: ProfileId, language: String, spelling: bool) {
        if !zephium_core::preferences::LANGUAGES.contains(&language.as_str()) {
            return;
        }
        let retirement = self.retirement.clone();
        let _ = self.run(move || {
            if lock_retirement_gate(&retirement).profile_is_active(profile) {
                let _ =
                    host::try_with(move |host| host.page_languages(profile, &language, spelling));
            }
        });
    }

    pub fn profile_proxy(
        &self,
        id: ProfileId,
        proxy: Option<zephium_core::proxy::ProxyServer>,
        done: Box<dyn FnOnce(bool) + Send>,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(7);
        self.answer_on_host(
            done,
            |done| done(false),
            move |_host, done| {
                if std::time::Instant::now() >= deadline {
                    return done(false);
                }
                #[cfg(any(target_os = "macos", windows))]
                if network::for_profile(id).is_err() || !_host.refresh_proxy(id, proxy.as_ref()) {
                    return done(false);
                }
                done(network::set_profile(id, proxy))
            },
        );
    }

    pub fn forget_profile_proxy(&self, id: ProfileId, public: ProfileId) {
        network::retire(id, public);
    }

    /// Update the construction parent before the previous window goes away.
    #[cfg(any(target_os = "macos", windows))]
    pub fn set_parent(&self, window: &dyn raw_window_handle::HasWindowHandle) -> bool {
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let raw = handle.as_raw();
        host::try_with(move |host| host.set_parent(raw))
    }
    #[cfg(windows)]
    pub fn release_windowless_views(&self, current: std::sync::Arc<WindowlessRelease>) -> bool {
        self.run(move || {
            if !host::try_with(move |host| {
                if current.take_pending() {
                    host.release_windowless_views(current.wait.clone());
                }
            }) {
                eprintln!("Couldn’t release idle browser views.");
            }
        })
    }

    /// Installs the profile-scoped download service before raw views are made.
    pub fn initialize_downloads(
        &self,
        store: Arc<dyn zephium_core::ports::store::Store + Send + Sync>,
        notify: impl Fn(ProfileId) + Send + Sync + 'static,
    ) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run(move || {
                host::try_with(move |host| {
                    if host.downloads.is_none() {
                        host.downloads =
                            Some(host::downloads::Downloads::new(store, Arc::new(notify)));
                    }
                    #[cfg(target_os = "macos")]
                    host.watch_extension_downloads();
                });
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (store, notify);
            true
        }
    }

    /// Takes the process-unique sequential native lifetime factory. This is
    /// mutually exclusive with `take_agent_browser_port`; no old port reopens.
    /// Merely taking the factory creates no native page, worker or timer.
    #[cfg(feature = "agentic-browser")]
    #[must_use]
    pub fn take_agent_browser_lifetime_factory(&self) -> Option<AgentBrowserLifetimeFactory> {
        self.agent_context_port.take_factory()
    }

    /// Takes the process-unique production agent-browser native port.
    ///
    /// Taking the port allocates only its fixed admission state. If this
    /// method is never called, no agent queue, timer, worker, page, or native
    /// object exists.
    #[cfg(feature = "agentic-browser")]
    #[must_use]
    pub fn take_agent_browser_port(
        &self,
        sink: impl Fn(zephium_agentic::ContextNativeEvent) + Send + Sync + 'static,
    ) -> Option<Arc<dyn zephium_agentic::AgentBrowserPort>> {
        self.agent_context_port.take(Arc::new(sink))
    }

    /// Feed an update signal from a privileged environment into the same
    /// sticky, deduplicated gate used by raw environments. This does not
    /// restart or rebuild anything; the shell owns user notification and the
    /// composition root retains its ordered whole-process shutdown path.
    pub fn notify_runtime_restart_required(&self) {
        (self.sink)(EngineEventIngress::global(
            EngineEvent::RuntimeRestartRequired,
        ));
    }

    /// Only this fresh, process-local partition admits anonymous card reads.
    #[cfg(feature = "agentic-browser")]
    pub fn public_card_partition(
        &self,
        profile: ProfileId,
        owner: Option<ProfileId>,
        proxy: Option<zephium_core::proxy::ProxyServer>,
    ) -> Option<Partition> {
        let id = ProfileId::generate();
        if !self.register_network(profile, id, owner, proxy) {
            return None;
        }
        if !self.run(move || {
            host::try_with(move |host| {
                host.public_cards.insert(id);
                #[cfg(target_os = "macos")]
                host.prepare_profile(Partition::Ephemeral(id));
            });
        }) {
            network::retire(profile, id);
            return None;
        }
        Some(Partition::Ephemeral(id))
    }

    /// Called on the engine thread at startup, after network registration.
    #[cfg(all(feature = "agentic-browser", any(target_os = "macos", windows)))]
    pub fn name_temporary_reader(&self, partition: Partition) {
        host::try_with(move |host| host.temporary_reader.name(partition));
    }

    /// Switches the Ask panel's Browse reader on with `policy`, or off with
    /// none. Off removes every script, handler and channel from every view.
    #[cfg(feature = "agentic-browser")]
    pub fn set_page_reader(&self, policy: Option<page_reader::PageReaderPolicy>) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.set_page_reader(policy));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = policy;
    }

    /// Reads `tab`'s document at `epoch`. `done` runs once on the main
    /// thread, or is dropped unrun when the engine is gone.
    #[cfg(feature = "agentic-browser")]
    pub fn page_read(
        &self,
        tab: ItemId,
        epoch: u64,
        done: impl FnOnce(Result<page_reader::PageReadout, page_reader::PageReadFailure>)
            + Send
            + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_read(tab, epoch, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch);
            done(Err(page_reader::PageReadFailure::Unavailable));
        }
    }

    /// Arm the trusted-input listener, or consume its pending input signal.
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub fn page_input(
        &self,
        id: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<bool>) + Send + 'static,
    ) {
        let _ =
            self.run_for_active_item(id, move |host| host.page_input(id, epoch, Box::new(done)));
    }

    /// Captions already loaded by the current video, when available.
    #[cfg(feature = "agentic-browser")]
    pub fn page_captions(
        &self,
        id: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<String>) + Send + 'static,
    ) {
        let _ = self.run_for_active_item(id, move |host| {
            host.page_captions(id, epoch, Box::new(done))
        });
    }

    /// A structural hint for local suggestions in the page margin.
    #[cfg(feature = "agentic-browser")]
    pub fn page_kind(
        &self,
        id: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<page_reader::PageKind>) + Send + 'static,
    ) {
        let _ = self.run_for_active_item(id, move |host| host.page_kind(id, epoch, Box::new(done)));
    }

    /// The text selected in `tab`'s document at `epoch`, when any.
    #[cfg(feature = "agentic-browser")]
    pub fn page_selection(
        &self,
        tab: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<String>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_selection(tab, epoch, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch);
            done(None);
        }
    }

    /// The words selected in `tab`'s document at `epoch` with what stands on
    /// each side of them, as `[before, words, after]`.
    #[cfg(feature = "agentic-browser")]
    pub fn page_spot(
        &self,
        tab: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<[String; 3]>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_spot(tab, epoch, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch);
            done(None);
        }
    }

    /// What is at `at` (fractions of the view's width and height) in `tab`'s
    /// document at `epoch`, or, given none, where the pointer last was there.
    #[cfg(feature = "agentic-browser")]
    pub fn page_under(
        &self,
        tab: ItemId,
        epoch: u64,
        at: Option<[f32; 2]>,
        done: impl FnOnce(Option<page_reader::PagePointed>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_under(tab, epoch, at, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, at);
            done(None);
        }
    }

    /// Marks up to three quotes of the document at once; `done` gets those
    /// found, counted from 1.
    #[cfg(feature = "agentic-browser")]
    pub fn page_mark_quotes(
        &self,
        tab: ItemId,
        epoch: u64,
        quotes: Vec<String>,
        done: impl FnOnce(Vec<u8>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_mark_quotes(tab, epoch, &quotes, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, quotes);
            done(Vec::new());
        }
    }

    /// Draws our ring, numbered 1 or 2, around what `selector` finds.
    #[cfg(feature = "agentic-browser")]
    pub fn page_ring(
        &self,
        tab: ItemId,
        epoch: u64,
        selector: String,
        n: u8,
        reduce_motion: bool,
        done: impl FnOnce(bool) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| {
                host.page_ring(tab, epoch, &selector, n, reduce_motion, Box::new(done))
            });
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, selector, n, reduce_motion);
            done(false);
        }
    }

    /// Takes ring `n` away; none takes both.
    #[cfg(feature = "agentic-browser")]
    pub fn page_unring(&self, tab: ItemId, n: Option<u8>) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_unring(tab, n));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (tab, n);
    }

    /// Scrolls to and marks, of the places where the words of `spot` stand,
    /// the one with its surroundings. `spot` is as [`Self::page_spot`] gives
    /// it; `done` says whether one was found.
    #[cfg(feature = "agentic-browser")]
    pub fn page_mark_spot(
        &self,
        tab: ItemId,
        epoch: u64,
        spot: [String; 3],
        done: impl FnOnce(bool) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_mark_spot(tab, epoch, spot, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, spot);
            done(false);
        }
    }

    /// Where the words marked last by [`Self::page_mark_spot`] stand in view:
    /// how wide and high that is, and the left, top, right and bottom of them.
    /// None while something lies over them.
    #[cfg(feature = "agentic-browser")]
    pub fn page_mark_place(
        &self,
        tab: ItemId,
        epoch: u64,
        done: impl FnOnce(Option<[u32; 6]>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_mark_place(tab, epoch, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch);
            done(None);
        }
    }

    /// The structure and palette of `tab`'s document at `epoch`, for a
    /// style turn. Untrusted: the caller admits it before use.
    #[cfg(feature = "agentic-browser")]
    pub fn page_outline(
        &self,
        tab: ItemId,
        epoch: u64,
        done: impl FnOnce(Result<page_reader::PageOutline, page_reader::PageReadFailure>)
            + Send
            + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_outline(tab, epoch, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch);
            done(Err(page_reader::PageReadFailure::Unavailable));
        }
    }

    /// Obtain before sharing the engine with page surfaces.
    #[cfg(feature = "agentic-browser")]
    pub fn page_actions(&mut self) -> PageActions {
        PageActions(self.dispatch.clone())
    }

    /// Marks `quote` in the current document, optionally scrolling to it, without
    /// the find bar. `done` reports a visible mark or the requested scroll fallback.
    #[cfg(feature = "agentic-browser")]
    pub fn page_highlight(
        &self,
        tab: ItemId,
        epoch: u64,
        quote: String,
        scroll: bool,
        done: impl FnOnce(bool) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| {
                host.page_highlight(tab, epoch, &quote, scroll, Box::new(done))
            });
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, quote);
            done(false);
        }
    }

    /// Replaces `tab`'s marks with `marks`, resolved against read `read` of
    /// `epoch`. `done` gets the numbers that were placed.
    #[cfg(feature = "agentic-browser")]
    pub fn page_marks(
        &self,
        tab: ItemId,
        epoch: u64,
        read: u64,
        marks: Vec<page_reader::PageMark>,
        reduce_motion: bool,
        done: impl FnOnce(Vec<u8>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| {
                host.page_marks(tab, epoch, read, marks, reduce_motion, Box::new(done));
            });
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, read, marks, reduce_motion);
            done(Vec::new());
        }
    }

    /// Emphasises mark `n` (None: none); `scroll` brings it into view.
    #[cfg(feature = "agentic-browser")]
    pub fn page_mark_focus(&self, tab: ItemId, epoch: u64, n: Option<u8>, scroll: bool) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_mark_focus(tab, epoch, n, scroll));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (tab, epoch, n, scroll);
    }

    /// Shows, holds or removes the light along `tab`'s page edges that says
    /// the assistant is acting there. Native and composited; nothing reaches
    /// the page.
    #[cfg(feature = "agentic-browser")]
    pub fn page_glow(&self, tab: ItemId, glow: page_reader::PageGlow, reduce_motion: bool) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_glow(tab, glow, reduce_motion));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (tab, glow, reduce_motion);
    }

    /// Removes `tab`'s marks.
    #[cfg(feature = "agentic-browser")]
    pub fn page_marks_clear(&self, tab: ItemId) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_marks_clear(tab));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = tab;
    }

    /// The person picks one element on `tab`. `done` runs on pick, Escape,
    /// navigation or a 120 s idle.
    #[cfg(feature = "agentic-browser")]
    pub fn page_pick(
        &self,
        tab: ItemId,
        epoch: u64,
        reduce_motion: bool,
        done: impl FnOnce(Result<page_reader::PagePick, page_reader::PagePickFailure>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_pick(tab, epoch, reduce_motion, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, reduce_motion);
            done(Err(page_reader::PagePickFailure::Unavailable));
        }
    }

    /// Ends `tab`'s running pick as cancelled.
    #[cfg(feature = "agentic-browser")]
    pub fn page_pick_cancel(&self, tab: ItemId) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_pick_cancel(tab));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = tab;
    }

    /// The picked element's current text (at most 4000 characters), or none
    /// if it is gone.
    #[cfg(feature = "agentic-browser")]
    pub fn page_pick_read(
        &self,
        tab: ItemId,
        epoch: u64,
        pick: u64,
        done: impl FnOnce(Option<page_reader::PagePick>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_pick_read(tab, epoch, pick, Box::new(done)));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, pick);
            done(None);
        }
    }

    /// Removes the attached outline of `pick`.
    #[cfg(feature = "agentic-browser")]
    pub fn page_pick_clear(&self, tab: ItemId, pick: u64) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(move || {
            host::try_with(move |host| host.page_pick_clear(tab, pick));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (tab, pick);
    }

    /// For each host, whether the profile's own website data holds cookies
    /// for its site: closed facts, never a cookie or an account. The receiver
    /// yields all false, or disconnects, when the answer is not available.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn work_sessions_present(
        &self,
        profile: zephium_core::ids::ProfileId,
        hosts: Vec<String>,
    ) -> std::sync::mpsc::Receiver<Vec<bool>> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| engine.work_sessions_present(profile, hosts, reply));
        });
        answer
    }

    /// For each host, whether Work's own store for the profile holds cookies
    /// for its site: closed facts, as for the profile's own store.
    #[cfg(all(feature = "agentic-browser", target_os = "macos"))]
    pub fn work_store_sessions_present(
        &self,
        profile: zephium_core::ids::ProfileId,
        hosts: Vec<String>,
    ) -> std::sync::mpsc::Receiver<Vec<bool>> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| engine.work_store_sessions_present(profile, hosts, reply));
        });
        answer
    }

    /// Clears Work's own website data for the profile: cookies, storage and
    /// caches of the pages Work opened without the person's session. The
    /// profile's own store is untouched. Yields whether the store is empty.
    #[cfg(all(
        feature = "agentic-browser",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub fn clear_work_website_data(
        &self,
        profile: zephium_core::ids::ProfileId,
    ) -> std::sync::mpsc::Receiver<bool> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| engine.clear_work_website_data(profile, reply));
        });
        answer
    }

    /// QA only: starts visiting each address off screen in the profile's own
    /// website data, as a person browsing normally; yields how many started.
    /// The pages keep loading until `end_profile_visits`.
    #[cfg(all(target_os = "macos", feature = "agentic-browser-qa"))]
    #[doc(hidden)]
    pub fn visit_in_profile(
        &self,
        profile: zephium_core::ids::ProfileId,
        urls: Vec<String>,
    ) -> std::sync::mpsc::Receiver<usize> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| {
                let _ = reply.send(engine.visit_in_profile(profile, urls));
            });
        });
        answer
    }

    /// QA only: closes the pages `visit_in_profile` opened.
    #[cfg(all(target_os = "macos", feature = "agentic-browser-qa"))]
    #[doc(hidden)]
    pub fn end_profile_visits(&self) -> std::sync::mpsc::Receiver<()> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            platform::macos::profile_seed_probe::finish();
            let _ = reply.send(());
        });
        answer
    }

    /// QA only: runs script in the page's main world and yields its string
    /// result, or `None` when the page gave none within the engine's limits.
    #[cfg(all(
        feature = "blocker-bench",
        any(target_os = "macos", target_os = "windows")
    ))]
    #[doc(hidden)]
    pub fn blocker_bench_evaluate(
        &self,
        id: ItemId,
        script: String,
    ) -> std::sync::mpsc::Receiver<Option<String>> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| engine.blocker_bench_evaluate(id, &script, reply));
        });
        answer
    }

    /// How much memory each of the profile's extensions takes for itself.
    /// What one adds to a page counts with that page. WebView2 doesn't say
    /// whose a process is, so nothing is known there.
    pub fn web_extension_weights(
        &self,
        profile: ProfileId,
        done: impl FnOnce(Vec<(zephium_core::ids::ExtensionInstallId, u64)>) + Send + 'static,
    ) {
        #[cfg(target_os = "macos")]
        self.answer_on_host(
            done,
            |done| done(Vec::new()),
            move |host, done| done(host.web_extension_weights(profile)),
        );
        #[cfg(not(target_os = "macos"))]
        {
            let _ = profile;
            done(Vec::new());
        }
    }

    /// Keeps the compiled rule lists with these digests through the native
    /// cache's collection, as the blocker's cache still names them.
    pub fn retain_content_rule_cache_digests(&self, digests: Vec<[u8; 32]>) {
        #[cfg(not(target_os = "windows"))]
        self.run(move || {
            let _ = host::try_with(move |engine| engine.retain_content_rule_cache_digests(digests));
        });
        #[cfg(target_os = "windows")]
        let _ = digests;
    }

    /// QA only: runs script at document start, in the main world of the main
    /// frame of every page loaded from now on; yields whether every open page
    /// took it.
    #[cfg(all(
        feature = "blocker-bench",
        any(target_os = "macos", target_os = "windows")
    ))]
    #[doc(hidden)]
    pub fn blocker_bench_preload(&self, script: String) -> std::sync::mpsc::Receiver<bool> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            let sent = reply.clone();
            if !host::try_with(move |engine| {
                let _ = sent.send(engine.blocker_bench_preload(&script));
            }) {
                let _ = reply.send(false);
            }
        });
        answer
    }

    /// Finished page loads in the profile's ordinary tabs on a site: a count
    /// that grows when the person loads a page there, such as after signing in.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn work_site_loads(
        &self,
        profile: zephium_core::ids::ProfileId,
        site: String,
    ) -> std::sync::mpsc::Receiver<u64> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.run(move || {
            host::try_with(move |engine| {
                let _ = reply.send(engine.work_site_loads(profile, &site));
            });
        });
        answer
    }

    /// Keep the native view and its accessibility tree in window points.
    #[cfg(target_os = "macos")]
    pub fn surface_scale(&self, id: ItemId, scale: f64) -> NativeDispatch {
        if !scale.is_finite() || scale <= 0. || scale > 16. {
            return NativeDispatch::Rejected;
        }
        self.run_for_active_item(id, move |host| host.surface_scale(id, scale))
    }

    /// Add one document rule to the local check profile before its next load.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn check_block_loopback(&self, tab: ItemId, address: &str) -> NativeDispatch {
        let Ok(url) = url::Url::parse(address) else {
            return NativeDispatch::Rejected;
        };
        if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
            return NativeDispatch::Rejected;
        }
        self.run_for_active_item(tab, move |host| host.check_block_loopback(tab, url.into()))
    }

    /// Send Escape to the owned popup, or query whether it is still shown.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn check_popup_escape(
        &self,
        runtime: zephium_core::extensions::ExtensionRuntimeInstance,
        tab: ItemId,
        press: bool,
        done: impl FnOnce(Option<bool>) + Send + 'static,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| done(host.check_popup_escape(runtime, tab, press)),
        );
    }

    /// The check reads back the transient extension view separately from the page.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn capture_check_popup(
        &self,
        runtime: zephium_core::extensions::ExtensionRuntimeInstance,
        tab: ItemId,
        done: TabPreviewCompletion,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.check_popup(runtime, tab, done),
        );
    }

    /// All a page shows, as sharp as its window.
    pub fn capture_screen_page(&self, target: TabPreviewTarget, done: TabPreviewCompletion) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.page_picture(target, true, done),
        );
    }

    /// A picture of what a page shows now, as sharp as its window.
    #[cfg(target_os = "macos")]
    pub fn still(&self, id: ItemId, done: Box<dyn FnOnce(Option<Still>) + Send>) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.still(id, done),
        );
    }

    /// Calls `done` once a page shows everything asked of it before this.
    #[cfg(target_os = "macos")]
    pub fn after_presented(&self, id: ItemId, done: Box<dyn FnOnce() + Send>) {
        self.answer_on_host(
            done,
            |done| done(),
            move |host, done| host.after_presented(id, done),
        );
    }

    /// Read the committed document only, in page coordinates.
    pub fn read_position(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(Option<zephium_core::product::PagePosition>) + Send>,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.read_position(target, done),
        );
    }

    fn queue_view(
        &self,
        id: ItemId,
        partition: Partition,
        create: impl FnOnce(&mut host::EngineHost, Arc<AtomicBool>) + Send + 'static,
    ) -> bool {
        let profile = partition.profile();
        let Some(active) = lock_retirement_gate(&self.retirement).reserve_item(id, profile) else {
            return false;
        };
        let queued_sink = self.sink.clone();
        let queued_retirement = self.retirement.clone();
        let queued_active = active.clone();
        let dispatched = self.run(move || {
            if !lock_retirement_gate(&queued_retirement).allows_reserved_item(
                id,
                profile,
                &queued_active,
            ) {
                return;
            }
            let failure_token = queued_active.clone();
            if !host::try_with(move |h| create(h, queued_active)) {
                queued_sink(EngineEventIngress::for_item(
                    EngineEvent::ViewCreationFailed { id },
                    failure_token,
                ));
            }
        });
        if !dispatched {
            lock_retirement_gate(&self.retirement).forget_item_if_token(id, &active);
        }
        dispatched
    }

    fn run(&self, f: impl FnOnce() + Send + 'static) -> bool {
        (self.dispatch)(Box::new(f))
    }

    /// Fingerprint of a refused main-frame certificate, if still available.
    pub fn refused_leaf(
        &self,
        item: ItemId,
        origin: zephium_core::permissions::PageOrigin,
        done: Box<dyn FnOnce(Option<[u8; 32]>) + Send>,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| done(host.refused_leaf(item, &origin)),
        );
    }

    /// Current resident views only. An unavailable or ambiguous count stays unknown.
    pub fn blocked_on_site(
        &self,
        profile: zephium_core::ids::ProfileId,
        site: zephium_core::blocker::BlockerSite,
        done: Box<dyn FnOnce(Option<u64>) + Send>,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| done(host.blocked_on_site(profile, &site)),
        );
    }

    /// Runs `f` on the host with `done`, or answers with `refused` when the
    /// host cannot take it, so a caller is never left waiting.
    fn answer_on_host<D: Send + 'static>(
        &self,
        done: D,
        refused: fn(D),
        f: impl FnOnce(&mut host::EngineHost, D) + Send + 'static,
    ) {
        let slot = Arc::new(Mutex::new(Some(done)));
        let take = |slot: &Arc<Mutex<Option<D>>>| slot.lock().ok().and_then(|mut done| done.take());
        let queued_slot = slot.clone();
        let queued = self.run(move || {
            let inner = queued_slot.clone();
            let admitted = host::try_with(move |host| {
                if let Some(done) = take(&inner) {
                    f(host, done);
                }
            });
            if !admitted && let Some(done) = take(&queued_slot) {
                refused(done);
            }
        });
        if !queued && let Some(done) = take(&slot) {
            refused(done);
        }
    }

    #[cfg(target_os = "macos")]
    pub fn saved_notice_permission(
        &self,
        id: ItemId,
        navigation: NavigationPresentationId,
        origin: zephium_core::permissions::PageOrigin,
        allow: bool,
    ) {
        let _ = self.run_for_active_item(id, move |host| {
            host.saved_notice_permission(id, navigation, origin, allow)
        });
    }

    #[cfg(any(target_os = "macos", windows))]
    pub fn answer_notice(&self, id: ItemId, serial: u64, click: bool) {
        let _ = self.run_for_active_item(id, move |host| host.answer_notice(id, serial, click));
    }

    fn run_for_active_item(
        &self,
        id: ItemId,
        f: impl FnOnce(&mut host::EngineHost) + Send + 'static,
    ) -> NativeDispatch {
        self.run_for_active_item_with_token(id, move |host, _| f(host))
    }

    fn run_for_active_item_with_token(
        &self,
        id: ItemId,
        f: impl FnOnce(&mut host::EngineHost, Arc<AtomicBool>) + Send + 'static,
    ) -> NativeDispatch {
        let Some(active) = lock_retirement_gate(&self.retirement).active_item(id) else {
            return NativeDispatch::Rejected;
        };
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        NativeDispatch::from_scheduled(self.run(move || {
            if lock_retirement_gate(&queued_retirement).allows_item_token(id, &active) {
                let host_active = active.clone();
                let admitted = host::try_with(move |host| {
                    if host_active.load(Ordering::Acquire) {
                        f(host, host_active);
                    }
                });
                if !admitted
                    && lock_retirement_gate(&queued_retirement).allows_item_token(id, &active)
                {
                    fail_native_host_admission(
                        &queued_delivery,
                        &queued_retirement,
                        &queued_fatal,
                        "active-item task was not admitted by the engine host",
                    );
                }
            }
        }))
    }
}

/// Asks the system who is at the computer, in its own window. `why` ends its
/// sentence, such as "show a password". Never call it without a press.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn check_person(
    why: &'static str,
    done: impl FnOnce(bool) + Send + 'static,
) -> Result<(), String> {
    platform::imp::person::check(why, done)
}

/// Whether Zephium can fill a site's own sign-in form.
pub const SIGN_IN_FORMS: bool = cfg!(any(target_os = "macos", windows));

/// The person's kept passwords, on the pages of profiles that keep them.
impl WebviewEngine {
    /// Only the original Windows store bound by migration can be cleared.
    #[cfg(windows)]
    pub fn clear_previous_passwords(
        &self,
        partition: Partition,
        done: zephium_core::browsing_data::EngineDataCompletion,
    ) {
        let gate = self.retirement.clone();
        let _ = self.run(move || {
            if lock_retirement_gate(&gate).profile_is_active(partition.profile()) {
                let _ = host::try_with(move |host| host.clear_previous_passwords(partition, done));
            }
        });
    }

    /// Pages of `profile` made from now on can be filled in, and say when a
    /// sign-in was sent while `offers` is on. A private window never asks.
    pub fn keep_sign_ins(&self, profile: ProfileId, offers: bool) {
        #[cfg(any(target_os = "macos", windows))]
        {
            let retirement = self.retirement.clone();
            let _ = self.run(move || {
                if lock_retirement_gate(&retirement).profile_is_active(profile) {
                    platform::sign_in::set_keeping(profile, offers);
                }
            });
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = (profile, offers);
    }

    /// Fills in the form the page shows now. `done` says whether there was one.
    pub fn fill_sign_in(
        &self,
        id: ItemId,
        document: NavigationPresentationId,
        sign_in: zephium_core::sign_in::SignIn,
        done: impl Fn(bool) + Send + 'static,
    ) -> NativeDispatch {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.run_for_active_item(id, move |h| h.fill_sign_in(id, document, &sign_in, done))
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (id, document, sign_in, done);
            NativeDispatch::Unsupported
        }
    }

    /// Whether the page still asks for a password.
    pub fn sign_in_stays(
        &self,
        id: ItemId,
        done: impl Fn(bool) + Send + 'static,
    ) -> NativeDispatch {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.run_for_active_item(id, move |h| h.sign_in_stays(id, done))
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (id, done);
            NativeDispatch::Unsupported
        }
    }
}

/// Whether a tab can be muted on this system: WebView2 always, WebKit when
/// it has the page-mute SPI.
pub fn page_mute_supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        platform::macos::audio::mute_supported()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

impl WebviewEngine {
    /// A canvas placement may be replaced before its native layout runs.
    pub fn set_page_dormancy(&self, mut ids: Vec<ItemId>, placed: Vec<ItemId>, request: u64) {
        let hidden = ids.len();
        ids.extend(placed);
        // `set_dormant` replaces the host's desired set. Once any profile is
        // retired, even an empty or filtered replacement could resume one of
        // its surviving controllers after a teardown failure, so suppress the
        // global transition for the rest of this engine process.
        let gate = lock_retirement_gate(&self.retirement);
        let Some(item_tokens) = (!gate.has_retired_profiles())
            .then(|| gate.active_item_tokens(&ids))
            .flatten()
        else {
            return;
        };
        drop(gate);
        let queued_retirement = self.retirement.clone();
        self.run(move || {
            let gate = lock_retirement_gate(&queued_retirement);
            if !gate.has_retired_profiles() && gate.allows_item_tokens(&item_tokens) {
                drop(gate);
                // The shell continually recomputes this desired resource
                // state; losing one sample cannot authorize or acknowledge a
                // user mutation and the next maintenance pass retries it.
                host::best_effort_with(move |h| {
                    if item_tokens
                        .iter()
                        .all(|(_, token)| token.load(Ordering::Acquire))
                    {
                        let placed = ids.split_off(hidden);
                        #[cfg(windows)]
                        h.keep_placed_asleep(&mut ids, placed);
                        #[cfg(not(windows))]
                        drop(placed);
                        h.set_dormant(ids, request);
                    }
                });
            }
        });
    }
}

impl Engine for WebviewEngine {
    fn read_page_frame(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(zephium_core::ports::engine::PageFrameRead) + Send>,
    ) {
        self.answer_on_host(
            done,
            |done| done(Default::default()),
            move |host, done| host.read_page_frame(target, done),
        );
    }

    fn restore_map_scroll(
        &self,
        id: ItemId,
        url: String,
        navigation: NavigationPresentationId,
        scroll: i32,
    ) {
        self.run(move || {
            let _ =
                host::try_with(move |host| host.restore_map_scroll(id, &url, navigation, scroll));
        });
    }
    fn capture_tab_preview(&self, target: TabPreviewTarget, done: TabPreviewCompletion) {
        let (window, id, timing) = (target.window, target.id, target.timing);
        let request = TabPreviewRequest::schedule(target, done, &self.tab_preview);
        let updates = self.layout_updates.clone();
        self.answer_on_host(
            request,
            |request| request.refuse(),
            move |host, request| {
                if timing != TabPreviewTiming::AfterLayout
                    || !defer_preview_to_placement(&updates, window, id, &request)
                {
                    request.capture(host);
                }
            },
        );
    }

    fn set_focus_gate(&self, gate: Option<zephium_core::time::FocusGate>) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_focus_gate(gate));
        });
    }
    fn set_media_suspended(&self, id: ItemId, suspended: bool) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_media_suspended(id, suspended));
        });
    }
    fn set_blocker_statistics(
        &self,
        profile: ProfileId,
        counter: zephium_core::blocker::BlockedLoadCounter,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_blocker_statistics(profile, counter));
        });
    }
    fn collect_blocker_statistics(
        &self,
        profile: ProfileId,
        reset: bool,
        done: Box<dyn FnOnce() + Send>,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| {
                host.collect_blocker_statistics(profile, reset);
                done();
            });
        });
    }

    fn validate_content_rules(
        &self,
        rules: Arc<ContentRules>,
        completion: zephium_core::ports::engine::ContentRuleValidationCompletion,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.validate_content_rules(rules, completion));
        });
    }

    fn element_picker(
        &self,
        profile: ProfileId,
        id: ItemId,
        site: zephium_core::blocker::BlockerSite,
        request: zephium_core::blocker::ElementPickerRequest,
        completion: zephium_core::blocker::ElementPickerCompletion,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| {
                host.element_picker(profile, id, site, request, completion)
            });
        });
    }

    fn set_blocker_site_preferences(
        &self,
        profile: ProfileId,
        preferences: Arc<zephium_core::blocker::PreparedBlockerSites>,
        completion: zephium_core::ports::engine::BlockerSiteCompletion,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| {
                let applied = host.set_blocker_site_preferences(profile, preferences);
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                if applied {
                    return host.finish_site_change(profile, completion);
                }
                completion.finish(applied)
            });
        });
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn prepare_profile(&self, partition: Partition) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.prepare_profile(partition));
        });
    }
    fn set_popup_sites(
        &self,
        profile: ProfileId,
        origins: Vec<zephium_core::permissions::PageOrigin>,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_popup_sites(profile, origins));
        });
    }
    // Only these platforms hold downloads; elsewhere the trait's default
    // keeps nothing.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn set_download_sites(
        &self,
        profile: ProfileId,
        sites: Vec<(zephium_core::permissions::PageOrigin, bool)>,
    ) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_download_sites(profile, sites));
        });
    }
    fn site_permissions(
        &self,
        profile: ProfileId,
        done: zephium_core::permissions::SitePermissionsDone,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.site_permissions(profile, done),
        );
    }
    fn site_permission_snapshot(
        &self,
        profile: ProfileId,
        done: zephium_core::permissions::SitePermissionsDone,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| host.site_permission_snapshot(profile, done),
        );
    }
    fn set_site_permission(
        &self,
        profile: ProfileId,
        origin: zephium_core::permissions::PageOrigin,
        kind: zephium_core::permissions::SitePermissionKind,
        decision: Option<zephium_core::permissions::RememberedPagePermission>,
        done: zephium_core::permissions::SitePermissionSetDone,
    ) {
        self.answer_on_host(
            done,
            |done| done(false),
            move |host, done| host.set_site_permission(profile, origin, kind, decision, done),
        );
    }
    fn set_page_style(&self, profile: ProfileId, site: String, css: Arc<str>) {
        let _ = self.run(move || {
            let _ = host::try_with(move |host| host.set_page_style(profile, site, css));
        });
    }
    fn browsing_data_call(
        &self,
        partition: Partition,
        call: zephium_core::browsing_data::EngineDataCall,
        completion: zephium_core::browsing_data::EngineDataCompletion,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if !lock_retirement_gate(&self.retirement).profile_is_active(partition.profile()) {
                completion.finish(zephium_core::browsing_data::EngineDataReply::Failed(
                    zephium_core::browsing_data::EngineDataFailure::Unavailable,
                ));
                return;
            }
            // A refused or torn-down dispatch drops the completion, which
            // answers `Unavailable` instead of leaving the caller waiting.
            let _ = self.run(move || {
                let _ = host::try_with(move |host| {
                    host.browsing_data_call(partition, call, completion)
                });
            });
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (partition, call);
            completion.finish(zephium_core::browsing_data::EngineDataReply::Failed(
                zephium_core::browsing_data::EngineDataFailure::Unsupported,
            ));
        }
    }
    fn download_call(
        &self,
        partition: Partition,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run(move || {
                host::try_with(move |host| {
                    if let Some(downloads) = &host.downloads {
                        downloads.call(partition, call, done);
                    } else {
                        done.finish(zephium_core::downloads::DownloadResponse::Error {
                            error: zephium_core::downloads::DownloadError::Unavailable,
                        });
                    }
                });
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (partition, call);
            done.finish(zephium_core::downloads::DownloadResponse::Error {
                error: zephium_core::downloads::DownloadError::Unsupported,
            });
            true
        }
    }

    fn runtime_restart_required(&self) -> bool {
        lock_retirement_gate(&self.retirement).runtime_restart_required
    }

    fn runtime_security_advisories(&self) -> RuntimeSecurityAdvisories {
        self.runtime_security_advisories
    }

    fn create_view(&self, id: ItemId, partition: Partition, url: &str, bounds: Rect) -> bool {
        self.create_view_with_cover(id, partition, url, bounds, None)
    }

    fn create_view_with_cover(
        &self,
        id: ItemId,
        partition: Partition,
        url: &str,
        bounds: Rect,
        cover: Option<zephium_core::ports::engine::TabRestoreCover>,
    ) -> bool {
        let url = url.to_owned();
        self.queue_view(id, partition, move |h, active| {
            h.create_view(id, partition, &url, bounds, active.clone());
            h.install_restore_cover(id, &active, cover);
        })
    }

    fn navigate(&self, id: ItemId, url: &str, request: NavigationRequestId) -> bool {
        let Some(active) = lock_retirement_gate(&self.retirement).active_item(id) else {
            return false;
        };
        let url = url.to_owned();
        let queued_sink = self.sink.clone();
        let queued_retirement = self.retirement.clone();
        self.run(move || {
            if !lock_retirement_gate(&queued_retirement).allows_item_token(id, &active) {
                return;
            }
            let failure_token = active.clone();
            let host_token = active.clone();
            if !host::try_with(move |h| h.navigate(id, &url, request, host_token)) {
                queued_sink(EngineEventIngress::for_item(
                    EngineEvent::NavigationFailed { id, request },
                    failure_token,
                ));
            }
        })
    }

    fn present_navigation(
        &self,
        id: ItemId,
        navigation: NavigationPresentationId,
    ) -> NativeDispatch {
        self.run_for_active_item(id, move |host| host.present_navigation(id, navigation))
    }

    fn warm_spare(&self, partition: Partition) {
        let profile = partition.profile();
        if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
            return;
        }
        let queued_retirement = self.retirement.clone();
        self.run(move || {
            if lock_retirement_gate(&queued_retirement).profile_is_active(profile) {
                // A spare is only a latency optimization; a later load can
                // construct its own view if this bounded admission is lost.
                host::best_effort_with(move |h| h.ensure_spare(partition));
            }
        });
    }

    fn sample_page_memory(&self, ids: Vec<ItemId>) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.run(move || {
            host::best_effort_with(move |host| host.sample_page_memory(ids));
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = ids;
    }

    fn set_memory_pressure(&self, pressure: zephium_core::ports::engine::MemoryPressure) {
        self.run(move || {
            host::best_effort_with(move |host| host.set_memory_pressure(pressure));
        });
    }

    fn release_spare(&self) {
        self.run(|| host::best_effort_with(|host| host.release_spare()));
    }

    fn set_dormant(&self, ids: Vec<ItemId>, request: u64) {
        self.set_page_dormancy(ids, Vec::new(), request);
    }

    fn set_extension_browser_surface(&self, surface: ExtensionBrowserSurface) -> NativeDispatch {
        let profile = surface.profile();
        if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
            return NativeDispatch::Rejected;
        }
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        NativeDispatch::from_scheduled(self.run(move || {
            if !lock_retirement_gate(&queued_retirement).profile_is_active(profile) {
                return;
            }
            let application_retirement = queued_retirement.clone();
            let application_delivery = queued_delivery.clone();
            let application_fatal = queued_fatal.clone();
            let admitted = host::try_with(move |host| {
                if !host.set_extension_browser_surface(surface) {
                    fail_native_host_admission(
                        &application_delivery,
                        &application_retirement,
                        &application_fatal,
                        "extension browser surface failed native application",
                    );
                }
            });
            if !admitted && lock_retirement_gate(&queued_retirement).profile_is_active(profile) {
                fail_native_host_admission(
                    &queued_delivery,
                    &queued_retirement,
                    &queued_fatal,
                    "extension browser surface was not admitted by the engine host",
                );
            }
        }))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn load_web_extension(
        &self,
        profile: ProfileId,
        load: zephium_core::ports::engine::WebExtensionLoad,
    ) -> NativeDispatch {
        if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
            return NativeDispatch::Rejected;
        }
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| host.load_web_extension(profile, load));
        }))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn unload_web_extension(
        &self,
        profile: ProfileId,
        install: zephium_core::ids::ExtensionInstallId,
    ) -> NativeDispatch {
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| host.unload_web_extension(profile, install));
        }))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn answer_web_extension_access(
        &self,
        profile: ProfileId,
        request: u64,
        allowed: bool,
    ) -> NativeDispatch {
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| {
                host.answer_web_extension_access(profile, request, allowed)
            });
        }))
    }

    #[cfg(target_os = "macos")]
    fn answer_web_extension_data(
        &self,
        profile: ProfileId,
        request: u64,
        reply: zephium_core::extension_data::ExtensionDataReply,
    ) -> NativeDispatch {
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| {
                host.answer_web_extension_data(profile, request, reply)
            });
        }))
    }

    #[cfg(target_os = "macos")]
    fn web_extension_data_changed(
        &self,
        profile: ProfileId,
        change: zephium_core::extension_data::ExtensionDataChange,
    ) -> NativeDispatch {
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| host.web_extension_data_changed(profile, change));
        }))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn remove_web_extension(
        &self,
        profile: ProfileId,
        load: zephium_core::ports::engine::WebExtensionLoad,
    ) -> NativeDispatch {
        NativeDispatch::from_scheduled(self.run(move || {
            host::best_effort_with(move |host| host.remove_web_extension(profile, load));
        }))
    }

    fn request_extension_actions(
        &self,
        profile: ProfileId,
        tab: ItemId,
        surface_generation: ExtensionBrowserSurfaceGeneration,
    ) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
                return NativeDispatch::Rejected;
            }
            let queued_retirement = self.retirement.clone();
            let sink = self.sink.clone();
            NativeDispatch::from_scheduled(self.run(move || {
                if !lock_retirement_gate(&queued_retirement).profile_is_active(profile) {
                    return;
                }
                let application_sink = sink.clone();
                let admitted = host::try_with(move |host| {
                    let settlement =
                        host.extension_actions_snapshot(profile, tab, surface_generation);
                    application_sink(EngineEventIngress::global(
                        EngineEvent::ExtensionActionsSnapshotSettled {
                            profile,
                            tab,
                            surface_generation,
                            settlement,
                        },
                    ));
                });
                if !admitted && lock_retirement_gate(&queued_retirement).profile_is_active(profile)
                {
                    sink(EngineEventIngress::global(
                        EngineEvent::ExtensionActionsSnapshotSettled {
                            profile,
                            tab,
                            surface_generation,
                            settlement: ExtensionActionSnapshotSettlement::Rejected(
                                ExtensionActionRejection::NativeAdmissionFailed,
                            ),
                        },
                    ));
                }
            }))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (profile, tab, surface_generation);
            NativeDispatch::Unsupported
        }
    }

    fn invoke_extension_action(&self, request: ExtensionActionRequest) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let profile = request.runtime().profile();
            if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
                return NativeDispatch::Rejected;
            }
            let queued_retirement = self.retirement.clone();
            let sink = self.sink.clone();
            NativeDispatch::from_scheduled(self.run(move || {
                if !lock_retirement_gate(&queued_retirement).profile_is_active(profile) {
                    return;
                }
                let request_id = request.id();
                let application_sink = sink.clone();
                let admitted = host::try_with(move |host| {
                    let settlement = host.invoke_extension_action(request);
                    application_sink(EngineEventIngress::global(
                        EngineEvent::ExtensionActionSettled {
                            profile,
                            request: request_id,
                            settlement,
                        },
                    ));
                });
                if !admitted && lock_retirement_gate(&queued_retirement).profile_is_active(profile)
                {
                    sink(EngineEventIngress::global(
                        EngineEvent::ExtensionActionSettled {
                            profile,
                            request: request_id,
                            settlement: ExtensionActionSettlement::Rejected(
                                ExtensionActionRejection::NativeAdmissionFailed,
                            ),
                        },
                    ));
                }
            }))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = request;
            NativeDispatch::Unsupported
        }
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
        #[cfg(target_os = "macos")]
        {
            NativeDispatch::from_scheduled(self.run(move || {
                let _ = host::with_extension_browser_request_terminal(move |host| {
                    let _ = host.settle_extension_browser_request(
                        profile,
                        request,
                        settlement,
                        first_url_after_reply,
                    );
                });
            }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (profile, request, settlement, first_url_after_reply);
            NativeDispatch::Unsupported
        }
    }

    fn settle_page_permission_request(
        &self,
        profile: ProfileId,
        item: ItemId,
        request: PagePermissionRequestId,
        settlement: PagePermissionRequestSettlement,
    ) -> NativeDispatch {
        #[cfg(target_os = "macos")]
        {
            // Terminal cleanup stays admissible after item/profile retirement.
            // The host still requires the exact retained tuple and view
            // generation before an Allow can reach WebKit.
            NativeDispatch::from_scheduled(self.run(move || {
                let _ = host::with_page_permission_terminal(move |host| {
                    let _ = host.settle_page_permission_request(profile, item, request, settlement);
                });
            }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (profile, item, request, settlement);
            NativeDispatch::Unsupported
        }
    }

    fn allow_blocked_navigation(&self, item: ItemId, url: String) -> NativeDispatch {
        self.run_for_active_item(item, move |host| host.allow_blocked_navigation(item, &url))
    }

    fn allow_certificate_exception(&self, item: ItemId, url: String) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(item, move |host| {
                host.allow_certificate_exception(item, &url)
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (item, url);
            NativeDispatch::Unsupported
        }
    }

    fn end_unresponsive_page(&self, item: ItemId) -> NativeDispatch {
        self.run_for_active_item(item, move |host| host.end_unresponsive_page(item))
    }

    fn answer_http_auth(
        &self,
        item: ItemId,
        request: u32,
        credentials: Option<zephium_core::http_auth::HttpCredentials>,
    ) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // A retiring view cancels its own native request as it drops.
            self.run_for_active_item(item, move |host| {
                host.answer_http_auth(item, request, credentials)
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (item, request, credentials);
            NativeDispatch::Unsupported
        }
    }

    fn answer_download_permission(
        &self,
        item: ItemId,
        request: u32,
        answer: zephium_core::permissions::DownloadAnswer,
    ) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(item, move |host| {
                host.answer_download_permission(item, request, answer)
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (item, request, answer);
            NativeDispatch::Unsupported
        }
    }

    fn fullscreen_presentation(&self) -> zephium_core::ports::engine::FullscreenPresentation {
        if cfg!(target_os = "windows") {
            zephium_core::ports::engine::FullscreenPresentation::FillHostWindow
        } else {
            zephium_core::ports::engine::FullscreenPresentation::OwnWindow
        }
    }

    fn automatic_pip(&self, id: ItemId, background: bool) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(id, move |host| host.automatic_pip(id, background))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (id, background);
            NativeDispatch::Unsupported
        }
    }

    fn cancel_automatic_pip(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run(|| {
            let _ = host::try_with(|host| host.cancel_automatic_pip());
        });
    }

    fn exit_fullscreen(&self, id: ItemId) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(id, move |host| host.exit_fullscreen(id))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = id;
            NativeDispatch::Unsupported
        }
    }

    fn mute_capture(
        &self,
        id: ItemId,
        navigation: zephium_core::ports::engine::NavigationPresentationId,
        device: zephium_core::ports::engine::CaptureDevice,
        muted: bool,
    ) -> NativeDispatch {
        self.run_for_active_item(id, move |host| {
            host.control_capture(id, navigation, Some((device, muted)))
        })
    }
    fn stop_media_capture(
        &self,
        id: ItemId,
        navigation: zephium_core::ports::engine::NavigationPresentationId,
    ) -> NativeDispatch {
        self.run_for_active_item(id, move |host| host.control_capture(id, navigation, None))
    }

    fn reload(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.reload(id))
    }

    fn hard_reload(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.hard_reload(id))
    }

    fn stop(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.stop(id))
    }

    fn go_back(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.go_back(id))
    }

    fn go_forward(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.go_forward(id))
    }

    fn history_entries(&self, id: ItemId, request: HistoryRequestId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.history_entries(id, request))
    }

    fn go_to_history_entry(&self, id: ItemId, offset: i32, url: &str) -> NativeDispatch {
        let url = url.to_owned();
        self.run_for_active_item(id, move |h| h.go_to_history_entry(id, offset, &url))
    }

    fn close(&self, id: ItemId) -> NativeDispatch {
        // The lifecycle write is the public close linearization point. It
        // deactivates the old native generation and suppresses its queued
        // callbacks before close returns to the shell.
        if mutate_lifecycle_gate(&self.event_delivery, &self.retirement, |gate| {
            gate.begin_close(id)
        })
        .is_none()
        {
            seal_lifecycle_gate_terminally(&self.event_delivery, &self.retirement);
            (self.fatal_security_failure)(
                "caller sink synchronously re-entered close during event delivery",
            );
            return NativeDispatch::Rejected;
        }

        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        let dispatched = self.run(move || {
            let close_retirement = queued_retirement.clone();
            if !host::try_with_close(id, move |h| {
                h.close(id);
                // The old token was revoked synchronously at `begin_close`,
                // so releasing the same-id reuse guard needs no delivery
                // transition and cannot deadlock through sink reentry.
                lock_retirement_gate(&close_retirement).finish_close(id);
            }) {
                if mutate_lifecycle_gate(&queued_delivery, &queued_retirement, |gate| {
                    gate.seal_all_profiles()
                })
                .is_none()
                {
                    seal_lifecycle_gate_terminally(&queued_delivery, &queued_retirement);
                }
                queued_fatal("native close was not admitted by the engine host");
            }
        });
        if !dispatched {
            if mutate_lifecycle_gate(&self.event_delivery, &self.retirement, |gate| {
                gate.seal_all_profiles()
            })
            .is_none()
            {
                seal_lifecycle_gate_terminally(&self.event_delivery, &self.retirement);
            }
            (self.fatal_security_failure)("native close was not admitted by the main event loop");
        }
        NativeDispatch::from_scheduled(dispatched)
    }

    fn set_content(
        &self,
        window: WindowId,
        tree: Option<Pane>,
        region: Option<Rect>,
        active: Option<ItemId>,
    ) -> NativeDispatch {
        // Hiding content is cleanup and remains available. Any operation that
        // could show views must prove every leaf is a currently active item.
        let visible_ids = if region.is_some() {
            tree.as_ref().map(Pane::tabs).unwrap_or_default()
        } else {
            Vec::new()
        };
        let active = active.filter(|id| visible_ids.contains(id));
        let (item_tokens, already_terminal) = {
            let retirement = lock_retirement_gate(&self.retirement);
            (
                retirement.active_item_tokens(&visible_ids),
                retirement.retire_all_profiles,
            )
        };
        // A leaf can go inactive between the engine retiring it (a renderer
        // crash, a failed creation) and the shell reading that event: two
        // split panes sharing a crashed process do exactly this. Showing
        // nothing for this layout is enough; the shell lays out again when it
        // handles the event. It is never a reason to end the browser.
        let Some(item_tokens) = item_tokens else {
            if !already_terminal {
                eprintln!("engine: content layout named a view that already ended; skipped");
            }
            return NativeDispatch::Rejected;
        };
        let update = PendingLayout {
            window,
            tree,
            region,
            active,
            item_tokens,
            tab_preview: self.tab_preview.clone(),
            preview_after: None,
            focus: None,
        };
        match self
            .layout_updates
            .submit_with(window, update, carry_layout_work)
        {
            layout_queue::Submit::Coalesced => NativeDispatch::Scheduled,
            layout_queue::Submit::Full => {
                self.layout_updates.reject_scheduled();
                fail_native_host_admission(
                    &self.event_delivery,
                    &self.retirement,
                    &self.fatal_security_failure,
                    "content layout window registry exceeded its native bound",
                );
                NativeDispatch::Rejected
            }
            layout_queue::Submit::Schedule => {
                let scheduled = dispatch_layout_turn(
                    self.dispatch.clone(),
                    self.layout_updates.clone(),
                    self.stage_motion.clone(),
                    self.retirement.clone(),
                    self.event_delivery.clone(),
                    self.fatal_security_failure.clone(),
                );
                if !scheduled {
                    self.layout_updates.reject_scheduled();
                    fail_native_host_admission(
                        &self.event_delivery,
                        &self.retirement,
                        &self.fatal_security_failure,
                        "content layout was rejected by the main event loop",
                    );
                }
                NativeDispatch::from_scheduled(scheduled)
            }
        }
    }

    fn hosts_mini_windows(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "windows"))
    }

    fn focus_page(&self, id: ItemId) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            // A layout still waiting to place the page carries the focus, so
            // the page takes the keyboard only once it is in its window.
            if self.layout_updates.amend(|layout| {
                let places = layout.region.is_some()
                    && layout
                        .tree
                        .as_ref()
                        .is_some_and(|tree| tree.tabs().contains(&id));
                if places {
                    layout.focus = Some(id);
                }
                places
            }) {
                return NativeDispatch::Scheduled;
            }
            NativeDispatch::from_scheduled(self.run(move || {
                let _ = host::try_with(move |host| {
                    if !host.focus_page(id) {
                        eprintln!("engine: a page was in no window to take the keyboard");
                    }
                });
            }))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = id;
            NativeDispatch::Unsupported
        }
    }

    fn release_window(&self, window: WindowId) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.stage_motion
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&window);
            self.layout_updates.forget(window);
            NativeDispatch::from_scheduled(self.run(move || {
                // Refused only once the host is sealed or gone, when every
                // native window and page is being torn down with it.
                if !host::try_with_window_release(move |host| host.release_window(window)) {
                    eprintln!("engine: window {window} released after the host stopped");
                }
            }))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = window;
            NativeDispatch::Unsupported
        }
    }

    fn hint_stage_motion(&self, window: WindowId, motion: StageMotion) -> NativeDispatch {
        self.stage_motion
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(window, motion);
        NativeDispatch::Scheduled
    }

    fn set_drop_indicator(
        &self,
        window: WindowId,
        preview: Option<zephium_core::ports::engine::DropPreview>,
    ) -> NativeDispatch {
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        NativeDispatch::from_scheduled(self.run(move || {
            if !host::try_with(move |h| h.set_drop_indicator(window, preview)) {
                fail_native_host_admission(
                    &queued_delivery,
                    &queued_retirement,
                    &queued_fatal,
                    "drop-indicator update was not admitted by the engine host",
                );
            }
        }))
    }

    fn set_resize_guide(&self, window: WindowId, zone: Option<Rect>) -> NativeDispatch {
        #[cfg(target_os = "windows")]
        {
            let queued_retirement = self.retirement.clone();
            let queued_delivery = self.event_delivery.clone();
            let queued_fatal = self.fatal_security_failure.clone();
            NativeDispatch::from_scheduled(self.run(move || {
                if !host::try_with(move |host| host.set_resize_guide(window, zone)) {
                    fail_native_host_admission(
                        &queued_delivery,
                        &queued_retirement,
                        &queued_fatal,
                        "resize-guide update was not admitted by the engine host",
                    );
                }
            }))
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (window, zone);
            NativeDispatch::Unsupported
        }
    }

    fn zoom(&self, id: ItemId, scale: f64, request: ZoomRequestId) -> NativeDispatch {
        if !valid_page_zoom(scale) {
            return NativeDispatch::Rejected;
        }
        self.run_for_active_item(id, move |h| h.zoom(id, scale, request))
    }

    fn set_muted(&self, id: ItemId, muted: bool) -> NativeDispatch {
        if !page_mute_supported() {
            return NativeDispatch::Unsupported;
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(id, move |h| h.set_muted(id, muted))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (id, muted);
            NativeDispatch::Unsupported
        }
    }

    fn can_mute(&self) -> bool {
        page_mute_supported()
    }

    fn watch_media(&self, id: ItemId) -> NativeDispatch {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(id, move |h| h.watch_media(id))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = id;
            NativeDispatch::Unsupported
        }
    }

    fn media_action(
        &self,
        id: ItemId,
        action: zephium_core::ports::engine::MediaAction,
    ) -> NativeDispatch {
        if matches!(action, zephium_core::ports::engine::MediaAction::Seek(seconds) if !seconds.is_finite() || seconds < 0.0)
        {
            return NativeDispatch::Rejected;
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.run_for_active_item(id, move |h| h.media_action(id, action))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = id;
            NativeDispatch::Unsupported
        }
    }

    fn find(
        &self,
        id: ItemId,
        request: Option<zephium_core::ports::engine::FindRequest>,
    ) -> NativeDispatch {
        if request.as_ref().is_some_and(|request| {
            request.query.is_empty()
                || request.query.len() > zephium_core::ports::engine::MAX_FIND_QUERY_BYTES
        }) {
            return NativeDispatch::Rejected;
        }
        self.run_for_active_item(id, move |h| h.find(id, request))
    }

    fn capture(&self, _id: ItemId) -> NativeDispatch {
        NativeDispatch::Unsupported
    }

    fn show_store_button(&self, id: ItemId, button: zephium_core::ports::engine::StoreButton) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.run_for_active_item(id, move |h| h.show_store_button(id, button));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (id, button);
    }

    fn extract_html(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.extract_html(id))
    }

    fn read_document(&self, id: ItemId, read: DocumentReadId) -> NativeDispatch {
        self.run_for_active_item_with_token(id, move |h, token| h.read_document(id, read, token, 0))
    }

    fn save_page(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.save_page(id))
    }

    #[cfg(target_os = "macos")]
    fn autofill_password(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.autofill_password(id))
    }

    #[cfg(target_os = "macos")]
    fn upgrades_https_natively(&self) -> bool {
        // WebKit names the policy human tabs set from macOS 15.2.
        static NATIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *NATIVE.get_or_init(|| {
            objc2::runtime::AnyClass::get(c"WKWebpagePreferences").is_some_and(|class| {
                class
                    .instance_method(objc2::sel!(setPreferredHTTPSNavigationPolicy:))
                    .is_some()
            })
        })
    }

    #[cfg(target_os = "macos")]
    fn autofill_insecure_password(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.autofill_insecure_password(id))
    }

    fn discover_favicon(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.discover_favicon(id))
    }

    fn rasterize_favicon(&self, id: ItemId, url: &str) -> NativeDispatch {
        if url.len() > zephium_core::icon::MAX_CANDIDATE_URL_BYTES {
            return NativeDispatch::Rejected;
        }
        let url = url.to_owned();
        self.run_for_active_item(id, move |h| h.rasterize_favicon(id, url))
    }

    fn native_favicons(&self) -> bool {
        cfg!(target_os = "windows")
    }

    fn probe_discard_safety(&self, id: ItemId, probe: DiscardProbeId) -> bool {
        let Some(active) = lock_retirement_gate(&self.retirement).active_item(id) else {
            return false;
        };
        let queued_retirement = self.retirement.clone();
        self.run(move || {
            if lock_retirement_gate(&queued_retirement).allows_item_token(id, &active) {
                let host_active = active.clone();
                // Missing this probe produces no positive result, so the
                // shell's bounded timeout keeps the page live and retries
                // resource maintenance later.
                host::best_effort_with(move |host| {
                    if host_active.load(Ordering::Acquire) {
                        host.probe_discard_safety(id, probe);
                    }
                });
            }
        })
    }

    fn discard_view(&self, id: ItemId, probe: DiscardProbeId) -> bool {
        let Some((profile, active)) =
            lock_retirement_gate(&self.retirement).begin_discard(id, probe)
        else {
            return false;
        };
        // The safety probe is advisory. Keep the exact native generation live
        // while the host refreshes activity and prepares restorable state.
        // Refusal at this stage must not revoke a usable page's permissions.
        let queued_sink = self.sink.clone();
        let rejected_sink = self.sink.clone();
        let queued_retirement = self.retirement.clone();
        let rejected_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        let dispatched = self.run(move || {
            let admitted = host::try_with(move |host| {
                if !lock_retirement_gate(&queued_retirement).discard_is_current(id, probe, &active) {
                    lock_retirement_gate(&queued_retirement).cancel_discard(id, probe);
                    queued_sink(EngineEventIngress::global(EngineEvent::ViewDiscardRefused {
                        id, profile, probe,
                    }));
                    return;
                }
                host.finalize_discard(id, probe, Box::new(move |host, safe| {
                    if !safe {
                        lock_retirement_gate(&queued_retirement).cancel_discard(id, probe);
                        queued_sink(EngineEventIngress::global(EngineEvent::ViewDiscardRefused {
                            id, profile, probe,
                        }));
                        return;
                    }
                    let retired = mutate_lifecycle_gate(&queued_delivery, &queued_retirement, |gate| {
                        if !gate.discard_is_current(id, probe, &active) {
                            gate.cancel_discard(id, probe);
                            return false;
                        }
                        gate.begin_close(id);
                        true
                    });
                    match retired {
                        Some(true) => {}
                        Some(false) => {
                            queued_sink(EngineEventIngress::global(EngineEvent::ViewDiscardRefused {
                                id, profile, probe,
                            }));
                            return;
                        }
                        None => {
                            seal_lifecycle_gate_terminally(&queued_delivery, &queued_retirement);
                            queued_fatal("caller sink synchronously re-entered final discard during event delivery");
                            return;
                        }
                    }
                    // Close acknowledgement remains after native destruction;
                    // only then may the shell reuse the residency slot.
                    host.close_for_discard(id);
                    lock_retirement_gate(&queued_retirement).finish_close(id);
                    queued_sink(EngineEventIngress::global(EngineEvent::ViewDiscarded {
                        id, profile, probe,
                    }));
                }));
            });
            if !admitted {
                lock_retirement_gate(&rejected_retirement).cancel_discard(id, probe);
                rejected_sink(EngineEventIngress::global(EngineEvent::ViewDiscardRefused {
                    id, profile, probe,
                }));
            }
        });
        if !dispatched {
            lock_retirement_gate(&self.retirement).cancel_discard(id, probe);
        }
        dispatched
    }

    fn cancel_discard(&self, id: ItemId, probe: DiscardProbeId) {
        // This shares the exact final-retirement lock. Once cancellation wins,
        // a delayed native positive callback can no longer destroy the view.
        lock_retirement_gate(&self.retirement).cancel_discard(id, probe);
        #[cfg(target_os = "windows")]
        {
            // Cancellation is already linearized. A queued native refusal
            // releases its UI timer promptly; the retained deadline remains
            // a bounded fallback if optional queue admission fails.
            let _ = self.run(move || {
                let _ = host::with_discard_terminal(id, move |host| {
                    host.cancel_final_discard(id, probe)
                });
            });
        }
    }

    fn forget_discarded_state(&self, profile: ProfileId, item: Option<ItemId>) {
        {
            let mut gate = lock_retirement_gate(&self.retirement);
            for (id, binding) in &mut gate.tracked_items {
                if binding.profile == profile && item.is_none_or(|item| item == *id) {
                    binding.pending_discard = None;
                }
            }
        }
        let retirement = self.retirement.clone();
        let delivery = self.event_delivery.clone();
        let fatal = self.fatal_security_failure.clone();
        let dispatched = self.run(move || {
            if !host::try_with_discard_state_erasure(profile, item, move |host| {
                host.forget_discarded_state(profile, item)
            }) {
                fail_native_host_admission(
                    &delivery,
                    &retirement,
                    &fatal,
                    "discard restoration erasure was not admitted by the engine host",
                );
            }
        });
        if !dispatched {
            fail_native_host_admission(
                &self.event_delivery,
                &self.retirement,
                &self.fatal_security_failure,
                "discard restoration erasure was not admitted by the main event loop",
            );
        }
    }

    fn print(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.print(id))
    }

    fn open_devtools(&self, id: ItemId) -> NativeDispatch {
        self.run_for_active_item(id, move |h| h.open_devtools(id))
    }

    fn open_external_app(&self, url: &str) -> NativeDispatch {
        if zephium_core::navigation::external_app_link(url).is_none() {
            return NativeDispatch::Rejected;
        }
        let url = url.to_owned();
        NativeDispatch::from_scheduled(self.run(move || {
            if !platform::imp::open_external_app(&url) {
                eprintln!("engine: no application opened an allowed link");
            }
        }))
    }

    fn set_user_content(
        &self,
        scope: ContentScope,
        generation: UserContentGeneration,
        content: UserContent,
    ) -> NativeDispatch {
        if scope == ContentScope::Global
            || content.validate().is_err()
            || !lock_retirement_gate(&self.retirement).allows_scope(scope)
        {
            return NativeDispatch::Rejected;
        }
        let Some(retained_bytes) = content.retained_budget_bytes() else {
            return NativeDispatch::Rejected;
        };
        let Some(permit) = self
            .user_content_dispatch
            .reserve(scope, generation, retained_bytes)
        else {
            return NativeDispatch::Rejected;
        };
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        let dispatched = self.run(move || {
            if !lock_retirement_gate(&queued_retirement).allows_scope(scope) {
                return;
            }
            let admitted = host::try_with(move |host| {
                let mut permit = permit;
                permit.commit_scope();
                host.set_user_content(scope, generation, content);
            });
            if !admitted && lock_retirement_gate(&queued_retirement).allows_scope(scope) {
                fail_native_host_admission(
                    &queued_delivery,
                    &queued_retirement,
                    &queued_fatal,
                    "user-content policy was not admitted by the engine host",
                );
            }
        });
        // On main-loop refusal the boxed task, candidate, and permit are
        // dropped. No logical/native state changed, and this synchronous
        // return is therefore authoritative rather than a fatal split.
        NativeDispatch::from_scheduled(dispatched)
    }

    fn set_proxy(&self, proxy: Option<zephium_core::proxy::ProxyServer>) {
        network::set(proxy);
    }

    fn set_shortcuts(&self, shortcuts: Vec<Shortcut>) {
        if lock_retirement_gate(&self.retirement).retire_all_profiles {
            return;
        }
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        let dispatched_retirement = queued_retirement.clone();
        let dispatched_delivery = queued_delivery.clone();
        let dispatched_fatal = queued_fatal.clone();
        if !self.run(move || {
            if !lock_retirement_gate(&queued_retirement).retire_all_profiles
                && !host::try_with(move |h| h.set_shortcuts(shortcuts))
            {
                fail_native_host_admission(
                    &queued_delivery,
                    &queued_retirement,
                    &queued_fatal,
                    "shortcut policy was not admitted by the engine host",
                );
            }
        }) {
            fail_native_host_admission(
                &dispatched_delivery,
                &dispatched_retirement,
                &dispatched_fatal,
                "shortcut policy was not admitted by the main event loop",
            );
        }
    }

    fn install_content_rules(
        &self,
        profile: ProfileId,
        generation: ContentPolicyGeneration,
        rules: Arc<ContentRules>,
    ) -> NativeDispatch {
        if !lock_retirement_gate(&self.retirement).profile_is_active(profile) {
            return NativeDispatch::Rejected;
        }
        let queued_retirement = self.retirement.clone();
        let queued_delivery = self.event_delivery.clone();
        let queued_fatal = self.fatal_security_failure.clone();
        let dispatched_retirement = queued_retirement.clone();
        let dispatched_delivery = queued_delivery.clone();
        let dispatched_fatal = queued_fatal.clone();
        let dispatched = self.run(move || {
            if lock_retirement_gate(&queued_retirement).profile_is_active(profile)
                && !host::try_with(move |host| {
                    host.install_content_rules(profile, generation, rules)
                })
                && lock_retirement_gate(&queued_retirement).profile_is_active(profile)
            {
                fail_native_host_admission(
                    &queued_delivery,
                    &queued_retirement,
                    &queued_fatal,
                    "content-rule policy was not admitted by the engine host",
                );
            }
        });
        if !dispatched {
            fail_native_host_admission(
                &dispatched_delivery,
                &dispatched_retirement,
                &dispatched_fatal,
                "content-rule policy was not admitted by the main event loop",
            );
        }
        NativeDispatch::from_scheduled(dispatched)
    }

    fn erase_profile_data(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
    ) {
        self.erase(profile, done, None);
    }

    fn shutdown(&self, done: Box<dyn FnOnce(bool) + Send>) {
        self.shutdown_with_process_wait(done, |_| {});
    }
}

struct PrivateErasure {
    #[cfg(windows)]
    settled: Option<std::sync::mpsc::Sender<ProfileId>>,
    stop: Arc<dyn Fn() + Send + Sync>,
    deadline: Option<std::time::Instant>,
}

impl WebviewEngine {
    /// Only the desktop owner closing a private window grants this authority.
    /// Ephemeral storage alone is insufficient (for example a temporary launch).
    pub fn erase_private_profile_data(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
        stop: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.erase(
            profile,
            done,
            Some(PrivateErasure {
                #[cfg(windows)]
                settled: None,
                stop,
                deadline: None,
            }),
        );
    }

    fn erase(
        &self,
        profile: ProfileId,
        done: Box<dyn FnOnce(ProfileDataErasureOutcome) + Send>,
        private: Option<PrivateErasure>,
    ) {
        // This is the public retirement linearization point. It deliberately
        // waits for earlier event delivery, precedes completion allocation and
        // UI dispatch, and blocks later delivery behind the visible tombstone.
        let admission = mutate_lifecycle_gate(&self.event_delivery, &self.retirement, |gate| {
            gate.retire(profile);
            gate.admit_erasure_attempt(profile)
        });
        let Some(admission) = admission else {
            seal_lifecycle_gate_terminally(&self.event_delivery, &self.retirement);
            dispatch_erasure_done(done, ProfileDataErasureOutcome::Failed);
            (self.fatal_security_failure)(
                "caller sink synchronously re-entered profile erasure during event delivery",
            );
            return;
        };
        // The public tombstone above prevents any later request for this
        // profile. Release its persistent settlement-key admission before
        // asynchronous native erasure; late events are retirement-filtered.
        self.user_content_dispatch.retire_profile(profile);
        let attempt = match admission {
            ErasureAdmission::Admitted(attempt) => attempt,
            ErasureAdmission::Duplicate => {
                // Duplicate in-flight attempts fail before allocating a
                // watchdog or consuming the host's reserved erasure cohort.
                done(ProfileDataErasureOutcome::Failed);
                return;
            }
            ErasureAdmission::TerminalCapacity => {
                dispatch_erasure_done(done, ProfileDataErasureOutcome::Failed);
                (self.fatal_security_failure)(
                    "profile-erasure admission exceeded the bounded process cohort",
                );
                return;
            }
        };
        let fatal_once = Arc::new(AtomicBool::new(false));
        let timeout_retirement = self.retirement.clone();
        let timeout_delivery = self.event_delivery.clone();
        let timeout_fatal = self.fatal_security_failure.clone();
        let timeout_fatal_once = fatal_once.clone();
        let private_deadline = private.as_ref().map(|close| {
            close
                .deadline
                .unwrap_or_else(|| std::time::Instant::now() + erasure::ERASURE_TIMEOUT)
        });
        let report = Box::new(move |outcome| {
            if outcome == ProfileDataErasureOutcome::TimedOut {
                // Never wait behind a stalled main-thread event sink.
                seal_lifecycle_gate_terminally(&timeout_delivery, &timeout_retirement);
                dispatch_erasure_done(done, outcome);
                if !timeout_fatal_once.swap(true, Ordering::AcqRel) {
                    if let Some(close) = private {
                        (close.stop)();
                    }
                    timeout_fatal("profile erasure timed out with native content still unproven");
                }
            } else {
                // On Windows a private native terminal follows process proof.
                // A locked file still fails the close and needs a notice, but
                // cannot justify stopping the other windows. Refusals before
                // admission bypass this callback and never settle the watch.
                #[cfg(windows)]
                if let Some(settled) = private.and_then(|close| close.settled) {
                    let _ = settled.send(profile);
                }
                done(outcome);
            }
        });
        let completion = if let Some(deadline) = private_deadline {
            erasure::Completion::start_until(report, attempt, deadline, true)
        } else {
            erasure::Completion::start(report, attempt)
        };
        let dispatched = completion.clone();
        let dispatched_retirement = self.retirement.clone();
        let dispatched_delivery = self.event_delivery.clone();
        let dispatched_fatal = self.fatal_security_failure.clone();
        let dispatched_fatal_once = fatal_once.clone();
        if !self.run(move || {
            let for_host = dispatched.clone();
            if !host::try_with_profile_erasure(move |host| {
                host.erase_profile_data(profile, for_host)
            }) {
                // Host unavailability or exhaustion of the dedicated erasure
                // band is terminal for content access: native controllers may
                // still exist, so no profile may continue through this engine.
                if mutate_lifecycle_gate(&dispatched_delivery, &dispatched_retirement, |gate| {
                    gate.seal_all_profiles()
                })
                .is_none()
                {
                    seal_lifecycle_gate_terminally(&dispatched_delivery, &dispatched_retirement);
                }
                dispatched.finish_detached(ProfileDataErasureOutcome::Failed);
                invoke_fatal_once(
                    &dispatched_fatal_once,
                    dispatched_fatal.as_ref(),
                    "profile erasure was not admitted by the engine host",
                );
            }
        }) {
            if mutate_lifecycle_gate(&self.event_delivery, &self.retirement, |gate| {
                gate.seal_all_profiles()
            })
            .is_none()
            {
                seal_lifecycle_gate_terminally(&self.event_delivery, &self.retirement);
            }
            completion.finish_detached(ProfileDataErasureOutcome::Failed);
            invoke_fatal_once(
                &fatal_once,
                self.fatal_security_failure.as_ref(),
                "profile erasure was not admitted by the main event loop",
            );
        }
    }
}

/// Windows shutdown milestones from the worker. Only the event and handle
/// waits share the process deadline. Cleanup and download receipts are app work.
pub enum ShutdownMilestone {
    Processes,
    #[cfg(windows)]
    Waiting {
        step: &'static str,
        left: usize,
    },
    Handles,
    Exited {
        clean: bool,
    },
    Cleaned {
        clean: bool,
    },
}

impl WebviewEngine {
    pub fn shutdown_with_process_wait(
        &self,
        done: Box<dyn FnOnce(bool) + Send>,
        waiting: impl Fn(ShutdownMilestone) + Send + 'static,
    ) {
        #[cfg(feature = "agentic-browser")]
        self.agent_context_port.seal();
        let completion = Arc::new(std::sync::Mutex::new(Some(done)));
        let dispatched_completion = completion.clone();
        if !self.run(move || {
            if let Some(done) = dispatched_completion
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                host::shutdown(done, waiting);
            }
        }) && let Some(done) = completion
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            done(false);
        }
    }
}

/// Native anonymous-session qualification; excluded from release builds.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_macos_anonymous_work_session_probe() -> Result<(), &'static str> {
    host::anonymous_session_probe::run()
}

/// Windows STA host for the release-excluded full Work application qualifier.
#[cfg(all(target_os = "windows", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_windows_work_application_with_input_probe(
    profile: zephium_core::ids::ProfileId,
    input: MacosWorkProbeInput,
    timeout: std::time::Duration,
    events: impl Fn(EngineEvent) + Send + Sync + 'static,
    start: impl FnOnce(std::sync::Arc<WebviewEngine>) -> Result<MacosAgentWorkProbePoll, &'static str>,
) -> Result<(), &'static str> {
    platform::windows::run_work_application_probe(profile, input, timeout, events, start)
}

/// Provider-free Windows SDK cookie persistence control; no Work policy or user profile.
#[cfg(all(
    debug_assertions,
    target_os = "windows",
    feature = "native-agentic-semantic-probe"
))]
#[doc(hidden)]
pub fn run_windows_cookie_persistence_control() -> Result<(), &'static str> {
    platform::windows::run_cookie_persistence_control()
}

/// Release-excluded Windows native rich-editor guard qualifier.
#[cfg(all(target_os = "windows", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn run_windows_semantic_action_guard_probe(
    request_id: u64,
) -> Result<[bool; 5], zephium_agentic::WindowsSemanticProbeFailure> {
    platform::windows::run_semantic_action_guard_probe(request_id)
}

#[cfg(feature = "agentic-browser")]
#[derive(Clone)]
pub struct PageActions(MainThreadDispatch);
#[cfg(feature = "agentic-browser")]
impl PageActions {
    /// Runs one step the person directed on `tab`'s document at `epoch`,
    /// through the same fixed recipes as Work; `done` says whether it took.
    pub fn page_act(
        &self,
        tab: ItemId,
        epoch: u64,
        read: u64,
        proposal: zephium_agentic::SemanticActionProposal,
        done: impl FnOnce(Result<(), page_reader::PageActFailure>) + Send + 'static,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = (self.0)(Box::new(move || {
            host::try_with(move |host| host.page_act(tab, epoch, read, proposal, Box::new(done)));
        }));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (tab, epoch, read, proposal);
            done(Err(page_reader::PageActFailure::Failed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;

    #[test]
    fn discard_cancellation_keeps_view_live_and_cannot_authorize_a_replacement() {
        let mut gate = RetirementGate::default();
        let id = ItemId::from(401);
        let profile = ProfileId::from(402);
        let active = gate.reserve_item(id, profile).unwrap();
        let probe = DiscardProbeId(1);
        assert!(gate.begin_discard(id, probe).is_some());
        assert!(gate.discard_is_current(id, probe, &active));
        gate.cancel_discard(id, DiscardProbeId(2));
        assert!(gate.discard_is_current(id, probe, &active));
        gate.cancel_discard(id, probe);
        assert!(!gate.discard_is_current(id, probe, &active));
        assert!(gate.allows_item_token(id, &active));
        assert!(gate.begin_discard(id, DiscardProbeId(2)).is_some());
        gate.begin_close(id);
        gate.finish_close(id);
        let replacement = gate.reserve_item(id, profile).unwrap();
        assert!(gate.begin_discard(id, DiscardProbeId(3)).is_some());
        assert!(!gate.discard_is_current(id, DiscardProbeId(3), &active));
        assert!(gate.discard_is_current(id, DiscardProbeId(3), &replacement));
        gate.retire(profile);
        assert!(!gate.discard_is_current(id, DiscardProbeId(3), &replacement));
    }

    fn test_layout_updates() -> Arc<layout_queue::LatestLayouts<PendingLayout>> {
        Arc::new(layout_queue::LatestLayouts::new(MAX_PENDING_LAYOUT_WINDOWS))
    }

    #[test]
    fn a_queued_focus_survives_a_replacement_that_still_shows_its_page() {
        let preview = TabPreviewSlot::default();
        let page = ItemId::from(7);
        let layout = |tree: Option<Pane>, region: Option<Rect>| PendingLayout {
            window: 1,
            tree,
            region,
            active: None,
            item_tokens: Vec::new(),
            tab_preview: preview.clone(),
            preview_after: None,
            focus: None,
        };
        let shown = || Some(Rect::new(0., 0., 800., 600.));
        let focus_page = |updates: &layout_queue::LatestLayouts<PendingLayout>| {
            updates.amend(|layout| {
                layout.focus = Some(page);
                true
            })
        };
        let drained = |updates: &layout_queue::LatestLayouts<PendingLayout>| {
            let focus: Vec<_> = updates.take_batch().iter().map(|l| l.focus).collect();
            assert!(!updates.finish_batch());
            focus
        };

        let updates = test_layout_updates();
        updates.submit(1, layout(Some(Pane::leaf(page)), shown()));
        assert!(focus_page(&updates));
        updates.submit_with(
            1,
            layout(Some(Pane::leaf(page)), shown()),
            carry_layout_work,
        );
        assert_eq!(drained(&updates), vec![Some(page)]);

        for (tree, region) in [
            (Some(Pane::leaf(page)), None),
            (Some(Pane::leaf(ItemId::from(8))), shown()),
            (None, None),
        ] {
            updates.submit(1, layout(Some(Pane::leaf(page)), shown()));
            assert!(focus_page(&updates));
            updates.submit_with(1, layout(tree, region), carry_layout_work);
            assert_eq!(drained(&updates), vec![None]);
        }
    }

    #[test]
    fn only_the_departing_windows_layout_consumes_its_capture_before_replacement() {
        let slot = TabPreviewSlot::default();
        let old = ItemId::from(1);
        let next = ItemId::from(2);
        let _request = TabPreviewRequest::schedule(
            TabPreviewTarget {
                scroll_y: 0,
                id: old,
                window: 7,
                url: "https://example.test/".into(),
                navigation: None,
                timing: TabPreviewTiming::BeforeLayout,
            },
            Box::new(|_| {}),
            &slot,
        );
        let mut order = Vec::new();
        for window in [6, 7, 7] {
            let layout = PendingLayout {
                window,
                tree: Some(Pane::leaf(next)),
                region: Some(Rect::new(0., 0., 800., 600.)),
                active: Some(next),
                item_tokens: vec![(next, Arc::new(AtomicBool::new(true)))],
                tab_preview: slot.clone(),
                preview_after: None,
                focus: None,
            };
            assert!(layout.apply(
                &mut order,
                |order, window, _, _, active, _| {
                    assert_eq!(active, Some(next));
                    order.push((window, next));
                    true
                },
                |request, order| {
                    let (target, done) = request.take().unwrap();
                    order.push((target.window, target.id));
                    done(None);
                }
            ));
        }
        assert_eq!(order, [(6, next), (7, old), (7, next), (7, next)]);
    }

    #[test]
    fn queued_layout_waits_for_exact_reveal_and_places_incoming_tab_before_capture() {
        let updates = test_layout_updates();
        let slot = TabPreviewSlot::default();
        let outgoing = ItemId::from(1);
        let incoming = ItemId::from(2);
        let navigation = NavigationPresentationId::from_raw(9);
        let layout = |window, id| PendingLayout {
            window,
            tree: Some(Pane::leaf(id)),
            region: Some(Rect::new(0., 0., 800., 600.)),
            active: Some(id),
            item_tokens: vec![(id, Arc::new(AtomicBool::new(true)))],
            tab_preview: slot.clone(),
            preview_after: None,
            focus: None,
        };
        let completions = Arc::new(Mutex::new(Vec::new()));
        let complete = completions.clone();
        let request = TabPreviewRequest::schedule(
            TabPreviewTarget {
                scroll_y: 0,
                window: 2,
                id: incoming,
                url: "https://example.test/".into(),
                navigation: Some(navigation),
                timing: TabPreviewTiming::AfterLayout,
            },
            Box::new(move |bytes| complete.lock().unwrap().push(bytes)),
            &slot,
        );

        let place = |stage: &mut (ItemId, Option<NavigationPresentationId>),
                     _,
                     tree: Option<Pane>,
                     _,
                     active,
                     _| {
            stage.0 = tree.unwrap().tabs()[0];
            assert_eq!(active, Some(stage.0));
            true
        };
        let capture =
            |request: &TabPreviewRequest,
             stage: &mut (ItemId, Option<NavigationPresentationId>)| {
                let (target, done) = request.take().unwrap();
                assert_eq!(stage.0, target.id);
                assert_eq!(stage.1, target.navigation);
                done(Some(vec![1]));
            };
        let mut stage = (outgoing, None);
        assert_eq!(
            updates.submit(1, layout(1, outgoing)),
            layout_queue::Submit::Schedule
        );
        assert_eq!(
            updates.submit(2, layout(2, incoming)),
            layout_queue::Submit::Coalesced
        );
        for pending in updates.take_batch() {
            assert!(pending.apply(&mut stage, place, capture));
        }
        assert!(!updates.finish_batch());
        assert!(completions.lock().unwrap().is_empty());

        assert_eq!(
            updates.submit(2, layout(2, incoming)),
            layout_queue::Submit::Schedule
        );
        stage.1 = Some(navigation);
        assert!(defer_preview_to_placement(&updates, 2, incoming, &request));
        assert_eq!(
            updates.submit_with(2, layout(2, incoming), carry_layout_work),
            layout_queue::Submit::Coalesced
        );
        assert!(completions.lock().unwrap().is_empty());
        for pending in updates.take_batch() {
            assert!(pending.apply(&mut stage, place, capture));
        }
        assert!(!updates.finish_batch());
        request.refuse();
        assert_eq!(*completions.lock().unwrap(), [Some(vec![1])]);
    }

    #[test]
    fn user_content_dispatch_gate_bounds_scope_count_and_retained_bytes() {
        let gate = Arc::new(UserContentDispatchGate::default());
        let generation = UserContentGeneration::new(1).unwrap();
        let first_scope = ContentScope::Profile(ProfileId::from(1));
        let first = gate.reserve(first_scope, generation, 1).unwrap();
        assert!(gate.reserve(first_scope, generation, 1).is_none());

        let mut permits = vec![first];
        for profile in 2..=MAX_IN_FLIGHT_USER_CONTENT_REQUESTS as u128 {
            permits.push(
                gate.reserve(
                    ContentScope::Profile(ProfileId::from(profile)),
                    generation,
                    1,
                )
                .unwrap(),
            );
        }
        assert!(gate
            .reserve(ContentScope::Profile(ProfileId::from(99)), generation, 1,)
            .is_none());
        drop(permits);

        assert!(gate
            .reserve(
                first_scope,
                generation,
                MAX_IN_FLIGHT_USER_CONTENT_BYTES + 1,
            )
            .is_none());
        let full = gate
            .reserve(first_scope, generation, MAX_IN_FLIGHT_USER_CONTENT_BYTES)
            .unwrap();
        assert!(gate
            .reserve(ContentScope::Profile(ProfileId::from(2)), generation, 1,)
            .is_none());
        drop(full);
        assert!(gate.reserve(first_scope, generation, 1).is_some());
    }

    #[test]
    fn user_content_dispatch_gate_bounds_persistent_settlement_scopes() {
        let gate = Arc::new(UserContentDispatchGate::default());
        let generation = UserContentGeneration::new(1).unwrap();

        for value in 1..=zephium_core::session::MAX_SESSION_PROFILES as u128 {
            let mut permit = gate
                .reserve(ContentScope::Profile(ProfileId::from(value)), generation, 1)
                .unwrap();
            permit.commit_scope();
        }

        let overflow = ProfileId::from(10_000);
        assert!(gate
            .reserve(ContentScope::Profile(overflow), generation, 1)
            .is_none());

        let known = ProfileId::from(1);
        let mut retry = gate
            .reserve(ContentScope::Profile(known), generation, 1)
            .unwrap();
        retry.commit_scope();

        gate.retire_profile(known);
        let mut replacement = gate
            .reserve(ContentScope::Profile(overflow), generation, 1)
            .unwrap();
        replacement.commit_scope();
    }

    #[test]
    fn uncommitted_user_content_scope_admission_rolls_back() {
        let gate = Arc::new(UserContentDispatchGate::default());
        let generation = UserContentGeneration::new(1).unwrap();
        let profile = ProfileId::from(1);

        drop(
            gate.reserve(ContentScope::Profile(profile), generation, 1)
                .unwrap(),
        );

        let state = gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(!state.known_profile_scopes.contains(&profile));
        assert!(state.active.is_empty());
        assert_eq!(state.retained_bytes, 0);
    }

    #[test]
    fn rejected_main_loop_user_content_dispatch_releases_new_scope() {
        let gate = Arc::new(UserContentDispatchGate::default());
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: Arc::new(|_| {}),
            retirement: Arc::new(Mutex::new(RetirementGate::default())),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(|_| {}),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: gate.clone(),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };
        let profile = ProfileId::from(1);

        assert_eq!(
            engine.set_user_content(
                ContentScope::Profile(profile),
                UserContentGeneration::new(1).unwrap(),
                UserContent::default(),
            ),
            NativeDispatch::Rejected
        );

        let state = gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(!state.known_profile_scopes.contains(&profile));
        assert!(state.active.is_empty());
        assert_eq!(state.retained_bytes, 0);
    }

    #[test]
    fn zoom_boundary_rejects_nonfinite_and_unsupported_scales_before_dispatch() {
        let id = ItemId::from(1);
        let profile = ProfileId::from(1);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        assert!(lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .is_some());
        let dispatches = Arc::new(AtomicUsize::new(0));
        let counted = dispatches.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(move |_| {
                counted.fetch_add(1, Ordering::Relaxed);
                true
            }),
            sink: Arc::new(|_| {}),
            retirement,
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(|_| {}),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        for scale in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY, 0.29, 3.01] {
            assert_eq!(
                engine.zoom(id, scale, ZoomRequestId(1)),
                NativeDispatch::Rejected
            );
        }
        assert_eq!(dispatches.load(Ordering::Relaxed), 0);
        for (request, scale) in [(2, 0.3), (3, 1.0), (4, 3.0)] {
            assert_eq!(
                engine.zoom(id, scale, ZoomRequestId(request)),
                NativeDispatch::Scheduled
            );
        }
        assert_eq!(dispatches.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn delivery_counter_overflow_seals_instead_of_panicking() {
        EVENT_DELIVERY_DEPTH.with(|depth| depth.set(0));
        let gate = Arc::new(EventDeliveryGate::default());
        gate.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active_deliveries = usize::MAX;
        assert!(gate.begin_delivery().is_none());
        assert!(
            gate.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .sealed
        );
    }

    #[test]
    fn lifecycle_writer_overflow_seals_instead_of_panicking() {
        EVENT_DELIVERY_DEPTH.with(|depth| depth.set(0));
        let gate = Arc::new(EventDeliveryGate::default());
        gate.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .waiting_transitions = usize::MAX;
        assert!(gate.begin_transition().is_none());
        assert!(
            gate.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .sealed
        );
    }

    #[test]
    fn delivery_guard_underflow_seals_instead_of_panicking() {
        EVENT_DELIVERY_DEPTH.with(|depth| depth.set(0));
        let gate = Arc::new(EventDeliveryGate::default());
        drop(EventDeliveryGuard { gate: gate.clone() });
        assert!(
            gate.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .sealed
        );
    }

    #[test]
    fn rejected_erasure_dispatch_completes_failed_exactly_once() {
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: Arc::new(|_| {}),
            retirement: Arc::new(Mutex::new(RetirementGate::default())),
            event_delivery,
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };
        let profile = ProfileId::from(88);
        let (tx, rx) = mpsc::channel();
        engine.erase_profile_data(profile, Box::new(move |outcome| tx.send(outcome).unwrap()));
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_millis(100))
                .unwrap(),
            ProfileDataErasureOutcome::Failed
        );
        assert!(rx
            .recv_timeout(std::time::Duration::from_millis(25))
            .is_err());
        assert!(!lock_retirement_gate(&engine.retirement).profile_is_active(profile));
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn fatal_erasure_dispatch_never_waits_for_blocking_public_completion() {
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let blocked_release = release.clone();
        let (done_entered_tx, done_entered_rx) = mpsc::channel();
        let (fatal_tx, fatal_rx) = mpsc::channel();
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: Arc::new(|_| {}),
            retirement: Arc::new(Mutex::new(RetirementGate::default())),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                fatal_tx.send(()).unwrap();
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        engine.erase_profile_data(
            ProfileId::from(89),
            Box::new(move |_| {
                done_entered_tx.send(()).unwrap();
                let (lock, changed) = &*blocked_release;
                let mut released = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                while !*released {
                    released = changed
                        .wait(released)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            }),
        );

        fatal_rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .expect("fatal callback must not depend on public completion returning");
        done_entered_rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .unwrap();
        let (lock, changed) = &*release;
        *lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
        changed.notify_all();
    }

    #[test]
    fn rejected_erasure_dispatch_blocks_create_navigation_and_spare_synchronously() {
        type Task = Box<dyn FnOnce() + Send + 'static>;

        let reject = Arc::new(AtomicBool::new(false));
        let attempts = Arc::new(AtomicUsize::new(0));
        let pending = Arc::new(Mutex::new(Vec::<Task>::new()));
        let dispatch: MainThreadDispatch = {
            let reject = reject.clone();
            let attempts = attempts.clone();
            let pending = pending.clone();
            Arc::new(move |task| {
                attempts.fetch_add(1, Ordering::Relaxed);
                if reject.load(Ordering::Acquire) {
                    false
                } else {
                    pending
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(task);
                    true
                }
            })
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let events = events.clone();
            Arc::new(move |event| {
                let label = match event {
                    EngineEvent::ViewCreationFailed { .. } => "create",
                    EngineEvent::NavigationFailed { .. } => "navigate",
                    _ => "other",
                };
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(label);
            })
        };
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let sink = retirement_filtering_sink(retirement.clone(), event_delivery.clone(), sink);
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch,
            sink,
            retirement,
            event_delivery,
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };
        let profile = ProfileId::from(91);
        let id = ItemId::from(1);
        let partition = Partition::Persistent(profile);

        // Both operations are admitted but deliberately held before the UI
        // thread. Retirement must invalidate them as well as future calls.
        assert!(engine.create_view(id, partition, "https://example.test", Rect::default()));
        assert!(engine.navigate(id, "https://example.test/queued", NavigationRequestId(1)));
        assert_eq!(attempts.load(Ordering::Relaxed), 2);

        reject.store(true, Ordering::Release);
        let (tx, rx) = mpsc::channel();
        engine.erase_profile_data(profile, Box::new(move |outcome| tx.send(outcome).unwrap()));
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_millis(100))
                .unwrap(),
            ProfileDataErasureOutcome::Failed
        );
        assert_eq!(attempts.load(Ordering::Relaxed), 3);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);

        assert!(!engine.create_view(
            ItemId::from(2),
            partition,
            "https://example.test/new",
            Rect::default()
        ));
        assert!(!engine.create_view(
            ItemId::from(3),
            Partition::Persistent(ProfileId::from(999)),
            "https://example.test/other-profile",
            Rect::default()
        ));
        assert!(!engine.navigate(id, "https://example.test/blocked", NavigationRequestId(2)));
        engine.warm_spare(partition);
        assert_eq!(engine.reload(id), NativeDispatch::Rejected);
        assert_eq!(engine.stop(id), NativeDispatch::Rejected);
        assert_eq!(engine.go_back(id), NativeDispatch::Rejected);
        assert_eq!(engine.go_forward(id), NativeDispatch::Rejected);
        assert_eq!(
            engine.zoom(id, 1.25, ZoomRequestId(1)),
            NativeDispatch::Rejected
        );
        assert_eq!(
            engine.set_muted(id, true),
            if page_mute_supported() {
                NativeDispatch::Rejected
            } else {
                NativeDispatch::Unsupported
            }
        );
        assert_eq!(
            engine.find(
                id,
                Some(zephium_core::ports::engine::FindRequest {
                    query: "secret".into(),
                    forward: true,
                })
            ),
            NativeDispatch::Rejected
        );
        assert_eq!(engine.capture(id), NativeDispatch::Unsupported);
        assert_eq!(engine.extract_html(id), NativeDispatch::Rejected);
        assert_eq!(engine.discover_favicon(id), NativeDispatch::Rejected);
        assert_eq!(
            engine.rasterize_favicon(id, "https://late.invalid/i.png"),
            NativeDispatch::Rejected
        );
        assert_eq!(engine.print(id), NativeDispatch::Rejected);
        assert_eq!(
            engine.set_content(1, None, None, None),
            NativeDispatch::Rejected,
            "an empty layout cannot bypass a terminal retirement gate"
        );
        assert_eq!(
            engine.set_content(
                1,
                Some(Pane::leaf(id)),
                Some(Rect::new(0.0, 0.0, 100.0, 100.0)),
                Some(id),
            ),
            NativeDispatch::Rejected
        );
        engine.set_dormant(vec![id], 1);
        assert_eq!(
            engine.set_user_content(
                ContentScope::Profile(profile),
                UserContentGeneration::new(1).unwrap(),
                UserContent::default(),
            ),
            NativeDispatch::Rejected
        );
        let rules = zephium_core::blocker::ContentRules::allow_all(
            zephium_core::blocker::ContentRuleDigest::from_bytes([0; 32]),
        );
        assert_eq!(
            engine.install_content_rules(
                profile,
                zephium_core::blocker::ContentPolicyGeneration::new(1).unwrap(),
                rules,
            ),
            NativeDispatch::Rejected
        );
        assert_eq!(attempts.load(Ordering::Relaxed), 3);

        // Close is never denied by retirement; it remains available for
        // best-effort cleanup even when this dispatcher rejects the task.
        assert_eq!(engine.close(id), NativeDispatch::Rejected);
        assert_eq!(attempts.load(Ordering::Relaxed), 4);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 2);

        for task in pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain(..)
            .collect::<Vec<_>>()
        {
            task();
        }
        assert_eq!(
            *events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn event_filter_forwards_only_active_sources_and_forgets_terminal_views() {
        let profile = ProfileId::from(94);
        let other_profile = ProfileId::from(95);
        let failed = ItemId::from(11);
        let exited = ItemId::from(12);
        let foreign = ItemId::from(13);
        let crashed = ItemId::from(14);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let (failed_token, exited_token, foreign_token, crashed_token) = {
            let mut gate = lock_retirement_gate(&retirement);
            (
                gate.reserve_item(failed, profile).unwrap(),
                gate.reserve_item(exited, profile).unwrap(),
                gate.reserve_item(foreign, other_profile).unwrap(),
                gate.reserve_item(crashed, profile).unwrap(),
            )
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let events = events.clone();
            Arc::new(move |event| {
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
            })
        };
        let sink = retirement_filtering_sink(
            retirement.clone(),
            Arc::new(EventDeliveryGate::default()),
            caller_sink,
        );

        sink(EngineEventIngress::for_item(
            EngineEvent::TitleChanged {
                id: failed,
                title: "active".into(),
            },
            failed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::ShortcutPressed {
                item: failed,
                at: std::time::Instant::now(),
                command: "reload".into(),
            },
            failed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::ZoomSettled {
                id: failed,
                request: ZoomRequestId(1),
                applied_scale: 1.25,
                succeeded: true,
            },
            failed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::NativeActionFailed {
                id: failed,
                action: zephium_core::ports::engine::NativeAction::Reload,
            },
            failed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::ViewCreationFailed { id: failed },
            failed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::UrlChanged {
                id: failed,
                url: "https://late.invalid".into(),
            },
            failed_token,
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::Crashed { id: crashed },
            crashed_token.clone(),
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::LoadingChanged {
                id: crashed,
                loading: true,
            },
            crashed_token,
        ));
        sink(EngineEventIngress::global(EngineEvent::SplitChanged {
            window: 1,
            tree: Pane::leaf(exited),
        }));
        sink(EngineEventIngress::global(
            EngineEvent::ProfileProcessExited {
                profile,
                ids: vec![foreign, exited, exited],
            },
        ));
        sink(EngineEventIngress::for_item(
            EngineEvent::Crashed { id: exited },
            exited_token,
        ));
        drop(foreign_token);

        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(events.len(), 8);
        assert!(matches!(&events[0], EngineEvent::TitleChanged { id, .. } if *id == failed));
        assert!(matches!(
            &events[1],
            EngineEvent::ShortcutPressed { item, .. } if *item == failed
        ));
        assert!(matches!(
            &events[2],
            EngineEvent::ZoomSettled { id, request, .. }
                if *id == failed && *request == ZoomRequestId(1)
        ));
        assert!(matches!(
            &events[3],
            EngineEvent::NativeActionFailed { id, .. } if *id == failed
        ));
        assert!(matches!(
            &events[4],
            EngineEvent::ViewCreationFailed { id } if *id == failed
        ));
        assert!(matches!(
            &events[5],
            EngineEvent::Crashed { id } if *id == crashed
        ));
        assert!(matches!(
            &events[6],
            EngineEvent::SplitChanged { tree, .. } if tree == &Pane::leaf(exited)
        ));
        assert!(matches!(
            &events[7],
            EngineEvent::ProfileProcessExited { profile: event_profile, ids }
                if *event_profile == profile && ids == &[exited]
        ));
        drop(events);
        let gate = lock_retirement_gate(&retirement);
        assert!(!gate.allows_item(failed));
        assert!(!gate.allows_item(exited));
        assert!(!gate.allows_item(crashed));
        assert!(gate.allows_item(foreign));
    }

    #[test]
    fn content_policy_settlement_is_profile_scoped_and_retirement_filtered() {
        let active = ProfileId::from(201);
        let retired = ProfileId::from(202);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        lock_retirement_gate(&retirement).retire(retired);
        let events = Arc::new(Mutex::new(Vec::new()));
        let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let events = events.clone();
            Arc::new(move |event| {
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
            })
        };
        let sink = retirement_filtering_sink(
            retirement,
            Arc::new(EventDeliveryGate::default()),
            caller_sink,
        );
        let generation = ContentPolicyGeneration::new(1).unwrap();
        for profile in [active, retired] {
            sink(EngineEventIngress::global(
                EngineEvent::ContentRulesSettled {
                    profile,
                    requested: generation,
                    settlement: zephium_core::ports::engine::ContentRuleSettlement::Applied {
                        generation,
                    },
                },
            ));
        }
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            EngineEvent::ContentRulesSettled { profile, .. } if profile == active
        ));
    }

    #[test]
    fn runtime_restart_event_is_process_global_sticky_and_deduplicated() {
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let events = events.clone();
            Arc::new(move |event| {
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
            })
        };
        let sink = retirement_filtering_sink(
            retirement.clone(),
            Arc::new(EventDeliveryGate::default()),
            caller_sink,
        );

        sink(EngineEventIngress::global(
            EngineEvent::RuntimeRestartRequired,
        ));
        sink(EngineEventIngress::global(
            EngineEvent::RuntimeRestartRequired,
        ));

        assert_eq!(
            *events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            vec![EngineEvent::RuntimeRestartRequired]
        );
        assert!(
            lock_retirement_gate(&retirement).runtime_restart_required,
            "the queryable backend state must remain sticky after delivery"
        );
    }

    #[test]
    fn rejected_erasure_dispatch_suppresses_facts_but_delivers_terminal_permission_cleanup() {
        let profile = ProfileId::from(96);
        let id = ItemId::from(21);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let item_token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let events = events.clone();
            Arc::new(move |event| {
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
            })
        };
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let sink =
            retirement_filtering_sink(retirement.clone(), event_delivery.clone(), caller_sink);
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: sink.clone(),
            retirement,
            event_delivery,
            fatal_security_failure: Arc::new(|_| {}),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };
        let (tx, rx) = mpsc::channel();
        engine.erase_profile_data(profile, Box::new(move |outcome| tx.send(outcome).unwrap()));
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_millis(100))
                .unwrap(),
            ProfileDataErasureOutcome::Failed
        );

        let late_events = [
            EngineEvent::TitleChanged {
                id,
                title: "late".into(),
            },
            EngineEvent::UrlChanged {
                id,
                url: "https://late.invalid".into(),
            },
            EngineEvent::NavigationFailed {
                id,
                request: NavigationRequestId(7),
            },
            EngineEvent::ZoomSettled {
                id,
                request: ZoomRequestId(8),
                applied_scale: 1.5,
                succeeded: false,
            },
            EngineEvent::NativeActionFailed {
                id,
                action: zephium_core::ports::engine::NativeAction::GoBack,
            },
            EngineEvent::LoadingChanged { id, loading: true },
            EngineEvent::ContentProtectionChanged {
                id,
                degraded: true,
                stranded_filters: 0,
            },
            EngineEvent::FaviconPixels {
                id,
                page_url: "https://late.invalid".into(),
                rgba: vec![0; zephium_core::icon::RGBA32_BYTES],
            },
            EngineEvent::FaviconRasterFailed {
                id,
                page_url: "https://late.invalid".into(),
                url: "https://late.invalid/i.png".into(),
            },
            EngineEvent::FaviconCandidates {
                id,
                page_url: "https://late.invalid".into(),
                complete: true,
                candidates: Vec::new(),
            },
            EngineEvent::FaviconImage {
                id,
                page_url: "https://late.invalid".into(),
                png: vec![0; 8],
            },
            EngineEvent::DiscardSafety {
                id,
                probe: DiscardProbeId(9),
                can_discard: true,
            },
            EngineEvent::ViewDiscarded {
                id,
                profile,
                probe: DiscardProbeId(9),
            },
            EngineEvent::ViewDiscardRefused {
                id,
                profile,
                probe: DiscardProbeId(9),
            },
            EngineEvent::NavState {
                id,
                can_go_back: true,
                can_go_forward: false,
            },
            EngineEvent::NewWindowRequested {
                id,
                url: "https://late.invalid/popup".into(),
            },
            EngineEvent::PermissionRequested {
                id,
                profile,
                require_prompt: false,
                navigation: zephium_core::ports::engine::NavigationPresentationId::from_raw(1),
                request: zephium_core::permissions::PagePermissionRequest {
                    id: zephium_core::permissions::PagePermissionRequestId::new(1).unwrap(),
                    origin: zephium_core::permissions::PageOrigin::parse_exact(
                        "https://late.invalid",
                    )
                    .unwrap(),
                    kind: zephium_core::permissions::PagePermissionRequestKind::Single(
                        zephium_core::ports::engine::PermissionKind::Camera,
                    ),
                    blocked_by_system: false,
                },
            },
            EngineEvent::DownloadRequested {
                id,
                url: "https://late.invalid/file".into(),
            },
            EngineEvent::ViewCreationFailed { id },
            EngineEvent::Crashed { id },
            EngineEvent::Captured {
                id,
                png: vec![1, 2, 3],
            },
            EngineEvent::HtmlExtracted {
                id,
                html: "<p>late</p>".into(),
                truncated: false,
            },
            EngineEvent::DocumentRead {
                id,
                read: DocumentReadId(1),
                result: Ok(zephium_core::ports::engine::DocumentSnapshot {
                    navigation: zephium_core::ports::engine::NavigationPresentationId::from_raw(1),
                    url: "https://late.invalid/".into(),
                    html: zephium_core::ports::engine::PageHtml("<p>late</p>".into()),
                    truncated: false,
                }),
            },
            EngineEvent::SplitChanged {
                window: 1,
                tree: Pane::leaf(id),
            },
            EngineEvent::ShortcutPressed {
                item: id,
                at: std::time::Instant::now(),
                command: "reload".into(),
            },
            EngineEvent::ProfileProcessExited {
                profile,
                ids: vec![id],
            },
        ];
        for event in late_events {
            let ingress = if matches!(
                &event,
                EngineEvent::SplitChanged { .. }
                    | EngineEvent::ProfileProcessExited { .. }
                    | EngineEvent::ViewDiscarded { .. }
                    | EngineEvent::ViewDiscardRefused { .. }
            ) {
                EngineEventIngress::global(event)
            } else {
                EngineEventIngress::for_item(event, item_token.clone())
            };
            sink(ingress);
        }
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            EngineEvent::PermissionRequested {
                id: delivered,
                profile: delivered_profile,
                request,
                ..
            } if *delivered == id
                && *delivered_profile == profile
                && request.id.get() == 1
        ));
    }

    #[test]
    fn item_profile_tracking_is_bounded_and_retirement_releases_capacity() {
        let retired = ProfileId::from(92);
        let active = ProfileId::from(93);
        let mut gate = RetirementGate::default();
        for value in 0..MAX_TRACKED_ITEMS {
            assert!(gate
                .reserve_item(ItemId::from(value as u128 + 1), retired)
                .is_some());
        }
        assert!(gate
            .reserve_item(ItemId::from(MAX_TRACKED_ITEMS as u128 + 1), active)
            .is_none());

        gate.retire(retired);
        assert!(gate.tracked_items.is_empty());
        assert!(!gate.profile_is_active(retired));
        assert!(gate.reserve_item(ItemId::from(10_000), active).is_some());
    }

    #[test]
    fn pending_lifecycle_writer_blocks_new_events_and_waits_for_prior_delivery() {
        let profile = ProfileId::from(101);
        let id = ItemId::from(31);
        let other_profile = ProfileId::from(104);
        let crashed_id = ItemId::from(33);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let (item_token, crashed_token) = {
            let mut gate = lock_retirement_gate(&retirement);
            (
                gate.reserve_item(id, profile).unwrap(),
                gate.reserve_item(crashed_id, other_profile).unwrap(),
            )
        };
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let delivered = Arc::new(AtomicUsize::new(0));
        let (entered_tx, entered_rx) = mpsc::channel();
        let caller_sink: Arc<dyn Fn(EngineEvent) + Send + Sync> = {
            let release = release.clone();
            let delivered = delivered.clone();
            Arc::new(move |_| {
                delivered.fetch_add(1, Ordering::Relaxed);
                entered_tx.send(()).unwrap();
                let (lock, changed) = &*release;
                let mut released = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                while !*released {
                    released = changed
                        .wait(released)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            })
        };
        let sink =
            retirement_filtering_sink(retirement.clone(), event_delivery.clone(), caller_sink);

        let first_sink = sink.clone();
        let first_token = item_token.clone();
        let first_delivery = std::thread::spawn(move || {
            first_sink(EngineEventIngress::for_item(
                EngineEvent::TitleChanged {
                    id,
                    title: "first".into(),
                },
                first_token,
            ));
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();

        let writer_retirement = retirement.clone();
        let writer_delivery = event_delivery.clone();
        let (writer_done_tx, writer_done_rx) = mpsc::channel();
        let writer = std::thread::spawn(move || {
            mutate_lifecycle_gate(&writer_delivery, &writer_retirement, |gate| {
                gate.retire(profile)
            })
            .unwrap();
            writer_done_tx.send(()).unwrap();
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            let waiting = event_delivery
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .waiting_transitions;
            if waiting != 0 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "writer did not declare intent"
            );
            std::thread::yield_now();
        }
        assert!(writer_done_rx
            .recv_timeout(std::time::Duration::from_millis(25))
            .is_err());

        // Writer intent is fair: this later reader waits behind the writer
        // rather than extending the earlier reader cohort indefinitely. It is
        // then filtered against the newly installed retirement state.
        let second_sink = sink.clone();
        let second_token = crashed_token;
        let (second_done_tx, second_done_rx) = mpsc::channel();
        let second_delivery = std::thread::spawn(move || {
            second_sink(EngineEventIngress::for_item(
                EngineEvent::Crashed { id: crashed_id },
                second_token,
            ));
            second_done_tx.send(()).unwrap();
        });
        assert!(second_done_rx
            .recv_timeout(std::time::Duration::from_millis(25))
            .is_err());
        assert_eq!(delivered.load(Ordering::Relaxed), 1);

        let (lock, changed) = &*release;
        *lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
        changed.notify_all();
        first_delivery.join().unwrap();
        writer_done_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();
        writer.join().unwrap();
        second_done_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();
        second_delivery.join().unwrap();
        assert_eq!(delivered.load(Ordering::Relaxed), 2);
        assert!(!lock_retirement_gate(&retirement).allows_item(crashed_id));

        sink(EngineEventIngress::for_item(
            EngineEvent::TitleChanged {
                id,
                title: "late".into(),
            },
            item_token,
        ));
        assert_eq!(delivered.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn lifecycle_reentry_from_delivery_fails_terminally_without_waiting_on_itself() {
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let retirement = Mutex::new(RetirementGate::default());
        let delivery = event_delivery.begin_delivery().unwrap();

        assert!(mutate_lifecycle_gate(&event_delivery, &retirement, |gate| {
            gate.seal_all_profiles()
        })
        .is_none());
        assert!(
            event_delivery
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .sealed
        );
        drop(delivery);
    }

    #[test]
    fn rejected_close_dispatch_revokes_item_and_invokes_fatal_once() {
        let profile = ProfileId::from(102);
        let id = ItemId::from(32);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: Arc::new(|_| {}),
            retirement: retirement.clone(),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        assert_eq!(engine.close(id), NativeDispatch::Rejected);

        assert!(!token.load(Ordering::Acquire));
        assert!(!lock_retirement_gate(&retirement).allows_item(id));
        assert!(lock_retirement_gate(&retirement).retire_all_profiles);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn rejected_initial_layout_dispatch_seals_content_authority_and_invokes_fatal_once() {
        let profile = ProfileId::from(105);
        let id = ItemId::from(35);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(|_| false),
            sink: Arc::new(|_| {}),
            retirement: retirement.clone(),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        assert_eq!(
            engine.set_content(
                1,
                Some(Pane::leaf(id)),
                Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
                Some(id),
            ),
            NativeDispatch::Rejected
        );

        assert!(!token.load(Ordering::Acquire));
        assert!(!lock_retirement_gate(&retirement).allows_item(id));
        assert!(lock_retirement_gate(&retirement).retire_all_profiles);
        assert!(engine.layout_updates.take_batch().is_empty());
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn native_stage_application_failure_is_terminal_instead_of_silent() {
        let profile = ProfileId::from(107);
        let id = ItemId::from(37);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let event_delivery = Arc::new(EventDeliveryGate::default());
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let fatal: Arc<dyn Fn(&'static str) + Send + Sync> = Arc::new(move |_| {
            counted_fatal.fetch_add(1, Ordering::Relaxed);
        });

        assert!(!require_native_layout_application(
            false,
            &event_delivery,
            &retirement,
            &fatal,
        ));

        assert!(!token.load(Ordering::Acquire));
        assert!(lock_retirement_gate(&retirement).retire_all_profiles);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn layout_referencing_an_ended_view_shows_nothing_and_keeps_running() {
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let dispatch_calls = Arc::new(AtomicUsize::new(0));
        let counted_dispatch = dispatch_calls.clone();
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(move |_| {
                counted_dispatch.fetch_add(1, Ordering::Relaxed);
                true
            }),
            sink: Arc::new(|_| {}),
            retirement: retirement.clone(),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        assert_eq!(
            engine.set_content(
                1,
                Some(Pane::leaf(ItemId::from(99))),
                Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
                Some(ItemId::from(99)),
            ),
            NativeDispatch::Rejected
        );

        assert_eq!(dispatch_calls.load(Ordering::Relaxed), 0);
        assert!(!lock_retirement_gate(&retirement).retire_all_profiles);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn bounded_layout_window_registry_overflow_is_terminal() {
        type Task = Box<dyn FnOnce() + Send + 'static>;

        let profile = ProfileId::from(106);
        let id = ItemId::from(36);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let pending = Arc::new(Mutex::new(Vec::<Task>::new()));
        let queued = pending.clone();
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            dispatch: Arc::new(move |task| {
                queued
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(task);
                true
            }),
            sink: Arc::new(|_| {}),
            retirement: retirement.clone(),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        for window in 0..MAX_PENDING_LAYOUT_WINDOWS as u64 {
            assert_eq!(
                engine.set_content(
                    window,
                    Some(Pane::leaf(id)),
                    Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
                    Some(id),
                ),
                NativeDispatch::Scheduled
            );
        }
        assert_eq!(
            engine.set_content(
                MAX_PENDING_LAYOUT_WINDOWS as u64,
                Some(Pane::leaf(id)),
                Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
                Some(id),
            ),
            NativeDispatch::Rejected
        );

        assert_eq!(
            pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len(),
            1
        );
        assert!(!token.load(Ordering::Acquire));
        assert!(lock_retirement_gate(&retirement).retire_all_profiles);
        assert!(engine.layout_updates.take_batch().is_empty());
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn second_stage_host_refusal_is_terminal_instead_of_silent() {
        host::make_unavailable_for_test();
        let profile = ProfileId::from(104);
        let id = ItemId::from(33);
        let retirement = Arc::new(Mutex::new(RetirementGate::default()));
        let token = lock_retirement_gate(&retirement)
            .reserve_item(id, profile)
            .unwrap();
        let fatal_calls = Arc::new(AtomicUsize::new(0));
        let counted_fatal = fatal_calls.clone();
        let engine = WebviewEngine {
            // The outer native-event-loop admission succeeds and executes
            // immediately, while the deliberately absent host rejects its
            // independent bounded admission.
            dispatch: Arc::new(|task| {
                task();
                true
            }),
            sink: Arc::new(|_| {}),
            retirement: retirement.clone(),
            event_delivery: Arc::new(EventDeliveryGate::default()),
            fatal_security_failure: Arc::new(move |_| {
                counted_fatal.fetch_add(1, Ordering::Relaxed);
            }),
            runtime_security_advisories: RuntimeSecurityAdvisories::new(),
            layout_updates: test_layout_updates(),
            tab_preview: TabPreviewSlot::default(),
            stage_motion: StageMotionHints::default(),
            user_content_dispatch: Arc::new(UserContentDispatchGate::default()),
            #[cfg(feature = "agentic-browser")]
            agent_context_port: agent_context_port::AgentContextPortSlot::disabled_for_test(),
        };

        assert_eq!(engine.reload(id), NativeDispatch::Scheduled);
        assert!(!token.load(Ordering::Acquire));
        assert!(lock_retirement_gate(&retirement).retire_all_profiles);
        assert_eq!(fatal_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn public_erasure_admission_is_per_profile_and_bounded() {
        let mut gate = RetirementGate::default();
        let profile = ProfileId::from(103);
        let first = match gate.admit_erasure_attempt(profile) {
            ErasureAdmission::Admitted(active) => active,
            _ => panic!("first erasure attempt must be admitted"),
        };
        assert!(matches!(
            gate.admit_erasure_attempt(profile),
            ErasureAdmission::Duplicate
        ));
        assert_eq!(gate.erasure_attempts.len(), 1);
        first.store(false, Ordering::Release);
        assert!(matches!(
            gate.admit_erasure_attempt(profile),
            ErasureAdmission::Admitted(_)
        ));

        for value in 1..zephium_core::session::MAX_SESSION_PROFILES {
            assert!(matches!(
                gate.admit_erasure_attempt(ProfileId::from(value as u128 + 10_000)),
                ErasureAdmission::Admitted(_)
            ));
        }
        assert_eq!(
            gate.erasure_attempts.len(),
            zephium_core::session::MAX_SESSION_PROFILES
        );
        assert!(matches!(
            gate.admit_erasure_attempt(ProfileId::from(99_999)),
            ErasureAdmission::TerminalCapacity
        ));
        assert!(gate.retire_all_profiles);
        assert_eq!(
            gate.erasure_attempts.len(),
            zephium_core::session::MAX_SESSION_PROFILES
        );
    }
}

/// Enables only fixed, content-free media counters in a public development probe.
/// Active account qualification always disables them, irrespective of environment.
#[cfg(all(target_os = "macos", feature = "native-agentic-semantic-probe"))]
#[doc(hidden)]
pub fn configure_macos_public_media_diagnostic(public: bool, account_active: bool) {
    platform::macos::configure_media_diagnostic(public, account_active);
}
