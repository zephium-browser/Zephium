use super::*;
use serde_json::{json, Value};
use zephium_core::work::{WorkExecutionId, WorkSnapshot};

fn run() -> WorkExecutionFact {
    let WorkRuntimeIntent::BeginAgent { grant, limits } = routine_agent_intent() else {
        panic!("expected agent grant");
    };
    let id = WorkExecutionId::generate();
    serde_json::from_value(json!({
        "authorization": "user_directed_agent", "id": id, "approved_revision": "3",
        "spec": {"plan_revision": "2", "limits": limits, "request": "Review notes", "nodes": [{
            "node": id, "parent": null, "limits": limits,
            "capability": {"kind": "agent", "grant": grant}
        }]},
        "status": "running", "attempts": [{"id": id, "node": id, "status": "running"}],
        "artifacts": []
    }))
    .unwrap()
}

fn step(kind: Value, local: Value) -> WorkStepFact {
    serde_json::from_value(json!({
        "id": WorkStepId::generate(), "turn": 1, "status": "running", "kind": kind, "local": local
    }))
    .unwrap()
}

fn project(executions: Vec<WorkExecutionFact>) -> DeskAgentRequestV1 {
    let profile = ProfileId::generate();
    let work = WorkSnapshot::create(WorkId::generate(), profile, "Review notes".into()).unwrap();
    let record = DeskAgentRecord {
        work: Box::new(WorkRuntimeProjection {
            version: 1,
            work,
            executions,
            interrupted: vec![],
            owners: vec![],
        }),
        root: None,
        about: None,
        context: vec![],
        at: 1,
        pending_start: false,
        expired_waits: vec![],
    };
    request(
        record,
        &AgentPictures {
            profile,
            desk: WorkEnvironmentId::generate(),
            pictures: &[],
            pages: &[],
            home: None,
            tabs: &[],
            live: &[],
        },
    )
}

fn card(kind: Value, local: Value) -> DeskAgentAskV1 {
    let mut run = run();
    run.steps.push(step(kind, local));
    project(vec![run]).asks.pop().expect("waiting card")
}

fn actionable(card: &DeskAgentAskV1) -> bool {
    card.choices
        .iter()
        .any(|c| !matches!(c, DeskAgentChoiceV1::Deny))
        || card.options.iter().any(|o| o.index == 0 || o.index == 1)
}

#[tokio::test]
async fn an_admission_refused_read_has_no_preview_ticket() {
    let run = run();
    let work = WorkId::generate();
    let home = super::super::home::HomeHost::for_preview_test();
    let pictures = AgentPictures {
        profile: ProfileId::generate(),
        desk: WorkEnvironmentId::generate(),
        pictures: &[],
        pages: &[],
        home: Some(&home),
        tabs: &[],
        live: &[],
    };
    let mut read = step(
        json!({"kind": "read", "url": "https://example.com/docs"}),
        json!({"page_title": "Docs"}),
    );
    read.status = WorkStepStatus::Failed;
    read.measurements = Some(WorkStepMeasurementsV1 {
        outcome: Some(WorkPageOutcomeV1::Refused {
            stage: WorkPageFailureStageV1::Admission,
        }),
        ..Default::default()
    });
    assert!(visit(work, &run, &read, false, &pictures)
        .unwrap()
        .preview
        .is_none());

    read.status = WorkStepStatus::Succeeded;
    read.measurements.as_mut().unwrap().outcome = Some(WorkPageOutcomeV1::Completed);
    assert!(visit(work, &run, &read, false, &pictures)
        .unwrap()
        .preview
        .is_some());
    read.local = None;
    assert!(visit(work, &run, &read, false, &pictures)
        .unwrap()
        .preview
        .is_none());
}

#[test]
fn request_limited_entry_button_never_stands_for_an_always_permission() {
    let (prompt, options) = zephium_app::work_sites::entry_question_for(&["GitHub".into()]);
    let card = card(
        json!({"kind": "ask", "purpose": "entry", "prompt": prompt, "options": options}),
        Value::Null,
    );
    assert!(matches!(card.state, DeskAgentAskStateV1::DecideElsewhere));
    assert!(!actionable(&card));
}

#[test]
fn an_address_with_an_undisclosed_path_has_no_open_or_trust_option() {
    let card = card(
        json!({"kind": "ask", "purpose": "address", "prompt": "https://github.com/rust-lang/rust",
        "options": ["Open", "Allow github.com for this request", "Not now"]}),
        Value::Null,
    );
    assert!(!actionable(&card));
}

#[test]
fn screenshot_consent_identifies_both_the_capability_and_origin() {
    let card = card(
        json!({"kind": "ask", "purpose": "screenshot", "prompt": "https://github.com",
        "options": ["Allow", "Always allow", "Not now"]}),
        Value::Null,
    );
    let description = serde_json::to_string(&card).unwrap().to_lowercase();
    assert!(
        !actionable(&card)
            || (description.contains("github.com") && description.contains("screenshot"))
    );
}

#[test]
fn choosing_a_folder_in_a_native_picker_is_not_a_generic_allow() {
    let card = card(
        json!({"kind":"ask", "purpose":"folder", "prompt":"Allow Reports?",
        "options":["Choose folder…", "Not now"]}),
        json!({"folder":"/Projects/Reports"}),
    );
    assert!(!card
        .choices
        .iter()
        .any(|c| matches!(c, DeskAgentChoiceV1::Allow)));
}

#[test]
fn a_folder_wide_command_grant_discloses_the_root_and_future_scope() {
    let root = "/Projects/Reports";
    let card = card(
        json!({"kind":"run_command", "cwd":"/Projects/Reports/draft", "command":"cargo fmt"}),
        json!({"policy":{"class":"write", "reason":"project_execution", "scope":"folder", "root":root}}),
    );
    let facts = card
        .facts
        .iter()
        .map(|f| format!("{} {}", f.label, f.value))
        .collect::<Vec<_>>()
        .join(" ");
    let description = format!("{} {facts}", card.headline).to_lowercase();
    assert!(
        !actionable(&card)
            || (card.facts.iter().any(|f| f.value == root)
                && (description.contains("future")
                    || description.contains("this run")
                    || description.contains("this request")))
    );
}

#[test]
fn a_question_with_distinct_native_choices_keeps_their_meaning() {
    let card = card(
        json!({"kind":"ask", "purpose":"question", "prompt":"Which reference should I use?",
        "options":["Read https://github.com/rust-lang/rust", "Read https://github.com/rust-lang/cargo"]}),
        Value::Null,
    );
    let mut labels = std::collections::BTreeSet::new();
    assert!(card
        .options
        .iter()
        .all(|option| labels.insert(&option.label)));
}

#[test]
fn a_page_title_cannot_put_markup_on_the_wire() {
    let mut run = run();
    run.steps.push(step(
        json!({"kind":"read", "url":"https://github.com"}),
        json!({"page_title":"Release <em>notes</em>"}),
    ));
    let wire = serde_json::to_string(&project(vec![run])).unwrap();
    assert!(!wire.contains("<em>"));
}

#[test]
fn projected_title_is_checked_for_secret_shapes_after_normalizing_whitespace() {
    let title = display("Bearer\u{a0}inertFixtureValue", MAX_TITLE);
    assert!(!zephium_agentic::contains_recognized_secret(&title));
}

#[test]
fn uncertain_attempt_settlement_survives_an_interrupted_execution_status() {
    let mut run = run();
    run.status = WorkExecutionStatus::Interrupted;
    run.attempts[0].status = WorkAttemptStatus::OutcomeUnknown;
    let request = project(vec![run]);
    assert!(matches!(
        (request.state, request.end),
        (
            DeskAgentStateV1::Unknown,
            Some(DeskAgentEndV1::Unknown { .. })
        )
    ));
}

fn reply_artifact(run: &WorkExecutionFact) -> WorkArtifactV1 {
    serde_json::from_value(json!({
        "version": 1, "id": run.id, "execution": run.id, "attempt": run.attempts[0].id,
        "node": run.spec.nodes[0].node, "title": "Review notes", "output":"Result",
        "data":{"kind":"reply", "headline":"Summary", "text":"Original text."}, "evidence":[],
        "review":"source_mapped_needs_review", "presentation":"automatic"
    }))
    .unwrap()
}

#[test]
fn the_desk_reply_respects_the_persons_saved_edit() {
    let mut run = run();
    run.status = WorkExecutionStatus::NeedsReview;
    run.attempts[0].status = WorkAttemptStatus::Succeeded;
    let reply = reply_artifact(&run);
    run.user_artifacts.push(WorkArtifactUserState {
        artifact: reply.id,
        revision: run.approved_revision,
        decision: None,
        edited_data: Some(WorkArtifactDataV1::Reply {
            headline: "Summary".into(),
            text: "Reviewed text.".into(),
            figures: vec![],
            points: vec![],
        }),
        evidence: vec![],
    });
    run.artifacts.push(reply);
    let request = project(vec![run]);
    assert_eq!(request.reply.unwrap().text, "Reviewed text.");
}

#[test]
fn continuing_a_budget_end_keeps_the_previous_result_visible() {
    let mut first = run();
    first.status = WorkExecutionStatus::NeedsReview;
    first.attempts[0].status = WorkAttemptStatus::Succeeded;
    let mut finish = step(json!({"kind":"finish", "budget_ended":true}), Value::Null);
    finish.status = WorkStepStatus::Succeeded;
    first.steps.push(finish);
    let reply = reply_artifact(&first);
    first.artifacts.push(reply);
    assert!(project(vec![first.clone()]).reply.is_some());
    let after = project(vec![first, run()]);
    assert!(after.reply.is_some());
}

#[test]
fn a_later_execution_supersedes_the_previous_artifact_without_counting_it_as_omitted() {
    let mut first = run();
    let mut second = run();
    let original = reply_artifact(&first);
    let mut revised = reply_artifact(&second);
    revised.revises = Some(original.id);
    let WorkArtifactDataV1::Reply { text, .. } = &mut revised.data else {
        panic!("reply");
    };
    *text = "New result.".into();
    first.artifacts.push(original);
    second.artifacts.push(revised);
    let request = project(vec![first, second]);
    assert_eq!(request.reply.unwrap().text, "New result.");
    assert_eq!(request.omitted.replies, 0);
}

#[test]
fn page_fill_preview_remains_bound_to_the_verbatim_text() {
    let mut run = run();
    let words = "First paragraph\nSecond paragraph";
    let page = step(
        json!({"kind":"read", "url":"https://github.com/", "goal":"Enter the note",
        "verbatim":words}),
        Value::Null,
    );
    let confirmation = step(
        json!({"kind":"confirm","confirm":{
            "site":"github.com", "category":"type", "headline":"Type on GitHub?", "action":"type into Notes",
            "text":"First paragraph Second paragraph", "facts":[], "page":page.id, "provenance":[],
            "run_option":true, "decision":null
        }}),
        Value::Null,
    );
    run.steps.extend([page, confirmation]);
    let ask = project(vec![run]).asks.pop().expect("page confirmation");
    assert!(!actionable(&ask) || ask.exact.as_deref() == Some(words));
}

#[test]
fn a_site_confirmation_keeps_the_disclosed_private_source_visible() {
    let ask = card(
        json!({"kind":"confirm", "confirm":{
            "site":"github.com", "category":"communication", "headline":"Send this note?", "action":"send",
            "text":"Quarterly draft", "facts":[], "page":WorkStepId::generate(), "provenance":["notion.so"],
            "run_option":false, "decision":null
        }}),
        Value::Null,
    );
    let wire = serde_json::to_string(&ask).unwrap();
    assert!(!actionable(&ask) || wire.contains("notion.so"));
}

#[test]
fn saving_a_memory_requires_the_exact_proposed_fact() {
    let fact = "Uses https://github.com/rust-lang/cargo";
    assert!(zephium_core::work::personal::check_memory(fact).is_ok());
    let ask = card(
        json!({"kind":"ask", "purpose":"confirm",
        "prompt":format!("Remember this for future work?\n{fact}"), "options":["Allow","Not now"]}),
        Value::Null,
    );
    assert!(
        ask.choices
            .iter()
            .all(|c| matches!(c, DeskAgentChoiceV1::Deny))
            && ask.options.iter().all(|o| o.index != 0)
    );
}
