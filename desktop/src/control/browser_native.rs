use std::{
    sync::{mpsc, Arc, Mutex, MutexGuard},
    task::{Wake, Waker},
    time::{Duration, Instant},
};

use tokio::sync::{oneshot, Notify};
use zephium_agent_controller::{AgentBrowserActionError, ScopedBrowserAction};
use zephium_agentic::{
    drive_agent_native_shutdown_until, prepare_semantic_screenshot, AgentBrowserPort,
    AgentNativeShutdownEventSource, AgentNativeShutdownWait, AgentPolicyInstant, ContextDispatch,
    ContextId, ContextNativeEvent, ContextNavigationTarget, ContextPortFailure,
    ContextProfileStorageClass, ContextResourceAuditId, ContextRunId, SemanticActionFailure,
    SemanticActionProposal, SemanticCaptureInstant, SemanticEffectClass, SemanticExpansionKind,
    SemanticObservation, SemanticObservationAcknowledgement, SemanticObservationAssembler,
    SemanticReferenceId, SemanticRuntimePortFailure, SemanticScreenshot, SemanticScreenshotBudget,
    SemanticScreenshotCoordinator, SemanticScreenshotRequestId, SemanticScreenshotSource,
    SemanticSettleInstant, WorkBrowserActionDispatch, WorkBrowserConstructionAttempt,
    WorkBrowserDocumentPolicy, WorkBrowserExecutionLease, WorkBrowserObservationCapability,
    WorkBrowserObservationDispatch, WorkBrowserObservationEvent, WorkBrowserRedirect,
    WorkBrowserResourceDispatch, WorkBrowserResourceEvent, WorkBrowserResourceId,
    WorkBrowserResourceJoin, WorkBrowserResourcePhase, WorkBrowserResourceRequest,
    WorkBrowserResources, WorkBrowserSession, WorkId,
};
use zephium_control::{
    catalog::browser::{Verdict, VerdictReason},
    wire::Error,
};
use zephium_core::ids::ProfileId;

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const LIFECYCLE_TIMEOUT: Duration = Duration::from_secs(35);

pub(super) struct NativeBrowser {
    rows: Arc<Mutex<WorkBrowserResources>>,
    port: Arc<dyn AgentBrowserPort>,
    events: Mutex<NativeEvents>,
}

pub(super) struct Page {
    pub lease: WorkBrowserExecutionLease,
    pub target: ContextNavigationTarget,
}

pub(super) struct ActionFailure(pub Verdict, pub VerdictReason);
impl ActionFailure {
    const REFUSED: Self = Self(Verdict::NotDispatched, VerdictReason::NativeRefused);
    const UNCONFIRMED: Self = Self(Verdict::EffectUnconfirmed, VerdictReason::NativeUnsettled);

    fn before_dispatch(error: AgentBrowserActionError) -> Self {
        match error {
            AgentBrowserActionError::UnsupportedInteraction => {
                Self(Verdict::NotDispatched, VerdictReason::Unsupported)
            }
            AgentBrowserActionError::NeedsHuman(_) | AgentBrowserActionError::Policy(_) => {
                Self(Verdict::Blocked, VerdictReason::ApprovalRequired)
            }
            AgentBrowserActionError::Binding(_) | AgentBrowserActionError::Checkpoint(_) => {
                Self(Verdict::NotDispatched, VerdictReason::StaleReference)
            }
            _ => Self::REFUSED,
        }
    }

    fn after_dispatch(error: AgentBrowserActionError) -> Self {
        let reason = match error {
            AgentBrowserActionError::Failed(SemanticActionFailure::TargetOccluded) => {
                VerdictReason::Obscured
            }
            AgentBrowserActionError::Failed(SemanticActionFailure::TargetDisabled) => {
                VerdictReason::Disabled
            }
            AgentBrowserActionError::Failed(
                SemanticActionFailure::StaleReference | SemanticActionFailure::TargetChanged,
            ) => VerdictReason::StaleReference,
            AgentBrowserActionError::Failed(SemanticActionFailure::UnsupportedInteraction) => {
                VerdictReason::Unsupported
            }
            _ => return Self::UNCONFIRMED,
        };
        Self(Verdict::NotDispatched, reason)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeFailure {
    BlockedOrigin,
    Refused(ContextPortFailure),
    Unsettled,
}

impl NativeFailure {
    pub(super) fn reason(self) -> VerdictReason {
        match self {
            Self::BlockedOrigin => VerdictReason::BlockedOrigin,
            Self::Refused(_) => VerdictReason::NativeRefused,
            Self::Unsettled => VerdictReason::NativeUnsettled,
        }
    }
}

impl NativeBrowser {
    pub fn new(
        factory: zephium_app::RetainedWorkNativeFactory,
        profile: ProfileId,
        work: WorkId,
    ) -> Result<Self, Error> {
        let (send, receive) = mpsc::sync_channel(16);
        let port = factory(Arc::new(move |event| {
            let _ = send.try_send(event);
        }))
        .ok_or(Error::Busy)?;
        Ok(Self {
            rows: Arc::new(Mutex::new(WorkBrowserResources::new(work, profile))),
            port,
            events: Mutex::new(NativeEvents(receive)),
        })
    }

    fn rows(&self) -> Result<MutexGuard<'_, WorkBrowserResources>, NativeFailure> {
        self.rows.lock().map_err(|_| NativeFailure::Unsettled)
    }

    pub async fn open(
        &self,
        target: ContextNavigationTarget,
        session: &WorkBrowserSession,
        deadline: Instant,
        signed_in: bool,
    ) -> Result<Page, NativeFailure> {
        let now = now()?;
        let lease_deadline = zephium_engine::work_browser_monotonic_deadline(deadline)
            .ok_or(NativeFailure::Unsettled)?;
        let policy = if signed_in {
            WorkBrowserDocumentPolicy::OriginSession
        } else if WorkBrowserDocumentPolicy::PublicOriginPage.admits_request(&target) {
            WorkBrowserDocumentPolicy::PublicOriginPage
        } else {
            WorkBrowserDocumentPolicy::Exact
        };
        let redirect = WorkBrowserRedirect::default();
        let requested = target.clone();
        let request = {
            let mut rows = self.rows()?;
            // The profile is durable. The signed-out view selects its separate store below.
            rows.construct_document_with_isolation(
                WorkBrowserResourceId::generate(),
                ContextId::generate(),
                ContextProfileStorageClass::Durable,
                target,
                policy,
                !signed_in,
                now,
            )
            .map_err(|_| NativeFailure::Refused(ContextPortFailure::ResourceExhausted))?
        };
        let resource = request.resource().clone();
        let construction_deadline = (Instant::now() + LIFECYCLE_TIMEOUT).min(deadline);
        let request = match request
            .with_construction_window(
                WorkBrowserConstructionAttempt::Initial,
                construction_deadline,
            )
            .and_then(|request| {
                if signed_in {
                    Ok(request)
                } else {
                    request.with_anonymous_session(session.clone())
                }
            })
            .and_then(|request| {
                if policy.is_public() {
                    request.with_redirect(redirect.clone())
                } else {
                    Ok(request)
                }
            }) {
            Ok(request) => request,
            Err(request) => {
                let _ = self
                    .rows()?
                    .dispatch_refused(*request, ContextPortFailure::Stale);
                let _ = self.rows()?.reap(&resource);
                return Err(NativeFailure::Refused(ContextPortFailure::Stale));
            }
        };
        let result = self
            .open_reserved(request, &resource, lease_deadline, construction_deadline)
            .await;
        if result.is_err() && self.destroy(&resource).await.is_err() {
            return Err(NativeFailure::Unsettled);
        }
        if result.is_err()
            && redirect
                .destination()
                .is_some_and(|destination| !policy.contains(&requested, &destination))
        {
            return Err(NativeFailure::BlockedOrigin);
        }
        result
    }

    async fn open_reserved(
        &self,
        request: WorkBrowserResourceRequest,
        resource: &WorkBrowserResourceJoin,
        deadline: AgentPolicyInstant,
        construction_deadline: Instant,
    ) -> Result<Page, NativeFailure> {
        match self.lifecycle(request, construction_deadline).await? {
            WorkBrowserResourceEvent::Retained(_) => {}
            _ => return Err(NativeFailure::Unsettled),
        }
        let request = self
            .rows()?
            .acquire(resource, ContextRunId::generate(), now()?, deadline)
            .map_err(|_| NativeFailure::Unsettled)?;
        let lease = match self
            .lifecycle(request, Instant::now() + SHUTDOWN_TIMEOUT)
            .await?
        {
            WorkBrowserResourceEvent::Acquired(lease) => lease,
            _ => return Err(NativeFailure::Unsettled),
        };
        let target = self
            .rows()?
            .read_binding(&lease, now()?)
            .map_err(|_| NativeFailure::Unsettled)?
            .document()
            .clone();
        Ok(Page { lease, target })
    }

    pub async fn observe(
        &self,
        page: &Page,
        capability: WorkBrowserObservationCapability,
        scope: Option<(&SemanticObservation, SemanticReferenceId)>,
        deadline: Instant,
    ) -> Result<SemanticObservation, Error> {
        let tick = now().map_err(|_| Error::Unavailable)?;
        let request = {
            let mut rows = self.rows().map_err(|_| Error::Unavailable)?;
            if let Some((observation, reference)) = scope {
                let acknowledgement = SemanticObservationAcknowledgement::exact_scope(observation)
                    .ok_or(Error::Conflict)?;
                rows.observe_expansion_with_capability(
                    &page.lease,
                    observation,
                    &acknowledgement,
                    reference,
                    SemanticExpansionKind::Subtree,
                    capability,
                    tick,
                )
            } else {
                rows.observe_initial_with_capability(&page.lease, capability, tick)
            }
        }
        .map_err(|_| Error::Conflict)?;
        let observation = request.observation().clone();
        let rows = self.rows.clone();
        let (sender, receiver) = oneshot::channel();
        let callback = Box::new(move |completion| {
            let result = now()
                .ok()
                .and_then(|tick| rows.lock().ok()?.settle_observation(completion, tick).ok());
            let _ = sender.send(result);
        });
        if let WorkBrowserObservationDispatch::Rejected { request, failure } =
            self.port.work_resource_observe(request, callback)
        {
            self.rows()
                .map_err(|_| Error::Unavailable)?
                .observation_dispatch_refused(*request)
                .map_err(|_| Error::Unavailable)?;
            return Err(context_error(failure));
        }
        let result = tokio::time::timeout_at(deadline.into(), receiver)
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?;
        match result {
            Some(WorkBrowserObservationEvent::Snapshot(snapshot)) => {
                SemanticObservationAssembler::new(observation, *snapshot)
                    .and_then(SemanticObservationAssembler::finish)
                    .map_err(|_| Error::Unavailable)
            }
            Some(WorkBrowserObservationEvent::Refused(SemanticRuntimePortFailure::NotReady)) => {
                Err(Error::Busy)
            }
            Some(WorkBrowserObservationEvent::DebtSettled) => Err(Error::Conflict),
            _ => Err(Error::Unavailable),
        }
    }

    pub async fn response_status(&self, page: &Page, deadline: Instant) -> Option<u16> {
        let sample_deadline = (Instant::now() + Duration::from_secs(1)).min(deadline);
        let observation = self
            .observe(
                page,
                WorkBrowserObservationCapability::RESTRICTED,
                None,
                sample_deadline,
            )
            .await
            .ok()?;
        observation.frames().first()?.response_status()
    }

    pub async fn act(
        &self,
        page: &Page,
        baseline: &SemanticObservation,
        proposal: SemanticActionProposal,
        effect: SemanticEffectClass,
        authorize: impl FnOnce() -> Result<(), Error>,
    ) -> Result<SemanticObservation, ActionFailure> {
        let tick = now().map_err(|_| ActionFailure::REFUSED)?;
        let millis = u64::from(proposal.settle_budget().millis());
        let deadline = Instant::now() + Duration::from_millis(millis);
        let automation = self
            .rows()
            .map_err(|_| ActionFailure::REFUSED)?
            .automation_state(&page.lease, tick)
            .map_err(|_| ActionFailure::REFUSED)?;
        let mut action = ScopedBrowserAction::prepare(
            baseline,
            proposal,
            effect,
            automation,
            tick,
            page.lease.deadline(),
        )
        .map_err(ActionFailure::before_dispatch)?;
        let request = action.request().map_err(ActionFailure::before_dispatch)?;
        authorize().map_err(|_| ActionFailure(Verdict::Blocked, VerdictReason::Takeover))?;
        let mut request = self
            .rows()
            .map_err(|_| ActionFailure::REFUSED)?
            .prepare_action(
                &page.lease,
                request,
                now().map_err(|_| ActionFailure::REFUSED)?,
            )
            .map_err(|_| ActionFailure::REFUSED)?;
        let mut delivery = request
            .take_delivery_ticket()
            .ok_or(ActionFailure::REFUSED)?;
        let wake = Arc::new(DeliveryWake(Notify::new()));
        delivery
            .register_waker(Waker::from(wake.clone()))
            .map_err(|_| ActionFailure::REFUSED)?;
        let rows = self.rows.clone();
        let (sender, receiver) = oneshot::channel();
        let callback = Box::new(move |completion| {
            let result = now()
                .ok()
                .and_then(|tick| rows.lock().ok()?.settle_action(completion, tick).ok());
            let _ = sender.send(result);
        });
        if let WorkBrowserActionDispatch::Rejected { request, failure } =
            self.port.work_resource_act(request, callback)
        {
            let _original = self
                .rows()
                .map_err(|_| ActionFailure::UNCONFIRMED)?
                .action_dispatch_refused(*request)
                .map_err(|_| ActionFailure::UNCONFIRMED)?;
            let _ = action.account_dispatch(ContextDispatch::Rejected(failure));
            return Err(ActionFailure::REFUSED);
        }
        action
            .account_dispatch(ContextDispatch::Scheduled)
            .map_err(|_| ActionFailure::UNCONFIRMED)?;
        let step = async {
            let event = receiver
                .await
                .ok()
                .flatten()
                .ok_or(ActionFailure::UNCONFIRMED)?;
            wake.0.notified().await;
            if delivery.try_take_returned() != Ok(Some(true)) {
                return Err(ActionFailure::UNCONFIRMED);
            }
            if !event.is_current() {
                return Err(ActionFailure::UNCONFIRMED);
            }
            let mut next = action
                .begin_settlement(event.into_terminal())
                .map_err(ActionFailure::after_dispatch)?;
            while let Some(at) = next {
                let tick = now().map_err(|_| ActionFailure::UNCONFIRMED)?;
                let delay = at.millis().saturating_sub(tick.millis());
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                next = action
                    .wake(settle_tick()?)
                    .map_err(ActionFailure::after_dispatch)?;
            }
            let current = self
                .observe(
                    page,
                    WorkBrowserObservationCapability::RESTRICTED,
                    None,
                    deadline,
                )
                .await
                .map_err(|_| ActionFailure::UNCONFIRMED)?;
            action
                .verify(baseline, &current, settle_tick()?)
                .map_err(|_| ActionFailure::UNCONFIRMED)?;
            Ok(current)
        };
        tokio::time::timeout_at(deadline.into(), step)
            .await
            .map_err(|_| ActionFailure::UNCONFIRMED)?
    }

    pub async fn screenshot(
        &self,
        page: &Page,
        baseline: &SemanticObservation,
    ) -> Result<(SemanticScreenshot, Arc<dyn SemanticScreenshotSource>), ActionFailure> {
        let tick = now().map_err(|_| ActionFailure::REFUSED)?;
        let protected = ActionFailure(Verdict::Blocked, VerdictReason::ScreenshotProtected);
        let context = baseline.request().context();
        if !self
            .port
            .work_screenshot_public_candidate(&page.lease, context)
        {
            return Err(protected);
        }
        let id = SemanticScreenshotRequestId::new(baseline.request().id().get())
            .ok_or(ActionFailure::REFUSED)?;
        let acknowledgement = SemanticObservationAcknowledgement::exact_scope(baseline)
            .ok_or(ActionFailure::REFUSED)?;
        let budget = SemanticScreenshotBudget::STANDARD;
        let requested_at = SemanticCaptureInstant::from_millis(tick.millis());
        let deadline = SemanticCaptureInstant::from_millis(
            (tick.millis() + 4000).min(page.lease.deadline().millis()),
        );
        let request = prepare_semantic_screenshot(
            id,
            baseline,
            &acknowledgement,
            requested_at,
            deadline,
            budget,
        )
        .map_err(|_| protected)?
        .require_public_page();
        let mut coordinator = SemanticScreenshotCoordinator::new();
        let (pending, native) = coordinator
            .begin(request)
            .map_err(|_| ActionFailure::REFUSED)?;
        let (sender, receiver) = oneshot::channel();
        let dispatch = self.port.capture_semantic_screenshot(
            native,
            Box::new(move |result| {
                let _ = sender.send(result);
            }),
        );
        if dispatch != ContextDispatch::Scheduled {
            let _ = coordinator.cancel(pending);
            return Err(ActionFailure::REFUSED);
        }
        let four_seconds = Duration::from_millis(deadline.millis() - tick.millis());
        let capture = tokio::time::timeout(four_seconds, receiver)
            .await
            .map_err(|_| ActionFailure::UNCONFIRMED)?
            .map_err(|_| ActionFailure::UNCONFIRMED)?;
        let capture = match capture {
            Ok(capture) => capture,
            Err(_) => {
                let _ = coordinator.cancel(pending);
                return Err(ActionFailure(
                    Verdict::Blocked,
                    VerdictReason::ScreenshotProtected,
                ));
            }
        };
        let image = coordinator
            .admit(pending, context, capture)
            .map_err(|_| ActionFailure::UNCONFIRMED)?;
        let source = self
            .port
            .claim_work_screenshot_source(&page.lease, &image)
            .filter(|source| source.authenticates(&image))
            .ok_or(ActionFailure::UNCONFIRMED)?;
        Ok((image, source))
    }

    async fn lifecycle(
        &self,
        request: WorkBrowserResourceRequest,
        deadline: Instant,
    ) -> Result<WorkBrowserResourceEvent, NativeFailure> {
        let rows = self.rows.clone();
        let (sender, receiver) = oneshot::channel();
        let callback = Box::new(move |completion| {
            let result = now()
                .ok()
                .and_then(|tick| rows.lock().ok()?.settle_at(completion, tick).ok());
            let _ = sender.send(result);
        });
        if let WorkBrowserResourceDispatch::Rejected { request, failure } =
            self.port.work_resource_lifecycle(request, callback)
        {
            let _refused = self
                .rows()?
                .dispatch_refused(*request, failure)
                .map_err(|_| NativeFailure::Unsettled)?;
            return Err(NativeFailure::Refused(failure));
        }
        tokio::time::timeout_at(deadline.into(), receiver)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .ok_or(NativeFailure::Unsettled)
    }

    pub async fn close(&self, page: &Page) -> Result<(), Error> {
        let request = self
            .rows()
            .map_err(|_| Error::Unavailable)?
            .revoke(&page.lease)
            .map_err(|_| Error::Unavailable);
        if let Ok(request) = request {
            let _ = self
                .lifecycle(request, Instant::now() + SHUTDOWN_TIMEOUT)
                .await;
        }
        self.destroy(page.lease.resource())
            .await
            .map_err(|_| Error::Unavailable)
    }

    async fn destroy(&self, resource: &WorkBrowserResourceJoin) -> Result<(), NativeFailure> {
        let request = {
            let mut rows = self.rows()?;
            match rows.phase(resource).map_err(|_| NativeFailure::Unsettled)? {
                WorkBrowserResourcePhase::Destroyed => {
                    return rows
                        .reap(resource)
                        .map(drop)
                        .map_err(|_| NativeFailure::Unsettled);
                }
                WorkBrowserResourcePhase::Retained | WorkBrowserResourcePhase::Quarantined => {}
                _ => rows
                    .quarantine(resource)
                    .map_err(|_| NativeFailure::Unsettled)?,
            }
            rows.destroy(resource)
                .map_err(|_| NativeFailure::Unsettled)?
        };
        match self
            .lifecycle(request, Instant::now() + SHUTDOWN_TIMEOUT)
            .await?
        {
            WorkBrowserResourceEvent::Destroyed(_) => self
                .rows()?
                .reap(resource)
                .map(drop)
                .map_err(|_| NativeFailure::Unsettled),
            _ => Err(NativeFailure::Unsettled),
        }
    }

    pub async fn retire(self) -> Result<(), Error> {
        let coordinator = {
            let mut rows = self.rows().map_err(|_| Error::Unavailable)?;
            rows.seal();
            rows.begin_native_shutdown()
                .map_err(|_| Error::Unavailable)?
        };
        let mut events = self.events.into_inner().map_err(|_| Error::Unavailable)?;
        let port = self.port;
        tokio::task::spawn_blocking(move || {
            drive_agent_native_shutdown_until(
                coordinator,
                port.as_ref(),
                ContextResourceAuditId::new(1).expect("nonzero audit identity"),
                &mut events,
                Instant::now() + SHUTDOWN_TIMEOUT,
            )
            .map(|_| ())
            .map_err(|_| Error::Unavailable)
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
}

struct NativeEvents(mpsc::Receiver<ContextNativeEvent>);
impl AgentNativeShutdownEventSource for NativeEvents {
    fn wait_until(&mut self, wake: Instant) -> AgentNativeShutdownWait {
        match self
            .0
            .recv_timeout(wake.saturating_duration_since(Instant::now()))
        {
            Ok(event) => AgentNativeShutdownWait::Event(Box::new(event)),
            Err(mpsc::RecvTimeoutError::Timeout) => AgentNativeShutdownWait::Elapsed,
            Err(mpsc::RecvTimeoutError::Disconnected) => AgentNativeShutdownWait::Closed,
        }
    }
}

struct DeliveryWake(Notify);
impl Wake for DeliveryWake {
    fn wake(self: Arc<Self>) {
        self.0.notify_one();
    }
}

fn settle_tick() -> Result<SemanticSettleInstant, ActionFailure> {
    now()
        .map(|tick| SemanticSettleInstant::from_millis(tick.millis()))
        .map_err(|_| ActionFailure::UNCONFIRMED)
}

fn now() -> Result<AgentPolicyInstant, NativeFailure> {
    zephium_engine::work_browser_monotonic_now().ok_or(NativeFailure::Unsettled)
}

fn context_error(failure: ContextPortFailure) -> Error {
    match failure {
        ContextPortFailure::ResourceExhausted => Error::Busy,
        ContextPortFailure::Stale => Error::Conflict,
        _ => Error::Unavailable,
    }
}
