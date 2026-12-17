use super::*;
use serde_json::json;

#[test]
fn native_listing_loads_the_missing_record_before_one_mapping_without_action_turns() {
    let _guard = lock(&SERIAL);
    provider_fixture(ProviderFault::Extraction(ExtractionFault::Listing));
}

#[test]
fn native_listing_policy_refusal_keeps_partial_records_without_dispatch() {
    let _guard = lock(&SERIAL);
    provider_fixture(ProviderFault::Extraction(ExtractionFault::ListingDenied));
}

pub(super) fn schema() -> SemanticExtractionFieldSchema {
    SemanticExtractionFieldSchema::try_rows(
        "label".into(),
        true,
        vec![
            SemanticExtractionFieldSchema::try_text("name".into(), true, 128)
                .unwrap()
                .with_verbatim_text()
                .unwrap(),
            SemanticExtractionFieldSchema::try_url("url".into(), true, 512).unwrap(),
        ],
        3,
    )
    .unwrap()
}

pub(super) struct WallClock(pub Instant);
impl TerraControllerClock for WallClock {
    fn now(&self) -> Result<AgentPolicyInstant, super::super::super::TerraControllerClockError> {
        Ok(AgentPolicyInstant::from_millis(
            FIXTURE_POLICY_NOW_MILLIS + self.0.elapsed().as_millis() as u64,
        ))
    }
}

pub(super) struct ListingTask(pub AgentWorkExtractionTask, pub bool, pub bool);
impl AgentWorkTask for ListingTask {
    fn read_block(&self, look: &SemanticObservation) -> Option<WorkReadFailure> {
        document_wall_heading(look).map(|h| h.reason())
    }
    fn allows_human_request(&self) -> bool {
        self.2
    }
    fn allows_access_handoff(&self) -> bool {
        false
    }
    fn consent_controls(&self, look: &SemanticObservation) -> crate::ConsentControls {
        let preferred = look.frames()[0].nodes().iter().find_map(|node| {
            let choice = match node.name()?.as_str() {
                "Settings" => crate::ConsentChoice::Settings,
                "Reject all" => crate::ConsentChoice::RefuseByList,
                _ => return None,
            };
            Some((choice, node.reference()))
        });
        crate::ConsentControls {
            preferred,
            ..Default::default()
        }
    }
    fn reads_results_page(&self) -> bool {
        self.extraction_schema()
            .is_some_and(SemanticExtractionSchema::is_whole_page_findings)
    }
    fn results_page(&self, look: &SemanticObservation) -> Vec<Vec<SemanticReferenceId>> {
        look.frames()[0]
            .nodes()
            .iter()
            .filter(|node| node.role() == SemanticRole::Heading)
            .map(|node| vec![node.reference()])
            .collect()
    }
    fn allows_progressive_observation(&self) -> bool {
        true
    }
    fn allows_baseline_read(&self) -> bool {
        true
    }
    fn allows_actions_before_extraction(&self) -> bool {
        true
    }
    fn extraction_schema(&self) -> Option<&SemanticExtractionSchema> {
        self.0.extraction_schema()
    }
    fn evaluate(
        &mut self,
        _: &SemanticObservation,
    ) -> Result<AgentWorkTaskProgress, AgentWorkFailure> {
        Ok(AgentWorkTaskProgress::ReadyForExtraction)
    }
    fn assess(
        &self,
        action: &SemanticPreparedAction,
    ) -> Result<AgentEffectAssessment, AgentWorkFailure> {
        assert_eq!(action.kind(), SemanticActionKind::Click);
        if self.1 {
            return Err(AgentWorkFailure::ActionDenied);
        }
        Ok(AgentEffectAssessment::new(
            action,
            action.frame().origin().clone(),
            SemanticEffectClass::Read,
        ))
    }
    fn attest_account(
        &self,
        context: ContextJoin,
        now: AgentPolicyInstant,
    ) -> Result<AgentContextAccountBinding, AgentWorkFailure> {
        self.0.attest_account(context, now)
    }
    fn accept_extraction(
        &mut self,
        result: &SemanticExtractionResult<'_>,
    ) -> Result<AgentWorkTaskProgress, AgentWorkFailure> {
        self.0.accept_extraction(result)
    }
}

pub(super) fn wire(invocation: u64, generation: u64, loaded: bool) -> String {
    let mut nodes = vec![
        json!({"k":1,"r":"document","o":16,"fc":true}),
        json!({"k":2,"p":0,"r":"list","fc":true}),
    ];
    for (index, title) in ["First record", "Second record", "Third record"]
        .into_iter()
        .take(if loaded { 3 } else { 2 })
        .enumerate()
    {
        let root = 2 + index * 3;
        nodes.extend([
            json!({"k":root+1,"p":1,"r":"list_item","fc":true}),
            json!({"k":root+2,"p":root,"r":"heading","l":2,"n":title,"fc":true}),
            json!({"k":root+3,"p":root+1,"r":"link","n":title,"u":format!("https://example.test/item?id={}",index+1),"o":1,"fc":true}),
        ]);
    }
    if !loaded {
        nodes.push(json!({"k":12,"p":0,"r":"button","n":"Load more","o":1,"fc":true,"b":{"x":10,"y":20,"w":120,"h":30}}));
    }
    json!({"v":SEMANTIC_WIRE_VERSION,"i":invocation,"g":generation,"c":"complete","n":nodes})
        .to_string()
}

pub(super) fn fare_wire(priced: bool, invocation: u64, generation: u64) -> String {
    let mut nodes = vec![
        json!({"k":1,"r":"document","o":16,"fc":true}),
        json!({"k":2,"p":0,"r":"list","fc":true}),
    ];
    for (i, (times, price)) in [
        ("LOT 08:45–10:55", "EUR 165"),
        ("Vueling 11:10–13:40", "EUR 181"),
        ("Wizz 17:20–19:45", "EUR 190"),
    ]
    .into_iter()
    .enumerate()
    {
        let fare = if priced {
            format!("{times} {price}")
        } else {
            times.to_owned()
        };
        nodes.push(json!({"k":3+i,"p":1,"r":"paragraph","t":fare,"fc":true}));
    }
    json!({"v":SEMANTIC_WIRE_VERSION,"i":invocation,"g":generation,"c":"complete","n":nodes})
        .to_string()
}

pub(super) fn mapped_rows(count: usize) -> String {
    json!({"k":"rows","rows":(0..count).map(|i| json!({"fields":[
        {"name":"name","value":{"k":"text","sources":[format!("@r{}",1+i*3)]}},
        {"name":"url","value":{"k":"url","sources":[format!("@r{}",3+i*3)]}}
    ]})).collect::<Vec<_>>()})
    .to_string()
}

pub(super) fn assert_result(
    outcome: AgentWorkOutcome,
    shutdown: AgentBrowserShutdownOutcome,
    calls: &[u8],
    denied: bool,
) {
    let AgentWorkOutcome::Succeeded(mut success) = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(
        success.closure().model_calls(),
        2,
        "one extraction decision and one mapping"
    );
    assert_eq!(
        calls.iter().filter(|&&call| call == 7).count(),
        usize::from(!denied),
        "native loading cannot bypass task approval"
    );
    let result = success.take_extraction().unwrap();
    let SemanticExtractedValue::Rows(rows) = result.fields()[0].value() else {
        panic!("rows")
    };
    assert_eq!(rows.items().len(), if denied { 2 } else { 3 });
    assert!(matches!(shutdown, AgentBrowserShutdownOutcome::Clean(_)));
}

#[test]
fn refusal_leads_to_extraction_of_the_successor_records() {
    check_consent_page(Fault::ConsentPage(true));
}

#[test]
fn refusal_that_leaves_the_consent_document_stops_before_a_model_call() {
    check_consent_page(Fault::ConsentPage(false));
}

#[test]
fn refusal_inside_settings_uses_the_fresh_controls_and_continues() {
    check_consent_page(Fault::ConsentSettings);
}

fn check_consent_page(fault: Fault) {
    let _guard = lock(&SERIAL);
    let field =
        SemanticExtractionFieldSchema::try_text_list("output_0".into(), true, 16, 1024).unwrap();
    let extraction =
        AgentWorkExtractionTask::try_new(vec![field], AgentAccountScope::Anonymous).unwrap();
    let mut input = input_with_effects(&[SemanticEffectClass::Read]);
    input.settings.clock = Arc::new(WallClock(Instant::now()));
    let (controller, handle) = AgentWorkController::try_new(
        input,
        AgentProviderTransportConfig::STANDARD,
        AgentProviderCredential::try_new(AgentProviderKind::OpenAiResponses, "fixture-key".into())
            .unwrap(),
        Arc::new(Audit(Fault::None)),
        Box::new(ListingTask(extraction, false, false)),
    )
    .unwrap();
    let (outcome, shutdown, calls, events) = drive(controller, handle, fault);
    assert!(
        matches!(shutdown, AgentBrowserShutdownOutcome::Clean(_)),
        "{shutdown:?} {outcome:?} {calls:?} {events:?}"
    );
    let methods: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            AgentWorkEventKind::ConsentChoice { choice, .. } => choice,
            _ => None,
        })
        .collect();
    let mut expected = Vec::new();
    if fault == Fault::ConsentSettings {
        expected.push(crate::ConsentChoice::Settings);
    }
    expected.push(crate::ConsentChoice::RefuseByList);
    assert_eq!(methods, expected);
    assert_eq!(calls.iter().filter(|&&c| c == 7).count(), expected.len());
    assert!(!events
        .iter()
        .any(|e| matches!(e.kind(), AgentWorkEventKind::ModelActive)));
    assert!(events.iter().any(|e| matches!(
        e.kind(),
        AgentWorkEventKind::ConsentChoice {
            choice: Some(crate::ConsentChoice::RefuseByList),
            nodes: Some(_),
            ..
        }
    )));
    if fault != Fault::ConsentPage(false) {
        let press = calls.iter().position(|&c| c == 7).unwrap();
        assert!(calls[press + 1..].iter().filter(|&&c| c == 3).count() >= 3);
        let AgentWorkOutcome::Succeeded(mut success) = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(success.closure().model_calls(), 0);
        let extraction = success.take_extraction().unwrap();
        let SemanticExtractedValue::TextList(rows) = extraction.fields()[0].value() else {
            panic!("findings")
        };
        assert_eq!(
            rows.items().iter().map(|r| r.as_str()).collect::<Vec<_>>(),
            ["First record", "Second record", "Third record"]
        );
        return;
    }
    assert!(
        matches!(outcome, AgentWorkOutcome::ClosedUnsuccessfully(ref failure)
        if failure.failure() == AgentWorkFailure::ReadBlocked(WorkReadFailure::Consent)),
        "{outcome:?}"
    );
}

#[derive(Clone, Copy, PartialEq)]
enum RecordScenario {
    Consent,
    Uncounted,
    LastRead,
    LateCheck,
    Person,
}

struct RecordModel(RecordScenario);

impl zephium_agentic::work_model::WorkModelClient for RecordModel {
    fn call<'a>(
        &'a self,
        request: zephium_agentic::work_model::WorkModelRequest,
        _: &'a (dyn Fn(zephium_agentic::work_model::WorkModelEvent) + Send + Sync),
    ) -> zephium_agentic::work_model::WorkModelFuture<'a> {
        use zephium_agentic::work_model::*;
        let (tool, arguments) = match &request.tool_choice {
            WorkModelToolChoice::Named(name) if name == "extract_result" => {
                let rows = if matches!(self.0, RecordScenario::Consent | RecordScenario::Uncounted)
                {
                    json!({"k":"rows","rows":(1..=3).map(|i|json!({"fields":[
                        {"name":"fare","value":{"k":"text","sources":[format!("@r{i}")]}}
                    ]})).collect::<Vec<_>>()})
                } else {
                    serde_json::from_str(&mapped_rows(3)).unwrap()
                };
                (
                    "extract_result",
                    json!({"v":1,"schema":1,"fields":[{"name":"label","value":rows}]}),
                )
            }
            WorkModelToolChoice::Named(name) if name == "typed_decision" => {
                assert!(matches!(
                    self.0,
                    RecordScenario::Person | RecordScenario::Uncounted
                ));
                (
                    "typed_decision",
                    json!({"answers":{"challenge":{"type":"noul","noul":if self.0 == RecordScenario::Person {1.0} else {0.0}}}}),
                )
            }
            _ if self.0 == RecordScenario::LateCheck => {
                ("show_for_human", json!({"reason":"human_challenge"}))
            }
            _ if self.0 == RecordScenario::LastRead => (
                "locate",
                json!({"semantic_query":"unknown result","scope":{"kind":"initial"}}),
            ),
            _ => ("extract", json!({"scope":{"kind":"initial"},"schema_id":1})),
        };
        assert!(request.tools.iter().any(|t| t.name == tool));
        Box::pin(async move {
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage {
                    input_tokens: 120,
                    output_tokens: 8,
                    ..Default::default()
                },
                assistant: vec![WorkModelPart::ToolCall(WorkModelToolCall {
                    id: "tool_one".into(),
                    name: tool.into(),
                    arguments,
                })],
            })
        })
    }
}

#[test]
fn record_task_resumes_after_refusal_and_confirms_ready_rows_without_empty_polls() {
    record_task(RecordScenario::Consent);
}

#[test]
fn complete_uncounted_page_reaches_extraction_after_two_polls() {
    record_task(RecordScenario::Uncounted);
}

#[test]
fn last_bounded_read_maps_rows_after_recovery_instead_of_another_locate() {
    record_task(RecordScenario::LastRead);
}

#[test]
fn unfamiliar_person_check_settles_after_one_classification() {
    record_task(RecordScenario::Person);
}

#[test]
fn three_polled_rows_are_mapped_when_the_planner_encounters_a_check() {
    record_task(RecordScenario::LateCheck);
}

fn record_task(scenario: RecordScenario) {
    let _guard = lock(&SERIAL);
    let field = if matches!(
        scenario,
        RecordScenario::Consent | RecordScenario::Uncounted
    ) {
        SemanticExtractionFieldSchema::try_rows(
            "label".into(),
            true,
            vec![
                SemanticExtractionFieldSchema::try_text("fare".into(), true, 80)
                    .unwrap()
                    .with_verbatim_text()
                    .unwrap(),
            ],
            3,
        )
        .unwrap()
    } else {
        schema()
    };
    let extraction =
        AgentWorkExtractionTask::try_new(vec![field], AgentAccountScope::Anonymous).unwrap();
    let mut input = input_with_effects(&[SemanticEffectClass::Read]);
    input.settings.clock = Arc::new(WallClock(Instant::now()));
    if scenario == RecordScenario::LastRead {
        input.settings.max_model_calls = 3;
    }
    let model = AgentProviderModelClient::try_new(&chosen_entry(), Arc::new(RecordModel(scenario)))
        .unwrap();
    let (controller, handle) = AgentWorkController::try_new(
        input,
        AgentProviderTransportConfig::STANDARD,
        super::super::super::AgentBrowserModelAccess::Chosen(model),
        Arc::new(Audit(Fault::None)),
        Box::new(ListingTask(
            extraction,
            false,
            scenario == RecordScenario::LateCheck,
        )),
    )
    .unwrap();
    let started = Instant::now();
    let (outcome, shutdown, calls, events) = drive(
        controller,
        handle,
        match scenario {
            RecordScenario::Person => Fault::None,
            RecordScenario::LastRead | RecordScenario::LateCheck => Fault::ConsentPage(true),
            RecordScenario::Consent | RecordScenario::Uncounted => Fault::ConsentFares {
                priced: scenario == RecordScenario::Consent,
            },
        },
    );
    assert!(
        matches!(shutdown, AgentBrowserShutdownOutcome::Clean(_)),
        "{outcome:?}"
    );
    let polls: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let AgentWorkEventKind::RecordPoll(n) = e.kind() {
                Some(n)
            } else {
                None
            }
        })
        .collect();
    if scenario == RecordScenario::Person {
        let AgentWorkOutcome::ClosedUnsuccessfully(failure) = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(
            failure.failure(),
            AgentWorkFailure::ReadBlocked(WorkReadFailure::Challenge)
        );
        assert_eq!(failure.policy_settlement().closure().model_calls(), 1);
        assert_eq!(polls, [0]);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!calls.contains(&7));
        return;
    }
    if scenario == RecordScenario::Uncounted {
        let before_extract: Vec<_> = events
            .iter()
            .take_while(|e| {
                !matches!(
                    e.kind(),
                    AgentWorkEventKind::ToolProposed(AgentBrowserToolKind::Extract)
                )
            })
            .filter_map(|e| match e.kind() {
                AgentWorkEventKind::RecordPoll(n) => Some(n),
                _ => None,
            })
            .collect();
        assert_eq!(before_extract, [0, 0], "{events:?}");
        assert!(started.elapsed() < Duration::from_secs(15));
        let AgentWorkOutcome::Succeeded(mut success) = outcome else {
            panic!("{outcome:?}")
        };
        let result = success.take_extraction().unwrap();
        let SemanticExtractedValue::Rows(rows) = result.fields()[0].value() else {
            panic!("rows")
        };
        assert_eq!(rows.items().len(), 3);
        return;
    }
    assert!(
        polls.starts_with(&[3, 3]) && polls.iter().all(|n| *n == 3),
        "{polls:?} {outcome:?} {events:?}"
    );
    assert_result(outcome, shutdown, &calls, false);
}
