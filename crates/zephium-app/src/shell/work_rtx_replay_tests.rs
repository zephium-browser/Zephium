use super::*;

const CARDS: [&str; 4] = ["RTX 5090", "RTX 4090", "RTX 3090", "RX 7900 XTX"];
const PAGES: [&str; 4] = [
    "https://www.nvidia.com/5090",
    "https://www.nvidia.com/4090",
    "https://www.nvidia.com/3090",
    "https://www.amd.com/7900",
];

fn fetch(id: &str, url: &str) -> WorkModelPart {
    call(id, "web_fetch", json!({"url":url}))
}

fn search(id: &str, query: &str) -> WorkModelPart {
    call(id, "web_search", json!({"query":query}))
}

fn sheet(seen: &str, invalid: bool) -> WorkModelPart {
    let source = first_key(
        seen.lines()
            .find(|line| line.contains("32 GB of VRAM"))
            .unwrap(),
    );
    let mut rows: Vec<_> = CARDS
        .iter()
        .enumerate()
        .map(|(i, card)| {
            let maker = if i == 3 { "AMD" } else { "NVIDIA" };
            let capacity = if i == 0 { "32 GB" } else { "24 GB" };
            let bandwidth = match (i, invalid) {
                (0, true) => "2 TB/s",
                (0, false) => "1,792 GB/s",
                _ => "—",
            };
            json!({"cells":[card, maker, capacity, bandwidth]})
        })
        .collect();
    rows[0]["source"] = json!(source);
    call(
        "sheet",
        "create",
        json!({"kind":"sheet","title":"GPU comparison","data":{
            "columns":[{"label":"Card","kind":"entity"},{"label":"Maker","kind":"text"},{"label":"VRAM","kind":"text"},{"label":"Bandwidth","kind":"text"}],
            "rows":rows,"note":format!("Capacity is per card. {}", "Runtime overhead varies. ".repeat(10))
        }}),
    )
}

// The retained QA trace records tool names and refusal classes, without arguments or page text.
// Supply representative findings and the same sequence, including the old post-finish tail.
fn rtx_turn(turn: usize, seen: &str) -> Vec<WorkModelPart> {
    match turn + 1 {
        1 => vec![call(
            "skill",
            "load_skill",
            json!({"name":"compare-and-choose"}),
        )],
        2 => vec![
            fetch("a", "https://www.techpowerup.com/gpu-specs/?name=5090"),
            fetch("b", "https://www.techpowerup.com/gpu-specs/?name=4090"),
            fetch("c", "https://www.techpowerup.com/gpu-specs/?name=3090"),
            fetch("d", "https://www.techpowerup.com/gpu-specs/?name=7900"),
            search("n", "Nvidia GPU specifications"),
            search("a1", "AMD GPU specifications"),
        ],
        3 => vec![
            search("v", "local AI VRAM"),
            search("b", "GPU bandwidth"),
            search("p", "GPU prices"),
            fetch("n", PAGES[0]),
            fetch("a", PAGES[3]),
            fetch("x", "https://www.nvidia.com/search/?q=VRAM"),
        ],
        4 => vec![
            fetch("n1", PAGES[1]),
            fetch("n2", PAGES[2]),
            fetch("n3", "https://www.nvidia.com/specifications"),
            fetch("a", "https://www.amd.com/specifications"),
            fetch("w", "https://www.techpowerup.com/"),
        ],
        5 => vec![sheet(seen, true)],
        6 => {
            assert!(
                seen.contains("rows[0].cells[3] (row 1, cell 4) has no unambiguous observed value"),
                "{seen}"
            );
            vec![sheet(seen, false)]
        }
        7 => vec![call(
            "reply",
            "create",
            json!({"kind":"reply","title":"Local GPU choice",
            "data":{"headline":"Choose the RTX 5090 for local AI","text":"Its 32 GB fits larger models than the three 24 GB alternatives."},
            "sources":[first_key(seen.lines().find(|line| line.contains("32 GB of VRAM")).unwrap())]}),
        )],
        8 => vec![call(
            "finish",
            "finish",
            json!({"title":"Local GPU choice","followups":["Size my model for VRAM"]}),
        )],
        9 => {
            let WorkModelPart::ToolCall(mut retry) = sheet(seen, false) else {
                unreachable!()
            };
            retry.arguments["data"]["note"] = json!("Capacity is per card.");
            vec![WorkModelPart::ToolCall(retry)]
        }
        10 => vec![fetch("n", PAGES[0]), fetch("a", PAGES[3])],
        11 => vec![call(
            "next",
            "create",
            json!({"kind":"list","title":"Model fit check","data":{
            "style":"todo","items":[{"title":"Choose a model and quantization"}]}}),
        )],
        12 | 13 => {
            let id = seen
                .split("Placed reply ")
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .trim_end_matches('.');
            let text = if turn + 1 == 12 {
                "Its 32 GB fits larger models than the three 24 GB alternatives. Allow room for context."
            } else {
                "The others have 24 GB."
            };
            vec![call(
                "revise",
                "revise",
                json!({"id":id,"data":{
                "headline":"Choose the RTX 5090 for local AI","text":text}}),
            )]
        }
        14 => vec![call(
            "finish",
            "finish",
            json!({"title":"Local GPU choice","reply":{
            "headline":"The RTX 5090 has the most headroom","text":"It offers 32 GB for local AI."}}),
        )],
        15 | 16 => vec![call("read", "read_canvas", json!({"ids":[]}))],
        _ => panic!("past the recorded run"),
    }
}

const GPU_EXCERPT: &str = "NVIDIA RTX 5090 has 32 GB of VRAM and 1,792 GB/s memory bandwidth.";

// Supply the captured-page excerpt at the same evidence-read port used after a native read.
// All publications, turns, and settlement still go through the fixture's SQLite store.
fn dispatch_with_gpu_excerpt(shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        if link.extraction_id == WorkArtifactId::from(902) && link.source_id == 1 {
            let profile = shell.windows.focused().unwrap().profile;
            assert_eq!(payload.expected_owner, Some(profile));
            let preview = WorkEvidencePreviewV1 {
                version: 1,
                link: link.clone(),
                origin: "https://www.nvidia.com".into(),
                role: "paragraph".into(),
                text: GPU_EXCERPT.into(),
                truncated: false,
                source_bytes: GPU_EXCERPT.len().to_string(),
                link_destination: None,
                source: WorkEvidenceSourceV1::NativeExtraction,
            };
            payload.reply.try_send(Ok(crate::WorkDocumentProjection {
                profile,
                reply: port::WorkReply::Evidence(preview),
            }));
            return;
        }
    }
    shell.work_document(crate::WorkDocumentSubmission::resume(payload));
}

#[tokio::test]
async fn first_live_rtx_tool_sequence_finishes_with_its_published_answer() {
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let run = scripted_on_page(
        "Compare RTX 5090, RTX 4090, RTX 3090 and RX 7900 XTX for local AI",
        Arc::new(StreamedTurns(rtx_turn)),
        &browser_search(&asked),
        dispatch_with_gpu_excerpt,
        |_, request| {
            if request.results.is_some() {
                return outcome(
                    Some(WorkSearchPage::Results(
                        PAGES
                            .iter()
                            .zip(CARDS)
                            .map(|(url, card)| WorkSearchHit {
                                title: card.into(),
                                url: (*url).into(),
                                snippet: None,
                            })
                            .collect(),
                    )),
                    vec![],
                );
            }
            let WorkStepKindV1::Read { url, .. } = &request.step else {
                panic!("expected GPU read")
            };
            if url.ends_with("/specifications") {
                let mut answer = notes(request, "Available memory limits model size.");
                answer.artifacts[0].evidence[0].extraction_id = WorkArtifactId::generate();
                return answer;
            }
            let Some(i) = PAGES.iter().position(|page| url == page) else {
                return WorkBrowserOutcome {
                    status: WorkStepStatus::Failed,
                    ..outcome(None, vec![])
                };
            };
            let mut answer = notes(
                request,
                &format!(
                    "{} has {} GB of VRAM.",
                    CARDS[i],
                    if i == 0 { 32 } else { 24 }
                ),
            );
            answer.artifacts[0].evidence[0].extraction_id = WorkArtifactId::from(902 + i as u128);
            answer
        },
    )
    .await;
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    assert_eq!(run.attempts[0].status, WorkAttemptStatus::Succeeded);
    let finish = run.steps.last().unwrap();
    assert!(matches!(
        finish.kind,
        WorkStepKindV1::Finish {
            answered: true,
            budget_ended: false,
            ..
        }
    ));
    assert_eq!(
        finish.turn, 8,
        "first finish, before either read_canvas-only turn"
    );
    let turns = run
        .steps
        .iter()
        .filter(|s| matches!(s.kind, WorkStepKindV1::Turn))
        .count();
    assert_eq!(turns, 8);
    let sheet = run
        .artifacts
        .iter()
        .find(|a| matches!(a.data, WorkArtifactDataV1::Sheet { .. }))
        .unwrap();
    let WorkArtifactDataV1::Sheet { rows, note, .. } = &sheet.data else {
        unreachable!()
    };
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].cells[3], "1,792 GB/s");
    assert!(rows[0].source.is_some());
    let note = note.as_ref().unwrap();
    assert!(note.starts_with("Capacity is per card.") && note.ends_with("overhead varies."));
    assert!(note.chars().count() <= zephium_core::work::objects::limit::SHEET_NOTE);
    let verdict = run
        .artifacts
        .iter()
        .find(|a| matches!(a.data, WorkArtifactDataV1::Reply { .. }))
        .unwrap();
    assert!(!verdict.evidence.is_empty());
}

#[tokio::test]
async fn a_restated_finish_keeps_the_published_reply_in_both_delivery_modes() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "r",
                "create",
                json!({"kind":"reply","title":"GPU choice","data":{
                "headline":"Choose the RTX 5090","text":"The extra VRAM leaves room for context."}}),
            )],
            1 => vec![call(
                "f",
                "finish",
                json!({"title":"GPU choice","reply":{
                "headline":"The RTX 5090 wins","text":"More VRAM leaves more room for context."}}),
            )],
            _ => panic!("a restatement cost another turn"),
        }
    }
    let models: [Arc<dyn WorkModelClient>; 2] =
        [Arc::new(Turns(turns)), Arc::new(StreamedTurns(turns))];
    for model in models {
        let run = scripted_on(
            "Choose the GPU with the most VRAM",
            model,
            &Search,
            |_| panic!(),
        )
        .await;
        assert_eq!(run.status, WorkExecutionStatus::Completed);
        assert_eq!(run.artifacts.len(), 1);
        assert!(
            matches!(&run.artifacts[0].data,WorkArtifactDataV1::Reply {headline,..} if headline == "Choose the RTX 5090")
        );
    }
}

#[tokio::test]
async fn a_held_finish_settles_after_one_repair_turn_without_a_second_finish_call() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![fetch("n", PAGES[0]), fetch("a", PAGES[3])],
            1 => vec![call(
                "f",
                "finish",
                json!({
                    "reply":{"headline":"GPU choice","text":"Choose the card with more memory."},
                    "title":"GPU choice","reply_sources":["s1","s2"],
                    "followups":["Estimate model capacity"]
                }),
            )],
            2 => {
                assert!(seen.contains("Create one structured result"), "{seen}");
                vec![call(
                    "s",
                    "create",
                    json!({"kind":"sheet","title":"GPU memory","data":{
                        "columns":[{"label":"Card","kind":"entity"},{"label":"VRAM","kind":"text"}],
                        "rows":[{"cells":["RTX 5090","32 GB"],"source":"s1"},{"cells":["RX 7900 XTX","24 GB"],"source":"s2"}]
                    }}),
                )]
            }
            _ => panic!("the repair should finish the run"),
        }
    }
    let run = scripted_search(
        "Compare Nvidia and AMD GPU memory",
        turns,
        &Search,
        |request| {
            let nvidia = matches!(&request.step, WorkStepKindV1::Read{url,..} if url == PAGES[0]);
            let mut answer = notes(
                request,
                if nvidia {
                    "RTX 5090: 32 GB"
                } else {
                    "RX 7900 XTX: 24 GB"
                },
            );
            answer.artifacts[0].evidence[0].extraction_id =
                WorkArtifactId::from(if nvidia { 902 } else { 903 });
            answer
        },
    )
    .await;
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    assert_eq!(run.title.as_deref(), Some("GPU choice"));
    let finish = run.steps.last().unwrap();
    assert_eq!(finish.turn, 3);
    assert!(
        matches!(&finish.kind, WorkStepKindV1::Finish { answered: true, followups,.. } if followups == &["Estimate model capacity"])
    );
}

#[tokio::test]
async fn an_explicitly_unanswered_requirement_keeps_a_useful_answer_partial() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![fetch("vendor", PAGES[0])],
            1 => vec![call(
                "f",
                "finish",
                json!({
                    "title":"GPU price and memory","partial":true,
                    "reply":{"headline":"32 GB of VRAM","text":"The manufacturer gives the capacity. The current price is still unknown."},
                    "reply_sources":[first_key(seen)]
                }),
            )],
            _ => panic!("a partial answer has already finished"),
        }
    }
    let run = scripted_search(
        "Find the current price and memory of the RTX 5090",
        turns,
        &Search,
        |r| notes(r, "The RTX 5090 has 32 GB of VRAM."),
    )
    .await;
    assert_eq!(run.status, WorkExecutionStatus::NeedsReview);
    let finish = run.steps.last().unwrap();
    assert!(matches!(
        finish.kind,
        WorkStepKindV1::Finish {
            answered: false,
            budget_ended: false,
            ..
        }
    ));
    assert!(finish
        .note
        .as_deref()
        .unwrap()
        .starts_with("Partial result"));
}

#[tokio::test]
async fn a_finish_on_the_last_model_call_keeps_the_answer_when_only_the_title_is_missing() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn + 1 {
            1..=14 => vec![call(
                "item",
                "create",
                json!({
                    "kind":"list","title":format!("Finding {}",turn+1),
                    "data":{"style":"requirements","items":[{"title":format!("Observation {}",turn+1)}]}
                }),
            )],
            15 => vec![call(
                "r",
                "create",
                json!({"kind":"reply","title":"Results","data":{
                "headline":"All fourteen observations are ready","text":"Each observation has its own entry."}}),
            )],
            16 => vec![call("f", "finish", json!({}))],
            _ => panic!("a final finish needs no extra model call"),
        }
    }
    let run = scripted("Collect fourteen observations", turns).await;
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    let finish = run.steps.last().unwrap();
    assert_eq!(finish.turn, 16);
    assert!(matches!(
        finish.kind,
        WorkStepKindV1::Finish {
            answered: true,
            budget_ended: false,
            ..
        }
    ));
}

#[tokio::test]
async fn a_second_finish_cannot_lose_unpublished_records_from_the_first() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "reply",
                "create",
                json!({
                    "kind":"reply","title":"GPU capacity","data":{"headline":"GPU capacity","text":"The offer is still missing."}
                }),
            )],
            1 => vec![call(
                "finish",
                "finish",
                json!({
                    "title":"GPU capacity","records":[{"source":"r999"}],"followups":["Find the original offer"]
                }),
            )],
            2 => vec![call("finish", "finish", json!({"title":"GPU capacity"}))],
            _ => panic!("a second finish must settle with what stands"),
        }
    }
    let run = scripted("Find the original GPU offer", turns).await;
    assert_eq!(run.status, WorkExecutionStatus::NeedsReview);
    assert!(
        matches!(&run.steps.last().unwrap().kind, WorkStepKindV1::Finish {
        answered: false, budget_ended: false, followups, ..
    } if followups == &["Find the original offer"])
    );
}
