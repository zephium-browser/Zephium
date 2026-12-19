//! Structural checks for the optional content-free Work durable boundary.

use std::{fs, path::Path};

pub(crate) fn check(root: &Path) -> Result<(), String> {
    for path in [
        "crates/zephium-agentic/src/agent_work_journal.rs",
        "crates/zephium-store/src/actor/agent_work.rs",
        "crates/zephium-store/src/hub/agent_work.rs",
    ] {
        let source = fs::read_to_string(root.join(path)).map_err(|_| format!("missing {path}"))?;
        validate_content_free(&source)?;
    }
    let manifest = fs::read_to_string(root.join("crates/zephium-store/Cargo.toml"))
        .map_err(|_| "missing Store manifest")?;
    // Map storage also uses private-fs. Check the actual journal modules
    // rather than inferring their activation from a shared dependency.
    if !manifest.contains("work-execution = []")
        || !manifest.contains("zephium-private-fs.workspace = true")
        || !manifest.contains("default = []")
    {
        return Err("Work persistence must remain an optional, idle-free Store adapter".into());
    }
    for path in [
        "crates/zephium-store/src/actor.rs",
        "crates/zephium-store/src/hub/mod.rs",
    ] {
        let source = fs::read_to_string(root.join(path)).map_err(|_| format!("missing {path}"))?;
        if !source.contains("#[cfg(feature = \"work-execution\")]\nmod agent_work;") {
            return Err(format!("Work journal is not feature gated in {path}"));
        }
    }
    let hub = fs::read_to_string(root.join("crates/zephium-store/src/hub/agent_work.rs"))
        .map_err(|_| "missing Work hub")?;
    for required in [
        "LockedPrivateNamespace::open_or_create",
        "static PROCESS_WORK_FENCE: Mutex<Option<Arc<WorkOwnership>>>",
        "with_verified_path",
        "AgentWorkIncarnation::generate()",
        "record.interrupted(owner)?",
        "current == Some(next)",
        "current != expected",
        "next.is_successor_of(previous)",
        "transaction.commit()",
    ] {
        if !hub.contains(required) {
            return Err(format!("Work persistence lost {required}"));
        }
    }
    validate_terminal_records(
        &fs::read_to_string(root.join("crates/zephium-agentic/src/agent_work_journal.rs"))
            .map_err(|_| "missing Work journal")?,
    )?;
    let artifact =
        fs::read_to_string(root.join("crates/zephium-agentic/src/agent_work_artifact.rs"))
            .map_err(|_| "missing bounded Work artifact codec")?;
    validate_artifact(&artifact)?;
    validate_artifact_store(&hub)?;
    validate_retention(
        &hub,
        &fs::read_to_string(root.join("crates/zephium-store/src/migrations.rs"))
            .map_err(|_| "missing Store migrations")?,
    )?;
    Ok(())
}

fn validate_artifact(source: &str) -> Result<(), String> {
    for forbidden in [
        "println!",
        "eprintln!",
        "dbg!",
        "tracing::",
        "log::",
        "reqwest",
        "thread::spawn",
        "tokio::spawn",
        "AgentProviderCredential",
        "AgentProviderObjective",
        "ContextJoin::",
        "SemanticOpaqueRef::",
        "AgentRunPolicy::",
        "AgentWorkJournalMutation::completed",
    ] {
        if source.contains(forbidden) {
            return Err(format!(
                "Work archive gains content logging or execution authority: {forbidden}"
            ));
        }
    }
    for required in [
        "MAX_AGENT_WORK_ARTIFACT_BYTES: usize = 256 * 1024",
        "MAX_AGENT_WORK_ARTIFACT_TOTAL_BYTES: usize = 32 * 1024 * 1024",
        "mutation.next().disposition() != AgentWorkDisposition::Succeeded",
        "identity.profile() != profile",
        "identity.owner().bytes() != mutation.next().key()[16..32]",
        "source.sensitivity != SemanticSensitivity::Public",
        "result.stats().sensitive_source_edges() != 0",
        "body: Arc<[u8]>",
        "Sha256::digest(bytes)",
        "document.validate()?",
        "document.profile != descriptor.profile",
        "serde_json::to_vec(&document).map_err(|_| AgentWorkJournalError::Uncertain)? != bytes",
        "SemanticExtractionTrust::ModelMapped",
        "#[serde(deny_unknown_fields)]",
    ] {
        if !source.contains(required) {
            return Err(format!(
                "Work archive lost bounded provenance/data-only contract: {required}"
            ));
        }
    }
    Ok(())
}

fn validate_artifact_store(source: &str) -> Result<(), String> {
    let compact: String = source.split_whitespace().collect();
    if !compact.contains(
        "ifownership.incarnation!=owner||!self.registry.contains(&profile)||self.work_profile_retired(profile)?{returnErr(Error::Fenced);}",
    ) {
        return Err("Work artifact Store lost its owner, registry or protected retirement fence".into());
    }
    for required in [
        "publication.mutation()",
        "stored_profile != Some(publication.descriptor.profile())",
        "archived.descriptor() != descriptor",
        "next.disposition() == AgentWorkDisposition::Succeeded && stored_profile.is_some()",
        "retained as usize + publication.body.len() > MAX_AGENT_WORK_ARTIFACT_TOTAL_BYTES",
        "INSERT INTO agent_work_artifacts",
        "CASE WHEN length(body) BETWEEN 1 AND ?3 THEN body END",
        "tests::Fault::AfterArtifactWrite",
        "transaction.commit()",
    ] {
        if !source.contains(required) {
            return Err(format!(
                "Work artifact Store lost atomic original-owner boundary: {required}"
            ));
        }
    }
    Ok(())
}

// Retention prunes clean history only; recovery history stays undeletable in
// SQL as well, and only it counts against admission.
fn validate_retention(hub: &str, migrations: &str) -> Result<(), String> {
    for required in [
        "const CLEAN_TERMINAL: &str = \"terminal = 1 AND substr(record, 3, 1) = X'00'\";",
        "DELETE FROM agent_work_runs WHERE run_key = ?1 AND {CLEAN_TERMINAL}",
        "outstanding(&transaction)? >= MAX_DURABLE_AGENT_WORK_RUNS",
    ] {
        if !hub.contains(required) {
            return Err(format!(
                "Work retention lost its clean-history bound: {required}"
            ));
        }
    }
    let compact: String = hub.split_whitespace().collect();
    if !compact.contains(
        "ifletSome((profile,id))=run.result&&self.work_result_cited(profile,id){continue;}",
    ) {
        return Err("Work retention must skip cited results".into());
    }
    for required in [
        "WHEN OLD.terminal = 0 OR substr(OLD.record, 3, 1) != X'00'",
        "WHERE terminal = 0 OR substr(record, 3, 1) != X'00') >= 1024",
    ] {
        if !migrations.contains(required) {
            return Err(format!(
                "Work schema lost its recovery-history guard: {required}"
            ));
        }
    }
    Ok(())
}

fn validate_terminal_records(source: &str) -> Result<(), String> {
    for boundary in [
        "pub fn closed_unsuccessfully(",
        "_native: &AgentNativeShutdownProof",
        "policy.closure().manifest_guard()",
        "match policy.closure().outcome()",
        "AgentRunProgressOutcome::Failed(_) => AgentWorkDisposition::Failed",
        "AgentRunProgressOutcome::Cancelled(_) => AgentWorkDisposition::Cancelled",
        "pub fn needs_approval_closed(",
        "review.matches_manifest_revision(closure.manifest(), closure.manifest_guard())",
        "self.0[48..64] != review.context().identity().owner().bytes()",
        "AgentRunProgressOutcome::Failed(AgentSupervisorFailure::PolicyDenied)",
    ] {
        if !source.contains(boundary) {
            return Err(format!(
                "Work terminal lost original closure proof: {boundary}"
            ));
        }
    }
    Ok(())
}

fn validate_content_free(source: &str) -> Result<(), String> {
    // 8755115b: a handoff keeps the run-local observation ordinal, never content.
    let source = source.replace("SemanticObservationId", "");
    for forbidden in [
        "println!",
        "eprintln!",
        "dbg!",
        "diagnostic!",
        "tracing::",
        "log::",
        "AgentProviderCredential",
        "AgentProviderObjective",
        "SemanticObservation",
        "serde_json",
        "reqwest",
        "thread::spawn",
        "tokio::spawn",
        "execute_semantic_action",
        "evaluate_javascript",
    ] {
        if source.contains(forbidden) {
            return Err(format!(
                "Work persistence exposes forbidden content/authority: {forbidden}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifacts_remain_bounded_data_and_atomic_profile_owned_publications() {
        let codec = include_str!("../../crates/zephium-agentic/src/agent_work_artifact.rs");
        let store = include_str!("../../crates/zephium-store/src/hub/agent_work.rs");
        validate_artifact(codec).unwrap();
        validate_artifact_store(store).unwrap();
        for removed in [
            "identity.profile() != profile",
            "Sha256::digest(bytes)",
            "document.validate()?",
        ] {
            assert!(validate_artifact(&codec.replace(removed, "removed_boundary")).is_err());
        }
        for mutation in [
            "ContextJoin::restored()",
            "eprintln!(body)",
            "AgentWorkJournalMutation::completed()",
        ] {
            assert!(validate_artifact(&format!("{codec}\n{mutation}")).is_err());
        }
        for removed in [
            "ownership.incarnation != owner",
            "!self.registry.contains(&profile)",
            "self.work_profile_retired(profile)?",
            "archived.descriptor() != descriptor",
            "CASE WHEN length(body) BETWEEN 1 AND ?3 THEN body END",
            "tests::Fault::AfterArtifactWrite",
        ] {
            assert!(validate_artifact_store(&store.replace(removed, "removed_boundary")).is_err());
        }
    }

    #[test]
    fn retention_prunes_only_clean_history_and_never_cited_results() {
        let hub = include_str!("../../crates/zephium-store/src/hub/agent_work.rs");
        let migrations = include_str!("../../crates/zephium-store/src/migrations.rs");
        validate_retention(hub, migrations).unwrap();
        for removed in [
            "AND {CLEAN_TERMINAL}",
            "self.work_result_cited(profile, id)",
            "continue;",
        ] {
            assert!(validate_retention(&hub.replace(removed, "removed"), migrations).is_err());
        }
        assert!(validate_retention(
            hub,
            &migrations.replace("WHEN OLD.terminal = 0 OR", "WHEN 0 AND")
        )
        .is_err());
    }

    #[test]
    fn closed_work_records_and_store_lane_remain_content_free() {
        for source in [
            include_str!("../../crates/zephium-agentic/src/agent_work_journal.rs"),
            include_str!("../../crates/zephium-store/src/actor/agent_work.rs"),
            include_str!("../../crates/zephium-store/src/hub/agent_work.rs"),
        ] {
            validate_content_free(source).unwrap();
            for mutation in [
                "println!(secret)",
                "AgentProviderObjective",
                "serde_json::to_string(page)",
                "execute_semantic_action(action)",
                "thread::spawn(worker)",
                "fn page(_: &SemanticObservation) {}",
            ] {
                assert!(validate_content_free(&format!("{source}\n{mutation}")).is_err());
            }
        }
    }

    #[test]
    fn unsuccessful_terminal_facts_require_native_and_exact_policy_outcome() {
        let source = include_str!("../../crates/zephium-agentic/src/agent_work_journal.rs");
        validate_terminal_records(source).unwrap();
        for boundary in [
            "_native: &AgentNativeShutdownProof",
            "policy.closure().manifest_guard()",
            "match policy.closure().outcome()",
        ] {
            assert!(
                validate_terminal_records(&source.replace(boundary, "removed_boundary")).is_err()
            );
        }
    }
}
