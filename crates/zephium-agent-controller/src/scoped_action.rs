use crate::{AgentBrowserAction, AgentBrowserActionError as Error, AgentBrowserActionProposal};
use zephium_agentic::{
    AgentAccountAttestationId, AgentAccountScope, AgentContextAccountBinding,
    AgentEffectAssessment, AgentEffectDispatchRequest, AgentEffectId, AgentEffectRequest,
    AgentEffectScope, AgentPlanLeaseBinding, AgentPlanLeaseId, AgentPlanNodeAuthority,
    AgentPlanNodeId, AgentPlanNodeScope, AgentPolicyInstant, AgentRunBudget, AgentRunManifest,
    AgentRunManifestId, AgentRunPolicy, ContextAutomationState, ContextDispatch,
    SemanticActionAttemptId, SemanticActionBatchId, SemanticActionExecutionCoordinator,
    SemanticActionExecutionInstant, SemanticActionNativeRequest, SemanticActionNativeSettlement,
    SemanticActionProposal, SemanticActionSettlementCoordinator, SemanticEffectClass,
    SemanticObservation, SemanticSensitivity, SemanticSettleInstant,
};

/// Model-free dispatch and verification for one host-assessed semantic step.
/// The caller owns consent, the native transport and terminal delivery.
#[must_use]
pub struct ScopedBrowserAction {
    controller: AgentBrowserAction,
    policy: AgentRunPolicy,
    execution: SemanticActionExecutionCoordinator,
    settlement: SemanticActionSettlementCoordinator,
}

impl ScopedBrowserAction {
    /// Binds the exact observed node and independently assesses its effect.
    /// This path supports only anonymous pages and read or local effects.
    pub fn prepare(
        observation: &SemanticObservation,
        proposal: SemanticActionProposal,
        assessed_effect: SemanticEffectClass,
        automation: ContextAutomationState,
        now: AgentPolicyInstant,
        deadline: AgentPolicyInstant,
    ) -> Result<Self, Error> {
        if !matches!(
            assessed_effect,
            SemanticEffectClass::Read | SemanticEffectClass::LocalWrite
        ) {
            return Err(Error::UnsupportedInteraction);
        }
        let frames: Vec<_> = observation
            .frames()
            .iter()
            .map(|frame| frame.frame().clone())
            .collect();
        let [frame] = frames.as_slice() else {
            return Err(Error::State);
        };
        let number = observation.request().id().get();
        let batch = SemanticActionBatchId::new(number).ok_or(Error::State)?;
        let attempt = SemanticActionAttemptId::new(number).ok_or(Error::State)?;
        let effect = AgentEffectId::new(number).ok_or(Error::State)?;
        let proposal =
            AgentBrowserActionProposal::bind_code_owned(proposal, observation, &frames, batch)?;
        let account = AgentContextAccountBinding::new(
            AgentAccountAttestationId::generate(),
            frame.context(),
            AgentAccountScope::Anonymous,
            now,
        );
        let assessment =
            AgentEffectAssessment::new(proposal.action(), frame.origin().clone(), assessed_effect);
        let node = AgentPlanNodeId::generate();
        let lease = AgentPlanLeaseId::generate();
        let budget = AgentRunBudget::try_new(1, 0, 0, 1).map_err(|_| Error::State)?;
        let effects = AgentEffectScope::try_new(&[assessed_effect]).map_err(|_| Error::State)?;
        let profiles = vec![frame.context().identity().profile()];
        let accounts = vec![AgentAccountScope::Anonymous];
        let origins = vec![frame.origin().clone()];
        let scope = zephium_agentic::AgentRunScope::try_new(
            profiles.clone(),
            accounts.clone(),
            origins.clone(),
            SemanticSensitivity::Public,
            effects,
            Vec::new(),
        )
        .map_err(|_| Error::State)?;
        let node_scope = AgentPlanNodeAuthority::try_new(
            profiles,
            accounts,
            origins,
            SemanticSensitivity::Public,
            effects,
        )
        .map_err(|_| Error::State)?;
        let manifest = AgentRunManifest::try_new(
            AgentRunManifestId::generate(),
            frame.context().identity().owner(),
            scope,
            budget,
            now,
            deadline,
            vec![AgentPlanNodeScope::new(node, node_scope, budget, deadline)],
        )
        .map_err(|_| Error::State)?;
        let mut policy =
            AgentRunPolicy::try_new(manifest, vec![AgentPlanLeaseBinding::new(lease, node)])
                .map_err(Error::Policy)?;
        policy
            .admit_owned_observation(observation, account)
            .map_err(Error::Policy)?;
        let mut execution = SemanticActionExecutionCoordinator::new();
        let controller = proposal.authorize(
            &mut policy,
            AgentEffectRequest::new(effect, lease, account, automation, now),
            &assessment,
            AgentEffectDispatchRequest::new(attempt, account, automation, now),
            SemanticActionExecutionInstant::from_millis(now.millis()),
            &mut execution,
            None,
            &mut None,
            &mut None,
        )?;
        Ok(Self {
            controller,
            policy,
            execution,
            settlement: SemanticActionSettlementCoordinator::new(),
        })
    }

    /// Transfers the exact bounded native request once.
    pub fn request(&mut self) -> Result<SemanticActionNativeRequest, Error> {
        self.controller.take_native_request()
    }

    /// Records native admission without claiming the action ran.
    pub fn account_dispatch(&mut self, dispatch: ContextDispatch) -> Result<(), Error> {
        self.controller
            .account_dispatch(dispatch, &mut self.policy, &mut self.execution)
    }

    /// Joins the original native callback with its retained authority.
    pub fn begin_settlement(
        &mut self,
        terminal: SemanticActionNativeSettlement,
    ) -> Result<Option<SemanticSettleInstant>, Error> {
        self.controller.begin_settlement(
            &mut self.policy,
            terminal,
            &mut self.execution,
            &mut self.settlement,
        )
    }

    /// Advances the original settle window through its exact clock boundary.
    pub fn wake(
        &mut self,
        now: SemanticSettleInstant,
    ) -> Result<Option<SemanticSettleInstant>, Error> {
        self.controller.wake_settlement(now, &mut self.settlement)
    }

    /// Requires a fresh semantic sample to independently verify the effect.
    pub fn verify(
        mut self,
        baseline: &SemanticObservation,
        current: &SemanticObservation,
        observed_at: SemanticSettleInstant,
    ) -> Result<(), Error> {
        let proof = self
            .controller
            .verify_settlement(&mut self.policy, current, observed_at)?;
        self.controller
            .into_transition(proof, baseline, current, observed_at)
            .map(|_| ())
            .map_err(|_| Error::State)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_agentic::{
        decode_semantic_snapshot, ContextCapabilities, ContextCapability, ContextId,
        ContextIdentity, ContextJoin, ContextKind, ContextOperationId, ContextRegistry,
        ContextRunId, ContextSettlement, FrameId, SemanticActionExecutionBackend,
        SemanticActionFailure, SemanticActionIntent, SemanticActionNativeFailure,
        SemanticActionNativeReadiness, SemanticActionNativeViewport, SemanticDecodeContext,
        SemanticFrameJoin, SemanticFrameTrust, SemanticInvocationId, SemanticObservationAssembler,
        SemanticObservationBudget, SemanticObservationId, SemanticObservationRequest,
        SemanticOrigin, SemanticReferenceId, SemanticSettleBudget, SemanticSnapshotGeneration,
        SemanticState, SemanticVerification, SemanticWaitCondition, SEMANTIC_WIRE_VERSION,
    };

    fn observation(context: ContextJoin, invocation: u64, expanded: bool) -> SemanticObservation {
        let id = SemanticInvocationId::new(invocation).unwrap();
        let generation = SemanticSnapshotGeneration::new(invocation).unwrap();
        let frame = SemanticFrameJoin::try_new(
            context,
            FrameId::MAIN,
            context.frame_generation(),
            SemanticOrigin::parse("https://example.org").unwrap(),
            SemanticFrameTrust::SameOrigin,
        )
        .unwrap();
        let wire = serde_json::json!({
            "v": SEMANTIC_WIRE_VERSION, "i": invocation, "g": invocation, "c": "complete",
            "n": [
                {"k":1,"r":"document","o":16},
                {"k":2,"p":0,"r":"button","n":"Departure options","o":1,"ak":6,
                 "s":if expanded { 4 } else { 0 },"b":{"x":20,"y":20,"w":100,"h":24}}
            ]
        });
        let snapshot = decode_semantic_snapshot(
            SemanticDecodeContext::new(id, frame, generation),
            &serde_json::to_vec(&wire).unwrap(),
        )
        .unwrap();
        let request = SemanticObservationRequest::initial(
            SemanticObservationId::new(invocation).unwrap(),
            context,
            SemanticObservationBudget::INITIAL_FILTERED,
        );
        SemanticObservationAssembler::new(request, snapshot)
            .unwrap()
            .finish()
            .unwrap()
    }

    fn baseline() -> (ContextAutomationState, SemanticObservation) {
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
                ContextCapabilities::try_new(
                    ContextKind::Owned,
                    &[ContextCapability::Observe, ContextCapability::Act],
                )
                .unwrap(),
            )
            .unwrap();
        let join = registry
            .begin_context(identity.id(), ContextOperationId::new(1).unwrap())
            .unwrap();
        registry
            .settle_construction(identity.id(), join, ContextSettlement::Applied)
            .unwrap();
        let context = registry.join(identity.id()).unwrap();
        registry
            .acknowledge_observation(identity.id(), context)
            .unwrap();
        (
            registry.automation_state(identity.id()).unwrap(),
            observation(context, 1, false),
        )
    }

    fn disclosure(
        baseline: &SemanticObservation,
        automation: ContextAutomationState,
    ) -> ScopedBrowserAction {
        let proposal = SemanticActionProposal::try_new(
            SemanticActionIntent::Click {
                target: SemanticReferenceId::new(2).unwrap(),
            },
            SemanticEffectClass::Read,
            SemanticWaitCondition::Immediate,
            SemanticVerification::TargetState {
                state: SemanticState::Expanded,
                present: true,
            },
            SemanticSettleBudget::try_new(3000).unwrap(),
        )
        .unwrap();
        ScopedBrowserAction::prepare(
            baseline,
            proposal,
            SemanticEffectClass::Read,
            automation,
            AgentPolicyInstant::from_millis(100),
            AgentPolicyInstant::from_millis(5000),
        )
        .unwrap()
    }

    #[test]
    fn native_admission_and_completion_require_a_fresh_effect() {
        for expanded in [false, true] {
            let (automation, baseline) = baseline();
            let mut action = disclosure(&baseline, automation);
            let request = action.request().unwrap();
            action.account_dispatch(ContextDispatch::Scheduled).unwrap();
            let rect = request.expected_geometry();
            let completion = request.complete(
                SemanticActionExecutionBackend::FixedSemanticRecipe,
                SemanticActionNativeReadiness::ExactVisibleUnoccludedTarget,
                SemanticActionNativeViewport::try_new(1280, 800).unwrap(),
                rect,
                SemanticActionExecutionInstant::from_millis(101),
                SemanticActionExecutionInstant::from_millis(102),
            );
            assert_eq!(action.begin_settlement(completion).unwrap(), None);
            let current = observation(automation.context(), 2, expanded);
            assert_eq!(
                action
                    .verify(&baseline, &current, SemanticSettleInstant::from_millis(103))
                    .is_ok(),
                expanded
            );
        }
    }

    #[test]
    fn an_obscured_target_retains_the_original_native_refusal() {
        let (automation, baseline) = baseline();
        let mut action = disclosure(&baseline, automation);
        let request = action.request().unwrap();
        action.account_dispatch(ContextDispatch::Scheduled).unwrap();
        let completion = request.fail(
            SemanticActionNativeFailure::TargetOccluded,
            SemanticActionExecutionInstant::from_millis(101),
        );
        assert_eq!(
            action.begin_settlement(completion),
            Err(Error::Failed(SemanticActionFailure::TargetOccluded))
        );
    }
}
