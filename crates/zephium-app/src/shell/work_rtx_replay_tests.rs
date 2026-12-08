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

const SSD: &str = "https://www.samsung.com/portable-ssd/t7";
const SHOP: &str = "https://allegro.pl/listing";

fn cited_page(shell: &mut crate::Shell, command: crate::Command) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        let pages = PAGES.into_iter().zip(CARDS).chain([(SSD, "Samsung T7")]);
        if let Some((index, (url, name))) = pages.enumerate().find(|(i, _)| {
            link.extraction_id == WorkArtifactId::from(902 + *i as u128) && link.source_id == 1
        }) {
            let text = match index {
                0 => "VRAM: 32 GB",
                4 => "Capacity: 500 GB",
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
                truncated: false,
                source_bytes: text.len().to_string(),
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
                assert!(seen.contains("does not verify"),"{seen}");
                CARDS.iter().enumerate().map(|(i,name)|{
                    let source=format!("s{}",i+1);
                    call(&format!("row{i}"),"record_candidate",json!({"source":source,"name":name,"facts":[{"field":"vram","value":if i==0{"32 GB"}else{"24 GB"},"source":source}]}))
                }).collect()
            }
            4=>vec![fetch("unnecessary","https://www.nvidia.com/unnecessary")],
            5=>{assert!(seen.contains("Name the missing field"),"{seen}");vec![call("bad","finish",json!({"winner":"c1","reply":{"headline":"Choose RTX 4090"},"title":"GPU memory"}))]}
            6=>{assert!(seen.contains("one winner id"),"{seen}");vec![call("end","finish",json!({"winner":"c1","title":"GPU memory"}))]}
            _=>panic!("comparison failed to finish: {seen}")
        }
    }
    let run = scripted_on_page(
        "Compare RTX 5090, RTX 4090, RTX 3090 and RX 7900 XTX for local AI",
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
    assert_eq!(result.candidates[0].name, "RTX 5090");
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
        matches!(&objects[0].data,WorkArtifactDataV1::Reply{headline,text,..} if headline=="RTX 5090" && text.contains("32 GB"))
    );
    assert!(
        matches!(&objects[1].data,WorkArtifactDataV1::Sheet{rows,..} if rows.len()==4 && rows[0].cells==["RTX 5090","32 GB"])
    );
    assert!(
        matches!(&objects[2].data,WorkArtifactDataV1::Plot{series,..} if series[0].points[0].x=="RTX 5090" && series[0].points[0].y.as_deref()==Some("32"))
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
                json!({"fields":["capacity","price"],"candidates":["Samsung T7"],"required_sites":["allegro.pl"]}),
            )],
            1 => vec![call(
                "read",
                "web_fetch",
                json!({"url":SSD,"intent":"Checking the T7 capacity","field":"capacity"}),
            )],
            2 => vec![call(
                "record",
                "record_candidate",
                json!({"source":"s1","name":"Samsung T7","facts":[{"field":"capacity","value":"500 GB","source":"s1"}]}),
            )],
            3 => vec![call(
                "shop",
                "web_fetch",
                json!({"url":SHOP,"intent":"Checking the price on Allegro","field":"price"}),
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
        "Recommend a 500 GB SSD on Allegro with a price",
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
        matches!(end.local.as_ref().and_then(|l|l.continuation.as_ref()),Some(zephium_core::work::comparison::WorkContinuationV1::OpenSite{site,reason:WorkReadFailure::Challenge}) if site=="allegro.pl")
    );
    assert!(run.artifacts.iter().any(|a|matches!(&a.data,WorkArtifactDataV1::Picks{items,..} if items[0].recommended && items[0].price.is_none() && items[0].facts[0].value=="500 GB")));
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
            "Explain how GPU memory affects model size",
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
        "Summarize Nvidia and AMD GPU memory",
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
