//! Scoped read-only objective contract, without a route or answer oracle.
use crate::{AgentWorkExtractionTask, AgentWorkFailure, AgentWorkTask, AgentWorkTaskProgress};
use std::cell::Cell;
use zephium_agentic::*;

/// Trusted host account facts for the current browser document.
///
/// Implementations must return an independently collected sample, preserving
/// its original ID and collection time. Polling a cached sample is allowed;
/// changing its timestamp is not. Calls must be bounded and nonblocking. A host
/// may refresh its source independently of model turns; missing facts refuse
/// admission. Page text, model output and profile selection are not account
/// attestations. The session enforces freshness, monotonicity and replay bounds.
pub trait AgentWorkAccountSource: Send {
    /// Returns the latest independently collected sample for this exact context.
    fn sample(&self, context: ContextJoin) -> Result<AgentContextAccountBinding, AgentWorkFailure>;
}

/// Host-owned task scope and effect assessment for browser interactions.
/// Page/model claims never grant authority. Implementations combine the trusted
/// assignment with current control evidence and refuse consequential actions
/// outside that scope. Native revalidation and outcome verification are separate;
/// an assessment cannot prove that arbitrary page handlers have no side effects.
/// Calls must be bounded and nonblocking.
pub trait AgentWorkLocalActionPolicy: Send {
    /// Allows native form preparation under this policy's existing per-action
    /// assessment. Default off; grants no effect or submission authority.
    fn allows_compound_forms(&self) -> bool {
        false
    }

    /// Supplies a fixed recipe for an accepted typed selection without granting authority.
    fn decision_action_recipe(
        &self,
        _: &DecisionOperation,
        _: &SemanticObservation,
    ) -> Result<Option<SemanticActionProposal>, AgentWorkFailure> {
        Ok(None)
    }

    /// The dismiss control of a cookie consent dialog, by a closed name list.
    fn consent_dismissal(&self, _: &SemanticObservation) -> Option<SemanticReferenceId> {
        None
    }

    /// The observed notice's choices for this task.
    fn consent_controls(&self, look: &SemanticObservation) -> crate::ConsentControls {
        crate::ConsentControls {
            preferred: self
                .consent_dismissal(look)
                .map(|id| (crate::ConsentChoice::RefuseByList, id)),
            ..Default::default()
        }
    }

    /// A consent banner or page the look may have cut off.
    fn consent_suspected(&self, _: &SemanticObservation) -> bool {
        false
    }

    /// The close control of a dialog the site laid over the page unasked (a
    /// sign-in, newsletter or app offer), by a closed name list.
    fn overlay_dismissal(&self, _: &SemanticObservation) -> Option<SemanticReferenceId> {
        None
    }

    /// Binds the active code-owned press to its target until it settles.
    fn consent_pressing(&self, _: Option<SemanticReferenceId>) {}

    /// A collapsed disclosure in view that may hold a read's values, such as
    /// a product's Specifications, by a closed name list; never a provider's
    /// choice. The operation toggles it.
    fn detail_disclosure(&self, _: &SemanticObservation) -> Option<DecisionOperation> {
        None
    }

    /// Returns the independently approved operation subset for this exact
    /// observed node. This is model-affordance projection only; `assess`
    /// remains the final host classification after semantic action binding.
    fn model_action_operations(
        &self,
        node: &SemanticNode,
        observation: &SemanticObservation,
    ) -> Result<SemanticOperations, AgentWorkFailure>;

    /// A page-state wall the person must pass first, such as a sign-in form.
    fn human_wall(&self, _: &SemanticObservation) -> Option<AgentBrowserHumanReason> {
        None
    }

    /// Classifies an access wall that should end the read without interaction.
    fn read_block(&self, _: &SemanticObservation) -> Option<WorkReadFailure> {
        None
    }

    /// Whether this task can ask the person to take over an access wall.
    fn allows_access_handoff(&self) -> bool {
        true
    }

    /// The page shows no sign-in form: signing in is optional on it.
    fn sign_in_optional(&self, _: &SemanticObservation) -> bool {
        false
    }

    /// A script bot check gets longer to clear by itself on this page.
    fn patient_checks(&self) -> bool {
        false
    }

    /// Prefer one direct extraction when a plain read has complete public text.
    fn prefers_direct_extraction(&self) -> bool {
        false
    }

    /// The first view is judged whole, before any model call, rather than
    /// as the model's fitted look.
    fn whole_first_look(&self) -> bool {
        false
    }

    /// A daily app's view is read as its records before any model call.
    fn reads_app_view(&self) -> bool {
        false
    }
    /// The control that opens the next view a daily app's read goes through.
    fn app_view(&self, _: &SemanticObservation) -> Option<SemanticReferenceId> {
        None
    }

    /// A search engine's results page is read by this policy from the
    /// whole first look, with no model call.
    fn reads_results_page(&self) -> bool {
        false
    }
    /// The nodes each result is cited to, or the node that stood in the way.
    fn results_page(&self, _: &SemanticObservation) -> Vec<Vec<SemanticReferenceId>> {
        Vec::new()
    }
    /// Whether the results page has drawn its results or a wall yet.
    fn results_drawn(&self, _: &SemanticObservation) -> bool {
        true
    }

    /// Narrows the model effect vocabulary when the assignment has one effect.
    fn model_action_effect(&self) -> Option<SemanticEffectClass> {
        None
    }

    /// A field whose fill commits nothing by itself, so the page rewriting
    /// it (an autocomplete, a date picker) is the model's to follow up.
    fn rewritable_field(&self, _: &SemanticPreparedAction, _: &SemanticObservation) -> bool {
        false
    }

    /// Resolves the model-selected proposal against fresh semantic evidence and
    /// classifies its destination and expected effect within task scope, or refuses.
    fn assess(
        &self,
        action: &SemanticPreparedAction,
        observation: &SemanticObservation,
    ) -> Result<AgentEffectAssessment, AgentWorkFailure>;

    /// Advances policy-owned task progress only after independent native
    /// verification. Pre-dispatch assessment must remain side-effect free.
    fn accept_verified_action(
        &mut self,
        _: &SemanticActionBatchResult,
        _: &SemanticObservation,
    ) -> Result<(), AgentWorkFailure> {
        Ok(())
    }

    /// The assessed step never reached the page: any approval it carried
    /// stays with that step.
    fn action_not_run(&self) {}

    /// The assessed step reached the page and its outcome was not seen: a
    /// step that may have committed is never assessed as runnable again.
    fn action_outcome_unknown(&self) {}

    /// Whether the required verified local-action sequence is complete.
    fn terminal_extraction_ready(&self) -> bool {
        true
    }
}

/// Bounded observed-link exploration followed by one current-document mapping.
/// Completion proves source-backed shape, not the usefulness or truth of an answer.
pub struct AgentWorkDiscoveryTask {
    identity: ContextIdentity,
    discovery: AgentNavigationDiscovery,
    extraction: AgentWorkExtractionTask,
    account: Cell<Option<AgentContextAccountBinding>>,
    account_scope: AgentAccountScope,
    account_source: Option<Box<dyn AgentWorkAccountSource>>,
    current: Option<(ContextJoin, SemanticObservationId)>,
    complete: bool,
    local_actions: Option<Box<dyn AgentWorkLocalActionPolicy>>,
}

impl AgentWorkDiscoveryTask {
    /// Freezes public scope and a schema before any provider/native execution.
    pub fn try_new(
        identity: ContextIdentity,
        discovery: AgentNavigationDiscovery,
        fields: Vec<SemanticExtractionFieldSchema>,
    ) -> Result<Self, AgentWorkFailure> {
        if identity.kind() != ContextKind::Owned {
            return Err(crate::contract!());
        }
        Ok(Self {
            identity,
            discovery,
            extraction: AgentWorkExtractionTask::try_new(fields, AgentAccountScope::Anonymous)?
                .with_baseline_read(),
            account: Cell::new(None),
            account_scope: AgentAccountScope::Anonymous,
            account_source: None,
            current: None,
            complete: false,
            local_actions: None,
        })
    }

    /// Freezes an account and host sampling source alongside navigation scope.
    /// The manifest must independently approve that same account. This grants
    /// no additional effects or permission to disclose sensitive content.
    pub fn try_new_with_account_source(
        identity: ContextIdentity,
        discovery: AgentNavigationDiscovery,
        fields: Vec<SemanticExtractionFieldSchema>,
        account: AgentAccountScope,
        source: Box<dyn AgentWorkAccountSource>,
    ) -> Result<Self, AgentWorkFailure> {
        let mut task = Self::try_new(identity, discovery, fields)?;
        task.account_scope = account;
        task.account_source = Some(source);
        Ok(task)
    }

    /// Freezes an independently approved local-action contract. This neither
    /// grants manifest effects nor increases the run's operation/action budget.
    /// Targets and the route remain model-selected from current observations.
    pub fn with_local_actions(mut self, policy: Box<dyn AgentWorkLocalActionPolicy>) -> Self {
        self.local_actions = Some(policy);
        self
    }
}

impl AgentWorkTask for AgentWorkDiscoveryTask {
    fn decision_action_recipe(
        &self,
        operation: &DecisionOperation,
        observation: &SemanticObservation,
    ) -> Result<Option<SemanticActionProposal>, AgentWorkFailure> {
        match self.local_actions.as_ref() {
            Some(policy) => policy.decision_action_recipe(operation, observation),
            None => Ok(None),
        }
    }

    fn consent_dismissal(&self, observation: &SemanticObservation) -> Option<SemanticReferenceId> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.consent_dismissal(observation))
    }

    fn consent_controls(&self, look: &SemanticObservation) -> crate::ConsentControls {
        self.local_actions
            .as_ref()
            .map(|p| p.consent_controls(look))
            .unwrap_or_default()
    }

    fn consent_suspected(&self, observation: &SemanticObservation) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.consent_suspected(observation))
    }

    fn overlay_dismissal(&self, observation: &SemanticObservation) -> Option<SemanticReferenceId> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.overlay_dismissal(observation))
    }

    fn consent_pressing(&self, pressing: Option<SemanticReferenceId>) {
        if let Some(policy) = self.local_actions.as_ref() {
            policy.consent_pressing(pressing);
        }
    }

    fn detail_disclosure(&self, observation: &SemanticObservation) -> Option<DecisionOperation> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.detail_disclosure(observation))
    }

    fn navigation_discovery(&self) -> Option<&AgentNavigationDiscovery> {
        Some(&self.discovery)
    }
    fn human_wall(&self, observation: &SemanticObservation) -> Option<AgentBrowserHumanReason> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.human_wall(observation))
    }
    fn read_block(&self, observation: &SemanticObservation) -> Option<WorkReadFailure> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.read_block(observation))
    }

    fn allows_access_handoff(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_none_or(|policy| policy.allows_access_handoff())
    }

    fn sign_in_optional(&self, observation: &SemanticObservation) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.sign_in_optional(observation))
    }
    fn patient_checks(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.patient_checks())
    }
    fn prefers_direct_extraction(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.prefers_direct_extraction())
    }
    fn whole_first_look(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.whole_first_look())
    }
    fn reads_app_view(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.reads_app_view())
    }
    fn app_view(&self, observation: &SemanticObservation) -> Option<SemanticReferenceId> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.app_view(observation))
    }
    fn reads_results_page(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.reads_results_page())
    }
    fn results_page(&self, observation: &SemanticObservation) -> Vec<Vec<SemanticReferenceId>> {
        self.local_actions
            .as_ref()
            .map(|policy| policy.results_page(observation))
            .unwrap_or_default()
    }
    fn results_drawn(&self, observation: &SemanticObservation) -> bool {
        self.local_actions
            .as_ref()
            .is_none_or(|policy| policy.results_drawn(observation))
    }

    fn allows_baseline_read(&self) -> bool {
        true
    }
    fn allows_progressive_observation(&self) -> bool {
        true
    }
    fn allows_standalone_wait(&self) -> bool {
        self.discovery.is_production()
    }
    fn allows_viewport_screenshot(&self) -> bool {
        self.discovery.is_production()
    }
    fn allows_human_request(&self) -> bool {
        self.discovery.is_production()
    }
    fn allows_history_back(&self) -> bool {
        self.discovery.is_production()
    }
    fn extraction_schema(&self) -> Option<&SemanticExtractionSchema> {
        self.extraction.extraction_schema()
    }
    fn allows_compound_forms(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.allows_compound_forms())
    }
    fn allows_actions_before_extraction(&self) -> bool {
        self.local_actions.is_some()
    }
    fn model_action_operations(
        &self,
        node: &SemanticNode,
        observation: &SemanticObservation,
    ) -> Result<SemanticOperations, AgentWorkFailure> {
        self.local_actions
            .as_ref()
            .ok_or_else(|| crate::contract!())?
            .model_action_operations(node, observation)
    }
    fn model_action_effect(&self) -> Option<SemanticEffectClass> {
        self.local_actions
            .as_ref()
            .and_then(|policy| policy.model_action_effect())
    }
    fn rewritable_field(
        &self,
        action: &SemanticPreparedAction,
        observation: &SemanticObservation,
    ) -> bool {
        self.local_actions
            .as_ref()
            .is_some_and(|policy| policy.rewritable_field(action, observation))
    }
    fn accept_verified_action(
        &mut self,
        result: &SemanticActionBatchResult,
        observation: &SemanticObservation,
    ) -> Result<(), AgentWorkFailure> {
        self.local_actions
            .as_mut()
            .ok_or_else(|| crate::contract!())?
            .accept_verified_action(result, observation)
    }
    fn action_not_run(&mut self) {
        if let Some(policy) = self.local_actions.as_ref() {
            policy.action_not_run();
        }
    }
    fn action_outcome_unknown(&mut self) {
        if let Some(policy) = self.local_actions.as_ref() {
            policy.action_outcome_unknown();
        }
    }
    fn terminal_extraction_ready(&self) -> bool {
        self.local_actions
            .as_ref()
            .is_none_or(|policy| policy.terminal_extraction_ready())
    }
    fn evaluate(
        &mut self,
        observation: &SemanticObservation,
    ) -> Result<AgentWorkTaskProgress, AgentWorkFailure> {
        self.current = None;
        let context = observation.request().context();
        if self.complete
            || context.identity() != self.identity
            || context.frame() != FrameId::MAIN
            || observation.frames().len() != 1
            // The controller retains blocked embedded-frame boundaries as
            // evidence; they do not grant child-frame capture/model authority.
            || observation.frame_boundaries().iter().any(|boundary| {
                boundary.parent_frame() != FrameId::MAIN
                    || boundary.status()
                        != SemanticFrameBoundaryStatus::Unsupported(
                            SemanticFrameUnsupported::PolicyBlocked,
                        )
            })
            || !self
                .discovery
                .admits_origin(observation.frames()[0].frame().origin())
        {
            return Err(crate::contract!());
        }
        self.current = Some((context, observation.request().id()));
        Ok(AgentWorkTaskProgress::Continue)
    }
    fn assess(
        &self,
        _: &SemanticPreparedAction,
    ) -> Result<AgentEffectAssessment, AgentWorkFailure> {
        Err(crate::contract!())
    }
    fn assess_observed(
        &self,
        action: &SemanticPreparedAction,
        observation: &SemanticObservation,
    ) -> Result<AgentEffectAssessment, AgentWorkFailure> {
        let policy = self
            .local_actions
            .as_ref()
            .ok_or_else(|| crate::contract!())?;
        let request = observation.request();
        let snapshot = observation
            .frames()
            .first()
            .ok_or_else(|| crate::contract!())?;
        if self.complete
            || self.current != Some((request.context(), request.id()))
            || action.source_observation() != request.id()
            || action.source_observation_generation() != request.generation()
            || action.frame() != snapshot.frame()
            || action.bound_action().snapshot_generation() != snapshot.generation()
            || action.checkpoint_snapshot() != snapshot.generation()
            || action.checkpoint_invocation() != snapshot.invocation()
            // Past local drafting only in a site session, where the policy
            // holds every commitment for the person.
            || !(self.discovery.is_site_session()
                || matches!(
                    action.effect(),
                    SemanticEffectClass::Read | SemanticEffectClass::LocalWrite
                ))
        {
            return Err(crate::contract!());
        }
        let assessment = policy.assess(action, observation)?;
        if !assessment.matches_action(action)
            || assessment.actual_effect() != action.effect()
            || assessment.destination_origin() != snapshot.frame().origin()
            || !self
                .discovery
                .admits_origin(assessment.destination_origin())
        {
            return Err(crate::contract!());
        }
        Ok(assessment)
    }
    fn attest_account(
        &self,
        context: ContextJoin,
        now: AgentPolicyInstant,
    ) -> Result<AgentContextAccountBinding, AgentWorkFailure> {
        if context.identity() != self.identity {
            return Err(crate::contract!());
        }
        if let Some(sample) = self.account.get() {
            if sample.context() == context && self.account_source.is_none() {
                if now < sample.observed_at() {
                    return Err(crate::contract!());
                }
                if now == sample.observed_at() {
                    return Ok(sample);
                }
            }
            let prior = sample.context();
            if prior != context
                && (prior.context_generation() != context.context_generation()
                    || prior.cancellation_generation() != context.cancellation_generation()
                    || prior.navigation_epoch().get().checked_add(1)
                        != Some(context.navigation_epoch().get())
                    || prior.frame_generation().get().checked_add(1)
                        != Some(context.frame_generation().get()))
            {
                return Err(crate::contract!());
            }
        }
        if let Some(source) = &self.account_source {
            let sample = source.sample(context)?;
            if sample.context() != context || sample.account() != self.account_scope {
                return Err(crate::contract!());
            }
            self.account.set(Some(sample));
            return Ok(sample);
        }
        // Anonymous scope has no external service identity to re-sample. The
        // trusted monotonic Work clock may therefore mint a fresh same-context
        // attestation at each idle boundary; session policy still enforces
        // identity, ordering, replay, age and the per-run attestation cap.
        let sample = AgentContextAccountBinding::new(
            AgentAccountAttestationId::generate(),
            context,
            AgentAccountScope::Anonymous,
            now,
        );
        self.account.set(Some(sample));
        Ok(sample)
    }
    fn judged(&self, observation: &SemanticObservation) -> bool {
        self.current
            .is_some_and(|(_, current)| current == observation.request().id())
    }
    fn accept_extraction(
        &mut self,
        result: &SemanticExtractionResult<'_>,
    ) -> Result<AgentWorkTaskProgress, AgentWorkFailure> {
        let (context, observation) = self.current.ok_or_else(|| crate::contract!())?;
        if self.complete
            || result.observation() != observation
            || self.account.get().map(|sample| sample.context()) != Some(context)
            || !self.terminal_extraction_ready()
        {
            return Err(crate::contract!());
        }
        let progress = self.extraction.accept_extraction(result)?;
        self.complete = true;
        Ok(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct LocalPolicy {
        effect: SemanticEffectClass,
        destination: SemanticOrigin,
    }
    impl AgentWorkLocalActionPolicy for LocalPolicy {
        fn model_action_operations(
            &self,
            node: &SemanticNode,
            _: &SemanticObservation,
        ) -> Result<SemanticOperations, AgentWorkFailure> {
            if node.name().is_some_and(|name| name.as_str() == "Search") {
                SemanticOperations::try_new(&[
                    SemanticOperationClass::Click,
                    SemanticOperationClass::Fill,
                ])
                .map_err(|_| crate::contract!())
            } else {
                Ok(SemanticOperations::NONE)
            }
        }

        fn assess(
            &self,
            action: &SemanticPreparedAction,
            _: &SemanticObservation,
        ) -> Result<AgentEffectAssessment, AgentWorkFailure> {
            let approved = match action.kind() {
                SemanticActionKind::Click => {
                    action.verification()
                        == SemanticVerification::TargetState {
                            state: SemanticState::Focused,
                            present: true,
                        }
                }
                SemanticActionKind::Fill => {
                    action.fill_text().map(SemanticActionText::as_str) == Some("approved")
                }
                _ => false,
            };
            if !approved {
                return Err(crate::contract!());
            }
            Ok(AgentEffectAssessment::new(
                action,
                self.destination.clone(),
                self.effect,
            ))
        }
    }

    fn local_observation(context: ContextJoin, generation: u64) -> SemanticObservation {
        let frame = SemanticFrameJoin::try_new(
            context,
            FrameId::MAIN,
            context.frame_generation(),
            SemanticOrigin::parse("https://example.test/").unwrap(),
            SemanticFrameTrust::SameOrigin,
        )
        .unwrap();
        let wire = format!(
            r#"{{"v":1,"i":{generation},"g":{generation},"c":"complete","n":[{{"k":1,"r":"document","o":16}},{{"k":2,"p":0,"r":"textbox","n":"Search","s":0,"o":3,"v":{{"k":"text","value":""}},"b":{{"x":1,"y":2,"w":100,"h":30}}}}]}}"#
        );
        let snapshot = decode_semantic_snapshot(
            SemanticDecodeContext::new(
                SemanticInvocationId::new(generation).unwrap(),
                frame,
                SemanticSnapshotGeneration::new(generation).unwrap(),
            ),
            wire.as_bytes(),
        )
        .unwrap();
        SemanticObservationAssembler::new(
            SemanticObservationRequest::initial(
                SemanticObservationId::new(generation).unwrap(),
                context,
                SemanticObservationBudget::INITIAL_FILTERED,
            ),
            snapshot,
        )
        .unwrap()
        .finish()
        .unwrap()
    }

    fn local_action(
        observation: &SemanticObservation,
        value: &str,
        effect: SemanticEffectClass,
    ) -> SemanticPreparedAction {
        let proposal = SemanticActionProposal::try_new(
            SemanticActionIntent::Fill {
                target: SemanticReferenceId::new(2).unwrap(),
                value: SemanticActionText::try_new(value.into()).unwrap(),
            },
            effect,
            SemanticWaitCondition::Immediate,
            SemanticVerification::TargetValueMatchesInput,
            SemanticSettleBudget::try_new(2000).unwrap(),
        )
        .unwrap();
        let snapshot = &observation.frames()[0];
        let batch = SemanticActionBatch::bind(
            SemanticActionBatchId::new(1).unwrap(),
            observation,
            &[snapshot.frame().clone()],
            vec![proposal],
        )
        .unwrap();
        batch.actions()[0].prepare(snapshot).unwrap()
    }

    #[test]
    fn read_click_requires_matching_host_classification_and_current_evidence() {
        let context = context();
        let observation = local_observation(context, 1);
        let snapshot = &observation.frames()[0];
        let proposal = SemanticActionProposal::try_new(
            SemanticActionIntent::Click {
                target: SemanticReferenceId::new(2).unwrap(),
            },
            SemanticEffectClass::Read,
            SemanticWaitCondition::Immediate,
            SemanticVerification::TargetState {
                state: SemanticState::Focused,
                present: true,
            },
            SemanticSettleBudget::try_new(2000).unwrap(),
        )
        .unwrap();
        let batch = SemanticActionBatch::bind(
            SemanticActionBatchId::new(1).unwrap(),
            &observation,
            &[snapshot.frame().clone()],
            vec![proposal],
        )
        .unwrap();
        let action = batch.actions()[0].prepare(snapshot).unwrap();
        let origin = SemanticOrigin::parse("https://example.test/").unwrap();
        for (effect, destination, accepted) in [
            (SemanticEffectClass::Read, origin.clone(), true),
            (SemanticEffectClass::LocalWrite, origin.clone(), false),
            (SemanticEffectClass::ExternalWrite, origin.clone(), false),
            (
                SemanticEffectClass::Read,
                SemanticOrigin::parse("https://foreign.test/").unwrap(),
                false,
            ),
        ] {
            let mut task = AgentWorkDiscoveryTask::try_new(
                context.identity(),
                AgentNavigationDiscovery::try_new(
                    ContextNavigationTarget::parse("https://example.test/start").unwrap(),
                    "/".into(),
                    2,
                )
                .unwrap(),
                vec![SemanticExtractionFieldSchema::try_text("answer".into(), true, 64).unwrap()],
            )
            .unwrap();
            task.evaluate(&observation).unwrap();
            assert!(task.assess_observed(&action, &observation).is_err());
            let mut task = task.with_local_actions(Box::new(LocalPolicy {
                effect,
                destination,
            }));
            assert_eq!(
                task.assess_observed(&action, &observation).is_ok(),
                accepted
            );
            task.evaluate(&local_observation(context, 2)).unwrap();
            assert!(task.assess_observed(&action, &observation).is_err());
        }
    }

    #[test]
    fn local_action_approval_is_current_exact_and_independent_of_model_effect() {
        let context = context();
        let old = local_observation(context, 1);
        let fresh = local_observation(context, 2);
        let old_action = local_action(&old, "approved", SemanticEffectClass::LocalWrite);
        let action = local_action(&fresh, "approved", SemanticEffectClass::LocalWrite);
        let origin = SemanticOrigin::parse("https://example.test/").unwrap();
        for (effect, destination, accepted) in [
            (SemanticEffectClass::LocalWrite, origin.clone(), true),
            (SemanticEffectClass::ExternalWrite, origin.clone(), false),
            (SemanticEffectClass::Read, origin.clone(), false),
            (
                SemanticEffectClass::LocalWrite,
                SemanticOrigin::parse("https://foreign.test/").unwrap(),
                false,
            ),
        ] {
            let mut task = AgentWorkDiscoveryTask::try_new(
                context.identity(),
                AgentNavigationDiscovery::try_new(
                    ContextNavigationTarget::parse("https://example.test/start").unwrap(),
                    "/".into(),
                    2,
                )
                .unwrap(),
                vec![SemanticExtractionFieldSchema::try_text("answer".into(), true, 64).unwrap()],
            )
            .unwrap();
            task.evaluate(&fresh).unwrap();
            assert!(
                task.assess_observed(&action, &fresh).is_err(),
                "read-only task has no action grant"
            );
            let mut task = task.with_local_actions(Box::new(LocalPolicy {
                effect,
                destination,
            }));
            assert_eq!(task.assess_observed(&action, &fresh).is_ok(), accepted);
            assert!(
                task.assess(&action).is_err(),
                "current evidence is mandatory"
            );
            assert!(task.assess_observed(&old_action, &old).is_err());
            assert!(task.assess_observed(&old_action, &fresh).is_err());
            assert!(task
                .assess_observed(
                    &local_action(&fresh, "unapproved", SemanticEffectClass::LocalWrite),
                    &fresh
                )
                .is_err());
            assert!(task
                .assess_observed(
                    &local_action(&fresh, "approved", SemanticEffectClass::ExternalWrite),
                    &fresh
                )
                .is_err());
            assert!(task
                .evaluate(&local_observation(self::context(), 3))
                .is_err());
            assert!(
                task.assess_observed(&action, &fresh).is_err(),
                "failed refresh revokes prior task bindings"
            );
        }
    }

    struct Source(Arc<Mutex<Option<AgentContextAccountBinding>>>);
    impl AgentWorkAccountSource for Source {
        fn sample(&self, _: ContextJoin) -> Result<AgentContextAccountBinding, AgentWorkFailure> {
            self.0.lock().unwrap().ok_or_else(|| crate::contract!())
        }
    }

    fn context() -> ContextJoin {
        let identity = ContextIdentity::new(
            ContextId::generate(),
            ContextRunId::generate(),
            1_u128.into(),
            ContextKind::Owned,
        );
        let mut registry = ContextRegistry::new();
        registry
            .reserve(
                identity,
                ContextCapabilities::try_new(ContextKind::Owned, &[]).unwrap(),
            )
            .unwrap();
        registry
            .begin_context(identity.id(), ContextOperationId::new(1).unwrap())
            .unwrap()
            .context()
    }

    #[test]
    fn anonymous_account_attestation_renews_only_from_the_trusted_monotonic_clock() {
        let context = context();
        let task = AgentWorkDiscoveryTask::try_new(
            context.identity(),
            AgentNavigationDiscovery::try_new(
                ContextNavigationTarget::parse("https://example.test/start").unwrap(),
                "/".into(),
                2,
            )
            .unwrap(),
            vec![SemanticExtractionFieldSchema::try_text("summary".into(), true, 64).unwrap()],
        )
        .unwrap();
        let first = task
            .attest_account(context, AgentPolicyInstant::from_millis(100))
            .unwrap();
        assert_eq!(
            task.attest_account(context, AgentPolicyInstant::from_millis(100)),
            Ok(first),
            "one clock instant does not consume another attestation"
        );
        let renewed = task
            .attest_account(context, AgentPolicyInstant::from_millis(30_101))
            .unwrap();
        assert_eq!(renewed.context(), first.context());
        assert_eq!(renewed.account(), AgentAccountScope::Anonymous);
        assert_ne!(renewed.attestation(), first.attestation());
        assert_eq!(
            renewed.observed_at(),
            AgentPolicyInstant::from_millis(30_101)
        );
        assert_eq!(
            task.attest_account(context, AgentPolicyInstant::from_millis(30_100)),
            Err(crate::contract!()),
            "the task cannot rewrite a trusted clock backwards"
        );
    }

    #[test]
    fn account_source_preserves_original_samples_and_refuses_missing_or_substituted_identity() {
        let context = context();
        let account = AgentAccountScope::Authenticated(AgentAccountId::generate());
        let published = Arc::new(Mutex::new(None));
        let task = AgentWorkDiscoveryTask::try_new_with_account_source(
            context.identity(),
            AgentNavigationDiscovery::try_new(
                ContextNavigationTarget::parse("https://example.test/start").unwrap(),
                "/".into(),
                2,
            )
            .unwrap(),
            vec![SemanticExtractionFieldSchema::try_text("summary".into(), true, 64).unwrap()],
            account,
            Box::new(Source(published.clone())),
        )
        .unwrap();
        let now = AgentPolicyInstant::from_millis(100);
        assert_eq!(task.attest_account(context, now), Err(crate::contract!()));
        let sample = AgentContextAccountBinding::new(
            AgentAccountAttestationId::generate(),
            context,
            account,
            now,
        );
        *published.lock().unwrap() = Some(sample);
        assert_eq!(task.attest_account(context, now), Ok(sample));
        // Later reads cannot synthesize freshness, even after the policy age
        // limit. The session is responsible for rejecting the original age.
        assert_eq!(
            task.attest_account(context, AgentPolicyInstant::from_millis(100_000)),
            Ok(sample)
        );
        for candidate in [
            AgentContextAccountBinding::new(
                AgentAccountAttestationId::generate(),
                context,
                AgentAccountScope::Anonymous,
                now,
            ),
            AgentContextAccountBinding::new(
                AgentAccountAttestationId::generate(),
                self::context(),
                account,
                now,
            ),
        ] {
            *published.lock().unwrap() = Some(candidate);
            assert_eq!(task.attest_account(context, now), Err(crate::contract!()));
        }
        let renewed = AgentContextAccountBinding::new(
            AgentAccountAttestationId::generate(),
            context,
            account,
            AgentPolicyInstant::from_millis(101),
        );
        *published.lock().unwrap() = Some(renewed);
        assert_eq!(
            task.attest_account(context, AgentPolicyInstant::from_millis(101)),
            Ok(renewed)
        );
    }
}
