//! The lead's one question and a part that keeps going: asked once before
//! any part, never ended by "Decide for me", a reply that only asks sent
//! back to ask, and a blocked browser part sent the next way by the app.
use super::*;

const DECIDE: &str = "Decide for me";
const TRIP: &str = "Plan my whole trip from Dublin to Lisbon, 1 person";
const STAY: &str = "Find a place to stay in Lisbon from 8 to 15 October 2030, 1 adult";

type LeadTurns = fn(usize, &str) -> Vec<WorkModelPart>;
type HelperTurn = fn(usize, &str) -> Vec<WorkModelPart>;

/// A lead scripted by turn and a helper that answers by turn from its brief;
/// a helper turn with nothing to say is a call the provider refuses.
struct Scripted(LeadTurns, HelperTurn);
impl WorkModelClient for Scripted {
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
                (self.0)(turn, &results(&request))
            } else {
                let brief = match request.messages.first() {
                    Some(WorkModelMessage::User(parts)) => parts
                        .iter()
                        .filter_map(|p| match p {
                            WorkModelPart::Text(text) => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                let said = (self.1)(turn, &brief);
                if said.is_empty() {
                    return Err(WorkModelError::PlanLimit);
                }
                said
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

fn nothing(_: usize, _: &str) -> Vec<WorkModelPart> {
    vec![call(
        "h",
        "finish",
        json!({"summary": "Nothing loaded", "digest": "The results page did not load.", "found": false,
        "need": {"kind": "retry", "target": "https://www.airbnb.com/"}}),
    )]
}

/// Airbnb will not load; Booking.com's results give three homes.
fn booking_reads(_: usize, brief: &str) -> Vec<WorkModelPart> {
    let booking = brief.find("booking.com/searchresults");
    let airbnb = brief.find("airbnb.com/s/");
    if booking.is_some() && airbnb.is_none_or(|a| booking < Some(a)) {
        return vec![call(
            "h",
            "finish",
            json!({"summary": "3 homes", "digest": "Three homes near the Gothic Quarter on Booking.com.", "found": true}),
        )];
    }
    nothing(0, brief)
}

async fn replay(
    objective: &str,
    lead: LeadTurns,
    helper: HelperTurn,
    answer: Option<&'static str>,
) -> WorkExecutionFact {
    Box::pin(replay_with(objective, lead, helper, answer, entry_page)).await
}

async fn replay_with<F>(
    objective: &str,
    lead: LeadTurns,
    helper: HelperTurn,
    answer: Option<&'static str>,
    pages: fn(WorkAgentBrowseRequest) -> F,
) -> WorkExecutionFact
where
    F: std::future::Future<Output = Result<WorkBrowserOutcome, WorkError>> + Send,
{
    Box::pin(replay_client(
        objective,
        Arc::new(Scripted(lead, helper)),
        answer,
        pages,
    ))
    .await
}

async fn replay_client<F>(
    objective: &str,
    client: Arc<dyn WorkModelClient>,
    answer: Option<&'static str>,
    pages: fn(WorkAgentBrowseRequest) -> F,
) -> WorkExecutionFact
where
    F: std::future::Future<Output = Result<WorkBrowserOutcome, WorkError>> + Send,
{
    let store = Arc::new(zephium_store::SqliteStore::in_memory().unwrap());
    let (mut shell, queue, handle, profile) = fixture(store);
    let create = handle
        .work_document(WorkIntent::Create {
            objective: objective.into(),
        })
        .unwrap();
    let work = create.work_id().unwrap();
    drive(&mut shell, &queue, create).await.unwrap();
    let model = LeadModel {
        client,
        ..model(Arc::new(Script {
            calls: Mutex::new(Vec::new()),
        }))
    };
    let models = WorkLeadModels {
        lead: model.clone(),
        page: model.clone(),
        light: model,
    };
    let answering = answer.map(|answer| answer_asks(&handle, profile, work, answer));
    let done = drive(
        &mut shell,
        &queue,
        WorkLeadService::new(handle.clone()).run(
            profile,
            command(work, WorkRevision::INITIAL),
            None,
            models,
            &Search,
            |_, request| pages(request),
            |_| {},
        ),
    )
    .await
    .unwrap();
    if let Some(answering) = answering {
        answering.abort();
    }
    done.executions[0].clone()
}

fn questions(run: &WorkExecutionFact) -> Vec<(Vec<String>, Option<String>)> {
    run.steps
        .iter()
        .filter_map(|s| match &s.kind {
            WorkStepKindV1::Ask {
                options,
                answer,
                purpose: Some(WorkAskPurposeV1::Question),
                ..
            } => Some((options.clone(), answer.clone())),
            _ => None,
        })
        .collect()
}

fn replies(run: &WorkExecutionFact) -> Vec<(String, String)> {
    run.artifacts
        .iter()
        .filter_map(|a| match &a.data {
            WorkArtifactDataV1::Reply { headline, text, .. } => {
                Some((headline.clone(), text.clone()))
            }
            _ => None,
        })
        .collect()
}

fn ask_dates() -> WorkModelPart {
    call(
        "q",
        "ask",
        json!({"prompt": "When do you travel, and on what budget?",
        "options": ["8 to 15 October, under €1,350", "Mid-November, under €2,200"]}),
    )
}

fn assumed_reply(id: &str) -> WorkModelPart {
    call(
        id,
        "finish",
        json!({"title": "Lisbon trip", "reply": {"headline": "Lisbon, 8 to 15 October",
        "text": "I planned around 8 to 15 October and €1,350, as you left the dates to me."}}),
    )
}

#[tokio::test]
async fn a_trip_without_dates_asks_once_and_decide_for_me_goes_on() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![
                ask_dates(),
                call(
                    "p",
                    "start_part",
                    json!({"title": "Stay", "helper": "browser", "service": "airbnb.com", "goal": "Homes in Lisbon"}),
                ),
            ],
            1 => {
                assert!(seen.contains("The person left it to you"), "{seen}");
                assert!(seen.contains("wait for the person's answer"), "{seen}");
                vec![ask_dates()]
            }
            2 => {
                assert!(
                    seen.contains("Not asked: the person is asked once"),
                    "{seen}"
                );
                vec![assumed_reply("f")]
            }
            _ => panic!("the run finished at turn 2: {seen}"),
        }
    }
    let run = replay(TRIP, turns, nothing, Some(DECIDE)).await;
    let asked = questions(&run);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (options, answer) = &asked[0];
    assert_eq!(options.len(), 3);
    assert_eq!(options.last().map(String::as_str), Some(DECIDE));
    assert_eq!(answer.as_deref(), Some(DECIDE));
    assert!(run.parts.is_empty(), "{:?}", run.parts);
    assert_eq!(
        replies(&run).first().map(|r| r.0.as_str()),
        Some("Lisbon, 8 to 15 October")
    );
}

#[tokio::test]
async fn a_reply_that_only_asks_at_the_start_is_sent_back_to_ask_once() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "r",
                "create",
                json!({"kind": "reply", "title": "Your trip", "data": {"headline": "Pick dates and budget",
                "text": "Which dates do you travel? What is your budget?"}}),
            )],
            1 => {
                assert!(seen.contains("Put the question to them with ask"), "{seen}");
                vec![ask_dates()]
            }
            2 => {
                assert!(
                    seen.contains("The person answered: 8 to 15 October, under €1,350"),
                    "{seen}"
                );
                vec![assumed_reply("f")]
            }
            _ => panic!("the run finished at turn 2: {seen}"),
        }
    }
    let run = replay(TRIP, turns, nothing, Some("8 to 15 October, under €1,350")).await;
    assert_eq!(questions(&run).len(), 1);
    let said = replies(&run);
    assert!(
        said.iter()
            .all(|(headline, _)| headline != "Pick dates and budget"),
        "{said:?}"
    );
}

fn stay_part() -> WorkModelPart {
    call(
        "p",
        "start_part",
        json!({"title": "Stay", "helper": "browser", "service": "airbnb.com",
        "goal": "Homes in Lisbon for the dates",
        "search": {"place": "Lisbon", "checkin": "2030-10-08", "checkout": "2030-10-15", "adults": 1}}),
    )
}

#[tokio::test]
async fn a_blocked_browser_part_goes_on_to_the_next_site_and_succeeds() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => {
                assert!(seen.contains("done: 3 homes"), "{seen}");
                assert!(!seen.contains("could not do its job"), "{seen}");
                vec![call(
                    "f",
                    "finish",
                    json!({"title": "Lisbon stay", "reply": {"headline": "Three homes in Lisbon",
                    "text": "Booking.com had three homes near the Gothic Quarter."}}),
                )]
            }
            _ => panic!("the run finished at turn 1: {seen}"),
        }
    }
    let run = replay(STAY, turns, booking_reads, Some("Allow")).await;
    let stay = &run.parts[0];
    assert_eq!(stay.state, WorkPartStateV1::Done, "{stay:?}");
    assert_eq!(
        stay.service.as_ref().and_then(|s| s.host.as_deref()),
        Some("booking.com")
    );
}

#[tokio::test]
async fn a_part_that_fails_every_way_ends_in_one_line_and_no_essay() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => {
                assert!(
                    seen.contains("Couldn't get places to stay from the two stay sites I tried or a web search"),
                    "{seen}"
                );
                vec![WorkModelPart::Text("Thinking.".into())]
            }
            _ => vec![WorkModelPart::Text("Thinking.".into())],
        }
    }
    let run = replay(STAY, turns, nothing, Some("Allow")).await;
    assert_eq!(run.parts.len(), 1);
    assert_eq!(run.parts[0].state, WorkPartStateV1::Failed);
    // Its row names each site it was sent to, in one line.
    let line = run.parts[0].summary.as_deref().unwrap_or_default();
    assert!(
        line.contains("Airbnb") && line.contains("Booking"),
        "{:?}",
        run.parts[0]
    );
    assert!(!line.contains("Source unavailable"), "{line}");
    let said = replies(&run);
    assert_eq!(said.len(), 1, "{said:?}");
    let (headline, text) = &said[0];
    assert_ne!(headline, "What the pages show");
    assert_ne!(headline, "Partial findings");
    assert!(
        text.contains("Couldn't get places to stay from the two stay sites I tried"),
        "{text}"
    );
    let Some(WorkArtifactDataV1::Reply { points, .. }) = run
        .artifacts
        .iter()
        .find(|a| a.data.kind_name() == "reply")
        .map(|a| &a.data)
    else {
        panic!("the reply")
    };
    assert!(points.is_empty(), "{points:?}");
}

/// Every page a replayed part reads gives one cited finding.
async fn entry_page(request: WorkAgentBrowseRequest) -> Result<WorkBrowserOutcome, WorkError> {
    Ok(notes(
        request,
        "EU citizens need a national ID card or passport.",
    ))
}

#[tokio::test]
async fn a_part_that_read_a_page_with_findings_is_done_when_its_next_call_is_refused() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "p",
                "start_part",
                json!({"title": "Entry", "helper": "research",
                "goal": "Entry documents for Portugal (passport or national ID)"}),
            )],
            1 => {
                assert!(!seen.contains("Nothing matched"), "{seen}");
                assert!(!seen.contains("could not do its job"), "{seen}");
                vec![assumed_reply("f")]
            }
            _ => panic!("the run finished at turn 1: {seen}"),
        }
    }
    fn entry(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "s",
                "web_search",
                json!({"query": "Portugal entry passport or ID"}),
            )],
            1 => vec![call(
                "r",
                "read",
                json!({"url": "https://travel.example.com/entry"}),
            )],
            _ => Vec::new(),
        }
    }
    let run = replay(TRIP, turns, entry, Some(DECIDE)).await;
    let part = &run.parts[0];
    let read = run
        .steps
        .iter()
        .filter(|s| {
            s.part == Some(part.id)
                && matches!(s.kind, WorkStepKindV1::Read { .. })
                && s.status == WorkStepStatus::Succeeded
                && !s.artifacts.is_empty()
        })
        .count();
    assert_eq!(read, 1, "{:?}", run.steps);
    assert_eq!(part.state, WorkPartStateV1::Done, "{part:?}");
    assert_eq!(part.need, None, "{part:?}");
    assert!(
        part.summary
            .as_deref()
            .is_some_and(|summary| !summary.starts_with("Nothing matched")),
        "{part:?}"
    );
}

/// A lodging results fixture with eleven homes, each with its
/// photo, nightly price and rating.
async fn homes_page(request: WorkAgentBrowseRequest) -> Result<WorkBrowserOutcome, WorkError> {
    let WorkStepKindV1::Read { url, .. } = &request.step else {
        return entry_page(request).await;
    };
    if !url.contains("airbnb.com") {
        return entry_page(request).await;
    }
    let subjects: Vec<Value> = (1..=11)
        .map(|n| {
            json!({"name": format!("Lisbon home {n}"),
            "homepage": format!("https://www.airbnb.com/rooms/{}", 1000 + n),
            "image_candidates": [format!("https://images.example.com/stays/home-{n}.jpeg")],
            "media_attempted": false})
        })
        .collect();
    let cells: Vec<Value> = (1..=11u16)
        .map(|n| {
            json!([
                {"value": {"kind": "text", "text": format!("€{} night", 60 + n * 5)}, "evidence": [n - 1]},
                {"value": {"kind": "text", "text": format!("4.{} ({} reviews)", 99 - n, 20 + n)}, "evidence": [n - 1]}
            ])
        })
        .collect();
    let data: WorkArtifactDataV1 = serde_json::from_value(json!({
        "kind": "comparison_matrix", "subjects": subjects,
        "criteria": [{"name": "price", "kind": {"kind": "text"}}, {"name": "rating", "kind": {"kind": "text"}}],
        "cells": cells
    }))
    .unwrap();
    Ok(outcome(
        None,
        vec![WorkArtifactDraft {
            output: request.output,
            title: "Lisbon stays".into(),
            data,
            evidence: (1..=11)
                .map(|n| WorkEvidenceLink {
                    extraction_id: WorkArtifactId::from(900),
                    source_id: n,
                })
                .collect(),
        }],
    ))
}

/// The stays part reads Airbnb's results once and finishes; other parts find nothing.
fn stay_reads(turn: usize, brief: &str) -> Vec<WorkModelPart> {
    if !brief.contains("Part: Stay") {
        return nothing(turn, brief);
    }
    let at = brief
        .find("https://www.airbnb.com/s/")
        .expect("the results page");
    let url: String = brief[at..]
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect();
    match turn {
        0 => vec![call(
            "h",
            "read",
            json!({"url": url, "records": {"title": "Lisbon stays", "max_items": 12,
            "columns": [{"name": "price", "value": {"kind": "text"}, "required": false},
            {"name": "rating", "value": {"kind": "text"}, "required": false}]}}),
        )],
        _ => vec![call(
            "f",
            "finish",
            json!({"summary": "11 homes", "digest": "Eleven homes in Lisbon.", "found": true}),
        )],
    }
}

fn picks_of(run: &WorkExecutionFact) -> Vec<&WorkArtifactV1> {
    run.artifacts
        .iter()
        .filter(|a| matches!(a.data, WorkArtifactDataV1::Picks { .. }))
        .collect()
}

#[tokio::test]
async fn a_run_out_of_turns_still_shows_the_homes_its_stays_part_read() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![
                stay_part(),
                call(
                    "fl",
                    "start_part",
                    json!({"title": "Flights", "helper": "browser", "service": "kayak.com",
                    "goal": "Return flights Dublin to Lisbon, 8 to 15 October"}),
                ),
            ],
            _ => vec![WorkModelPart::Text("Thinking.".into())],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let stay = run.parts.iter().find(|p| p.title == "Stay").unwrap();
    assert_eq!(stay.state, WorkPartStateV1::Done, "{stay:?}");
    let picks: Vec<_> = run
        .artifacts
        .iter()
        .filter_map(|a| match &a.data {
            WorkArtifactDataV1::Picks { items, .. } => Some(items),
            _ => None,
        })
        .collect();
    assert_eq!(picks.len(), 1, "{:?}", run.artifacts);
    let items = picks[0];
    assert_eq!(
        items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
        ["Lisbon home 1", "Lisbon home 2", "Lisbon home 3"]
    );
    assert!(items.iter().all(|i| !i.recommended));
    for item in items {
        assert!(item.price.is_some(), "{:?}", serde_json::to_value(item));
        // A rating as the page worded it is a fact the card draws as stars.
        assert!(
            item.rating.is_some() || item.facts.iter().any(|fact| fact.label == "Rating"),
            "{:?}",
            serde_json::to_value(item)
        );
        assert!(!item.image_candidates.is_empty(), "{item:?}");
    }
    assert!(
        !run.artifacts
            .iter()
            .any(|a| matches!(a.data.kind_name(), "sheet" | "table" | "document")),
        "{:?}",
        run.artifacts
            .iter()
            .map(|a| a.data.kind_name())
            .collect::<Vec<_>>()
    );
    let said = replies(&run);
    assert_eq!(said.len(), 1, "{said:?}");
    let (_, text) = &said[0];
    assert_eq!(text.matches("light").count(), 1, "{text}");
}

#[tokio::test]
async fn a_stays_part_places_its_three_homes_and_the_lead_only_marks_one() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => {
                let at = seen.find(" picks \"").expect("the part placed its picks");
                let id = seen[..at]
                    .rsplit(|c: char| c.is_whitespace())
                    .next()
                    .unwrap();
                vec![call(
                    "r",
                    "revise",
                    json!({"id": id, "data": {"records": [{"source": "r1"},
                    {"source": "r2", "recommended": true, "annotation": "Best rated for the price."},
                    {"source": "r3"}]}}),
                )]
            }
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A home in Lisbon",
                "text": "Lisbon home 2 is the best rated for the price."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let picks = picks_of(&run);
    assert_eq!(
        picks.len(),
        2,
        "the part's picks and the lead's one revision"
    );
    assert!(picks[0].part.is_some() && picks[0].revises.is_none());
    assert_eq!(picks[1].revises, Some(picks[0].id));
    let WorkArtifactDataV1::Picks { items, .. } = &picks[1].data else {
        unreachable!()
    };
    let marked: Vec<_> = items.iter().filter(|i| i.recommended).collect();
    assert_eq!(marked.len(), 1);
    assert_eq!(marked[0].name, "Lisbon home 2");
    assert!(marked[0].why.is_some());
    assert_eq!(items.len(), 3);
}

/// The stays part reads its rows, then writes six of them as its own picks before finishing.
fn stay_reads_and_picks(turn: usize, brief: &str) -> Vec<WorkModelPart> {
    if !brief.contains("Part: Stay") || turn != 1 {
        return stay_reads(turn, brief);
    }
    let homes: Vec<Value> = (1..=6)
        .map(|n| {
            json!({"name": format!("Lisbon home {n}"), "subtitle": "Private room · Lisbon",
        "price": {"display": format!("€{} total", 460 + n)}, "recommended": n == 1})
        })
        .collect();
    vec![call(
        "p",
        "create",
        json!({"kind": "picks", "title": "Lisbon stays · Oct 8–15", "data": {"items": homes}}),
    )]
}

#[tokio::test]
async fn a_stays_part_that_writes_its_own_picks_still_shows_one_group_of_three() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A home in Lisbon",
                "text": "Take Lisbon home 1 for €461."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads_and_picks,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let picks = picks_of(&run);
    assert_eq!(
        picks.len(),
        1,
        "one stays object: {:?}",
        picks.iter().map(|p| &p.title).collect::<Vec<_>>()
    );
    assert!(picks[0].part.is_some());
    let WorkArtifactDataV1::Picks { items, .. } = &picks[0].data else {
        unreachable!()
    };
    assert_eq!(items.len(), 3);
}

/// Six records of the part's rows, the fifth marked: the lead writes them as its own group.
fn six_homes() -> Value {
    json!({"records": [{"source": "r1"}, {"source": "r2"}, {"source": "r3"}, {"source": "r4"},
    {"source": "r5", "recommended": true, "annotation": "Quietest street for the price."},
    {"source": "r6"}]})
}

fn one_group_of_three(run: &WorkExecutionFact) {
    let picks = picks_of(run);
    assert_eq!(picks.len(), 2, "the part's picks and one revision of them");
    assert!(picks[0].part.is_some());
    assert_eq!(picks[1].revises, Some(picks[0].id));
    assert_eq!(picks[1].part, picks[0].part);
    let WorkArtifactDataV1::Picks { items, .. } = &picks[1].data else {
        unreachable!()
    };
    assert_eq!(items.len(), 3, "a part's picks hold three places");
    let marked: Vec<_> = items.iter().filter(|i| i.recommended).collect();
    assert_eq!(marked.len(), 1);
    assert_eq!(marked[0].name, "Lisbon home 5");
    assert!(marked[0].why.is_some());
}

#[tokio::test]
async fn a_lead_revising_the_parts_picks_with_six_rows_keeps_three_and_its_mark() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => {
                let at = seen.find(" picks \"").expect("the part placed its picks");
                let id = seen[..at]
                    .rsplit(|c: char| c.is_whitespace())
                    .next()
                    .unwrap();
                vec![call("r", "revise", json!({"id": id, "data": six_homes()}))]
            }
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A home in Lisbon",
                "text": "Take Lisbon home 5, the quietest street for the price."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    one_group_of_three(&run);
}

#[tokio::test]
async fn a_lead_creating_picks_from_the_parts_rows_revises_the_parts_group() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => vec![call(
                "c",
                "create",
                json!({"kind": "picks", "title": "Lisbon stays · Apr 10–20", "data": six_homes()}),
            )],
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A home in Lisbon",
                "text": "Take Lisbon home 5, the quietest street for the price."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    one_group_of_three(&run);
}

#[tokio::test]
async fn a_planned_comparison_yields_to_the_rows_its_part_read() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "plan",
                "plan_comparison",
                json!({"fields": ["price", "rating"], "candidates": []}),
            )],
            1 => vec![stay_part()],
            2 => vec![call(
                "c",
                "record_candidate",
                json!({"source": "r1", "name": "Lisbon home 1",
                "facts": [{"field": "price", "value": "€90", "source": "r1"}]}),
            )],
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon homes", "reply": {"headline": "Three homes in Lisbon",
                "text": "Take Lisbon home 1 for the price."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        "Find three homes in Lisbon on airbnb.com from 8 to 15 October 2030 and compare their prices and ratings",
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let picks = picks_of(&run);
    assert!(!picks.is_empty(), "the part's rows stand as cards");
    assert!(picks[0].part.is_some());
    let WorkArtifactDataV1::Picks { items, .. } = &picks.last().unwrap().data else {
        unreachable!()
    };
    assert_eq!(items.len(), 3);
    assert!(
        !run.artifacts
            .iter()
            .any(|a| matches!(a.data, WorkArtifactDataV1::Sheet { .. })),
        "no comparison table beside them"
    );
}

/// What a reply never says: the reading's own disclaimers.
const NEVER_SAID: &[&str] = &[
    "Entry note assumes",
    "search snapshots",
    "not bookings",
    "The selected",
    "weren't shown",
    "needs checking before booking",
];

#[tokio::test]
async fn a_reply_written_as_a_list_with_disclaimers_publishes_as_sentences() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A home in Lisbon",
                "text": "Stay at Lisbon home 1 for the week.\n- Book it this week\n- Entry note assumes Irish/EU citizenship.",
                "points": ["Prices are search snapshots, not bookings."]}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let reply = run
        .artifacts
        .iter()
        .find_map(|a| match &a.data {
            WorkArtifactDataV1::Reply { text, points, .. } => Some((text.clone(), points.clone())),
            _ => None,
        })
        .expect("a reply");
    assert!(reply.1.is_empty(), "no list: {:?}", reply.1);
    assert!(reply.0.contains("Book it this week."), "{}", reply.0);
    for said in NEVER_SAID {
        assert!(!reply.0.contains(said), "{said}: {}", reply.0);
    }
}

#[tokio::test]
async fn a_reply_that_names_nothing_is_sent_back_once_and_names_the_choice() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            1 => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "A week in Lisbon",
                "text": "The selected private room totals about €461. The return flight's schedule and the room's neighborhood weren't shown, so the all-in budget still needs checking before booking."}}),
            )],
            _ => {
                assert!(
                    seen.contains("Name the choice"),
                    "the lead is told to name it"
                );
                vec![call(
                    "f",
                    "finish",
                    json!({"title": "Lisbon stay", "reply": {"headline": "A week in Lisbon",
                    "text": "Stay at Lisbon home 1 for €461, its street not shown. Pack your ID card: Irish citizens need nothing more."}}),
                )]
            }
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let replies = replies(&run);
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(
        replies[0].1.contains("Lisbon home 1 for €461"),
        "{}",
        replies[0].1
    );
    for said in NEVER_SAID {
        assert!(!replies[0].1.contains(said), "{said}: {}", replies[0].1);
    }
}

#[tokio::test]
async fn a_lead_that_never_touches_the_parts_picks_finishes_with_them() {
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![stay_part()],
            _ => vec![call(
                "f",
                "finish",
                json!({"title": "Lisbon stay", "reply": {"headline": "Three homes in Lisbon",
                "text": "Three homes for the dates."}}),
            )],
        }
    }
    let run = Box::pin(replay_with(
        STAY,
        turns,
        stay_reads,
        Some("Allow"),
        homes_page,
    ))
    .await;
    let picks = picks_of(&run);
    assert_eq!(
        picks.len(),
        1,
        "{:?}",
        run.artifacts
            .iter()
            .map(|a| a.data.kind_name())
            .collect::<Vec<_>>()
    );
    let WorkArtifactDataV1::Picks { facet, items } = &picks[0].data else {
        unreachable!()
    };
    assert_eq!(*facet, zephium_core::work::objects::WorkPickFacetV1::Stay);
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|i| !i.recommended && i.price.is_some()));
}

async fn price_page(request: WorkAgentBrowseRequest) -> Result<WorkBrowserOutcome, WorkError> {
    Ok(notes(request, "Cedar Lantern. See all buying options."))
}

#[tokio::test]
#[ignore = "the named-site hold is off until a declined approval card settles a page task; see branch build/named-site"]
async fn a_named_site_only_fetched_is_opened_before_the_lead_says_it_could_not_verify() {
    const UNVERIFIED: &str = "Amazon's live price isn't verifiable from the pages I read.";
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        let gave_up = || {
            call(
                "f",
                "finish",
                json!({"title": "Cedar Lantern price", "reply": {"headline": "Cedar Lantern on Amazon",
                "text": UNVERIFIED}}),
            )
        };
        match turn {
            0 => ["", "kindle", "deals"]
                .iter()
                .enumerate()
                .map(|(n, path)| {
                    call(
                        &format!("w{n}"),
                        "web_fetch",
                        json!({"url": format!("https://www.amazon.com/{path}")}),
                    )
                })
                .collect(),
            1 => vec![gave_up()],
            2 => {
                assert!(
                    seen.contains("Start a browser part on amazon.com"),
                    "the finish is held once to open the site"
                );
                vec![call(
                    "p",
                    "start_part",
                    json!({"title": "Amazon price", "helper": "browser", "service": "amazon.com",
                    "goal": "The Cedar Lantern's current price on amazon.com"}),
                )]
            }
            _ => vec![gave_up()],
        }
    }
    let run = Box::pin(replay_with(
        "What does the Cedar Lantern cost on amazon.com right now?",
        turns,
        nothing,
        None,
        price_page,
    ))
    .await;
    assert!(
        run.parts
            .iter()
            .any(|part| part.helper == WorkHelperV1::Browser && part.goal.contains("amazon.com")),
        "a browser part was started on amazon.com"
    );
    assert_eq!(replies(&run).len(), 1, "the second finish stands");
}

/// Fetching a listing alone leaves the requested price unverified.
#[tokio::test]
#[ignore = "the named-site hold is off until a declined approval card settles a page task; see branch build/named-site"]
async fn a_price_on_a_named_site_needs_a_page_task_there_even_after_a_fetch_of_it() {
    fn turns(turn: usize, seen: &str) -> Vec<WorkModelPart> {
        let gave_up = || {
            call(
                "f",
                "finish",
                json!({"title": "Cedar Lantern price", "reply": {"headline": "Amazon\u{2019}s live Lantern price isn\u{2019}t verified",
                "text": "I couldn\u{2019}t verify the current Amazon price. The Amazon listing I found resolves to a Cedar Flashlight."}}),
            )
        };
        match turn {
            0 => vec![call(
                "w",
                "web_fetch",
                json!({"url": "https://www.amazon.com/dp/lantern-sample"}),
            )],
            1 => vec![gave_up()],
            2 => {
                assert!(
                    seen.contains("a fetched page does not count"),
                    "the finish is held for a page task: {seen}"
                );
                vec![call(
                    "p",
                    "start_part",
                    json!({"title": "Amazon price", "helper": "browser", "service": "amazon.com",
                    "goal": "Find the Cedar Lantern through amazon.com's search and read its price"}),
                )]
            }
            _ => vec![gave_up()],
        }
    }
    let run = Box::pin(replay_with(
        "What does the Cedar Lantern cost on amazon.com right now?",
        turns,
        nothing,
        None,
        price_page,
    ))
    .await;
    assert!(
        run.parts
            .iter()
            .any(|part| part.helper == WorkHelperV1::Browser && part.goal.contains("amazon.com")),
        "a page task was sent to amazon.com"
    );
}

/// A fallback following two video-page reads should use the subject of the request.
#[tokio::test]
async fn a_fallback_on_a_named_site_is_said_in_the_persons_words() {
    const WATCH: [&str; 2] = [
        "https://www.youtube.com/watch?v=fixture-001",
        "https://www.youtube.com/watch?v=fixture-002",
    ];
    fn turns(turn: usize, _: &str) -> Vec<WorkModelPart> {
        match turn {
            0 => vec![call(
                "plan",
                "plan_comparison",
                json!({"fields": ["youtube_video_title", "publication_date", "video_link"]}),
            )],
            1 => WATCH
                .iter()
                .enumerate()
                .map(|(n, url)| call(&format!("w{n}"), "web_fetch", json!({"url": url})))
                .collect(),
            _ => vec![call("f", "finish", json!({"title": "Lisbon videos"}))],
        }
    }
    let run = Box::pin(replay_with(
        "Find three recent YouTube videos about visiting Lisbon.",
        turns,
        nothing,
        None,
        price_page,
    ))
    .await;
    let (headline, text) = replies(&run).pop().expect("a reply");
    assert_ne!(headline, "How the options compare", "nothing was compared");
    assert!(headline.contains("Lisbon"), "{headline}");
    for field in [
        "youtube video title",
        "publication date",
        "video link",
        "offers on",
    ] {
        assert!(!text.contains(field), "no field names: {text}");
    }
    assert!(
        text.contains("YouTube") && text.contains("Lisbon"),
        "{text}"
    );
}

/// The provider allows one read and refuses subsequent calls.
struct Refuses(WorkModelError);
impl WorkModelClient for Refuses {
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
            if !lead || turn > 0 {
                return Err(self.0);
            }
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage::default(),
                assistant: vec![call(
                    "w",
                    "web_fetch",
                    json!({"url": "https://www.lantern-shop.example.com/"}),
                )],
            })
        })
    }
}

const LANTERN: &str = "What does the Cedar Lantern cost on lantern-shop.example.com right now?";

async fn footer_page(request: WorkAgentBrowseRequest) -> Result<WorkBrowserOutcome, WorkError> {
    Ok(notes(
        request,
        "\u{a9} 2002-2030, Lantern Shop, Inc. or its affiliates",
    ))
}

async fn priced_page(request: WorkAgentBrowseRequest) -> Result<WorkBrowserOutcome, WorkError> {
    Ok(notes(
        request,
        "Cedar Lantern 400 lm is listed at $47.50",
    ))
}

fn reply_of(run: &WorkExecutionFact) -> (String, String, Vec<String>) {
    run.artifacts
        .iter()
        .rev()
        .find_map(|a| match &a.data {
            WorkArtifactDataV1::Reply {
                headline,
                text,
                points,
                ..
            } => Some((headline.clone(), text.clone(), points.clone())),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "a reply: {:?} {:?}",
                run.status,
                run.steps
                    .iter()
                    .map(|s| (s.kind.clone(), s.status, s.note.clone()))
                    .collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn a_run_the_provider_refuses_says_why_and_offers_no_page_footer() {
    for (error, title) in [
        (
            WorkModelError::OverBudget,
            "The model provider refused the request for credit or quota",
        ),
        (
            WorkModelError::Unauthorized,
            "The model provider refused the key",
        ),
        (
            WorkModelError::PlanLimit,
            "The model provider's plan limit refused the request",
        ),
        (
            WorkModelError::Overloaded,
            "The model provider is down or overloaded",
        ),
    ] {
        let run = Box::pin(replay_client(
            LANTERN,
            Arc::new(Refuses(error)),
            None,
            footer_page,
        ))
        .await;
        let (headline, text, points) = reply_of(&run);
        assert_eq!(headline, title, "{error:?}: {text}");
        assert!(
            points.is_empty(),
            "a copyright footer is no finding: {points:?}"
        );
        assert!(!text.contains("confirm so far"), "{text}");
    }
}

#[tokio::test]
async fn a_refused_run_keeps_the_lines_that_bear_on_the_request() {
    let run = Box::pin(replay_client(
        LANTERN,
        Arc::new(Refuses(WorkModelError::OverBudget)),
        None,
        priced_page,
    ))
    .await;
    let (headline, _, points) = reply_of(&run);
    assert_eq!(
        headline,
        "The model provider refused the request for credit or quota"
    );
    assert_eq!(points, ["Cedar Lantern 400 lm is listed at $47.50"]);
}
