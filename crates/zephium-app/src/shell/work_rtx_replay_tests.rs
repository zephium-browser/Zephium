use super::*;

const CARDS: [&str; 4] = ["Quartz Q90", "Quartz Q80", "Quartz Q70", "Slate S70"];
const PAGES: [&str; 4] = [
    "https://www.quartz.example.com/q90",
    "https://www.quartz.example.com/q80",
    "https://www.quartz.example.com/q70",
    "https://www.slate.example.org/s70",
];

fn fetch(id: &str, url: &str) -> WorkModelPart {
    call(id, "web_fetch", json!({"url":url}))
}

const SSD: &str = "https://www.cedar.example.net/portable-ssd/c5";
const SHOP: &str = "https://www.amazon.com/dp/fixture-drive";
const PRICING: [&str; 2] = [
    "https://www.swift-launch.example.com/pricing",
    "https://www.key-launch.example.org/powerpack",
];
const PRICES: [&str; 2] = [
    "Plan: Pro | Price: 8 USD per month | Other plans follow",
    "KeyLaunch costs £34 for a single licence.",
];

fn cited_page(shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        let pages = PAGES
            .into_iter()
            .zip(CARDS)
            .chain([(SSD, "Cedar C5")])
            .chain(
                PRICING
                    .into_iter()
                    .zip(["SwiftLaunch pricing", "KeyLaunch Powerpack"]),
            );
        if let Some((index, (url, name))) = pages.enumerate().find(|(i, _)| {
            link.extraction_id == WorkArtifactId::from(902 + *i as u128) && link.source_id == 1
        }) {
            let text = match index {
                0 => "VRAM: 32 GB",
                4 => "Capacity: 500 GB",
                5 | 6 => PRICES[index - 5],
                _ => "VRAM: 24 GB",
            };
            let profile = shell.windows.focused().unwrap().profile;
            assert_eq!(profile, payload.expected_owner.unwrap());
            let preview = WorkEvidencePreviewV1 {
                version: 1,
                link: link.clone(),
                origin: url::Url::parse(url).unwrap().origin().ascii_serialization(),
                role: "paragraph".into(),
                text: text.into(),
                truncated: index == 5,
                source_bytes: (text.len() + usize::from(index == 5) * 100).to_string(),
                link_destination: None,
                source: WorkEvidenceSourceV1::PublicPage {
                    url: url.into(),
                    title: name.into(),
                },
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

fn observed_page(
    _: crate::work_runtime::WorkAttemptProbe,
    request: WorkAgentBrowseRequest,
) -> WorkBrowserOutcome {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        panic!("unexpected visit")
    };
    if url == SHOP {
        assert_eq!(request.session, crate::work_sites::SiteSession::Private);
        return WorkBrowserOutcome {
            status: WorkStepStatus::Failed,
            measurements: Some(WorkStepMeasurementsV1 {
                outcome: Some(WorkPageOutcomeV1::ReadBlocked {
                    reason: WorkReadFailure::Challenge,
                }),
                ..Default::default()
            }),
            ..outcome(None, vec![])
        };
    }
    let index = PAGES
        .into_iter()
        .chain([SSD])
        .position(|page| page == url)
        .expect("a visit without a gap reached the browser");
    let mut answer = notes(
        request,
        if index == 4 {
            "Capacity: 500 GB"
        } else if index == 0 {
            "VRAM: 32 GB"
        } else {
            "VRAM: 24 GB"
        },
    );
    answer.artifacts[0].evidence[0].extraction_id = WorkArtifactId::from(902 + index as u128);
    answer
}

#[tokio::test]
async fn gpu_comparison_checks_each_candidate_then_publishes_one_cited_winner() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0=>vec![call("plan","plan_comparison",json!({"fields":["vram"],"candidates":CARDS}))],
            1=>PAGES.iter().zip(CARDS).enumerate().map(|(i,(url,name))|call(&format!("page{i}"),"web_fetch",json!({"url":url,"intent":format!("Checking memory on the {name}"),"field":"vram"}))).collect(),
            2=>vec![call("invented","record_candidate",json!({"source":"s1","name":CARDS[0],"facts":[{"field":"vram","value":"320 GB","source":"s1"}]}))],
            3=>{
                assert!(seen.contains("Left empty: vram"),"{seen}");
                CARDS.iter().enumerate().map(|(i,name)|{
                    let source=format!("s{}",i+1);
                    call(&format!("row{i}"),"record_candidate",json!({"source":source,"name":name,"facts":[{"field":"vram","value":if i==0{"32 GB"}else{"24 GB"},"source":source}]}))
                }).collect()
            }
            4=>vec![fetch("unnecessary","https://www.quartz.example.com/unnecessary")],
            5=>{assert!(seen.contains("Name the missing field"),"{seen}");vec![call("bad","finish",json!({"winner":"c1","verdict":"Choose Quartz Q80","title":"GPU memory"}))]}
            6=>{assert!(seen.contains("optional winner id"),"{seen}");vec![call("end","finish",json!({"winner":"c1","title":"GPU memory"}))]}
            _=>panic!("comparison failed to finish: {seen}")
        }
    }
    let run = scripted_on_page(
        "Compare Quartz Q90, Quartz Q80, Quartz Q70 and Slate S70 for local AI",
        Arc::new(StreamedTurns(turns)),
        &Search,
        cited_page,
        observed_page,
    )
    .await;
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    assert_eq!(reads(&run).len(), 4);
    let publication = run
        .steps
        .iter()
        .find(|s| matches!(s.kind, WorkStepKindV1::Publish))
        .unwrap();
    let result = publication
        .local
        .as_ref()
        .unwrap()
        .comparison
        .as_ref()
        .unwrap();
    assert_eq!(result.recommended.as_deref(), Some("c1"));
    assert_eq!(result.candidates[0].name, "Quartz Q90");
    let objects = publication
        .artifacts
        .iter()
        .map(|id| run.artifacts.iter().find(|a| a.id == *id).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        objects
            .iter()
            .map(|a| a.data.kind_name())
            .collect::<Vec<_>>(),
        ["reply", "sheet", "plot"]
    );
    assert!(
        matches!(&objects[0].data,WorkArtifactDataV1::Reply{headline,text,..} if headline=="Quartz Q90" && text.contains("32 GB"))
    );
    assert!(
        matches!(&objects[1].data,WorkArtifactDataV1::Sheet{rows,..} if rows.len()==4 && rows[0].cells==["Quartz Q90","32 GB"])
    );
    assert!(
        matches!(&objects[2].data,WorkArtifactDataV1::Plot{series,..} if series[0].points[0].x=="Quartz Q90" && series[0].points[0].y.as_deref()==Some("32"))
    );
    for step in &run.steps {
        if matches!(
            step.kind,
            WorkStepKindV1::Turn
                | WorkStepKindV1::Publish
                | WorkStepKindV1::Finish { .. }
                | WorkStepKindV1::Read { .. }
        ) {
            assert!(step
                .local
                .as_ref()
                .and_then(|local| local.purpose.as_ref())
                .is_some_and(|purpose| purpose.valid()));
        }
    }
    for s in run
        .steps
        .iter()
        .filter(|s| matches!(s.kind, WorkStepKindV1::Read { .. }))
    {
        assert_eq!(
            s.local.as_ref().unwrap().purpose.as_ref().unwrap().field,
            "vram"
        );
    }
}

#[tokio::test]
async fn blocked_required_store_keeps_verified_ssd_and_offers_a_site_without_granting_entry() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "plan",
                "plan_comparison",
                json!({"fields":["capacity","price"],"candidates":["Cedar C5"],"required_sites":["amazon.com"]}),
            )],
            1 => vec![call(
                "read",
                "web_fetch",
                json!({"url":SSD,"intent":"Checking the C5 capacity","field":"capacity"}),
            )],
            2 => vec![call(
                "record",
                "record_candidate",
                json!({"source":"s1","name":"Cedar C5","facts":[{"field":"capacity","value":"500 GB","source":"s1"}]}),
            )],
            3 => vec![call(
                "shop",
                "web_fetch",
                json!({"url":SHOP,"intent":"Checking the price on Amazon","field":"price"}),
            )],
            4 => vec![call(
                "end",
                "finish",
                json!({"winner":"c1","title":"Portable SSD"}),
            )],
            _ => panic!("SSD partial failed to settle: {seen}"),
        }
    }
    let run = scripted_on_page(
        "Recommend a 500 GB SSD on amazon.com with a price",
        Arc::new(Turns(turns)),
        &Search,
        cited_page,
        observed_page,
    )
    .await;
    let end = run.steps.last().unwrap();
    assert!(matches!(
        end.kind,
        WorkStepKindV1::Finish {
            answered: false,
            ..
        }
    ));
    assert!(end.note.as_ref().unwrap().contains("price"));
    assert!(
        matches!(end.local.as_ref().and_then(|l|l.continuation.as_ref()),Some(zephium_core::work::comparison::WorkContinuationV1::OpenSite{site,reason:WorkReadFailure::Challenge}) if site=="amazon.com")
    );
    assert!(run.artifacts.iter().any(|a|matches!(&a.data,WorkArtifactDataV1::Picks{items,..} if !items[0].recommended && items[0].price.is_none() && items[0].facts[0].value=="500 GB")));
}

#[tokio::test]
async fn read_prices_survive_an_incomplete_choice_in_the_reply_table_and_cards() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "plan",
                "plan_comparison",
                json!({"fields":["price_usd","extensions","offline_support"],"candidates":["SwiftLaunch","KeyLaunch"]}),
            )],
            1 => PRICING
                .into_iter()
                .enumerate()
                .map(|(i, url)| {
                    call(
                        &format!("page{i}"),
                        "web_fetch",
                        json!({"url":url,"intent":"Reading the price","field":"price"}),
                    )
                })
                .collect(),
            2 => vec![call(
                "done",
                "finish",
                json!({"winner":"c1","title":"Launcher comparison"}),
            )],
            _ => panic!("read prices need no additional model call"),
        }
    }
    let run = scripted_on_page(
        "Compare SwiftLaunch and KeyLaunch by price, extensions and offline support",
        Arc::new(Turns(turns)),
        &Search,
        cited_page,
        |_, request| {
            let WorkStepKindV1::Read { url, .. } = &request.step else {
                panic!()
            };
            let i = PRICING.iter().position(|u| u == url).unwrap();
            let mut answer = notes(request, PRICES[i]);
            answer.artifacts[0].evidence[0].extraction_id = WorkArtifactId::from(907 + i as u128);
            answer
        },
    )
    .await;
    let publication = run
        .steps
        .iter()
        .find(|s| matches!(s.kind, WorkStepKindV1::Publish))
        .unwrap();
    let comparison = publication
        .local
        .as_ref()
        .unwrap()
        .comparison
        .as_ref()
        .unwrap();
    assert!(comparison.recommended.is_none());
    assert_eq!(
        comparison.required,
        ["price", "extensions", "offline support"]
    );
    assert_eq!(comparison.candidates.len(), 2);
    let mut kinds = Vec::new();
    for artifact in run
        .artifacts
        .iter()
        .filter(|a| publication.artifacts.contains(&a.id))
    {
        kinds.push(artifact.data.kind_name());
        match &artifact.data {
            WorkArtifactDataV1::Reply { text, .. } => {
                for phrase in [
                    "SwiftLaunch",
                    "Pro: 8 USD per month",
                    "KeyLaunch",
                    "£34 for a single licence",
                    "extensions",
                    "offline support",
                ] {
                    assert!(text.contains(phrase), "{text}");
                }
                assert!(!text.contains("budget") && !text.contains("price usd"));
            }
            WorkArtifactDataV1::Picks { items, .. } => {
                for (pick, row) in items.iter().zip(&comparison.candidates) {
                    assert!(!pick.recommended);
                    assert_eq!(pick.name, row.name);
                    assert_eq!(pick.price.as_ref().unwrap().display, row.values[0].value);
                }
            }
            WorkArtifactDataV1::Sheet { rows, .. } => {
                for (sheet, row) in rows.iter().zip(&comparison.candidates) {
                    assert_eq!(sheet.cells, [row.name.clone(), row.values[0].value.clone()]);
                    assert!(artifact.evidence.contains(&row.values[0].source));
                }
            }
            _ => panic!("unexpected comparison object"),
        }
    }
    assert_eq!(kinds.len(), 3);
    assert!(["reply", "sheet", "picks"]
        .iter()
        .all(|kind| kinds.contains(kind)));
}

#[tokio::test]
async fn a_comparison_without_candidates_closes_with_the_pages_actual_findings() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        if turn == 0 {
            return vec![fetch("read", PAGES[0])];
        }
        vec![WorkModelPart::Text("Thinking.".into())]
    }
    let run = scripted_on_page(
        "Compare the supported configurations",
        Arc::new(Turns(turns)),
        &Search,
        cited_page,
        observed_page,
    )
    .await;
    assert!(run.artifacts.iter().any(|a| matches!(&a.data, WorkArtifactDataV1::Reply { points, .. } if points == &["VRAM: 32 GB"] && a.evidence.len() == 1)));
    assert!(matches!(
        run.steps.last().unwrap().kind,
        WorkStepKindV1::Finish {
            answered: false,
            ..
        }
    ));
}

#[tokio::test]
async fn the_last_turn_publishes_recorded_values_without_picking_a_winner() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "criteria",
                "plan_comparison",
                json!({"fields":["vram"],"candidates":[CARDS[0],CARDS[1]]}),
            )],
            1 => vec![fetch("read", PAGES[0])],
            _ => vec![call(
                "record",
                "record_candidate",
                json!({"source":"s1","name":CARDS[0],"facts":[{"field":"vram","value":"32 GB","source":"s1"}]}),
            )],
        }
    }
    let run = scripted_on_page(
        "Compare GPU memory",
        Arc::new(Turns(turns)),
        &Search,
        cited_page,
        observed_page,
    )
    .await;
    assert_eq!(run.steps.last().unwrap().turn, 16);
    assert!(run.artifacts.iter().any(|a| matches!(&a.data, WorkArtifactDataV1::Reply {text,..} if text.contains("32 GB") && !text.contains("budget"))));
}

#[tokio::test]
async fn budget_and_deadline_publish_the_same_read_value_without_a_finishing_call() {
    struct UntilLimit {
        deadline: bool,
    }
    impl WorkModelClient for UntilLimit {
        fn call<'a>(
            &'a self,
            request: WorkModelRequest,
            events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
        ) -> WorkModelFuture<'a> {
            Box::pin(async move {
                let turn = request
                    .messages
                    .iter()
                    .filter(|m| matches!(m, WorkModelMessage::Assistant(_)))
                    .count();
                if self.deadline && turn == 2 {
                    return std::future::pending().await;
                }
                let mut answer = Turns(|t, _| match t {
                    0 => vec![call(
                        "plan",
                        "plan_comparison",
                        json!({"fields":["vram"],"candidates":CARDS}),
                    )],
                    1 => vec![fetch("read", PAGES[0])],
                    _ => panic!("a stopped run must not call the model to write the ending"),
                })
                .call(request, events)
                .await?;
                if !self.deadline && turn == 1 {
                    answer.usage.input_tokens = 1_000_000;
                }
                Ok(answer)
            })
        }
    }
    for deadline in [false, true] {
        let store = Arc::new(zephium_store::SqliteStore::in_memory().unwrap());
        let (mut shell, queue, handle, profile) = fixture(store);
        let create = handle
            .work_document(WorkIntent::Create {
                objective: "Compare GPU memory".into(),
            })
            .unwrap();
        let work = create.work_id().unwrap();
        drive(&mut shell, &queue, create).await.unwrap();
        let mut start = command(work, WorkRevision::INITIAL);
        if deadline {
            let WorkRuntimeIntent::BeginAgent { limits, .. } = &mut start.intent else {
                panic!()
            };
            limits.timeout_seconds = 12;
        }
        let lead = model(Arc::new(UntilLimit { deadline }));
        let models = WorkLeadModels {
            lead: lead.clone(),
            page: lead.clone(),
            light: lead,
        };
        let done = super::super::work_planning_tests::drive_with(
            &mut shell,
            &queue,
            WorkLeadService::new(handle.clone()).run(
                profile,
                start,
                None,
                models,
                &Search,
                |probe, request| std::future::ready(Ok(observed_page(probe, request))),
                |_| {},
            ),
            cited_page,
        )
        .await
        .unwrap();
        let run = &done.executions[0];
        assert!(run.artifacts.iter().any(|a| matches!(&a.data, WorkArtifactDataV1::Reply {text,..} if text.contains("32 GB") && !text.contains("budget") && !text.contains("deadline"))), "deadline={deadline}");
        assert!(matches!(
            run.steps.last().unwrap().kind,
            WorkStepKindV1::Finish {
                answered: false,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn a_restated_finish_keeps_the_published_reply_in_both_delivery_modes() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "r",
                "create",
                json!({"kind":"reply","title":"GPU choice","data":{
                "headline":"Choose the Quartz Q90","text":"The extra VRAM leaves room for context."}}),
            )],
            1 => vec![call(
                "f",
                "finish",
                json!({"title":"GPU choice","reply":{
                "headline":"The Quartz Q90 wins","text":"More VRAM leaves more room for context."}}),
            )],
            _ => panic!("a restatement cost another turn"),
        }
    }
    let models: [Arc<dyn WorkModelClient>; 2] =
        [Arc::new(Turns(turns)), Arc::new(StreamedTurns(turns))];
    for model in models {
        let run = scripted_on(
            "Explain how GPU memory affects model size",
            model,
            &Search,
            |_| panic!(),
        )
        .await;
        assert_eq!(run.status, WorkExecutionStatus::Completed);
        assert_eq!(run.artifacts.len(), 1);
        assert!(
            matches!(&run.artifacts[0].data,WorkArtifactDataV1::Reply {headline,..} if headline == "Choose the Quartz Q90")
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
                        "rows":[{"cells":["Quartz Q90","32 GB"],"source":"s1"},{"cells":["Slate S70","24 GB"],"source":"s2"}]
                    }}),
                )]
            }
            _ => panic!("the repair should finish the run"),
        }
    }
    let run = scripted_search(
        "Summarize Quartz and Slate GPU memory",
        turns,
        &Search,
        |request| {
            let quartz = matches!(&request.step, WorkStepKindV1::Read{url,..} if url == PAGES[0]);
            let mut answer = notes(
                request,
                if quartz {
                    "Quartz Q90: 32 GB"
                } else {
                    "Slate S70: 24 GB"
                },
            );
            answer.artifacts[0].evidence[0].extraction_id =
                WorkArtifactId::from(if quartz { 902 } else { 903 });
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
        "Find the current price and memory of the Quartz Q90",
        turns,
        &Search,
        |r| notes(r, "The Quartz Q90 has 32 GB of VRAM."),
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
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        let reply = || {
            call(
                "reply",
                "create",
                json!({
                    "kind":"reply","title":"GPU capacity","data":{"headline":"GPU capacity","text":"The offer is still missing."}
                }),
            )
        };
        match turn {
            0 => vec![reply()],
            1 => {
                assert!(seen.contains("read before you answer"), "{seen}");
                vec![reply()]
            }
            2 => vec![call(
                "finish",
                "finish",
                json!({
                    "title":"GPU capacity","records":[{"source":"r999"}],"followups":["Find the original offer"]
                }),
            )],
            3 => vec![call("finish", "finish", json!({"title":"GPU capacity"}))],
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

const PYTHON_REQUEST: &str = "What changed in Python 3.14 compared with 3.13, in short?";
const PYTHON_PAGES: [(&str, &str, u128); 4] = [
    (
        "https://docs.python.org/3/whatsnew/3.14.html",
        "What\u{2019}s new in Python 3.14",
        940,
    ),
    (
        "https://docs.python.org/3/whatsnew/3.13.html",
        "What\u{2019}s New In Python 3.13",
        941,
    ),
    (
        "https://docs.python.org/3.14/whatsnew/3.14.html",
        "What\u{2019}s new in Python 3.14",
        942,
    ),
    (
        "https://docs.python.org/3.13/whatsnew/3.13.html",
        "What\u{2019}s New In Python 3.13",
        943,
    ),
];
const PYTHON_314: [&str; 16] = [
    ":",
    "Adam Turner and Hugo van Kemenade",
    "This article explains the new features in Python 3.14, compared to 3.13. Python 3.14 was released on 7 October 2025. For full details, see the changelog.",
    "See also",
    "PEP 745 \u{2013} Python 3.14 release schedule",
    "Python 3.14 is a stable release of the Python programming language, with a mix of changes to the language, the implementation, and the standard library. The biggest changes include template string literals, deferred evaluation of annotations, and support for subinterpreters in the standard library.",
    "The library changes include significantly improved capabilities for introspection in asyncio, support for Zstandard via a new compression.zstd module, syntax highlighting in the REPL, as well as the usual deprecations and removals, and improvements in user-friendliness and correctness.",
    "This article doesn\u{2019}t attempt to provide a complete specification of all new features, but instead gives a convenient overview. For full details refer to the documentation, such as the Library Reference and Language Reference.",
    "Interpreter improvements:",
    "PEP 649 and PEP 749: Deferred evaluation of annotations",
    "PEP 734: Multiple interpreters in the standard library",
    "PEP 750: Template strings",
    "PEP 758: Allow except and except* expressions without brackets",
    "PEP 765: Control flow in finally blocks",
    "PEP 768: Safe external debugger interface for CPython",
    "A new type of interpreter",
];
const PYTHON_313: [&str; 16] = [
    ":",
    "Adam Turner and Thomas Wouters",
    "This article explains the new features in Python 3.13, compared to 3.12. Python 3.13 was released on October 7, 2024. For full details, see the changelog.",
    "See also",
    "PEP 719 \u{2013} Python 3.13 Release Schedule",
    "Python 3.13 is a stable release of the Python programming language, with a mix of changes to the language, the implementation and the standard library. The biggest changes include a new interactive interpreter, experimental support for running in a free-threaded mode (PEP 703), and a Just-In-Time compiler (PEP 744).",
    "Error messages continue to improve, with tracebacks now highlighted in color by default. The locals() builtin now has defined semantics for changing the returned mapping, and type parameters now support default values.",
    "The library changes contain removal of deprecated APIs and modules, as well as the usual improvements in user-friendliness and correctness. Several legacy standard library modules have now been removed following their deprecation in Python 3.11 (PEP 594).",
    "This article doesn\u{2019}t attempt to provide a complete specification of all new features, but instead gives a convenient overview. For full details refer to the documentation, such as the Library Reference and Language Reference.",
    "Interpreter improvements:",
    "A greatly improved interactive interpreter and improved error messages.",
    "PEP 667: The locals() builtin now has defined semantics when mutating the returned mapping. Python debuggers and similar tools may now more reliably update local variables in optimized scopes even during concurrent code execution.",
    "PEP 703: CPython 3.13 has experimental support for running with the global interpreter lock disabled. See Free-threaded CPython for more details.",
    "PEP 744: A basic JIT compiler was added. It is currently disabled by default (though we may turn it on later). Performance improvements are modest \u{2013} we expect to improve this over the next few releases.",
    "Color support in the new interactive interpreter, as well as in tracebacks and doctest output. This can be disabled through the PYTHON_COLORS and NO_COLOR environment variables.",
    "Python data model improvements:",
];
const PYTHON_ANSWER: &str = "Python 3.14 highlights three changes:\n\n\u{2022} Template string literals use a `t` prefix, like `t\"Hello, {name}\"`. Unlike f-strings, they produce a structured template object containing literal and interpolated parts, enabling custom processing. ([docs.python.org](https://docs.python.org/3.14/whatsnew/3.14.html))\n\n\u{2022} Annotations are generally deferred: they\u{2019}re evaluated when needed rather than when a function, class, or module is defined. The new `annotationlib` module provides ways to inspect them. ([docs.python.org](https://docs.python.org/3.14/whatsnew/3.14.html))\n\n\u{2022} The standard library adds `concurrent.interpreters` for working with multiple interpreters, plus `concurrent.futures.InterpreterPoolExecutor`. ([docs.python.org](https://docs.python.org/3.14/whatsnew/3.14.html))";

fn python_claims(index: usize) -> &'static [&'static str; 16] {
    if index.is_multiple_of(2) {
        &PYTHON_314
    } else {
        &PYTHON_313
    }
}

fn python_page(shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        if let Some(index) = PYTHON_PAGES
            .iter()
            .position(|(.., id)| link.extraction_id == WorkArtifactId::from(*id))
        {
            let (url, title, _) = PYTHON_PAGES[index];
            let text = python_claims(index)[..8].join(" ");
            let preview = WorkEvidencePreviewV1 {
                version: 1,
                link: link.clone(),
                origin: "https://docs.python.org".into(),
                role: "paragraph".into(),
                source_bytes: text.len().to_string(),
                text,
                truncated: false,
                link_destination: None,
                source: WorkEvidenceSourceV1::PublicPage {
                    url: url.into(),
                    title: title.into(),
                },
            };
            let profile = shell.windows.focused().unwrap().profile;
            payload.reply.try_send(Ok(crate::WorkDocumentProjection {
                profile,
                reply: port::WorkReply::Evidence(preview),
            }));
            return;
        }
    }
    shell.work_document(crate::WorkDocumentSubmission::resume(payload));
}

fn python_read(request: WorkAgentBrowseRequest) -> WorkBrowserOutcome {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        panic!("unexpected visit")
    };
    let index = PYTHON_PAGES
        .iter()
        .position(|(page, ..)| page == url)
        .expect("a page the run read");
    let (_, title, id) = PYTHON_PAGES[index];
    let claims = python_claims(index);
    outcome(
        None,
        vec![WorkArtifactDraft {
            output: request.output,
            title: title.into(),
            data: WorkArtifactDataV1::Findings {
                subjects: vec![],
                items: claims
                    .iter()
                    .enumerate()
                    .map(|(i, claim)| WorkFinding {
                        claim: (*claim).into(),
                        subject: None,
                        evidence: vec![i as u16],
                        confidence: WorkConfidence::Supported,
                        detail: None,
                        general_knowledge: false,
                    })
                    .collect(),
            },
            evidence: (1..=claims.len() as u16)
                .map(|source_id| WorkEvidenceLink {
                    extraction_id: WorkArtifactId::from(id),
                    source_id,
                })
                .collect(),
        }],
    )
}

struct PythonSearch;
impl WorkPublicSearchProvider for PythonSearch {
    fn grant(&self) -> Option<(WorkSearchProvider, String)> {
        Some((WorkSearchProvider::Native, super::SEARCH_MODEL.into()))
    }

    fn search<'a>(
        &'a self,
        _: &'a WorkPublicSearchScope,
        _: &'a [zephium_core::work::context::WorkContextBody],
        _: WorkExecutionLimits,
    ) -> WorkPublicSearchFuture<'a> {
        Box::pin(async move {
            Ok(WorkPublicSearchResult {
                evidence: WorkProviderSearchEvidenceV1 {
                    version: 1,
                    provider: WorkSearchProvider::Native,
                    model: super::SEARCH_MODEL.into(),
                    response_model: super::SEARCH_MODEL.into(),
                    response_id: "zr_python".into(),
                    search_call_id: "zs_python".into(),
                    answer: PYTHON_ANSWER.into(),
                    citations: vec![WorkProviderSearchCitation {
                        url: PYTHON_PAGES[2].0.into(),
                        title: PYTHON_PAGES[2].1.into(),
                        start_index: 240,
                        end_index: 308,
                        snippet: None,
                    }],
                    actual_input_tokens: 8550,
                    actual_output_tokens: 230,
                },
                usage: WorkUsage {
                    model_tokens: 8780,
                    cost_micro_usd: 10_970,
                    operations: 1,
                    accounting: WorkUsageAccounting::Exact,
                },
            })
        })
    }
}

fn python_fetch(id: &str, index: usize, field: &str) -> WorkModelPart {
    call(
        id,
        "web_fetch",
        json!({"url":PYTHON_PAGES[index].0,"intent":"Read the official release notes","field":field}),
    )
}

#[tokio::test]
async fn a_what_changed_question_is_answered_with_the_cited_changes_not_an_empty_comparison() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        let attempt = || {
            vec![call(
                "row",
                "record_candidate",
                json!({"source":"s1","name":"Python 3.14","facts":[{"field":"language","value":"Template strings","source":"s1"}]}),
            )]
        };
        match turn {
            0 => vec![
                WorkModelPart::Text("I\u{2019}ll compare the official Python 3.14 and 3.13 release notes, focusing on the headline language, runtime, and standard-library changes.".into()),
                call(
                    "plan",
                    "plan_comparison",
                    json!({"fields":["language","runtime","library","deprecations"],"candidates":["Python 3.14","Python 3.13"]}),
                ),
                python_fetch("p314", 0, "python 3.14"),
                python_fetch("p313", 1, "python 3.13"),
            ],
            4 => vec![call(
                "search",
                "web_search",
                json!({"query":"Python 3.14 template strings deferred annotations subinterpreters","intent":"Find an official-search citation for Python 3.14 feature changes.","field":"language"}),
            )],
            5 => vec![
                python_fetch("p314b", 2, "language"),
                python_fetch("p313b", 3, "runtime"),
            ],
            _ => attempt(),
        }
    }
    let run = scripted_on_page(
        PYTHON_REQUEST,
        Arc::new(Turns(turns)),
        &PythonSearch,
        python_page,
        |_, request| python_read(request),
    )
    .await;
    assert!(
        !run.artifacts.iter().any(|a| matches!(
            a.data,
            WorkArtifactDataV1::Sheet { .. } | WorkArtifactDataV1::Picks { .. }
        )),
        "a question about changes gets no comparison table"
    );
    let changed: Vec<_> = PYTHON_PAGES
        .iter()
        .filter(|(_, title, _)| title.contains("3.14"))
        .map(|(.., id)| WorkArtifactId::from(*id))
        .collect();
    let reply = run
        .artifacts
        .iter()
        .rev()
        .find(|a| a.data.kind_name() == "reply")
        .expect("the run ends with a reply");
    let WorkArtifactDataV1::Reply {
        headline,
        text,
        points,
        ..
    } = &reply.data
    else {
        unreachable!()
    };
    let said = format!("{headline} {text} {}", points.join(" "));
    for change in [
        "template string",
        "Deferred evaluation of annotations",
        "Multiple interpreters",
    ] {
        assert!(said.contains(change), "{said}");
    }
    for empty in [
        "did not establish",
        "before choosing",
        "options compare",
        "Kemenade",
    ] {
        assert!(!said.contains(empty), "{said}");
    }
    assert!(!reply.evidence.is_empty());
    assert!(reply
        .evidence
        .iter()
        .all(|link| changed.contains(&link.extraction_id)));
    assert_ne!(reply.title, "Comparison");
    assert_eq!(run.title.as_deref(), Some("Python 3.14 vs 3.13"));
}

fn launcher_findings(request: WorkAgentBrowseRequest, claims: [&str; 2]) -> WorkBrowserOutcome {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        panic!()
    };
    let i = PRICING.iter().position(|u| u == url).unwrap();
    let claims = claims.map(|c| c.replace("{price}", PRICES[i]));
    let link = WorkEvidenceLink {
        extraction_id: WorkArtifactId::from(907 + i as u128),
        source_id: 1,
    };
    outcome(
        None,
        vec![WorkArtifactDraft {
            output: request.output,
            title: "Notes".into(),
            data: WorkArtifactDataV1::Findings {
                subjects: vec![],
                items: claims
                    .iter()
                    .map(|claim| WorkFinding {
                        claim: claim.clone(),
                        subject: None,
                        evidence: vec![0],
                        confidence: WorkConfidence::Supported,
                        detail: None,
                        general_knowledge: false,
                    })
                    .collect(),
            },
            evidence: vec![link],
        }],
    )
}

fn launcher_turns(fields: &'static [&'static str]) -> impl Fn(usize) -> Vec<WorkModelPart> {
    move |turn| match turn {
        0 => vec![call(
            "plan",
            "plan_comparison",
            json!({"fields":fields,"candidates":["SwiftLaunch","KeyLaunch"]}),
        )],
        1 => PRICING
            .into_iter()
            .enumerate()
            .map(|(i, url)| {
                call(
                    &format!("page{i}"),
                    "web_fetch",
                    json!({"url":url,"intent":"Reading the plans","field":fields[0]}),
                )
            })
            .collect(),
        2 => vec![call(
            "done",
            "finish",
            json!({"title":"Launcher comparison"}),
        )],
        _ => panic!("the comparison should have finished"),
    }
}

#[tokio::test]
async fn a_labeled_finding_on_the_options_page_fills_its_field_in_the_table() {
    let run = scripted_on_page(
        "Compare SwiftLaunch and KeyLaunch by price and extensions",
        Arc::new(Turns(|turn, _| {
            launcher_turns(&["price", "extensions"])(turn)
        })),
        &Search,
        cited_page,
        |_, request| {
            let swift_launch =
                matches!(&request.step, WorkStepKindV1::Read { url, .. } if url == PRICING[0]);
            let count = if swift_launch {
                "Extensions: 1,500 in the store"
            } else {
                "Extensions: Workflows gallery"
            };
            let claims = ["{price}", count];
            launcher_findings(request, claims)
        },
    )
    .await;
    let sheet = run
        .artifacts
        .iter()
        .find_map(|a| match &a.data {
            WorkArtifactDataV1::Sheet { columns, rows, .. } => Some((columns, rows, &a.evidence)),
            _ => None,
        })
        .expect("both options hold sourced values");
    let labels: Vec<_> = sheet.0.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Option", "price", "extensions"]);
    assert_eq!(sheet.1[0].cells[2], "1,500 in the store");
    assert_eq!(sheet.1[1].cells[2], "Workflows gallery");
}

#[tokio::test]
async fn options_with_nothing_on_their_pages_get_two_plain_sentences_and_no_table() {
    let run = scripted_on_page(
        "Compare SwiftLaunch and KeyLaunch by extensions",
        Arc::new(Turns(|turn, _| launcher_turns(&["extensions"])(turn))),
        &Search,
        cited_page,
        |_, request| launcher_findings(request, [":", "See also"]),
    )
    .await;
    assert!(!run.artifacts.iter().any(|a| matches!(
        a.data,
        WorkArtifactDataV1::Sheet { .. } | WorkArtifactDataV1::Picks { .. }
    )));
    let text = run
        .artifacts
        .iter()
        .find_map(|a| match &a.data {
            WorkArtifactDataV1::Reply { text, points, .. } if points.is_empty() => Some(text),
            _ => None,
        })
        .expect("a plain reply");
    assert!(
        text.starts_with(
            "I read 2 pages on www.swift-launch.example.com, www.key-launch.example.org."
        ),
        "{text}"
    );
    assert!(text.contains("did not show extensions"), "{text}");
    assert!(!text.contains("before choosing") && !text.contains("did not establish"));
}

const NODE_REQUEST: &str = "What changed in Node.js 24 compared with Node.js 22?";
/// Two release posts and a migration guide with openings, credits and changes.
const NODE_PAGES: [Page; 3] = [
    (
        "https://nodejs.org/en/blog/release/v24.0.0",
        "Node.js 24.0.0",
        960,
        &[
            "We\u{2019}re excited to announce the release of Node.js 24! This release brings several significant updates.",
            "The V8 engine is updated to version 13.6 with Float16Array and RegExp.escape.",
            "The V8 update was a contribution by Michaël Zasso in #58070.",
            "AsyncLocalStorage now uses AsyncContextFrame by default.",
            "This change was a contribution by Stephen Belanger in #55552.",
            "Node.js 24 will enter long-term support in October.",
        ],
    ),
    (
        "https://nodejs.org/en/blog/announcements/v22-release-announce",
        "Node.js 22",
        961,
        &[
            "We're excited to announce the release of Node.js 22! Highlights include require()ing ESM graphs.",
            "The V8 release 12.4 includes new features like WebAssembly Garbage Collection.",
            "Contributed by Michaël Zasso in #52465",
            "Node.js 22 will enter long-term support in October.",
        ],
    ),
    (
        "https://nodejs.org/en/blog/migrations/v22-to-v24",
        "Node.js v22 to v24",
        962,
        &[
            "If you are migrating from Node.js 22 LTS, the following summarizes the breaking changes.",
            "32-bit Windows (x86) is no longer built as of Node.js 23.0.0.",
            "Pre-built binaries for macOS now require macOS 13.5 or later.",
        ],
    ),
];

type Page = (&'static str, &'static str, u128, &'static [&'static str]);

/// Answers a page's evidence preview: all its findings as one text.
fn serve_page(pages: &[Page], shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        if let Some((url, title, _, claims)) = pages
            .iter()
            .find(|(.., id, _)| link.extraction_id == WorkArtifactId::from(*id))
        {
            let text = claims.join(" ");
            let preview = WorkEvidencePreviewV1 {
                version: 1,
                link: link.clone(),
                origin: url::Url::parse(url).unwrap().origin().ascii_serialization(),
                role: "paragraph".into(),
                source_bytes: text.len().to_string(),
                text,
                truncated: false,
                link_destination: None,
                source: WorkEvidenceSourceV1::PublicPage {
                    url: (*url).into(),
                    title: (*title).into(),
                },
            };
            let profile = shell.windows.focused().unwrap().profile;
            payload.reply.try_send(Ok(crate::WorkDocumentProjection {
                profile,
                reply: port::WorkReply::Evidence(preview),
            }));
            return;
        }
    }
    shell.work_document(crate::WorkDocumentSubmission::resume(payload));
}

/// Each page reads as its findings, all cited to one source of the page.
fn read_page(pages: &[Page], request: WorkAgentBrowseRequest) -> WorkBrowserOutcome {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        panic!("unexpected visit")
    };
    let (_, title, id, claims) = pages
        .iter()
        .find(|(page, ..)| page == url)
        .expect("a page the run read");
    outcome(
        None,
        vec![WorkArtifactDraft {
            output: request.output,
            title: (*title).into(),
            data: WorkArtifactDataV1::Findings {
                subjects: vec![],
                items: claims
                    .iter()
                    .map(|claim| WorkFinding {
                        claim: (*claim).into(),
                        subject: None,
                        evidence: vec![0],
                        confidence: WorkConfidence::Supported,
                        detail: None,
                        general_knowledge: false,
                    })
                    .collect(),
            },
            evidence: vec![WorkEvidenceLink {
                extraction_id: WorkArtifactId::from(*id),
                source_id: 1,
            }],
        }],
    )
}

fn node_page(shell: &mut crate::Shell, command: crate::Command) {
    serve_page(&NODE_PAGES, shell, command)
}

fn node_read(
    _: crate::work_runtime::WorkAttemptProbe,
    request: WorkAgentBrowseRequest,
) -> WorkBrowserOutcome {
    read_page(&NODE_PAGES, request)
}

fn node_fetches() -> Vec<WorkModelPart> {
    NODE_PAGES
        .iter()
        .enumerate()
        .map(|(i, (url, ..))| call(&format!("n{i}"), "web_fetch", json!({"url": url})))
        .collect()
}

/// The lead's calls by turn; a research helper finds nothing and fails.
struct NodeModel(fn(usize, &str) -> Vec<WorkModelPart>);
impl WorkModelClient for NodeModel {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        _: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let turn = request
                .messages
                .iter()
                .filter(|m| matches!(m, WorkModelMessage::Assistant(_)))
                .count();
            let lead = request
                .system
                .iter()
                .any(|b| b.text.contains("You are the Work agent"));
            let assistant = if lead {
                // Tool results and the run's own notes to the lead.
                let notes: Vec<String> = request
                    .messages
                    .iter()
                    .skip(1)
                    .filter_map(|m| match m {
                        WorkModelMessage::User(parts) => Some(
                            parts
                                .iter()
                                .filter_map(|p| match p {
                                    WorkModelPart::Text(text) => Some(text.clone()),
                                    _ => None,
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        ),
                        _ => None,
                    })
                    .collect();
                (self.0)(
                    turn,
                    &format!("{}\n{}", results(&request), notes.join("\n")),
                )
            } else {
                vec![call(
                    "h",
                    "finish",
                    json!({"summary": "Nothing found", "digest": "No page answered.", "found": false}),
                )]
            };
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage {
                    input_tokens: 1_000,
                    cached_input_tokens: 0,
                    cache_write_input_tokens: 0,
                    output_tokens: 100,
                    reasoning_tokens: 0,
                    cost_micros: None,
                },
                assistant,
            })
        })
    }
}

fn reply_of(run: &WorkExecutionFact) -> (&WorkArtifactV1, &str, &str, &[String]) {
    let reply = run
        .artifacts
        .iter()
        .rev()
        .find(|a| a.data.kind_name() == "reply")
        .expect("the run ends with a reply");
    let WorkArtifactDataV1::Reply {
        headline,
        text,
        points,
        ..
    } = &reply.data
    else {
        unreachable!()
    };
    (reply, headline, text, points)
}

fn page_id(index: usize) -> WorkArtifactId {
    WorkArtifactId::from(NODE_PAGES[index].2)
}

/// The first create places the table, and finish publishes the repaired headline.
#[tokio::test]
async fn the_node_run_places_its_table_once_and_ends_with_its_own_reply() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => node_fetches(),
            1 => vec![call(
                "t",
                "create",
                json!({"kind":"sheet","title":"Node.js 24 vs 22","data":{
                "columns":[{"label":"Line / step","kind":"entity"},{"label":"Engine","kind":"text"},{"label":"Compatibility notes","kind":"text"}],
                "rows":[
                    {"cells":["Node.js 22","12.4","require() of ESM graphs stays behind a flag in this line and needs --experimental-require-module, which most packages that ship ESM and CommonJS side by side do not expect, so mixed graphs keep failing at load time."],"source":"s2"},
                    {"cells":["Node.js 24","13.6","macOS 13.5"],"source":"s1"},
                    {"cells":["Upgrade 22 → 24","long-term support","V8 13.6 engine"],"source":"s3"}
                ]}}),
            )],
            2 => {
                assert!(seen.contains("Placed sheet"), "{seen}");
                vec![
                    call(
                        "p1",
                        "start_part",
                        json!({"title":"Node 22 baseline","helper":"research","goal":"What Node.js 22 shipped"}),
                    ),
                    call(
                        "p2",
                        "start_part",
                        json!({"title":"Upgrade risks","helper":"research","goal":"Breaking changes from 22 to 24"}),
                    ),
                ]
            }
            3 => vec![call(
                "f",
                "finish",
                json!({"title":"Node.js 24 vs Node.js 22","reply":{
                    "headline":"Node.js 24 changes verified",
                    "text":"Node.js 24 moves V8 to 13.6 and AsyncLocalStorage now uses AsyncContextFrame by default; upgrading drops 32-bit Windows builds and needs macOS 13.5."
                },"reply_sources":["s1","s3"]}),
            )],
            _ => panic!("the run finished at turn 3"),
        }
    }
    let run = scripted_on_page(
        NODE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        node_page,
        node_read,
    )
    .await;
    let sheets: Vec<_> = run
        .artifacts
        .iter()
        .filter(|a| matches!(a.data, WorkArtifactDataV1::Sheet { .. }))
        .collect();
    assert_eq!(sheets.len(), 1, "the table is placed on its first create");
    let WorkArtifactDataV1::Sheet { rows, .. } = &sheets[0].data else {
        unreachable!()
    };
    // A value on the cited page stands; one only on another read page is
    // cited to it; one no page holds, or two pages hold, is emptied.
    assert_eq!(rows[0].cells[1], "12.4");
    assert_eq!(rows[0].cells[2], "");
    assert_eq!(rows[1].cells[1..], ["13.6", "macOS 13.5"]);
    assert_eq!(rows[2].cells[1..], ["", ""]);
    let cited: Vec<_> = sheets[0].evidence.iter().map(|l| l.extraction_id).collect();
    for page in [0, 1, 2] {
        assert!(cited.contains(&page_id(page)), "{cited:?}");
    }
    let (reply, headline, text, _) = reply_of(&run);
    assert_eq!(headline, "Node.js 24 changes");
    assert!(text.starts_with("Node.js 24 moves V8"), "{text}");
    assert!(reply
        .evidence
        .iter()
        .all(|l| [page_id(0), page_id(2)].contains(&l.extraction_id)));
    assert!(run.parts.iter().all(|p| p.state == WorkPartStateV1::Failed));
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    assert_eq!(run.title.as_deref(), Some("Node.js 24 vs Node.js 22"));
    let finish = run.steps.last().unwrap();
    assert!(
        matches!(
            &finish.kind,
            WorkStepKindV1::Finish {
                answered: true,
                budget_ended: false,
                ..
            }
        ),
        "{:?} {:?}",
        finish.kind,
        finish.note
    );
    assert!(!finish.note.as_deref().unwrap_or("").contains("Partial"));
    let turns = run
        .steps
        .iter()
        .filter(|s| matches!(s.kind, WorkStepKindV1::Turn) && s.part.is_none())
        .count();
    assert!(turns <= 10, "{turns} model turns");
}

/// A plain question whose part failed: the finish reply's claim of a
/// checked result is dropped and the cited reply stands, not as partial.
#[tokio::test]
async fn a_finish_reply_claiming_a_check_beside_a_failed_part_is_mended_and_stands() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![
                call("n0", "web_fetch", json!({"url": NODE_PAGES[0].0})),
                call(
                    "p",
                    "start_part",
                    json!({"title":"Benchmarks","helper":"research","goal":"Benchmarks of AsyncContextFrame"}),
                ),
            ],
            1 => vec![call(
                "f",
                "finish",
                json!({"title":"Async context in Node","reply":{
                    "headline":"Async context fully checked",
                    "text":"AsyncLocalStorage now uses AsyncContextFrame by default."
                },"reply_sources":["s1"]}),
            )],
            _ => panic!("the run finished at turn 1"),
        }
    }
    let run = scripted_on_page(
        "How does Node.js 24 track async context?",
        Arc::new(NodeModel(turns)),
        &Search,
        node_page,
        node_read,
    )
    .await;
    assert_eq!(run.parts[0].state, WorkPartStateV1::Failed);
    let (reply, headline, ..) = reply_of(&run);
    assert_eq!(headline, "Async context");
    assert_eq!(reply.evidence[0].extraction_id, page_id(0));
    let finish = run.steps.last().unwrap();
    assert!(
        matches!(&finish.kind, WorkStepKindV1::Finish { answered: true, .. }),
        "{:?}",
        finish.note
    );
    assert!(!finish.note.as_deref().unwrap_or("").contains("Partial"));
    assert_eq!(run.status, WorkExecutionStatus::Completed);
}

/// A run that stalls after its reply was refused for an unread source ends
/// on that reply, the unread source dropped, never on page excerpts.
#[tokio::test]
async fn a_stall_ends_on_the_reply_the_lead_proposed() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => node_fetches(),
            1 => vec![call(
                "r",
                "create",
                json!({"kind":"reply","title":"Node.js 24 changes","data":{
                    "headline":"What Node.js 24 changed",
                    "text":"Node.js 24 moves V8 to 13.6 and needs macOS 13.5 for its binaries."
                },"sources":["s1","s3","s9"]}),
            )],
            _ => vec![WorkModelPart::Text("Still thinking.".into())],
        }
    }
    let run = scripted_on_page(
        NODE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        node_page,
        node_read,
    )
    .await;
    let replies = run
        .artifacts
        .iter()
        .filter(|a| a.data.kind_name() == "reply")
        .count();
    assert_eq!(replies, 1);
    let (reply, headline, text, points) = reply_of(&run);
    assert_eq!(headline, "What Node.js 24 changed");
    assert!(text.starts_with("Node.js 24 moves V8"), "{text}");
    assert!(points.is_empty(), "{points:?}");
    let cited: Vec<_> = reply.evidence.iter().map(|l| l.extraction_id).collect();
    assert_eq!(cited, [page_id(0), page_id(2)]);
}

/// The ending the run writes itself, when no reply was ever proposed, never
/// opens with a release post's announcement nor lists its credits.
#[tokio::test]
async fn an_ending_without_a_proposed_reply_skips_announcements_and_credits() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => node_fetches(),
            _ => vec![WorkModelPart::Text("Still thinking.".into())],
        }
    }
    let run = scripted_on_page(
        NODE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        node_page,
        node_read,
    )
    .await;
    let (_, _, text, points) = reply_of(&run);
    let said = format!("{text} {}", points.join(" "));
    for clutter in [
        "excited",
        "contribution by",
        "Contributed by",
        "As a reminder",
    ] {
        assert!(!said.contains(clutter), "{said}");
    }
    assert!(
        said.contains("13.6") || said.contains("AsyncContextFrame"),
        "{said}"
    );
}

/// A part asked for when the run's model turns are nearly spent does not
/// start, and the lead reads why in one sentence instead of a failed part.
#[tokio::test]
async fn a_part_too_late_to_do_its_job_does_not_start() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0..=11 => vec![call(
                &format!("n{turn}"),
                "web_fetch",
                json!({"url": NODE_PAGES[turn % 3].0}),
            )],
            12 => vec![call(
                "p",
                "start_part",
                json!({"title":"Upgrade risks","helper":"research","goal":"Breaking changes from 22 to 24"}),
            )],
            _ => {
                assert!(seen.contains("Part Upgrade risks did not start"), "{seen}");
                vec![call(
                    "f",
                    "finish",
                    json!({"reply":{"headline":"What Node.js 24 changed","text":"AsyncLocalStorage now uses AsyncContextFrame by default."},"reply_sources":["s1"]}),
                )]
            }
        }
    }
    let run = scripted_on_page(
        NODE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        node_page,
        node_read,
    )
    .await;
    assert!(run.parts.is_empty(), "{:?}", run.parts);
    let (_, headline, ..) = reply_of(&run);
    assert_eq!(headline, "What Node.js 24 changed");
}

const CHOICE_REQUEST: &str =
    "SwiftLaunch or KeyLaunch: which should I pick? Keep the answer short and name the one you would choose.";
/// Six launcher pages with prices amid navigation and other page text.
const LAUNCHER_PAGES: [Page; 6] = [
    (
        "https://www.swift-launch.example.com/pricing",
        "SwiftLaunch Pricing",
        970,
        &[
            "SwiftLaunch Pro costs 8 USD per month, billed annually.",
            "Get product updates and news in your inbox. No spam.",
        ],
    ),
    (
        "https://www.swift-launch.example.com/",
        "SwiftLaunch",
        971,
        &[
            "SwiftLaunch is a blazingly fast, totally extendable launcher.",
            "Mastering Quicklinks in SwiftLaunch",
            "⌘2",
        ],
    ),
    (
        "https://www.key-launch.example.org/",
        "KeyLaunch",
        972,
        &[
            "KeyLaunch is an award-winning productivity app for macOS.",
            "Get product updates and news in your inbox. No spam.",
        ],
    ),
    (
        "https://www.key-launch.example.org/powerpack/",
        "KeyLaunch Powerpack",
        973,
        &[
            "A single Powerpack licence costs £34 and includes free updates for v5.",
            "Buy Powerpack",
        ],
    ),
    (
        "https://www.key-launch.example.org/help/why-choose-alfred/",
        "Why choose KeyLaunch",
        974,
        &["KeyLaunch works offline and keeps your data on your Mac."],
    ),
    (
        "https://manual.swift-launch.example.com/billing",
        "SwiftLaunch Manual: Billing",
        975,
        &[
            "Pricing USD: 8 per month for Pro",
            "Mastering Quicklinks in SwiftLaunch",
        ],
    ),
];
const LAUNCHER_FIELDS: [&str; 3] = [
    "pricing usd",
    "platform support",
    "distinctive capabilities",
];

fn launcher_page(shell: &mut crate::Shell, command: crate::Command) {
    serve_page(&LAUNCHER_PAGES, shell, command)
}

fn launcher_read(
    _: crate::work_runtime::WorkAttemptProbe,
    request: WorkAgentBrowseRequest,
) -> WorkBrowserOutcome {
    read_page(&LAUNCHER_PAGES, request)
}

fn launcher_fetches(pages: std::ops::Range<usize>) -> Vec<WorkModelPart> {
    pages
        .map(|i| {
            call(
                &format!("l{i}"),
                "web_fetch",
                json!({"url": LAUNCHER_PAGES[i].0, "intent": "Reading the plans", "field": "pricing usd"}),
            )
        })
        .collect()
}

fn launcher_plan() -> WorkModelPart {
    call(
        "plan",
        "plan_comparison",
        json!({"fields": LAUNCHER_FIELDS, "candidates": ["SwiftLaunch", "KeyLaunch"]}),
    )
}

fn launcher_reply() -> WorkModelPart {
    call(
        "f",
        "finish",
        json!({"title":"SwiftLaunch vs KeyLaunch","reply":{
            "headline":"I would pick SwiftLaunch",
            "text":"SwiftLaunch Pro costs 8 USD per month, while an KeyLaunch Powerpack licence costs £34 once; SwiftLaunch is the one I would choose for its extensions."
        },"reply_sources":["s1","s4"]}),
    )
}

fn page_of(index: usize) -> WorkArtifactId {
    WorkArtifactId::from(LAUNCHER_PAGES[index].2)
}

/// The verdict includes the observed price and marks the recommended option.
#[tokio::test]
async fn a_choice_ends_with_the_leads_pick_and_the_valued_field_only() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => {
                let mut calls = vec![launcher_plan()];
                calls.extend(launcher_fetches(0..3));
                calls
            }
            1 => launcher_fetches(3..6),
            2 => vec![
                // Each price cited to the option's home page, which does not
                // hold it: the one read page that does is cited instead.
                call(
                    "r1",
                    "record_candidate",
                    json!({"source":"s1","name":"SwiftLaunch","facts":[{"field":"pricing usd","value":"8 USD per month","source":"s2"}]}),
                ),
                call(
                    "r2",
                    "record_candidate",
                    json!({"source":"s3","name":"KeyLaunch","facts":[{"field":"pricing usd","value":"£34","source":"s3"},{"field":"platform support","value":"Windows and Linux","source":"s3"}]}),
                ),
            ],
            3 => {
                assert!(seen.contains("Recorded c1"), "{seen}");
                assert!(seen.contains("Left empty: platform support"), "{seen}");
                vec![launcher_reply()]
            }
            _ => panic!("the run finished at turn 3: {seen}"),
        }
    }
    let run = scripted_on_page(
        CHOICE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        launcher_page,
        launcher_read,
    )
    .await;
    let (reply, headline, text, _) = reply_of(&run);
    assert_eq!(headline, "I would pick SwiftLaunch");
    assert!(!text.contains("before choosing"), "{text}");
    let cited: Vec<_> = reply.evidence.iter().map(|l| l.extraction_id).collect();
    assert_eq!(cited, [page_of(0), page_of(3)]);
    let (columns, rows) = run
        .artifacts
        .iter()
        .find_map(|a| match &a.data {
            WorkArtifactDataV1::Sheet { columns, rows, .. } => Some((columns, rows)),
            _ => None,
        })
        .expect("a table of the valued field");
    let labels: Vec<_> = columns.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Option", "pricing usd"]);
    assert_eq!(rows.len(), 2);
    let publish = run
        .steps
        .iter()
        .rev()
        .find_map(|s| s.local.as_ref().and_then(|l| l.comparison.clone()))
        .expect("the comparison contract");
    let pick = publish
        .candidates
        .iter()
        .find(|c| Some(&c.id) == publish.recommended.as_ref())
        .expect("a pick");
    assert_eq!(pick.name, "SwiftLaunch");
    assert_eq!(run.status, WorkExecutionStatus::Completed);
    let finish = run.steps.last().unwrap();
    assert!(
        matches!(
            &finish.kind,
            WorkStepKindV1::Finish {
                answered: true,
                budget_ended: false,
                ..
            }
        ),
        "{:?}",
        finish.note
    );
    assert!(!finish
        .note
        .as_deref()
        .unwrap_or("")
        .contains("before choosing"));
    let turns = run
        .steps
        .iter()
        .filter(|s| matches!(s.kind, WorkStepKindV1::Turn) && s.part.is_none())
        .count();
    assert!(turns <= 8, "{turns} lead turns");
}

/// A lead that keeps calling the field tool without effect after every
/// option was read is asked once for its answer, then the run ends on the
/// labeled findings, never on page furniture.
#[tokio::test]
async fn a_comparison_stuck_on_its_first_field_is_asked_once_then_ends_on_labeled_findings() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => {
                let mut calls = vec![launcher_plan()];
                calls.extend(launcher_fetches(0..3));
                calls
            }
            1 => launcher_fetches(3..6),
            _ => {
                if turn > 4 {
                    assert!(seen.contains("Every option has a page read"), "{seen}");
                }
                vec![call(
                    "r",
                    "record_candidate",
                    json!({"source":"s99","name":"SwiftLaunch","facts":[]}),
                )]
            }
        }
    }
    let run = scripted_on_page(
        CHOICE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        launcher_page,
        launcher_read,
    )
    .await;
    let (_, _, text, points) = reply_of(&run);
    let said = format!("{text} {}", points.join(" "));
    for clutter in [
        "No spam",
        "Quicklinks",
        "⌘",
        "award-winning",
        "Buy Powerpack",
        "before choosing",
    ] {
        assert!(!said.contains(clutter), "{said}");
    }
    assert!(
        points
            .iter()
            .any(|p| p.starts_with("SwiftLaunch — Pricing USD: 8 per month"))
            || text.starts_with("I read"),
        "{said}"
    );
    let turns = run
        .steps
        .iter()
        .filter(|s| matches!(s.kind, WorkStepKindV1::Turn) && s.part.is_none())
        .count();
    assert!(turns < 16, "{turns} lead turns");
}

/// A verdict before one named option was read is held once, naming it.
#[tokio::test]
async fn a_verdict_before_an_option_was_read_is_held_once_naming_it() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => {
                let mut calls = vec![launcher_plan()];
                calls.extend(launcher_fetches(0..2));
                calls
            }
            1 => vec![call(
                "f",
                "finish",
                json!({"title":"SwiftLaunch vs KeyLaunch","reply":{"headline":"I would pick SwiftLaunch","text":"SwiftLaunch Pro costs 8 USD per month."},"reply_sources":["s1"]}),
            )],
            2 => {
                assert!(
                    seen.contains("Read a page of KeyLaunch before giving the verdict"),
                    "{seen}"
                );
                launcher_fetches(2..4)
            }
            3 => vec![launcher_reply()],
            _ => panic!("the run finished at turn 3"),
        }
    }
    let run = scripted_on_page(
        CHOICE_REQUEST,
        Arc::new(NodeModel(turns)),
        &Search,
        launcher_page,
        launcher_read,
    )
    .await;
    let (_, headline, ..) = reply_of(&run);
    assert_eq!(headline, "I would pick SwiftLaunch");
    assert_eq!(
        run.artifacts
            .iter()
            .filter(|a| a.data.kind_name() == "reply")
            .count(),
        1
    );
}

/// The first verdict has no page evidence and must be held until the options are read.
const MARKETS: [&str; 2] = [
    "https://market.example.com/",
    "https://www.trade.example.org/",
];
const FEES: [&str; 2] = [
    "Harbor Market seller fees: 5 to 15 percent commission",
    "TradeBay seller fees: 7 to 15 percent referral fee",
];

fn market_evidence(shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        if let Some(index) = (0..MARKETS.len())
            .find(|i| link.extraction_id == WorkArtifactId::from(902 + *i as u128))
        {
            let profile = shell.windows.focused().unwrap().profile;
            let preview = WorkEvidencePreviewV1 {
                version: 1,
                link: link.clone(),
                origin: url::Url::parse(MARKETS[index])
                    .unwrap()
                    .origin()
                    .ascii_serialization(),
                role: "paragraph".into(),
                text: FEES[index].into(),
                truncated: false,
                source_bytes: FEES[index].len().to_string(),
                link_destination: None,
                source: WorkEvidenceSourceV1::PublicPage {
                    url: MARKETS[index].into(),
                    title: ["Harbor Market", "TradeBay"][index].into(),
                },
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

fn market_page(
    _: crate::work_runtime::WorkAttemptProbe,
    request: WorkAgentBrowseRequest,
) -> WorkBrowserOutcome {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        panic!("unexpected visit")
    };
    let index = MARKETS
        .iter()
        .position(|page| page == url)
        .unwrap_or_else(|| panic!("an unexpected page: {url}"));
    let mut answer = notes(request, FEES[index]);
    answer.artifacts[0].evidence[0].extraction_id = WorkArtifactId::from(902 + index as u128);
    answer
}

fn market_turns(turn: usize, seen: &str, plan: Value) -> Vec<WorkModelPart> {
    match turn {
        0 => vec![call(
            "skill",
            "load_skill",
            json!({"name": "compare-and-choose"}),
        )],
        1 => vec![call("plan", "plan_comparison", plan)],
        2 => {
            assert!(!seen.contains("must come from the request"), "{seen}");
            vec![call(
                "f",
                "finish",
                json!({"title": "Harbor Market vs TradeBay", "reply": {"headline": "Pick Harbor Market for buying supplies",
                "text": "Harbor Market is my pick for buying supplies. No source pages were available in this run."}}),
            )]
        }
        3 => {
            assert!(
                seen.contains("read before you answer") || seen.contains("Read a page of"),
                "{seen}"
            );
            let mut calls: Vec<WorkModelPart> = Vec::new();
            if seen.contains("Correct the plan") {
                calls.push(call(
                    "plan2",
                    "plan_comparison",
                    json!({"fields": ["seller fees"], "candidates": ["Harbor Market", "TradeBay"]}),
                ));
            }
            calls.extend(MARKETS.iter().enumerate().map(|(i, url)| {
                call(
                    &format!("w{i}"),
                    "web_fetch",
                    json!({"url": url, "intent": "Checking seller fees", "field": "seller fees"}),
                )
            }));
            calls
        }
        4 => ["Harbor Market", "TradeBay"]
            .iter()
            .zip(["5 to 15 percent commission", "7 to 15 percent referral fee"])
            .enumerate()
            .map(|(i, (name, value))| {
                let source = format!("s{}", i + 1);
                call(
                    &format!("c{i}"),
                    "record_candidate",
                    json!({"source": source, "name": name,
                    "facts": [{"field": "seller fees", "value": value, "source": source}]}),
                )
            })
            .collect(),
        5 => vec![call(
            "end",
            "finish",
            json!({"winner": "c1", "title": "Harbor Market vs TradeBay"}),
        )],
        _ => panic!("the comparison did not finish: {seen}"),
    }
}

async fn landed_cited(turns: fn(usize, &str) -> Vec<WorkModelPart>) {
    let run = scripted_on_page(
        "Harbor Market vs TradeBay",
        Arc::new(StreamedTurns(turns)),
        &Search,
        market_evidence,
        market_page,
    )
    .await;
    let read: Vec<&str> = run
        .steps
        .iter()
        .filter_map(|s| match (&s.kind, s.status) {
            (WorkStepKindV1::Read { url, .. }, WorkStepStatus::Succeeded) => Some(url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        read.len(),
        2,
        "it read before it finished: {:?}",
        run.steps
            .iter()
            .map(|s| (s.kind.clone(), s.status, s.note.clone()))
            .collect::<Vec<_>>()
    );
    let kinds: Vec<&str> = run.artifacts.iter().map(|a| a.data.kind_name()).collect();
    let compared = run
        .artifacts
        .iter()
        .find(|a| {
            matches!(
                a.data,
                WorkArtifactDataV1::ComparisonMatrix { .. } | WorkArtifactDataV1::Sheet { .. }
            )
        })
        .unwrap_or_else(|| panic!("a comparison object: {kinds:?}"));
    assert!(
        !compared.evidence.is_empty(),
        "the comparison cites its pages"
    );
    assert!(
        run.artifacts.iter().all(|a| !matches!(&a.data,
            WorkArtifactDataV1::Reply { text, .. } if text.contains("No source pages"))),
        "no general-knowledge reply stands: {kinds:?}"
    );
}

#[tokio::test]
async fn a_comparison_that_read_nothing_reads_before_it_lands_as_a_cited_comparison() {
    fn guessed_site(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        market_turns(
            turn,
            seen,
            json!({"fields": ["seller fees"], "candidates": ["Harbor Market", "TradeBay"],
            "required_sites": ["market.example.com", "trade.example.org"]}),
        )
    }
    fn refused_plan(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        market_turns(
            turn,
            seen,
            json!({"fields": ["seller fees and commission rates"], "candidates": ["Harbor Market", "TradeBay"]}),
        )
    }
    landed_cited(guessed_site).await;
    landed_cited(refused_plan).await;
}
