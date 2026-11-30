#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unreachable, clippy::unwrap_used)
)]

//! Production WebView2 adapter for the fixed semantic isolated world.
//!
//! All CDP syntax lives in the platform-neutral closed protocol module. This
//! adapter contributes only exact COM identity, bounded native string handling,
//! one-command-at-a-time sequencing, document lifecycle cancellation, and
//! callback ownership. Chromium's named document-start worlds grant universal
//! access, so this adapter instead lazily installs the fixed program only after
//! proving a root-frame world created with universal access explicitly denied.

use crate::platform::agent_semantic_cdp_protocol::NetworkQuiet;
use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

use webview2_com::DevToolsProtocolEventReceivedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2CallDevToolsProtocolMethodCompletedHandler,
    ICoreWebView2CallDevToolsProtocolMethodCompletedHandler_Impl,
    ICoreWebView2DevToolsProtocolEventReceiver,
};
use windows_core::{IUnknown, Interface as _, HRESULT, HSTRING, PCWSTR, PWSTR};
use zephium_agentic::{
    SemanticActionAttemptId, SemanticActionRuntimeEvidence, SemanticActionRuntimeFault,
    SemanticActionRuntimeInvocation, SemanticActionRuntimeResultError, SemanticInvocationId,
    SemanticRuntimeInvocation, SemanticRuntimePortFailure, SemanticRuntimeResultError,
    SemanticSnapshot, MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS,
};

use crate::platform::agent_semantic_cdp_protocol::{
    decode_action_response, decode_empty_success, decode_invocation_response, decode_root_frame,
    decode_runtime_install_response, get_frame_tree_command, install_runtime_in_context_command,
    invoke_runtime_command, next_action_command, prepare_action_command, runtime_disable_command,
    runtime_enable_command, ActionCdpReply, FixedSemanticCdpCommand, SemanticCdpInvocationError,
    SemanticContextDiscovery, SemanticExecutionContext, SemanticWorldName, MAX_CONTEXT_EVENT_BYTES,
};

const MAX_CLEANUP_DISABLE_ATTEMPTS: u8 = 1;
static NEXT_SEMANTIC_WORLD: AtomicU64 = AtomicU64::new(1);

fn next_world_name() -> Result<SemanticWorldName, ()> {
    let epoch = NEXT_SEMANTIC_WORLD
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_| ())?;
    let unpredictable = windows_core::GUID::new().map_err(|_| ())?.to_u128();
    SemanticWorldName::from_nonce(epoch, unpredictable).map_err(|_| ())
}

use crate::platform::record_media::{MediaCompletion, MediaInvocation, NativeMediaResult};
use crate::platform::semantic_pixel_privacy::{PixelPrivacyProof, PrivacyCompletion};
enum ReadResult {
    HumanWall(String),
    Observation(Box<SemanticSnapshot>),
    Privacy(PixelPrivacyProof),
    Media(NativeMediaResult),
}
enum ReadInvocation {
    HumanWall,
    Observation(Box<SemanticRuntimeInvocation>),
    Privacy(bool),
    Media(MediaInvocation),
}
impl ReadInvocation {
    fn observation(&self) -> Option<&SemanticRuntimeInvocation> {
        match self {
            Self::Observation(value) => Some(value),
            _ => None,
        }
    }
    fn command(&self, context: &SemanticExecutionContext) -> Option<FixedSemanticCdpCommand> {
        match self {
            Self::HumanWall => {
                crate::platform::agent_semantic_cdp_protocol::invoke_human_wall_command(context)
                    .ok()
            }
            Self::Observation(value) => invoke_runtime_command(context, value).ok(),
            Self::Privacy(public) => {
                crate::platform::agent_semantic_cdp_protocol::invoke_privacy_command_mode(
                    context, *public,
                )
                .ok()
            }
            Self::Media(value) => {
                crate::platform::agent_semantic_cdp_protocol::invoke_media_command(context, value)
                    .ok()
            }
        }
    }
    fn decode(&self, response: &str) -> Result<ReadResult, SemanticCdpInvocationError> {
        match self {
            Self::HumanWall => {
                crate::platform::agent_semantic_cdp_protocol::decode_human_wall_response(response)
                    .map(ReadResult::HumanWall)
            }
            Self::Observation(value) => decode_invocation_response(value, response)
                .map(|snapshot| ReadResult::Observation(Box::new(snapshot))),
            Self::Privacy(public) => {
                crate::platform::agent_semantic_cdp_protocol::decode_privacy_response_mode(
                    response, *public,
                )
                .map(ReadResult::Privacy)
            }
            Self::Media(value) => {
                crate::platform::agent_semantic_cdp_protocol::decode_media_response(value, response)
                    .map(ReadResult::Media)
            }
        }
    }
}
type SemanticCompletion = Box<dyn FnOnce(Result<ReadResult, SemanticRuntimePortFailure>)>;
type NativeCompletion = Box<dyn FnOnce(Result<String, NativeCdpFailure>)>;
type ActionCompletion =
    Box<dyn FnOnce(Result<SemanticActionRuntimeEvidence, AgentSemanticActionRuntimeFailure>)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AgentSemanticRuntimeDispatchError {
    NotReady,
    Busy,
    Exhausted,
    Retired,
}

#[derive(Debug)]
pub(crate) enum AgentSemanticActionRuntimeFailure {
    Dispatch(AgentSemanticRuntimeDispatchError),
    Cancelled,
    DocumentReplaced,
    RendererLost,
    TimedOut,
    Retired,
    Transport,
    Result(SemanticActionRuntimeResultError),
}

fn requires_passive_action_settlement(
    failure: Option<&AgentSemanticActionRuntimeFailure>,
    revoked: bool,
) -> bool {
    // This is lifetime debt for an uncertain dispatched effect, not a delay
    // before independent verification of a successful native terminal.
    revoked
        || matches!(
            failure,
            Some(AgentSemanticActionRuntimeFailure::Result(
                SemanticActionRuntimeResultError::Runtime(fault)
            )) if matches!(super::semantic_action::map_runtime_fault(*fault), zephium_agentic::SemanticActionNativeFailure::AppliedUnverified | zephium_agentic::SemanticActionNativeFailure::FillValueMismatch)
        )
}

struct PendingAction {
    quiet_until: Option<std::time::Instant>,
    evidence: Option<SemanticActionRuntimeEvidence>,
    invocation: SemanticActionRuntimeInvocation,
    document_generation: u64,
    context: SemanticExecutionContext,
    completion: ActionCompletion,
    authority: Option<Rc<dyn Fn() -> bool>>,
    index: u32,
    handed_off: bool,
    revoked: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NativeCdpFailure {
    Native,
    ResponseLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DocumentPhase {
    Loading,
    Ready,
    RendererLost,
    Failed,
    Retired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommandStage {
    GetFrameTree,
    RuntimeEnable,
    CreateIsolatedWorld,
    RuntimeDisable,
    InstallRuntime,
    Invoke,
    CleanupRuntimeDisable,
    ActionPrepare,
    ActionQuiet,
    ActionNext,
    ActionInput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct InFlightCommand {
    document_generation: u64,
    stage: CommandStage,
}

struct PendingInvocation {
    invocation: ReadInvocation,
    completion: SemanticCompletion,
}

struct RuntimeState {
    bound: bool,
    phase: DocumentPhase,
    document_generation: u64,
    world: SemanticWorldName,
    completed_invocations: u16,
    pending: Option<PendingInvocation>,
    pending_action: Option<PendingAction>,
    settling_action: Option<SemanticActionAttemptId>,
    settling_revoked: bool,
    in_flight: Option<InFlightCommand>,
    discovery: Option<SemanticContextDiscovery>,
    installed_context: Option<SemanticExecutionContext>,
    context_events_enabled: bool,
    cleanup_disable_pending: bool,
    cleanup_disable_attempts: u8,
}

impl RuntimeState {
    fn new(world: SemanticWorldName) -> Self {
        Self {
            bound: false,
            phase: DocumentPhase::Loading,
            document_generation: 1,
            world,
            completed_invocations: 0,
            pending: None,
            pending_action: None,
            settling_action: None,
            settling_revoked: false,
            in_flight: None,
            discovery: None,
            installed_context: None,
            context_events_enabled: false,
            cleanup_disable_pending: false,
            cleanup_disable_attempts: 0,
        }
    }
}

struct SharedRuntime {
    state: RefCell<RuntimeState>,
    native: RefCell<Weak<NativeRuntime>>,
}

/// Pre-construction semantic authority. It is created before Wry attaches any
/// navigation handler so the construction-only commit can be lifecycle-bound.
#[derive(Clone)]
pub(crate) struct AgentSemanticRuntimePlan {
    shared: Rc<SharedRuntime>,
}

impl AgentSemanticRuntimePlan {
    pub(crate) fn revoke_document_authority(&self) {
        if let Some(native) = self.native() {
            native.invalidate(
                DocumentPhase::Failed,
                SemanticRuntimePortFailure::DocumentReplaced,
            );
        } else if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            if state.phase != DocumentPhase::Retired {
                state.phase = DocumentPhase::Failed;
            }
        }
    }
    pub(crate) fn begin_document_load(&self) -> Result<(), ()> {
        self.native().ok_or(())?.begin_document_load()
    }
    pub(crate) fn prepare() -> Result<Self, ()> {
        let world = next_world_name()?;
        Ok(Self {
            shared: Rc::new(SharedRuntime {
                state: RefCell::new(RuntimeState::new(world)),
                native: RefCell::new(Weak::new()),
            }),
        })
    }

    pub(crate) fn document_committed(&self) -> Result<(), ()> {
        if let Some(native) = self.native() {
            return native.document_committed();
        }
        let mut state = self.shared.state.try_borrow_mut().map_err(|_| ())?;
        if state.phase != DocumentPhase::Loading {
            if state.phase != DocumentPhase::Retired {
                state.phase = DocumentPhase::Failed;
            }
            return Err(());
        }
        state.phase = DocumentPhase::Ready;
        Ok(())
    }

    pub(crate) fn renderer_lost(&self) {
        if let Some(native) = self.native() {
            native.renderer_lost();
            return;
        }
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            if state.phase != DocumentPhase::Retired {
                state.phase = DocumentPhase::RendererLost;
            }
        }
    }

    pub(crate) fn bind(
        self,
        core: &ICoreWebView2,
        on_invariant_failure: Rc<dyn Fn()>,
        on_callback_panic: Rc<dyn Fn()>,
    ) -> Result<AgentSemanticRuntimeRegistration, ()> {
        {
            let mut state = self.shared.state.try_borrow_mut().map_err(|_| ())?;
            if state.bound {
                return Err(());
            }
            // Claim the one binding permit before the external COM call. A
            // navigation callback may re-enter while the event receiver is
            // registered, but no second controller can bind this plan.
            state.bound = true;
        }
        let native = Rc::new(NativeRuntime {
            core: core.clone(),
            network: Rc::default(),
            shared: self.shared.clone(),
            on_invariant_failure,
            on_callback_panic,
        });
        let events = match register_events(&native) {
            Ok(events) => events,
            Err(_) => {
                if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                    state.bound = false;
                }
                return Err(());
            }
        };
        let stored = self
            .shared
            .native
            .try_borrow_mut()
            .ok()
            .filter(|slot| slot.upgrade().is_none())
            .is_some_and(|mut slot| {
                *slot = Rc::downgrade(&native);
                true
            });
        if !stored {
            let _ = call_cdp_async(
                &native.core,
                crate::platform::agent_semantic_cdp_protocol::network_command(false),
                |_| {},
                native.on_callback_panic.clone(),
            );
            if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                state.bound = false;
            }
            return Err(());
        }
        Ok(AgentSemanticRuntimeRegistration {
            controller: AgentSemanticRuntimeController { native },
            events,
        })
    }

    fn native(&self) -> Option<Rc<NativeRuntime>> {
        self.shared.native.try_borrow().ok()?.upgrade()
    }
}

impl std::fmt::Debug for AgentSemanticRuntimePlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AgentSemanticRuntimePlan([redacted])")
    }
}

#[derive(Clone)]
pub(crate) struct AgentSemanticRuntimeController {
    native: Rc<NativeRuntime>,
}

impl AgentSemanticRuntimeController {
    pub(crate) fn revoke_document_authority(&self) {
        self.native.invalidate(
            DocumentPhase::Failed,
            SemanticRuntimePortFailure::DocumentReplaced,
        );
    }
    pub(crate) fn dispatch_action_guarded(
        &self,
        invocation: SemanticActionRuntimeInvocation,
        authority: Option<Box<dyn Fn() -> bool>>,
        completion: impl FnOnce(Result<SemanticActionRuntimeEvidence, AgentSemanticActionRuntimeFailure>)
            + 'static,
    ) -> Result<(), AgentSemanticRuntimeDispatchError> {
        self.native
            .dispatch_action(invocation, authority, Box::new(completion))
    }

    pub(crate) fn draining_action(&self, attempt: SemanticActionAttemptId) -> bool {
        self.native.shared.state.try_borrow().is_ok_and(|state| {
            state.pending_action.as_ref().is_some_and(|pending| {
                pending.invocation.attempt() == attempt && pending.handed_off && pending.revoked
            })
        })
    }
    pub(crate) fn settling_action(&self, attempt: SemanticActionAttemptId) -> bool {
        self.native.shared.state.try_borrow().is_ok_and(|state| {
            state.pending_action.is_none() && state.settling_action == Some(attempt)
        })
    }
    pub(crate) fn revoked_settling_action(&self, attempt: SemanticActionAttemptId) -> bool {
        self.settling_action(attempt)
            && self
                .native
                .shared
                .state
                .try_borrow()
                .is_ok_and(|state| state.settling_revoked)
    }
    pub(crate) fn timeout_action(&self, attempt: SemanticActionAttemptId) -> bool {
        let matches = self.native.shared.state.try_borrow().is_ok_and(|state| {
            state
                .pending_action
                .as_ref()
                .is_some_and(|pending| pending.invocation.attempt() == attempt)
        });
        if matches {
            self.native.revoke_action();
        }
        matches
    }
    pub(crate) fn dispatch(
        &self,
        invocation: SemanticRuntimeInvocation,
        completion: impl FnOnce(Result<SemanticSnapshot, SemanticRuntimePortFailure>) + 'static,
    ) -> Result<(), SemanticRuntimePortFailure> {
        self.native.dispatch(
            ReadInvocation::Observation(Box::new(invocation)),
            Box::new(move |result| {
                completion(result.and_then(|result| match result {
                    ReadResult::Observation(snapshot) => Ok(*snapshot),
                    ReadResult::Privacy(_) | ReadResult::Media(_) | ReadResult::HumanWall(_) => {
                        Err(SemanticRuntimePortFailure::Transport)
                    }
                }))
            }),
        )
    }

    pub(crate) fn dispatch_media(
        &self,
        plan: &zephium_agentic::SemanticRecordMediaPlan,
        validate: bool,
        fetch: crate::platform::record_media::MediaFetchAttempt,
        completion: MediaCompletion,
    ) {
        let _ = self.native.dispatch(
            ReadInvocation::Media(MediaInvocation::new(plan, validate, fetch)),
            Box::new(move |result| {
                completion(match result {
                    Ok(ReadResult::Media(value)) => Some(value),
                    _ => None,
                })
            }),
        );
    }
    pub(crate) fn sample_human_wall(&self, completion: impl FnOnce(String) + 'static) {
        let _ = self.native.dispatch(
            ReadInvocation::HumanWall,
            Box::new(move |result| {
                completion(match result {
                    Ok(ReadResult::HumanWall(code)) => code,
                    _ => String::new(),
                })
            }),
        );
    }
    pub(crate) fn dispatch_privacy(&self, completion: PrivacyCompletion) {
        self.dispatch_privacy_mode(false, completion);
    }
    pub(crate) fn dispatch_public_privacy(&self, completion: PrivacyCompletion) {
        self.dispatch_privacy_mode(true, completion);
    }
    fn dispatch_privacy_mode(&self, public: bool, completion: PrivacyCompletion) {
        let _ = self.native.dispatch(
            ReadInvocation::Privacy(public),
            Box::new(move |result| {
                completion(match result {
                    Ok(ReadResult::Privacy(proof)) => Some(proof),
                    _ => None,
                })
            }),
        );
    }

    pub(crate) fn begin_document_load(&self) -> Result<(), ()> {
        self.native.begin_document_load()
    }

    pub(crate) fn cancel(&self) {
        self.native.cancel();
    }

    pub(crate) fn timeout(&self, invocation: SemanticInvocationId) -> bool {
        self.native.timeout(invocation)
    }

    pub(crate) fn pending_for_audit(&self) -> Option<bool> {
        self.native.pending_for_audit()
    }

    pub(crate) fn work_drained_for_audit(&self) -> Option<bool> {
        self.native.work_drained_for_audit()
    }

    /// Reports the native lifecycle edge that WebView2 maps from this exact
    /// main-frame `ContentLoading` event. It is content-free and grants no
    /// semantic invocation or screenshot authority by itself.
    pub(crate) fn document_content_available_for_audit(&self) -> Option<bool> {
        let state = self.native.shared.state.try_borrow().ok()?;
        Some(state.bound && state.phase == DocumentPhase::Ready)
    }

    pub(crate) fn attest(&self, core: &ICoreWebView2) -> bool {
        self.native.attest(core)
    }
}

impl std::fmt::Debug for AgentSemanticRuntimeController {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AgentSemanticRuntimeController([native, redacted])")
    }
}

pub(crate) struct AgentSemanticRuntimeRegistration {
    controller: AgentSemanticRuntimeController,
    events: Vec<CdpEventRegistration>,
}

impl AgentSemanticRuntimeRegistration {
    pub(crate) const fn controller(&self) -> &AgentSemanticRuntimeController {
        &self.controller
    }

    /// Retires logical authority and the exact native event callback. No
    /// document-start script registration exists: the fixed runtime is scoped
    /// to the isolated execution context and dies with that document/target.
    pub(crate) fn retire(mut self) -> Result<(), ()> {
        let state_clean = self.controller.native.retire();
        let mut event_clean = true;
        for registration in &mut self.events {
            event_clean &= registration.retire();
        }
        if state_clean && event_clean {
            Ok(())
        } else {
            Err(())
        }
    }
}

impl Drop for AgentSemanticRuntimeRegistration {
    fn drop(&mut self) {
        self.controller.native.retire();
        for registration in &mut self.events {
            let _ = registration.retire();
        }
    }
}

struct NativeRuntime {
    network: Rc<RefCell<NetworkQuiet>>,
    core: ICoreWebView2,
    shared: Rc<SharedRuntime>,
    on_invariant_failure: Rc<dyn Fn()>,
    on_callback_panic: Rc<dyn Fn()>,
}

impl NativeRuntime {
    fn dispatch_action(
        self: &Rc<Self>,
        invocation: SemanticActionRuntimeInvocation,
        authority: Option<Box<dyn Fn() -> bool>>,
        completion: ActionCompletion,
    ) -> Result<(), AgentSemanticRuntimeDispatchError> {
        let refusal = self.shared.state.try_borrow().map_or(
            Some(AgentSemanticRuntimeDispatchError::Busy),
            |state| {
                if state.phase == DocumentPhase::Retired {
                    Some(AgentSemanticRuntimeDispatchError::Retired)
                } else if !state.bound
                    || state.phase != DocumentPhase::Ready
                    || state.installed_context.is_none()
                {
                    Some(AgentSemanticRuntimeDispatchError::NotReady)
                } else if state.pending.is_some()
                    || state.pending_action.is_some()
                    || state.in_flight.is_some()
                {
                    Some(AgentSemanticRuntimeDispatchError::Busy)
                } else if state.completed_invocations >= MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS {
                    Some(AgentSemanticRuntimeDispatchError::Exhausted)
                } else {
                    None
                }
            },
        );
        if let Some(error) = refusal {
            self.invoke_action_completion(
                completion,
                Err(AgentSemanticActionRuntimeFailure::Dispatch(error)),
            );
            return Err(error);
        }
        if authority
            .as_ref()
            .is_some_and(|guard| !self.guard_permitted(guard.as_ref()))
        {
            self.invoke_action_completion(
                completion,
                Err(AgentSemanticActionRuntimeFailure::Cancelled),
            );
            return Ok(());
        }
        let installed = self
            .shared
            .state
            .try_borrow()
            .ok()
            .and_then(|state| state.installed_context.clone());
        let Some(context) = installed else {
            self.invoke_action_completion(
                completion,
                Err(AgentSemanticActionRuntimeFailure::Transport),
            );
            return Err(AgentSemanticRuntimeDispatchError::NotReady);
        };
        let command = prepare_action_command(&context, &invocation);
        let Ok(command) = command else {
            self.invoke_action_completion(
                completion,
                Err(AgentSemanticActionRuntimeFailure::Transport),
            );
            return Ok(());
        };
        let generation = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invoke_action_completion(
                    completion,
                    Err(AgentSemanticActionRuntimeFailure::Transport),
                );
                return Err(AgentSemanticRuntimeDispatchError::Busy);
            };
            state.settling_action = None;
            state.settling_revoked = false;
            let document_generation = state.document_generation;
            state.pending_action = Some(PendingAction {
                quiet_until: invocation.quiet_budget_millis().map(|ms| {
                    std::time::Instant::now() + std::time::Duration::from_millis(ms.into())
                }),
                evidence: None,
                invocation,
                document_generation,
                context,
                completion,
                authority: authority.map(Rc::from),
                index: 0,
                handed_off: false,
                revoked: false,
            });
            state.document_generation
        };
        if self
            .dispatch_action_native(generation, CommandStage::ActionPrepare, command)
            .is_err()
        {
            self.finish_action(Err(AgentSemanticActionRuntimeFailure::Transport));
        }
        Ok(())
    }

    fn dispatch_action_native(
        self: &Rc<Self>,
        generation: u64,
        stage: CommandStage,
        command: FixedSemanticCdpCommand,
    ) -> Result<(), ()> {
        let permitted = self.action_permitted();
        if stage == CommandStage::ActionInput && !permitted {
            self.revoke_action();
            return self.dispatch_action_next();
        }
        if stage == CommandStage::ActionPrepare && !permitted {
            self.finish_action(Err(AgentSemanticActionRuntimeFailure::Cancelled));
            return Ok(());
        }
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            if let Some(pending) = state.pending_action.as_mut() {
                pending.handed_off = true;
            }
        }
        self.dispatch_command(generation, stage, command)
    }

    fn guard_permitted(&self, guard: &dyn Fn() -> bool) -> bool {
        match std::panic::catch_unwind(AssertUnwindSafe(guard)) {
            Ok(permitted) => permitted,
            Err(_) => {
                self.callback_panicked();
                false
            }
        }
    }

    fn action_permitted(&self) -> bool {
        let Some((attempt, authority)) = self.shared.state.try_borrow().ok().and_then(|state| {
            let pending = state.pending_action.as_ref()?;
            (!pending.revoked && state.phase == DocumentPhase::Ready)
                .then(|| (pending.invocation.attempt(), pending.authority.clone()))
        }) else {
            return false;
        };
        // External authority can re-enter the native host. Never hold its state
        // borrow while invoking it, and rejoin the same attempt after it returns.
        if authority
            .as_ref()
            .is_some_and(|guard| !self.guard_permitted(guard.as_ref()))
        {
            return false;
        }
        self.shared.state.try_borrow().is_ok_and(|state| {
            state.phase == DocumentPhase::Ready
                && state.pending_action.as_ref().is_some_and(|pending| {
                    !pending.revoked && pending.invocation.attempt() == attempt
                })
        })
    }

    fn revoke_action(&self) {
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            if let Some(pending) = state.pending_action.as_mut() {
                pending.revoked = true;
            }
            if state.settling_action.is_some() {
                state.settling_revoked = true;
            }
        }
    }

    fn dispatch_action_next(self: &Rc<Self>) -> Result<(), ()> {
        if !self.action_permitted() {
            self.revoke_action();
        }
        let command = self.shared.state.try_borrow().ok().and_then(|state| {
            let pending = state.pending_action.as_ref()?;
            let abort = pending.revoked;
            next_action_command(&pending.context, &pending.invocation, pending.index, abort)
                .ok()
                .map(|command| (state.document_generation, command))
        });
        let Some((generation, command)) = command else {
            return Err(());
        };
        self.dispatch_action_native(generation, CommandStage::ActionNext, command)
    }

    fn handle_action_stage(
        self: &Rc<Self>,
        stage: CommandStage,
        outcome: Result<String, NativeCdpFailure>,
    ) {
        let response = match outcome {
            Ok(response) => response,
            Err(_) => {
                self.finish_action(Err(AgentSemanticActionRuntimeFailure::Result(
                    SemanticActionRuntimeResultError::Runtime(
                        SemanticActionRuntimeFault::AppliedUnverified,
                    ),
                )));
                return;
            }
        };
        if stage == CommandStage::ActionQuiet {
            let evidence = self
                .shared
                .state
                .borrow_mut()
                .pending_action
                .as_mut()
                .and_then(|pending| pending.evidence.take());
            if let Some(evidence) = evidence
                .filter(|_| crate::platform::agent_semantic_cdp_protocol::quiet_response(&response))
            {
                self.settle_network(evidence);
            } else {
                self.finish_action(Err(AgentSemanticActionRuntimeFailure::Result(
                    SemanticActionRuntimeResultError::Runtime(
                        SemanticActionRuntimeFault::AppliedUnverifiedPostcondition,
                    ),
                )));
            }
            return;
        }
        if stage == CommandStage::ActionInput {
            if decode_empty_success(&response).is_err() || self.dispatch_action_next().is_err() {
                self.finish_action(Err(AgentSemanticActionRuntimeFailure::Result(
                    SemanticActionRuntimeResultError::Runtime(
                        SemanticActionRuntimeFault::AppliedUnverified,
                    ),
                )));
            }
            return;
        }
        let decoded = self.shared.state.try_borrow().ok().and_then(|state| {
            state.pending_action.as_ref().map(|pending| {
                decode_action_response(&pending.invocation, pending.index, &response)
            })
        });
        match decoded {
            Some(Ok(ActionCdpReply::Terminal(Ok(evidence)))) => self.settle_network(evidence),
            Some(Ok(ActionCdpReply::Terminal(outcome))) => {
                self.finish_action(outcome.map_err(AgentSemanticActionRuntimeFailure::Result))
            }
            Some(Ok(ActionCdpReply::Input(command))) => {
                let generation = {
                    let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                        self.invariant_failed();
                        return;
                    };
                    if let Some(pending) = state.pending_action.as_mut() {
                        pending.index = pending.index.saturating_add(1);
                    }
                    state.document_generation
                };
                if self
                    .dispatch_action_native(generation, CommandStage::ActionInput, command)
                    .is_err()
                {
                    self.finish_action(Err(AgentSemanticActionRuntimeFailure::Result(
                        SemanticActionRuntimeResultError::Runtime(
                            SemanticActionRuntimeFault::AppliedUnverified,
                        ),
                    )));
                }
            }
            _ => self.finish_action(Err(AgentSemanticActionRuntimeFailure::Result(
                SemanticActionRuntimeResultError::Runtime(
                    SemanticActionRuntimeFault::AppliedUnverified,
                ),
            ))),
        }
    }

    fn settle_network(self: &Rc<Self>, evidence: SemanticActionRuntimeEvidence) {
        let wait = {
            let mut state = self.shared.state.borrow_mut();
            let ready = state.phase == DocumentPhase::Ready;
            state.pending_action.as_mut().and_then(|pending| {
                let left = pending
                    .quiet_until?
                    .saturating_duration_since(std::time::Instant::now())
                    .as_millis();
                if !ready
                    || pending.revoked
                    || left <= 150
                    || self.network.borrow().quiet(std::time::Instant::now())
                {
                    return None;
                }
                let command = crate::platform::agent_semantic_cdp_protocol::quiet_command(
                    &pending.context,
                    left as u32,
                )
                .ok()?;
                pending.evidence = Some(evidence);
                Some((pending.document_generation, command))
            })
        };
        if let Some((generation, command)) = wait {
            if self
                .dispatch_action_native(generation, CommandStage::ActionQuiet, command)
                .is_ok()
            {
                return;
            }
        }
        self.finish_action(Ok(evidence));
    }

    fn finish_action(
        &self,
        mut outcome: Result<SemanticActionRuntimeEvidence, AgentSemanticActionRuntimeFailure>,
    ) {
        let pending = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            let pending = state.pending_action.take();
            if let Some(pending) = pending.as_ref() {
                if state.document_generation == pending.document_generation {
                    state.completed_invocations = state.completed_invocations.saturating_add(1);
                }
                if outcome.is_ok()
                    && pending.quiet_until.is_some_and(|until| {
                        let now = std::time::Instant::now();
                        now >= until || !self.network.borrow().quiet(now)
                    })
                {
                    outcome = Err(AgentSemanticActionRuntimeFailure::Result(
                        SemanticActionRuntimeResultError::Runtime(
                            SemanticActionRuntimeFault::AppliedUnverifiedPostcondition,
                        ),
                    ));
                }
                if pending.revoked {
                    if state.phase == DocumentPhase::Ready
                        && state.document_generation == pending.document_generation
                    {
                        state.phase = DocumentPhase::Failed;
                    }
                    // A late successful reply cannot restore revoked action authority.
                    // Native input already handed off is indeterminate and cannot retry.
                    outcome = Err(AgentSemanticActionRuntimeFailure::Result(
                        SemanticActionRuntimeResultError::Runtime(
                            SemanticActionRuntimeFault::AppliedUnverified,
                        ),
                    ));
                }
                state.settling_action =
                    requires_passive_action_settlement(outcome.as_ref().err(), pending.revoked)
                        .then_some(pending.invocation.attempt());
                state.settling_revoked = pending.revoked && state.settling_action.is_some();
            }
            pending
        };
        if let Some(pending) = pending {
            self.invoke_action_completion(pending.completion, outcome);
        }
    }

    fn invoke_action_completion(
        &self,
        completion: ActionCompletion,
        outcome: Result<SemanticActionRuntimeEvidence, AgentSemanticActionRuntimeFailure>,
    ) {
        if std::panic::catch_unwind(AssertUnwindSafe(|| completion(outcome))).is_err() {
            self.callback_panicked();
        }
    }

    fn dispatch(
        self: &Rc<Self>,
        invocation: ReadInvocation,
        completion: SemanticCompletion,
    ) -> Result<(), SemanticRuntimePortFailure> {
        let refusal = {
            let state = match self.shared.state.try_borrow() {
                Ok(state) => state,
                Err(_) => {
                    self.invoke_completion(completion, Err(SemanticRuntimePortFailure::Transport));
                    self.invariant_failed();
                    return Err(SemanticRuntimePortFailure::Transport);
                }
            };
            if !state.bound || state.phase == DocumentPhase::Loading {
                Some(SemanticRuntimePortFailure::NotReady)
            } else if state.phase == DocumentPhase::RendererLost {
                Some(SemanticRuntimePortFailure::RendererLost)
            } else if state.phase == DocumentPhase::Retired {
                Some(SemanticRuntimePortFailure::Retired)
            } else if state.phase == DocumentPhase::Failed {
                Some(SemanticRuntimePortFailure::Transport)
            } else if state.pending.is_some()
                || state.pending_action.is_some()
                || state.in_flight.is_some()
            {
                Some(SemanticRuntimePortFailure::ResourceExhausted)
            } else if !matches!(invocation, ReadInvocation::HumanWall)
                && state.completed_invocations >= MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS
            {
                Some(SemanticRuntimePortFailure::InvocationLimit)
            } else {
                None
            }
        };
        if let Some(failure) = refusal {
            self.invoke_completion(completion, Err(failure));
            return Err(failure);
        }

        let (generation, installed_context) = {
            let mut state = match self.shared.state.try_borrow_mut() {
                Ok(state) => state,
                Err(_) => {
                    self.invoke_completion(completion, Err(SemanticRuntimePortFailure::Transport));
                    self.invariant_failed();
                    return Err(SemanticRuntimePortFailure::Transport);
                }
            };
            let generation = state.document_generation;
            state.settling_action = None;
            state.settling_revoked = false;
            state.pending = Some(PendingInvocation {
                invocation,
                completion,
            });
            (generation, state.installed_context.clone())
        };
        let command = match installed_context.as_ref() {
            Some(context) => self
                .shared
                .state
                .try_borrow()
                .ok()
                .and_then(|state| state.pending.as_ref()?.invocation.command(context)),
            None => Some(get_frame_tree_command()),
        };
        let stage = if installed_context.is_some() {
            CommandStage::Invoke
        } else {
            CommandStage::GetFrameTree
        };
        if command
            .ok_or(())
            .and_then(|command| self.dispatch_command(generation, stage, command))
            .is_err()
        {
            self.fail_current(SemanticRuntimePortFailure::Transport, true);
            return Err(SemanticRuntimePortFailure::Transport);
        }
        Ok(())
    }

    fn document_committed(&self) -> Result<(), ()> {
        let mut state = self.shared.state.try_borrow_mut().map_err(|_| ())?;
        if !state.bound || state.phase != DocumentPhase::Loading {
            if state.phase != DocumentPhase::Retired {
                state.phase = DocumentPhase::Failed;
            }
            drop(state);
            self.invariant_failed();
            return Err(());
        }
        state.phase = DocumentPhase::Ready;
        Ok(())
    }

    fn begin_document_load(self: &Rc<Self>) -> Result<(), ()> {
        self.revoke_action();
        {
            let state = self.shared.state.try_borrow().map_err(|_| ())?;
            if !state.bound || state.phase == DocumentPhase::Retired {
                return Err(());
            }
        }
        // Blink caches an inspector world by frame and name. A new name per
        // document prevents a cross-origin navigation from reusing the prior
        // world's security origin even if the underlying LocalFrame survives.
        let next_world = next_world_name()?;
        let completion = {
            let mut state = self.shared.state.try_borrow_mut().map_err(|_| ())?;
            if !state.bound || state.phase == DocumentPhase::Retired {
                return Err(());
            }
            state.document_generation = state.document_generation.checked_add(1).ok_or(())?;
            state.world = next_world;
            state.phase = DocumentPhase::Loading;
            state.completed_invocations = 0;
            state.discovery = None;
            state.installed_context = None;
            state.cleanup_disable_pending |= state.context_events_enabled;
            state.pending.take().map(|pending| pending.completion)
        };
        if let Some(completion) = completion {
            self.invoke_completion(
                completion,
                Err(SemanticRuntimePortFailure::DocumentReplaced),
            );
        }
        self.maybe_dispatch_cleanup_disable();
        Ok(())
    }

    fn renderer_lost(self: &Rc<Self>) {
        self.invalidate(
            DocumentPhase::RendererLost,
            SemanticRuntimePortFailure::RendererLost,
        );
    }

    fn cancel(self: &Rc<Self>) {
        self.invalidate(DocumentPhase::Failed, SemanticRuntimePortFailure::Cancelled);
    }

    fn timeout(self: &Rc<Self>, invocation: SemanticInvocationId) -> bool {
        let completion = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return false;
            };
            if state.pending.as_ref().is_none_or(|pending| {
                pending
                    .invocation
                    .observation()
                    .is_none_or(|current| current.invocation() != invocation)
            }) {
                return false;
            }
            state.phase = DocumentPhase::Failed;
            state.discovery = None;
            state.installed_context = None;
            state.cleanup_disable_pending |= state.context_events_enabled;
            state.pending.take().map(|pending| pending.completion)
        };
        if let Some(completion) = completion {
            self.invoke_completion(completion, Err(SemanticRuntimePortFailure::TimedOut));
        }
        self.maybe_dispatch_cleanup_disable();
        true
    }

    fn retire(self: &Rc<Self>) -> bool {
        if self
            .shared
            .state
            .try_borrow()
            .is_ok_and(|state| state.phase != DocumentPhase::Retired)
        {
            let _ = call_cdp_async(
                &self.core,
                crate::platform::agent_semantic_cdp_protocol::network_command(false),
                |_| {},
                self.on_callback_panic.clone(),
            );
        }
        let (completion, contradictory_retirement) = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return false;
            };
            let already_retired = state.phase == DocumentPhase::Retired;
            state.phase = DocumentPhase::Retired;
            state.bound = false;
            state.discovery = None;
            state.installed_context = None;
            state.context_events_enabled = false;
            state.cleanup_disable_pending = false;
            state.cleanup_disable_attempts = 0;
            state.settling_action = None;
            state.settling_revoked = false;
            let completion = state.pending.take().map(|pending| pending.completion);
            let contradictory_retirement = already_retired && completion.is_some();
            (completion, contradictory_retirement)
        };
        // Publish retirement before invoking external action completion. A
        // reentrant callback cannot admit a replacement action during close.
        self.finish_action(Err(AgentSemanticActionRuntimeFailure::Retired));
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            state.settling_action = None;
            state.settling_revoked = false;
        }
        if let Some(completion) = completion {
            self.invoke_completion(completion, Err(SemanticRuntimePortFailure::Retired));
        }
        if contradictory_retirement {
            self.invariant_failed();
        }
        true
    }

    fn pending_for_audit(&self) -> Option<bool> {
        let state = self.shared.state.try_borrow().ok()?;
        let pending = state.pending.is_some() || state.pending_action.is_some();
        let active_command = state.in_flight.is_some();
        let waiting_for_context =
            pending && !active_command && state.context_events_enabled && state.discovery.is_some();
        let stale_native_work = !pending
            && active_command
            && state.phase != DocumentPhase::Ready
            && state.discovery.is_none();
        let reporting_is_owned = !state.context_events_enabled
            || (pending && state.discovery.is_some())
            || state.cleanup_disable_pending;
        let valid = state.bound
            && state.completed_invocations <= MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS
            && state.cleanup_disable_attempts <= MAX_CLEANUP_DISABLE_ATTEMPTS
            && (pending == active_command || waiting_for_context || stale_native_work)
            && reporting_is_owned
            && (!matches!(
                state.phase,
                DocumentPhase::RendererLost | DocumentPhase::Failed | DocumentPhase::Retired
            ) || ((state.pending.is_none() || state.pending_action.is_some())
                && state.discovery.is_none()));
        valid.then_some(pending)
    }

    fn work_drained_for_audit(&self) -> Option<bool> {
        let state = self.shared.state.try_borrow().ok()?;
        let drained = state.pending.is_none()
            && state.pending_action.is_none()
            && state.in_flight.is_none()
            && state.discovery.is_none()
            && !state.context_events_enabled
            && !state.cleanup_disable_pending;
        let valid = state.bound
            && state.completed_invocations <= MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS
            && state.cleanup_disable_attempts <= MAX_CLEANUP_DISABLE_ATTEMPTS
            && state.phase != DocumentPhase::Retired;
        valid.then_some(drained)
    }

    fn attest(self: &Rc<Self>, core: &ICoreWebView2) -> bool {
        same_interface(&self.core, core)
            && self
                .shared
                .native
                .try_borrow()
                .ok()
                .and_then(|native| native.upgrade())
                .is_some_and(|native| Rc::ptr_eq(&native, self))
            && self.pending_for_audit().is_some()
    }

    fn invalidate(self: &Rc<Self>, phase: DocumentPhase, failure: SemanticRuntimePortFailure) {
        self.revoke_action();
        let completion = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            state.phase = phase;
            state.discovery = None;
            state.installed_context = None;
            state.cleanup_disable_pending |= state.context_events_enabled;
            state.pending.take().map(|pending| pending.completion)
        };
        if let Some(completion) = completion {
            self.invoke_completion(completion, Err(failure));
        }
        self.maybe_dispatch_cleanup_disable();
    }

    fn dispatch_command(
        self: &Rc<Self>,
        document_generation: u64,
        stage: CommandStage,
        command: FixedSemanticCdpCommand,
    ) -> Result<(), ()> {
        {
            let mut state = self.shared.state.try_borrow_mut().map_err(|_| ())?;
            if state.in_flight.is_some() {
                return Err(());
            }
            if stage == CommandStage::RuntimeEnable {
                state.context_events_enabled = true;
                state.cleanup_disable_pending = false;
                state.cleanup_disable_attempts = 0;
            }
            state.in_flight = Some(InFlightCommand {
                document_generation,
                stage,
            });
        }
        let weak = Rc::downgrade(self);
        let callback_panicked = self.on_callback_panic.clone();
        let dispatched = call_cdp_async(
            &self.core,
            command,
            move |outcome| {
                if let Some(native) = weak.upgrade() {
                    native.on_command_completion(document_generation, stage, outcome);
                }
            },
            callback_panicked,
        );
        if dispatched.is_err() {
            if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                if state.in_flight
                    == Some(InFlightCommand {
                        document_generation,
                        stage,
                    })
                {
                    state.in_flight = None;
                    if stage == CommandStage::RuntimeEnable {
                        state.context_events_enabled = false;
                    }
                }
            }
            return Err(());
        }
        Ok(())
    }

    fn on_command_completion(
        self: &Rc<Self>,
        document_generation: u64,
        stage: CommandStage,
        outcome: Result<String, NativeCdpFailure>,
    ) {
        let current = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            let expected = InFlightCommand {
                document_generation,
                stage,
            };
            if state.in_flight != Some(expected) {
                drop(state);
                self.invariant_failed();
                return;
            }
            state.in_flight = None;
            state.document_generation == document_generation
                && state.phase == DocumentPhase::Ready
                && (state.pending.is_some() || state.pending_action.is_some())
        };

        if stage == CommandStage::CleanupRuntimeDisable {
            self.handle_disable_completion(outcome, true);
            return;
        }

        if matches!(
            stage,
            CommandStage::ActionQuiet
                | CommandStage::ActionPrepare
                | CommandStage::ActionNext
                | CommandStage::ActionInput
        ) {
            self.handle_action_stage(stage, outcome);
            return;
        }

        if !current {
            self.handle_stale_completion(stage, outcome);
            return;
        }
        if stage == CommandStage::RuntimeEnable && outcome.is_ok() {
            if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                state.context_events_enabled = true;
                state.cleanup_disable_pending = false;
                state.cleanup_disable_attempts = 0;
            } else {
                self.fail_current(SemanticRuntimePortFailure::Transport, true);
                return;
            }
        }
        let response = match outcome {
            Ok(response) => response,
            Err(_) => {
                self.fail_current(SemanticRuntimePortFailure::Transport, true);
                return;
            }
        };
        match stage {
            CommandStage::GetFrameTree => {
                let root = match decode_root_frame(&response) {
                    Ok(root) => root,
                    Err(_) => {
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    }
                };
                let discovery = match self.shared.state.try_borrow() {
                    Ok(state) => SemanticContextDiscovery::new(state.world.clone(), root),
                    Err(_) => {
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    }
                };
                if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                    state.discovery = Some(discovery);
                } else {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                }
                let _ = self.dispatch_or_fail(
                    document_generation,
                    CommandStage::RuntimeEnable,
                    runtime_enable_command(),
                );
            }
            CommandStage::RuntimeEnable => {
                if decode_empty_success(&response).is_err() {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                }
                let command = self
                    .shared
                    .state
                    .try_borrow()
                    .ok()
                    .and_then(|state| state.discovery.as_ref()?.create_world_command().ok());
                let Some(command) = command else {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                };
                let _ = self.dispatch_or_fail(
                    document_generation,
                    CommandStage::CreateIsolatedWorld,
                    command,
                );
            }
            CommandStage::CreateIsolatedWorld => {
                let ready = {
                    let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    };
                    let Some(discovery) = state.discovery.as_mut() else {
                        drop(state);
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    };
                    if discovery.record_created_context(&response).is_err() {
                        drop(state);
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    }
                    discovery.resolved().ok().flatten().is_some()
                };
                if ready {
                    let _ = self.dispatch_or_fail(
                        document_generation,
                        CommandStage::RuntimeDisable,
                        runtime_disable_command(),
                    );
                }
            }
            CommandStage::RuntimeDisable => {
                if decode_empty_success(&response).is_err() {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                }
                let context = {
                    let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                        self.fail_current(SemanticRuntimePortFailure::Transport, true);
                        return;
                    };
                    state.context_events_enabled = false;
                    state.cleanup_disable_pending = false;
                    state.cleanup_disable_attempts = 0;
                    let context = state
                        .discovery
                        .as_ref()
                        .and_then(|discovery| discovery.resolved().ok().flatten());
                    state.discovery = None;
                    state.installed_context = context.clone();
                    context
                };
                let Some(context) = context else {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                };
                let command = install_runtime_in_context_command(&context).ok();
                let Some(command) = command else {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                };
                let _ = self.dispatch_or_fail(
                    document_generation,
                    CommandStage::InstallRuntime,
                    command,
                );
            }
            CommandStage::InstallRuntime => {
                if decode_runtime_install_response(&response).is_err() {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                }
                let command = self.shared.state.try_borrow().ok().and_then(|state| {
                    let context = state.installed_context.as_ref()?;
                    state.pending.as_ref()?.invocation.command(context)
                });
                let Some(command) = command else {
                    self.fail_current(SemanticRuntimePortFailure::Transport, true);
                    return;
                };
                let _ = self.dispatch_or_fail(document_generation, CommandStage::Invoke, command);
            }
            CommandStage::Invoke => self.settle_invocation(response),
            CommandStage::CleanupRuntimeDisable => {
                self.invariant_failed();
            }
            CommandStage::ActionQuiet
            | CommandStage::ActionPrepare
            | CommandStage::ActionNext
            | CommandStage::ActionInput => self.invariant_failed(),
        }
    }

    fn handle_stale_completion(
        self: &Rc<Self>,
        stage: CommandStage,
        outcome: Result<String, NativeCdpFailure>,
    ) {
        match stage {
            CommandStage::RuntimeEnable if outcome.is_ok() => {
                let valid = outcome
                    .as_deref()
                    .is_ok_and(|response| decode_empty_success(response).is_ok());
                if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                    state.context_events_enabled = true;
                    state.cleanup_disable_pending = true;
                }
                if !valid {
                    self.invariant_failed();
                }
            }
            CommandStage::RuntimeDisable | CommandStage::CleanupRuntimeDisable => {
                self.handle_disable_completion(
                    outcome,
                    stage == CommandStage::CleanupRuntimeDisable,
                );
                return;
            }
            CommandStage::GetFrameTree
            | CommandStage::RuntimeEnable
            | CommandStage::CreateIsolatedWorld
            | CommandStage::InstallRuntime
            | CommandStage::Invoke => {}
            CommandStage::ActionQuiet
            | CommandStage::ActionPrepare
            | CommandStage::ActionNext
            | CommandStage::ActionInput => {}
        }
        self.maybe_dispatch_cleanup_disable();
    }

    fn handle_disable_completion(
        self: &Rc<Self>,
        outcome: Result<String, NativeCdpFailure>,
        cleanup_attempt: bool,
    ) {
        let valid = outcome
            .as_deref()
            .is_ok_and(|response| decode_empty_success(response).is_ok());
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            state.discovery = None;
            if valid {
                state.context_events_enabled = false;
                state.cleanup_disable_pending = false;
                state.cleanup_disable_attempts = 0;
            } else {
                state.cleanup_disable_pending |= state.context_events_enabled;
                state.installed_context = None;
                if state.phase != DocumentPhase::Retired {
                    state.phase = DocumentPhase::Failed;
                }
            }
        } else {
            self.invariant_failed();
            return;
        }
        if !valid {
            self.invariant_failed();
            if !cleanup_attempt {
                self.maybe_dispatch_cleanup_disable();
            }
        }
    }

    fn dispatch_or_fail(
        self: &Rc<Self>,
        document_generation: u64,
        stage: CommandStage,
        command: FixedSemanticCdpCommand,
    ) -> Result<(), ()> {
        if self
            .dispatch_command(document_generation, stage, command)
            .is_err()
        {
            self.fail_current(SemanticRuntimePortFailure::Transport, true);
            Err(())
        } else {
            Ok(())
        }
    }

    fn on_context_created(self: &Rc<Self>, event_json: &str) {
        let (generation, ready) = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            if !state.context_events_enabled
                || state.phase != DocumentPhase::Ready
                || state.pending.is_none()
            {
                return;
            }
            let Some(discovery) = state.discovery.as_mut() else {
                drop(state);
                self.fail_current(SemanticRuntimePortFailure::Transport, true);
                return;
            };
            if discovery.observe_context_created(event_json).is_err() {
                drop(state);
                self.fail_current(SemanticRuntimePortFailure::Transport, true);
                return;
            }
            let ready = discovery.resolved().ok().flatten().is_some();
            (
                state.document_generation,
                ready && state.in_flight.is_none(),
            )
        };
        if ready {
            let _ = self.dispatch_or_fail(
                generation,
                CommandStage::RuntimeDisable,
                runtime_disable_command(),
            );
        }
    }

    fn settle_invocation(&self, response: String) {
        let (completion, outcome, invariant_failed) = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            let Some(pending) = state.pending.take() else {
                drop(state);
                self.invariant_failed();
                return;
            };
            let outcome = pending.invocation.decode(&response);
            let (outcome, recoverable) = match outcome {
                Ok(snapshot) => (Ok(snapshot), true),
                Err(SemanticCdpInvocationError::Result(error)) => {
                    let recoverable = matches!(error, SemanticRuntimeResultError::Runtime(_));
                    (Err(SemanticRuntimePortFailure::Result(error)), recoverable)
                }
                Err(SemanticCdpInvocationError::Protocol(_)) => {
                    (Err(SemanticRuntimePortFailure::Transport), false)
                }
            };
            let completed = state.completed_invocations.checked_add(u16::from(!matches!(
                pending.invocation,
                ReadInvocation::HumanWall
            )));
            let count_valid =
                completed.filter(|count| *count <= MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS);
            if let Some(completed) = count_valid {
                state.completed_invocations = completed;
            }
            if !recoverable || count_valid.is_none() {
                state.phase = DocumentPhase::Failed;
                state.installed_context = None;
            }
            (
                pending.completion,
                if count_valid.is_some() {
                    outcome
                } else {
                    Err(SemanticRuntimePortFailure::Transport)
                },
                !recoverable || count_valid.is_none(),
            )
        };
        self.invoke_completion(completion, outcome);
        if invariant_failed {
            self.invariant_failed();
        }
    }

    fn fail_current(self: &Rc<Self>, failure: SemanticRuntimePortFailure, invariant: bool) {
        let completion = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            state.phase = DocumentPhase::Failed;
            state.discovery = None;
            state.installed_context = None;
            state.cleanup_disable_pending |= state.context_events_enabled;
            state.pending.take().map(|pending| pending.completion)
        };
        if let Some(completion) = completion {
            self.invoke_completion(completion, Err(failure));
        }
        if invariant {
            self.invariant_failed();
        }
        self.maybe_dispatch_cleanup_disable();
    }

    fn maybe_dispatch_cleanup_disable(self: &Rc<Self>) {
        let generation = {
            let Ok(mut state) = self.shared.state.try_borrow_mut() else {
                self.invariant_failed();
                return;
            };
            if !state.cleanup_disable_pending
                || !state.context_events_enabled
                || state.in_flight.is_some()
                || state.phase == DocumentPhase::Retired
            {
                return;
            }
            if state.cleanup_disable_attempts >= MAX_CLEANUP_DISABLE_ATTEMPTS {
                drop(state);
                self.invariant_failed();
                return;
            }
            state.cleanup_disable_attempts += 1;
            state.document_generation
        };
        if self
            .dispatch_command(
                generation,
                CommandStage::CleanupRuntimeDisable,
                runtime_disable_command(),
            )
            .is_err()
        {
            if let Ok(mut state) = self.shared.state.try_borrow_mut() {
                state.phase = DocumentPhase::Failed;
            }
            self.invariant_failed();
        }
    }

    fn invoke_completion(
        &self,
        completion: SemanticCompletion,
        outcome: Result<ReadResult, SemanticRuntimePortFailure>,
    ) {
        if std::panic::catch_unwind(AssertUnwindSafe(|| completion(outcome))).is_err() {
            self.callback_panicked();
        }
    }

    fn invariant_failed(&self) {
        if std::panic::catch_unwind(AssertUnwindSafe(|| (self.on_invariant_failure)())).is_err() {
            self.callback_panicked();
        }
    }

    fn callback_panicked(&self) {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| (self.on_callback_panic)()));
    }
}

fn register_events(native: &Rc<NativeRuntime>) -> Result<Vec<CdpEventRegistration>, ()> {
    let weak = Rc::downgrade(native);
    let context_event = register_event(
        &native.core,
        "Runtime.executionContextCreated",
        move |event| {
            if let Some(native) = weak.upgrade() {
                match event {
                    Some(event) => native.on_context_created(event),
                    None => native.fail_current(SemanticRuntimePortFailure::Transport, true),
                }
            }
        },
    )
    .map_err(|_| ())?;
    let mut events = register_network(
        &native.core,
        &native.network,
        native.on_callback_panic.clone(),
    )?;
    events.push(context_event);
    Ok(events)
}

pub(super) fn register_network(
    core: &ICoreWebView2,
    network: &Rc<RefCell<NetworkQuiet>>,
    on_panic: Rc<dyn Fn()>,
) -> Result<Vec<CdpEventRegistration>, ()> {
    let events = [
        "Network.requestWillBeSent",
        "Network.loadingFinished",
        "Network.loadingFailed",
    ]
    .into_iter()
    .map(|name| {
        let state = network.clone();
        register_event(core, name, move |event| {
            let mut state = state.borrow_mut();
            match event {
                Some(event) => state.event(
                    name == "Network.requestWillBeSent",
                    event,
                    std::time::Instant::now(),
                ),
                None => state.invalid = true,
            }
        })
    })
    .collect::<windows_core::Result<Vec<_>>>()
    .map_err(|_| ())?;
    let state = network.clone();
    call_cdp_async(
        core,
        crate::platform::agent_semantic_cdp_protocol::network_command(true),
        move |result| {
            state.borrow_mut().enabled =
                result.is_ok_and(|response| decode_empty_success(&response).is_ok());
        },
        on_panic,
    )
    .map_err(|_| ())?;
    Ok(events)
}

fn register_event(
    core: &ICoreWebView2,
    name: &'static str,
    receive: impl Fn(Option<&str>) + 'static,
) -> windows_core::Result<CdpEventRegistration> {
    let event_name = HSTRING::from(name);
    // SAFETY: the live STA core returns an owned receiver for the supplied event name.
    let receiver = unsafe { core.GetDevToolsProtocolEventReceiver(&event_name)? };
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
        let event = args.and_then(|args| {
            let mut raw = PWSTR::null();
            // SAFETY: WebView2 owns the live arguments. The helper frees the returned string.
            unsafe { args.ParameterObjectAsJson(&mut raw) }.ok()?;
            super::take_pwstr_bounded(raw, MAX_CONTEXT_EVENT_BYTES, MAX_CONTEXT_EVENT_BYTES)
        });
        receive(event.as_deref());
        Ok(())
    }));
    let mut token = 0_i64;
    // SAFETY: receiver and handler are live reference-counted COM interfaces;
    // `token` is exact writable out storage. The registration retains the
    // handler until removal and returns its matching token synchronously.
    unsafe { receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)? };
    Ok(CdpEventRegistration {
        receiver,
        token,
        retired: false,
    })
}

pub(super) struct CdpEventRegistration {
    receiver: ICoreWebView2DevToolsProtocolEventReceiver,
    token: i64,
    retired: bool,
}

impl CdpEventRegistration {
    fn retire(&mut self) -> bool {
        if self.retired {
            return false;
        }
        self.retired = true;
        // SAFETY: `receiver` remains live and `token` is the exact value
        // returned by its successful add call; retirement is single-shot.
        unsafe {
            self.receiver
                .remove_DevToolsProtocolEventReceived(self.token)
                .is_ok()
        }
    }
}

impl Drop for CdpEventRegistration {
    fn drop(&mut self) {
        if !self.retired {
            let _ = self.retire();
        }
    }
}

fn same_interface(left: &ICoreWebView2, right: &ICoreWebView2) -> bool {
    left.cast::<IUnknown>()
        .ok()
        .zip(right.cast::<IUnknown>().ok())
        .is_some_and(|(left, right)| left.as_raw() == right.as_raw())
}

pub(super) fn call_cdp_async(
    core: &ICoreWebView2,
    command: FixedSemanticCdpCommand,
    completion: impl FnOnce(Result<String, NativeCdpFailure>) + 'static,
    on_callback_panic: Rc<dyn Fn()>,
) -> Result<(), NativeCdpFailure> {
    let response_limit = command.response_limit();
    let handler: ICoreWebView2CallDevToolsProtocolMethodCompletedHandler = BoundedCdpCompletion {
        response_limit,
        completion: RefCell::new(Some(Box::new(completion))),
        on_callback_panic,
    }
    .into();
    let method = HSTRING::from(command.method().as_str());
    let parameters = HSTRING::from(command.parameters());
    // SAFETY: `core`, both HSTRING arguments, and the COM handler are live for
    // dispatch. WebView2 retains the handler until its completion callback and
    // all of these Rc-backed values stay on the owning STA.
    unsafe { core.CallDevToolsProtocolMethod(&method, &parameters, &handler) }
        .map_err(|_| NativeCdpFailure::Native)
}

#[windows_core::implement(ICoreWebView2CallDevToolsProtocolMethodCompletedHandler)]
struct BoundedCdpCompletion {
    response_limit: usize,
    completion: RefCell<Option<NativeCompletion>>,
    on_callback_panic: Rc<dyn Fn()>,
}

impl ICoreWebView2CallDevToolsProtocolMethodCompletedHandler_Impl for BoundedCdpCompletion_Impl {
    fn Invoke(&self, result: HRESULT, response: &PCWSTR) -> windows_core::Result<()> {
        let outcome = if result.is_err() {
            Err(NativeCdpFailure::Native)
        } else {
            borrowed_pcwstr_bounded(response, self.response_limit, self.response_limit)
                .ok_or(NativeCdpFailure::ResponseLimit)
        };
        let completion = match self.completion.try_borrow_mut() {
            Ok(mut completion) => completion.take(),
            Err(_) => None,
        };
        let Some(completion) = completion else {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| (self.on_callback_panic)()));
            return Ok(());
        };
        if std::panic::catch_unwind(AssertUnwindSafe(|| completion(outcome))).is_err() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| (self.on_callback_panic)()));
        }
        Ok(())
    }
}

fn borrowed_pcwstr_bounded(
    source: &PCWSTR,
    max_utf16_units: usize,
    max_utf8_bytes: usize,
) -> Option<String> {
    let pointer = source.as_ptr();
    if pointer.is_null() {
        return Some(String::new());
    }
    let mut length = 0_usize;
    while length <= max_utf16_units {
        // SAFETY: WebView2 owns a NUL-terminated result for the duration of
        // this callback. The scan stops at the policy ceiling plus one unit.
        if unsafe { pointer.add(length).read() } == 0 {
            // SAFETY: the bounded scan established this initialized prefix.
            let units = unsafe { std::slice::from_raw_parts(pointer, length) };
            let mut utf8_bytes = 0_usize;
            for character in char::decode_utf16(units.iter().copied()) {
                let character = character.unwrap_or(char::REPLACEMENT_CHARACTER);
                utf8_bytes = utf8_bytes.checked_add(character.len_utf8())?;
                if utf8_bytes > max_utf8_bytes {
                    return None;
                }
            }
            let mut value = String::new();
            value.try_reserve_exact(utf8_bytes).ok()?;
            for character in char::decode_utf16(units.iter().copied()) {
                value.push(character.unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            return Some(value);
        }
        length += 1;
    }
    None
}

#[cfg(test)]
mod action_settlement_tests {
    use super::*;

    #[test]
    fn successful_native_action_delivers_without_uncertain_effect_hold() {
        assert!(!requires_passive_action_settlement(None, false));
        for failure in [
            AgentSemanticActionRuntimeFailure::Transport,
            AgentSemanticActionRuntimeFailure::TimedOut,
            AgentSemanticActionRuntimeFailure::Result(SemanticActionRuntimeResultError::Runtime(
                SemanticActionRuntimeFault::TargetChanged,
            )),
        ] {
            assert!(!requires_passive_action_settlement(Some(&failure), false));
        }
    }

    #[test]
    fn uncertain_or_revoked_effect_preserves_passive_lifetime_without_authority() {
        for fault in [
            SemanticActionRuntimeFault::AppliedUnverified,
            SemanticActionRuntimeFault::AppliedUnverifiedBeforeInputRevalidation,
            SemanticActionRuntimeFault::AppliedUnverifiedRelayDeadline,
            SemanticActionRuntimeFault::AppliedUnverifiedPostcondition,
            SemanticActionRuntimeFault::AppliedUnverifiedLogicalEditor,
        ] {
            let failure = AgentSemanticActionRuntimeFailure::Result(
                SemanticActionRuntimeResultError::Runtime(fault),
            );
            assert!(requires_passive_action_settlement(Some(&failure), false));
        }
        assert!(requires_passive_action_settlement(None, true));
        assert!(requires_passive_action_settlement(
            Some(&AgentSemanticActionRuntimeFailure::Transport),
            true,
        ));
    }
}
