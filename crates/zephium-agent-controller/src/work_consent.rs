use super::*;
use crate::ConsentChoice;

pub(super) const CONSENT_RETURN_LIMIT: Duration = Duration::from_secs(25);

fn on_consent_host(look: &SemanticObservation) -> bool {
    look.frames().first().is_some_and(|frame| {
        wall_address_reason(frame.frame().origin().as_url()) == Some(WorkReadFailure::Consent)
    })
}

fn waiting_for_document(error: AgentWorkFailure) -> bool {
    matches!(
        error,
        AgentWorkFailure::Observation(
            SemanticRuntimePortFailure::NotReady
                | SemanticRuntimePortFailure::DocumentReplaced
                | SemanticRuntimePortFailure::Stale
                | SemanticRuntimePortFailure::Result(SemanticRuntimeResultError::Runtime(
                    SemanticRuntimeFault::DocumentLoading
                ))
        )
    )
}

impl AgentWorkController {
    pub(super) async fn clear_consent(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        mut look: SemanticObservation,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        let document = state.task.read_block(&look) == Some(WorkReadFailure::Consent);
        let site = state
            .navigation_discovery
            .as_ref()
            .is_some_and(AgentNavigationDiscovery::is_site_session);
        if state.actions_before_extraction
            && (document || (site && !state.tried_banner))
            && !looks_like_human_challenge(&look)
            && known_check(&look).is_none()
            && state.task.human_wall(&look).is_none()
        {
            if document {
                state.refresh_account(worker, browser)?;
                let initial = Box::pin(Self::observe(state, worker, browser)).await?;
                look = Box::pin(Self::whole_page_capture(
                    state,
                    worker,
                    browser,
                    initial,
                    SemanticExpansionKind::Subtree,
                ))
                .await?;
            }
            if known_check(&look).is_some()
                || looks_like_human_challenge(&look)
                || state.task.human_wall(&look).is_some()
            {
                return Ok(look);
            }
            let document = state.task.read_block(&look) == Some(WorkReadFailure::Consent);
            if let Some(reason) = state
                .task
                .read_block(&look)
                .filter(|r| *r != WorkReadFailure::Consent)
            {
                return Err(AgentWorkFailure::ReadBlocked(reason));
            }
            let host = on_consent_host(&look);
            let controls = state.task.consent_controls(&look);
            let refusal = controls
                .preferred
                .is_some_and(|(choice, _)| choice <= ConsentChoice::RefuseByStem);
            let pick =
                if document && !refusal && !state.asked_consent && !controls.buttons.is_empty() {
                    state.asked_consent = true;
                    state.refresh_account(worker, browser)?;
                    let session = state.session.as_mut().ok_or_else(|| crate::contract!())?;
                    Self::provider(
                        &mut state.native,
                        worker,
                        browser,
                        session.cancellation.clone(),
                        session.pick_consent(&look, &controls.buttons),
                    )
                    .await?
                } else {
                    None
                };
            let mut selected = controls
                .select(pick)
                .filter(|(how, _)| document || *how <= ConsentChoice::RefuseByStem);
            if document || selected.is_some() {
                let deadline = (Instant::now() + CONSENT_RETURN_LIMIT).min(state.native.deadline);
                loop {
                    let Some((how, target)) = selected else {
                        state
                            .journal_mut()?
                            .emit(AgentWorkEventKind::ConsentChoice {
                                choice: None,
                                after_press_look: false,
                                left_host: host.then_some(false),
                                nodes: Some(look.node_count()),
                            })?;
                        break;
                    };
                    if !document {
                        state.tried_banner = true;
                    }
                    let mut after_press_look = false;
                    let after = async {
                        let after = Box::pin(Self::dismiss_consent(
                            state, worker, browser, look, how, target,
                        ))
                        .await?;
                        after_press_look = true;
                        if document && how != ConsentChoice::Settings {
                            Box::pin(Self::wait_for_consent_return(
                                state, worker, browser, after, deadline,
                            ))
                            .await
                        } else {
                            Ok(after)
                        }
                    }
                    .await;
                    state
                        .journal_mut()?
                        .emit(AgentWorkEventKind::ConsentChoice {
                            choice: Some(how),
                            after_press_look,
                            left_host: after
                                .as_ref()
                                .ok()
                                .filter(|_| host)
                                .map(|look| !on_consent_host(look)),
                            nodes: after.as_ref().ok().map(|look| look.node_count()),
                        })?;
                    look = after?;
                    if how != ConsentChoice::Settings
                        && state.record_schema()
                        && state.task.read_block(&look).is_none()
                    {
                        state.tried_banner = true;
                        state.expect_records();
                        state.refresh_account(worker, browser)?;
                        let initial = match tokio::time::timeout_at(
                            state.record_deadline().into(),
                            Box::pin(Self::observe(state, worker, browser)),
                        )
                        .await
                        .unwrap_or(Err(AgentWorkFailure::Deadline))
                        {
                            Ok(initial) => initial,
                            Err(error) => {
                                state.log_record_count(&look)?;
                                return Err(error);
                            }
                        };
                        validate_fresh_document_capture(&look, &initial)?;
                        look = Box::pin(Self::wait_for_records(state, worker, browser, initial))
                            .await?;
                    }
                    if how != ConsentChoice::Settings
                        || state.task.read_block(&look) != Some(WorkReadFailure::Consent)
                        || known_check(&look).is_some()
                        || state.task.human_wall(&look).is_some()
                    {
                        break;
                    }
                    let fresh = Box::pin(Self::observe(state, worker, browser)).await?;
                    look = Box::pin(Self::whole_page_capture(
                        state,
                        worker,
                        browser,
                        fresh,
                        SemanticExpansionKind::Subtree,
                    ))
                    .await?;
                    if known_check(&look).is_some()
                        || state.task.human_wall(&look).is_some()
                        || state.task.read_block(&look) != Some(WorkReadFailure::Consent)
                    {
                        break;
                    }
                    let controls = state.task.consent_controls(&look);
                    selected = controls
                        .preferred
                        .filter(|(how, _)| *how != ConsentChoice::Settings)
                        .or_else(|| {
                            controls
                                .acknowledge
                                .map(|id| (ConsentChoice::Acknowledge, id))
                        });
                }
            }
        }
        state.record_look(&look)?;
        if state.task.read_block(&look) == Some(WorkReadFailure::Consent)
            && (known_check(&look).is_some()
                || looks_like_human_challenge(&look)
                || state.task.human_wall(&look).is_some())
        {
            if !state.human_request && known_check(&look) == Some(KnownCheck::Person) {
                return Err(AgentWorkFailure::ReadBlocked(WorkReadFailure::Challenge));
            }
            return Ok(look);
        }
        if let Some(reason) = state.task.read_block(&look) {
            state.log_record_count(&look)?;
            return Err(AgentWorkFailure::ReadBlocked(reason));
        }
        Ok(look)
    }

    /// The consent return can replace a document while its navigation or snapshot
    /// checkpoint is outstanding. Only the newly accounted arrival can resume the planner.
    pub(super) async fn resume_consent_document(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        look: &SemanticObservation,
        authority: Option<&AgentProviderActionAuthority>,
    ) -> Result<AgentBrowserProviderTurn, AgentWorkFailure> {
        state.refresh_account(worker, browser)?;
        let session = state.session.as_mut().ok_or_else(|| crate::contract!())?;
        session.check_live().map_err(AgentWorkFailure::Browser)?;
        if !session.initial_provider_started
            || session.account.context() != look.request().context()
            || session.arrived.take().map(|op| op.context()) != Some(look.request().context())
        {
            return Err(crate::contract!());
        }
        Self::provider(
            &mut state.native,
            worker,
            browser,
            session.cancellation.clone(),
            session.send_document_observation(look, authority),
        )
        .await
    }

    async fn wait_for_consent_return(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        mut look: SemanticObservation,
        deadline: Instant,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        let mut pause = listing::RECORD_POLL_MIN;
        let mut unavailable = None;
        while state.task.read_block(&look) == Some(WorkReadFailure::Consent) {
            if known_check(&look).is_some()
                || looks_like_human_challenge(&look)
                || state.task.human_wall(&look).is_some()
            {
                break;
            }
            if let Some(target) = state.follow.take_consent_return() {
                let target =
                    Self::followable(state, target).ok_or(AgentWorkFailure::ActionDenied)?;
                let progress = state.task_progress(&look)?;
                let at = SemanticCaptureInstant::from_millis(Self::look_begins(state)?.millis());
                return Ok(Box::pin(Self::navigate_current(
                    state,
                    worker,
                    browser,
                    navigation::NavigationStart::ConsentReturn(target),
                    &look,
                    at,
                    progress,
                ))
                .await?
                .0);
            }
            let now = Instant::now();
            let wake = (now + pause).min(deadline);
            if now >= wake {
                break;
            }
            tokio::select! {
                biased;
                event = state.native.next_event(worker, browser) => {
                    state.native.retain(event?)?;
                    return Err(AgentWorkFailure::Mailbox);
                }
                () = tokio::time::sleep_until(wake.into()) => {}
            }
            if Instant::now() >= deadline {
                // Check the finalized native address once more at the wait boundary.
                continue;
            }
            state.refresh_account(worker, browser)?;
            match tokio::time::timeout_at(
                deadline.into(),
                Self::observe_once(state, worker, browser),
            )
            .await
            {
                Ok(Ok(next)) if next.request().context() == look.request().context() => {
                    if look.request().scope() == next.request().scope() {
                        validate_document_successor(&look, &next)?;
                    } else if replaced_document(&look, &next) {
                        return Err(AgentWorkFailure::ContextLost);
                    }
                    unavailable = None;
                    look = next;
                }
                Ok(Ok(_)) => return Err(AgentWorkFailure::ContextLost),
                Ok(Err(error)) if waiting_for_document(error) => unavailable = Some(error),
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err(AgentWorkFailure::Deadline),
            }
            pause = (pause * 2).min(listing::RECORD_POLL_MAX);
        }
        match unavailable {
            Some(error) => Err(error),
            None => Ok(look),
        }
    }

    async fn dismiss_consent(
        state: &mut WorkState,
        worker: &mut AgentRuntimeWorker,
        browser: &WorkBrowser<'_>,
        look: SemanticObservation,
        choice: ConsentChoice,
        target: SemanticReferenceId,
    ) -> Result<SemanticObservation, AgentWorkFailure> {
        let press = SemanticActionProposal::try_new(
            SemanticActionIntent::Click { target },
            SemanticEffectClass::Read,
            SemanticWaitCondition::MutationQuiet(
                SemanticMutationQuietPeriod::try_new(100).map_err(|_| crate::contract!())?,
            ),
            SemanticVerification::PageChanged,
            SemanticSettleBudget::try_new(MIN_AGENT_BROWSER_SNAPSHOT_SETTLE_MILLIS)
                .map_err(|_| crate::contract!())?,
        )
        .map_err(|_| crate::contract!())?;
        state.consent_refusal =
            (choice <= ConsentChoice::RefuseByModel).then_some((look.request().id(), target));
        state.task.consent_pressing(Some(target));
        let pressed = Box::pin(Self::code_owned_read(state, worker, browser, &look, press)).await;
        state.consent_refusal = None;
        state.task.consent_pressing(None);
        match pressed? {
            Some(after) => Self::fit_model_observation(after),
            None => {
                state.refresh_account(worker, browser)?;
                match Box::pin(Self::observe_once(state, worker, browser)).await {
                    Ok(after) => Self::fit_model_observation(after),
                    Err(error) if on_consent_host(&look) && waiting_for_document(error) => Ok(look),
                    Err(error) => Err(error),
                }
            }
        }
    }
}
