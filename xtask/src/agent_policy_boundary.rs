//! Policy, observation and navigation invariants in the agentic core.
use std::path::Path;

const ACTION_REFUSAL: &str = "crates/zephium-agentic/src/agent_provider/action_refusal.rs";
const OBSERVATION_CHECKPOINT: &str =
    "crates/zephium-agentic/src/agent_provider/observation_checkpoint.rs";
const NAVIGATION_POLICY: &str = "crates/zephium-agentic/src/agent_policy/navigation.rs";
const RUN_MANIFEST: &str = "crates/zephium-agentic/src/agent_manifest.rs";
const READ: &str = "crates/zephium-agentic/src/semantic_read.rs";
const CONTINUATION: &str = "crates/zephium-agentic/src/agent_provider/continuation.rs";
const PROVIDER_REQUEST: &str = "crates/zephium-agentic/src/agent_provider/request.rs";
const POLICY: &str = "crates/zephium-agentic/src/agent_policy.rs";

pub(crate) fn check(repository: &Path) -> Result<(), String> {
    let policy = read(repository.join(POLICY))?;
    if !policy.contains("MAX_AGENT_ACCOUNT_ATTESTATION_AGE_MILLIS: u64 = 30_000;") {
        return Err("agent account attestation expiry changed".into());
    }
    validate_action(&read(repository.join(ACTION_REFUSAL))?)?;
    validate_progressive_observation(&read(repository.join(OBSERVATION_CHECKPOINT))?)?;
    let navigation = read(repository.join(NAVIGATION_POLICY))?;
    let continuation = read(repository.join(CONTINUATION))?;
    validate_navigation(&navigation, &continuation)?;
    validate_navigation_route_contract(&read(repository.join(RUN_MANIFEST))?)?;
    validate_navigation_progress(
        &navigation,
        &continuation,
        &read(repository.join(PROVIDER_REQUEST))?,
    )?;
    validate_scoped_extraction(&read(repository.join(READ))?, &continuation, &policy)
}

fn read(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn validate_scoped_extraction(read: &str, continuation: &str, policy: &str) -> Result<(), String> {
    for (source, required) in [
        (
            read,
            &[
                "struct SemanticReadSubtreeProof",
                "predecessor: SemanticObservationAcknowledgement",
                "if &exact != request",
                "frame.generation() <= anchor.snapshot_generation()",
                "root.key() != anchor.capability().node_key()",
                "ZEPHIUM-SEMANTIC-SUBTREE-READ-GUARD-1",
            ][..],
        ),
        (
            continuation,
            &[
                "pub fn begin_extraction_subtree(",
                "read.matches_subtree(&self.baseline, *target)",
                "subtree_target: Option<crate::SemanticReferenceId>",
                "self.correlation.extraction_schema != Some(schema.id())",
            ][..],
        ),
        (
            policy,
            &[
                "fn provider_subtree_read_taints(",
                "!read.matches_subtree(baseline, target)",
                "cohort.source_guard == baseline.guard()",
                "cohort.contains_reference(target)",
                "fragment.provenance().origin() != anchor.origin()",
                "read_taints(read, account)",
            ][..],
        ),
    ] {
        for boundary in required {
            if !source.contains(boundary) {
                return Err(format!("scoped extraction lost proof boundary: {boundary}"));
            }
        }
    }
    Ok(())
}

fn validate_navigation_route_contract(source: &str) -> Result<(), String> {
    for required in [
        "pub const MAX_AGENT_NAVIGATION_ROUTE_HOPS: usize = 2;",
        "destinations.is_empty() || destinations.len() > MAX_AGENT_NAVIGATION_ROUTE_HOPS",
        "target.as_url().fragment().is_some()",
        "SemanticOrigin::parse(target.as_url().as_str()).as_ref() != Ok(&origin)",
        "target == &departure || destinations[..index - 1].contains(target)",
        "self.navigation_route.is_some()",
        "|| self.navigation_discovery.is_some()",
        "|| self.origins.binary_search(route.origin()).is_err()",
        "if routed != 0",
        "ZEPHIUM-AGENT-NAVIGATION-ROUTES-1",
        "hasher.update(node.id().bytes())",
        "std::iter::once(route.departure()).chain(route.destinations())",
        "hasher.update((bytes.len() as u64).to_be_bytes())",
        "hasher.update(bytes)",
    ] {
        if !source.contains(required) {
            return Err(format!(
                "finite navigation route lost immutable boundary: {required}"
            ));
        }
    }
    Ok(())
}

fn validate_navigation_progress(
    policy: &str,
    continuation: &str,
    request: &str,
) -> Result<(), String> {
    for (source, required) in [
        (policy, &[
            "pub(crate) struct AgentNavigationCheckpointBinding",
            "checkpoint.binding == binding", "receipt.hop != hop",
            "receipt.target_guard != target_guard(&route.destinations()[hop])",
            "receipt.settlement != AgentNavigationSettlement::Committed",
            "receipt.operation.context() != context",
        ][..]),
        (continuation, &[
            "navigation_checkpoint: Option<super::request::AgentProviderNavigationContext>",
            "checkpoint.text.len() > super::request::MAX_AGENT_PROVIDER_NAVIGATION_CHECKPOINT_BYTES",
            "policy.validate_provider_navigation_checkpoint(request, checkpoint.binding)",
        ][..]),
        (request, &[
            "struct AgentProviderNavigationContext", "ZEPHIUM_HOST_NAVIGATION_CHECKPOINT_V1",
            // acc7cc16: every checkpoint URL passes the model-safe public URL gate.
            "crate::semantic_wire::model_safe_public_url(target)",
            ".map(provider_navigation_url)",
            "checkpoint.binding()", "openai_text_message(\"developer\", checkpoint)",
        ][..]),
    ] {
        for boundary in required {
            let compact = |text: &str| text.split_whitespace().collect::<String>();
            if !compact(source).contains(&compact(boundary)) {
                return Err(format!("trusted navigation progress lost boundary: {boundary}"));
            }
        }
    }
    // Since 884dc52c the two screenshot paths validate the checkpoint, which
    // still rejects unstructured input when none is carried, instead of
    // rejecting navigation input outright.
    if request
        .matches(".validate_navigation_checkpoint(policy, call_request)?;")
        .count()
        != 11
        || request
            .matches("policy.reject_unstructured_navigation_input(call_request)?;")
            .count()
            != 4
    {
        return Err(
            "navigation progress can be omitted, replayed or undercounted by a provider path"
                .into(),
        );
    }
    let initial = request
        .split("pub fn try_openai_for_provider_exact_count(")
        .nth(1)
        .and_then(|source| source.split("pub fn try_anthropic(").next())
        .ok_or("navigation progress lost whole-input observation builder")?;
    let projection = initial
        .find(".provider_navigation_checkpoint(call_request, observation)?")
        .ok_or("missing policy projection")?;
    let encoding = initial
        .find("encode_openai_observation_body_with_action_targets(")
        .ok_or("missing checkpoint encoding")?;
    let inspection = initial
        .find("let text = progress.encode(observation)?;")
        .ok_or("missing bounded inspection projection")?;
    let bound = initial
        .find("text.len() > MAX_AGENT_PROVIDER_INSPECTION_CHECKPOINT_BYTES")
        .ok_or("missing inspection checkpoint size bound")?;
    let measurement = initial
        .find("conservative_request_measurement(&config, &body)?")
        .ok_or("missing whole-input measurement")?;
    let admission = initial
        .find("policy.prepare_provider_observation_input(")
        .ok_or("missing whole-input admission")?;
    if !(projection < inspection
        && inspection < bound
        && bound < encoding
        && encoding < measurement
        && measurement < admission)
    {
        return Err("navigation progress serialized after policy reservation".into());
    }
    Ok(())
}
fn validate_navigation(policy: &str, continuation: &str) -> Result<(), String> {
    for (source, boundaries) in [
        (
            policy,
            &[
                "self.navigation.is_some()",
                "!self.calls.is_empty()",
                "!self.effects.is_empty()",
                "let route = node.navigation_route();",
                "route.map_or(1, |route| route.destinations().len())",
                "hop != self.navigation_receipts.iter().flatten().count()",
                "route.destinations().get(hop) != Some(target)",
                "node.navigation_discovery()",
                "!scope.admits(target)",
                "node.link_destination() == Some(target)",
                "node.sensitivity() == SemanticSensitivity::Public",
                // 506c0c96: discovery caps visits per destination instead of one.
                ".filter(|destination| *destination == target)",
                ">= scope.max_visits_per_destination()",
                "prior.settlement() == AgentNavigationSettlement::Committed",
                "prior.lease() == request.lease",
                "prior.node() == node_id",
                "prior.operation().context() == observation.request().context()",
                "request.account.observed_at() >= prior.settled_at()",
                "!baseline.matches(observation)",
                "!request.automation.can_automate()",
                // 506c0c96: discovery binds both origins to its scope, else same-origin.
                "!scope.admits_origin(source_origin) || !scope.admits_origin(&target_origin)",
                "discovery.is_none() && source_origin != &target_origin",
                "operation.kind() != ContextOperationKind::Navigate",
                "!is_document_successor(",
                "terminal.operation() != active.operation",
                ".admits_final_document(&active.row.target, target)",
                "self.navigation_attempts += 1;",
                ".get_mut(active.row.hop)",
                "*slot = Some(receipt)",
                "hash.update(node.bytes())",
                "hash.update(lease.bytes())",
                "hash.update((hop as u64).to_be_bytes())",
                "AgentNavigationProgressId(hash.finalize().into())",
            ][..],
        ),
        (
            continuation,
            &[
                "pub struct AgentProviderNavigationCheckpoint",
                "pub fn retire_for_navigation(",
                "self.correlation.navigation_target.as_ref() != Some(target)",
                "pub fn validate_successor(",
                "request.id() <= self.prior_call.call()",
                "receipt.matches_source(&self.baseline, &self.target)",
                "observation.request().context() != successor",
                "request.account().account() != receipt.account()",
            ][..],
        ),
    ] {
        for boundary in boundaries {
            if !source.contains(boundary) {
                return Err(format!("navigation lost boundary: {boundary}"));
            }
        }
    }
    for forbidden in [
        "self.policy =",
        "self.deadline =",
        "self.turns =",
        "self.config =",
        "self.clock =",
        "execute_semantic_action",
        "try_new_with_redirect_policy",
        "AgentProviderTranscript::",
    ] {
        if policy.contains(forbidden) {
            return Err(format!(
                "navigation widened or replaced authority: {forbidden}"
            ));
        }
    }
    let checkpoint = continuation
        .split("pub struct AgentProviderNavigationCheckpoint {")
        .nth(1)
        .and_then(|tail| tail.split('}').next())
        .ok_or("navigation checkpoint is missing")?;
    for forbidden in ["transcript", "String", "Arc<str>", "correlation:"] {
        if checkpoint.contains(forbidden) {
            return Err(format!(
                "retired checkpoint retained page replay: {forbidden}"
            ));
        }
    }
    Ok(())
}

fn validate_action(refusal: &str) -> Result<(), String> {
    for required in [
        "config != &continuation.config",
        "!continuation.baseline.matches(observation)",
        "actions.iter().find_map(|action| {",
        "targets.permitted_operations(context.target)",
        "SemanticReferenceError::OperationDenied",
        "SemanticActionBatch::bind",
    ] {
        if !refusal.contains(required) {
            return Err(format!(
                "provider action resolution lost grounding boundary: {required}"
            ));
        }
    }
    Ok(())
}

fn validate_progressive_observation(checkpoint: &str) -> Result<(), String> {
    for required in [
        "config != &self.config",
        "!self.baseline.matches(observation)",
        ".matches_manifest_revision(policy.manifest().id(), policy.manifest().guard())",
        "request.lease() != self.prior_call.lease()",
        "self.validate_successor(previous, current, request, &config)",
        "AgentPreparedObservationRequest::try_for_config_with_inspections_and_action_authority(",
        "successor_generation(previous, current, self.anchor_lost)",
        "!anchor_lost && matches!(current.request().scope(), crate::SemanticScope::Initial)",
        "== Some(current_generation)",
        "node.parent().is_some()",
        "self.context == observation.request().context()",
        "capture.snapshot == observation.frames()[0].generation().get()",
        "progress.captures.len() >= MAX_AGENT_INSPECTION_CAPTURES",
        ".find(|node| node.key() == key)",
        "node.reference().model_token()",
    ] {
        if !checkpoint.contains(required) {
            return Err(format!(
                "progressive observation lost delivery authority: {required}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repository_passes() {
        check(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").as_path()).unwrap();
    }
    const ACTION_REFUSAL: &str =
        include_str!("../../crates/zephium-agentic/src/agent_provider/action_refusal.rs");
    const READ: &str = include_str!("../../crates/zephium-agentic/src/semantic_read.rs");
    const CONTINUATION: &str =
        include_str!("../../crates/zephium-agentic/src/agent_provider/continuation.rs");
    const PROVIDER_REQUEST: &str =
        include_str!("../../crates/zephium-agentic/src/agent_provider/request.rs");
    const POLICY: &str = include_str!("../../crates/zephium-agentic/src/agent_policy.rs");
    const RUN_MANIFEST: &str = include_str!("../../crates/zephium-agentic/src/agent_manifest.rs");
    const NAVIGATION_POLICY: &str =
        include_str!("../../crates/zephium-agentic/src/agent_policy/navigation.rs");

    #[test]
    fn progressive_observation_cannot_bypass_the_original_delivery_or_native_owners() {
        let checkpoint = include_str!(
            "../../crates/zephium-agentic/src/agent_provider/observation_checkpoint.rs"
        );
        for boundary in [
            "request.lease() != self.prior_call.lease()",
            "successor_generation(previous, current, self.anchor_lost)",
            "!anchor_lost && matches!(current.request().scope(), crate::SemanticScope::Initial)",
            "== Some(current_generation)",
            "node.parent().is_some()",
            "self.context == observation.request().context()",
            "capture.snapshot == observation.frames()[0].generation().get()",
            "progress.captures.len() >= MAX_AGENT_INSPECTION_CAPTURES",
            ".find(|node| node.key() == key)",
            "node.reference().model_token()",
        ] {
            assert!(super::validate_progressive_observation(
                &checkpoint.replace(boundary, "removed")
            )
            .is_err());
        }
    }

    #[test]
    fn navigation_progress_cannot_lose_trust_replay_or_whole_input_admission() {
        validate_navigation_progress(NAVIGATION_POLICY, CONTINUATION, PROVIDER_REQUEST).unwrap();
        for boundary in ["receipt.hop != hop", "checkpoint.binding == binding"] {
            assert!(validate_navigation_progress(
                &NAVIGATION_POLICY.replace(boundary, "removed"),
                CONTINUATION,
                PROVIDER_REQUEST
            )
            .is_err());
        }
        for boundary in [
            ".validate_navigation_checkpoint(policy, call_request)?;",
            "policy.reject_unstructured_navigation_input(call_request)?;",
            "openai_text_message(\"developer\", checkpoint)",
            "crate::semantic_wire::model_safe_public_url(target)",
            "let text = progress.encode(observation)?;",
            "text.len() > MAX_AGENT_PROVIDER_INSPECTION_CHECKPOINT_BYTES",
            "conservative_request_measurement(&config, &body)?",
        ] {
            assert!(validate_navigation_progress(
                NAVIGATION_POLICY,
                CONTINUATION,
                &PROVIDER_REQUEST.replace(boundary, "removed")
            )
            .is_err());
        }
    }

    #[test]
    fn scoped_read_cannot_lose_anchor_delivery_or_fresh_read_taint_binding() {
        for boundary in [
            "if &exact != request",
            "frame.generation() <= anchor.snapshot_generation()",
            "root.key() != anchor.capability().node_key()",
            "ZEPHIUM-SEMANTIC-SUBTREE-READ-GUARD-1",
        ] {
            assert!(validate_scoped_extraction(
                &READ.replace(boundary, "removed_boundary"),
                CONTINUATION,
                POLICY
            )
            .is_err());
        }
        for boundary in [
            "read.matches_subtree(&self.baseline, *target)",
            "subtree_target: Option<crate::SemanticReferenceId>",
        ] {
            assert!(validate_scoped_extraction(
                READ,
                &CONTINUATION.replace(boundary, "removed_boundary"),
                POLICY
            )
            .is_err());
        }
        for boundary in [
            "!read.matches_subtree(baseline, target)",
            "cohort.contains_reference(target)",
            "fragment.provenance().origin() != anchor.origin()",
        ] {
            assert!(validate_scoped_extraction(
                READ,
                CONTINUATION,
                &POLICY.replace(boundary, "removed_boundary")
            )
            .is_err());
        }
    }

    #[test]
    fn navigation_preserves_route_and_authority() {
        validate_navigation_route_contract(RUN_MANIFEST).unwrap();
        for removed in [
            "MAX_AGENT_NAVIGATION_ROUTE_HOPS: usize = 2",
            "destinations.is_empty() || destinations.len() > MAX_AGENT_NAVIGATION_ROUTE_HOPS",
            "target == &departure || destinations[..index - 1].contains(target)",
            "std::iter::once(route.departure()).chain(route.destinations())",
            "ZEPHIUM-AGENT-NAVIGATION-ROUTES-1",
        ] {
            assert!(
                validate_navigation_route_contract(&RUN_MANIFEST.replace(removed, "removed"))
                    .is_err()
            );
        }
        for removed in [
            ".admits_final_document(&active.row.target, target)",
            "!is_document_successor(",
            "*slot = Some(receipt)",
            "hop != self.navigation_receipts.iter().flatten().count()",
            "route.destinations().get(hop) != Some(target)",
            "prior.operation().context() == observation.request().context()",
            "request.account.observed_at() >= prior.settled_at()",
        ] {
            assert!(validate_navigation(
                &NAVIGATION_POLICY.replace(removed, "removed"),
                CONTINUATION
            )
            .is_err());
        }
        for forbidden in [
            "self.policy =",
            "self.deadline =",
            "self.turns =",
            "try_new_with_redirect_policy",
        ] {
            assert!(validate_navigation(
                &format!("{NAVIGATION_POLICY}\n{forbidden}"),
                CONTINUATION
            )
            .is_err());
        }
    }
    #[test]
    fn action_resolution_requires_grounding() {
        for boundary in [
            "config != &continuation.config",
            "!continuation.baseline.matches(observation)",
            "actions.iter().find_map(|action| {",
            "targets.permitted_operations(context.target)",
            "SemanticReferenceError::OperationDenied",
            "SemanticActionBatch::bind",
        ] {
            assert!(
                validate_action(&ACTION_REFUSAL.replace(boundary, "removed_boundary")).is_err(),
                "{boundary}"
            );
        }
    }
}
