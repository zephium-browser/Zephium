use super::*;
use crate::tests::{reopen, setup};

const URL: &str = "https://example.com/press";

async fn price(p: &ProductService, s: Scope) -> Start {
    let op = p
        .submit(
            s,
            2,
            Intent::Open {
                origin: Origin::Field,
                content: Open::Page {
                    title: "Coffee press".into(),
                    url: URL.into(),
                },
            },
        )
        .await
        .unwrap();
    let changed = op.revision;
    Start {
        card: outside::opened(op).unwrap(),
        changed,
        target: Target::Price {
            url: URL.into(),
            product: None,
            currency: "USD".into(),
            below: 900,
        },
        minutes: None,
    }
}

async fn look(
    p: &ProductService,
    row: &Watching,
    now: i64,
    result: Result<Reading, Problem>,
) -> Result<(), Error> {
    let (key, next) = (row.key, row.next_ms);
    p.on_worker(move |w| {
        w.now = now;
        w.finish_look(key, next, result)
    })
    .await
}

fn usd(amount: &str) -> Result<Reading, Problem> {
    Ok(Reading::Price(
        Money {
            amount: amount.into(),
            currency: "USD".into(),
        },
        PriceReading::ProductPage,
    ))
}

async fn notices(p: &ProductService, s: Scope) -> Vec<WindowTask> {
    let View::WindowTasks(rows) = p.read(s, Query::WindowTasks).await.unwrap() else {
        panic!()
    };
    rows.into_iter().filter(|r| r.outcome.is_some()).collect()
}

#[tokio::test]
async fn missed_day_interrupted_look_and_edges_survive_restart() {
    let (dir, p, s) = setup().await;
    let start = price(&p, s).await;
    let proposal = p.propose(s, Proposal::Watch(start)).await.unwrap();
    assert!(p.next_watch().await.unwrap().is_none());
    p.decide(s, proposal, true).await.unwrap();
    let first = p.next_watch().await.unwrap().unwrap();
    let wake = first.next_ms + 86_400_000;
    let p = reopen(&dir, p, s).await;
    let retry = p.next_watch().await.unwrap().unwrap();
    assert_eq!(retry, first);
    assert_eq!(retry.waiting(wake, false), Waiting::Offline);
    assert_eq!(retry.waiting(wake, true), Waiting::Due);
    assert_eq!(retry.last_look_ms, None);
    look(&p, &retry, wake, usd("899.99")).await.unwrap();
    assert_eq!(
        look(&p, &first, wake, usd("899.99")).await,
        Err(Error::Conflict)
    );
    let p = reopen(&dir, p, s).await;
    let row = p.next_watch().await.unwrap().unwrap();
    assert_eq!(row.next_ms, wake + 3_600_000);
    assert_eq!(row.waiting(wake, true), Waiting::Until(row.next_ms));
    let rows = notices(&p, s).await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0]
        .outcome
        .as_ref()
        .unwrap()
        .line
        .contains("899.99 USD"));
    assert_eq!(rows[0].workspace.as_ref().unwrap().1, "Today");
    let View::NeedsMe(needs) = p.read(s, Query::NeedsMe).await.unwrap() else {
        panic!()
    };
    assert!(needs.contains(&Attention::Review(rows[0].task.id)));
    look(&p, &row, row.next_ms, Err(Problem::Person))
        .await
        .unwrap();
    let failed = p.next_watch().await.unwrap().unwrap();
    assert_eq!(failed.last_value(), row.last_value());
    assert_eq!(failed.last_error.as_deref(), Some(Problem::Person.words()));
    assert_eq!(failed.next_ms, row.next_ms + 7_200_000);
    assert_eq!(
        failed.waiting(row.next_ms, true),
        Waiting::Retry(failed.next_ms)
    );
    look(&p, &failed, failed.next_ms, Err(Problem::Timeout))
        .await
        .unwrap();
    let again = p.next_watch().await.unwrap().unwrap();
    assert_eq!(again.next_ms, failed.next_ms + 14_400_000);
    for (amount, count) in [("875", 1), ("900", 1), ("897", 2)] {
        let row = p.next_watch().await.unwrap().unwrap();
        look(&p, &row, row.next_ms, usd(amount)).await.unwrap();
        assert_eq!(notices(&p, s).await.len(), count);
    }
    let row = p.next_watch().await.unwrap().unwrap();
    assert_eq!(row.next_ms, row.last_look_ms.unwrap() + 3_600_000);
    assert!(row.last_error.is_none());
    p.change_watch(s, WatchAsk::Pause(row.key, true))
        .await
        .unwrap();
    assert!(p.next_watch().await.unwrap().is_none());
    assert!(look(&p, &row, row.next_ms, usd("898")).await.is_err());
    let paused = p.watches(s).await.unwrap().pop().unwrap();
    assert_eq!(paused.history, row.history);
    p.change_watch(s, WatchAsk::Stop(paused.key)).await.unwrap();
    assert!(p.watches(s).await.unwrap().is_empty());
    p.close().await.unwrap();
}

#[tokio::test]
async fn only_the_issued_source_and_scope_and_current_generation_can_change_a_watch() {
    let (_dir, p, s) = setup().await;
    let start = price(&p, s).await;
    let mut forged = start.clone();
    if let Target::Price { url, .. } = &mut forged.target {
        url.push_str("/other");
    }
    assert!(p.change_watch(s, WatchAsk::Start(forged)).await.is_err());
    p.change_watch(s, WatchAsk::Start(start)).await.unwrap();
    let row = p.next_watch().await.unwrap().unwrap();
    for other in [
        Scope {
            space: SpaceId::generate(),
            ..s
        },
        Scope {
            profile: ProfileId::generate(),
            ..s
        },
    ] {
        assert!(p
            .change_watch(other, WatchAsk::Stop(row.key))
            .await
            .is_err());
        assert!(p.watches(other).await.is_err());
    }
    assert!(p
        .change_watch(s, WatchAsk::Interval(row.key, 9))
        .await
        .is_err());
    assert!(p
        .change_watch(s, WatchAsk::UseSignIn(row.key, true))
        .await
        .is_err());
    p.change_watch(s, WatchAsk::Limit(row.key, 800))
        .await
        .unwrap();
    assert!(look(&p, &row, row.next_ms, usd("850")).await.is_err());
    let row = p.next_watch().await.unwrap().unwrap();
    p.change_watch(s, WatchAsk::Interval(row.key, 10))
        .await
        .unwrap();
    let row = p.next_watch().await.unwrap().unwrap();
    look(&p, &row, row.next_ms, usd("850")).await.unwrap();
    assert_eq!(
        p.next_watch().await.unwrap().unwrap().next_ms,
        row.next_ms + 600_000
    );
    assert!(notices(&p, s).await.is_empty());
    p.close().await.unwrap();
}

fn subject(paths: &[&str]) -> Subject {
    let records=paths.iter().map(|p|serde_json::json!({"Link":{"title":"Coffee press","url":format!("https://example.com/{p}")}})).collect::<Vec<_>>();
    Subject::restore(
        "coffee press",
        &serde_json::json!({"v":2,"mode":"shopping","records":records}).to_string(),
    )
    .unwrap()
}

#[tokio::test]
async fn a_search_ignores_reranking_tracking_and_returning_results() {
    let (_dir, p, s) = setup().await;
    let op = p
        .submit(
            s,
            2,
            Intent::Open {
                origin: Origin::Field,
                content: Open::Search("coffee press".into()),
            },
        )
        .await
        .unwrap();
    let card = outside::opened(op).unwrap();
    let op = p
        .submit(s, 3, subject(&["a", "b"]).archive(card).unwrap())
        .await
        .unwrap();
    let start = Start {
        card,
        changed: op.revision,
        target: Target::Search {
            query: "coffee press".into(),
        },
        minutes: None,
    };
    p.change_watch(s, WatchAsk::Start(start)).await.unwrap();
    for (paths, count) in [
        (["b", "a?utm_source=guide"], 0),
        (["c", "b"], 1),
        (["a", "b"], 1),
        (["c", "d"], 2),
    ] {
        let row = p.next_watch().await.unwrap().unwrap();
        look(
            &p,
            &row,
            row.next_ms,
            Ok(Reading::Results(Box::new(subject(&paths)))),
        )
        .await
        .unwrap();
        assert_eq!(notices(&p, s).await.len(), count);
    }
    p.close().await.unwrap();
}

#[tokio::test]
async fn an_existing_accepted_check_gets_a_deadline_and_waits_for_review() {
    let (dir, p, s) = setup().await;
    let src = price(&p, s).await;
    let task = ResourceId::generate();
    let at = PagePlace {
        url: URL.into(),
        selector: "#stock".into(),
        quote: "In stock".into(),
    };
    let saved = p
        .save_task(
            s,
            src.changed,
            Task {
                id: task,
                title: "Buy a press".into(),
                notes: String::new(),
                due: None,
                due_time: None,
                deadline: None,
                repeat: None,
                project: None,
                plan: Default::default(),
                context: TaskContext {
                    owner: Owner::Person,
                    workspace: s.workspace,
                    cards: vec![src.card],
                    source: Some(at.clone()),
                    watch: None,
                },
                state: TaskState::Ready,
                run: false,
                review: false,
            },
            0,
        )
        .await
        .unwrap();
    let check = Check {
        task,
        watch: Watch {
            at,
            condition: Condition::Appeared,
        },
        source: ReadingSource::Page {
            card: src.card,
            changed: src.changed,
        },
    };
    let proposal = p.propose(s, Proposal::Check(check.clone())).await.unwrap();
    assert!(p.decide(s, proposal, true).await.unwrap().unwrap().revision > saved.revision);
    assert_eq!(p.next_watch().await.unwrap().unwrap().key.task, task);
    // Write the three-field task record shipped before watches ran.
    p.on_worker(move |w| {
        w.records.tasks.get_mut(&task).unwrap().watching = None;
        Ok(())
    })
    .await
    .unwrap();
    let p = reopen(&dir, p, s).await;
    let row = p.next_watch().await.unwrap().unwrap();
    look(&p, &row, row.next_ms, Ok(Reading::Absent))
        .await
        .unwrap();
    assert!(notices(&p, s).await.is_empty());
    let row = p.next_watch().await.unwrap().unwrap();
    look(
        &p,
        &row,
        row.next_ms,
        Ok(Reading::Place(Observation::Present, "Available".into())),
    )
    .await
    .unwrap();
    assert_eq!(notices(&p, s).await.len(), 1);
    assert!(p.next_watch().await.unwrap().is_none());
    assert!(
        matches!(p.read(s,Query::Task(task)).await.unwrap(),View::Task(t) if t.state==TaskState::NeedsYou)
    );
    let evidence = p.evidence(s, task).await.unwrap();
    assert_eq!(evidence[0].check, check);
    assert_eq!(evidence[0].display.as_deref(), Some("Available"));
    p.close().await.unwrap();
}

#[tokio::test]
async fn finding_and_seen_state_follow_the_profile_and_are_removed_together() {
    let (dir, p, s) = setup().await;
    let start = price(&p, s).await;
    let mut options = Options {
        card: start.card,
        at: PagePlace {
            url: URL.into(),
            selector: "main".into(),
            quote: String::new(),
        },
        words: "this is under $900".into(),
        minutes: LOCAL_MINUTES,
        until: None,
        urgent: false,
        signed: false,
        account: Some("owner".into()),
        complete: None,
    };
    options.signed = true;
    assert!(options.target().is_none());
    options.signed = false;
    options.account = None;
    p.change_watch(s, WatchAsk::Pin(start.changed, Box::new(options)))
        .await
        .unwrap();
    for amount in ["950", "899", "875"] {
        let row = p.next_watch().await.unwrap().unwrap();
        look(&p, &row, row.next_ms, usd(amount)).await.unwrap();
    }
    let p = reopen(&dir, p, s).await;
    let row = p.next_watch().await.unwrap().unwrap();
    let hits = &row.plan.unwrap().findings;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].before.as_deref(), Some("950 USD"));
    p.change_watch(s, WatchAsk::Seen(row.key, hits[0].id.clone(), false))
        .await
        .unwrap();
    assert!(p.change_watch(s, WatchAsk::Stop(row.key)).await.is_err());
    let p = reopen(&dir, p, s).await;
    let row = p.next_watch().await.unwrap().unwrap();
    let hit = &row.plan.unwrap().findings[0];
    assert!(hit.seen);
    let undo = WatchAsk::UndoSeen(row.key, hit.id.clone());
    p.change_watch(s, undo.clone()).await.unwrap();
    assert!(p.change_watch(s, undo).await.is_err());
    let p = reopen(&dir, p, s).await;
    let row = p.next_watch().await.unwrap().unwrap();
    let hit = &row.plan.unwrap().findings[0];
    assert!(!hit.seen);
    p.change_watch(s, WatchAsk::Seen(row.key, hit.id.clone(), false))
        .await
        .unwrap();
    let row = p.next_watch().await.unwrap().unwrap();
    assert!(row.plan.as_ref().unwrap().findings[0].seen);
    p.change_watch(s, WatchAsk::MakeTask(row.key, hit.id.clone()))
        .await
        .unwrap();
    let row = p.next_watch().await.unwrap().unwrap();
    let saved = row.plan.as_ref().unwrap().findings[0].task.unwrap();
    let View::Task(task) = p.read(s, Query::Task(saved)).await.unwrap() else {
        panic!()
    };
    assert!(task.notes.contains("950 USD → 899 USD"));
    assert!(p
        .change_watch(s, WatchAsk::MakeTask(row.key, hit.id.clone()))
        .await
        .is_err());
    p.change_watch(s, WatchAsk::Stop(row.key)).await.unwrap();
    let p = reopen(&dir, p, s).await;
    assert!(p.watches(s).await.unwrap().is_empty());
}

#[tokio::test]
async fn only_an_unambiguous_merge_finishes_the_attached_task() {
    let (_dir, p, s) = setup().await;
    let src = price(&p, s).await;
    let task = ResourceId::generate();
    let at = PagePlace {
        url: URL.into(),
        selector: "main".into(),
        quote: String::new(),
    };
    p.save_task(
        s,
        src.changed,
        Task {
            id: task,
            title: "Land the change".into(),
            notes: "Keep this".into(),
            due: None,
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            context: TaskContext {
                owner: Owner::Person,
                workspace: s.workspace,
                cards: vec![src.card],
                source: Some(at.clone()),
                watch: None,
            },
            state: TaskState::Ready,
            run: false,
            review: false,
        },
        0,
    )
    .await
    .unwrap();
    let options = Options {
        card: src.card,
        at,
        words: "the pull request is merged".into(),
        minutes: LOCAL_MINUTES,
        until: None,
        urgent: false,
        signed: false,
        account: None,
        complete: Some(task),
    };
    p.change_watch(s, WatchAsk::Pin(src.changed, Box::new(options)))
        .await
        .unwrap();
    for state in [vec!["Open"], vec!["Open", "Merged"], vec!["Merged"]] {
        let row = p.next_watch().await.unwrap().unwrap();
        let View::Task(t) = p.read(s, Query::Task(task)).await.unwrap() else {
            panic!()
        };
        assert_eq!(t.state, TaskState::Ready);
        look(
            &p,
            &row,
            row.next_ms,
            Ok(Reading::Passages(
                state.into_iter().map(String::from).collect(),
            )),
        )
        .await
        .unwrap();
    }
    let View::Task(t) = p.read(s, Query::Task(task)).await.unwrap() else {
        panic!()
    };
    assert_eq!(t.state, TaskState::Done);
    assert!(t.notes.starts_with("Keep this") && t.notes.contains("Open → Merged"));
    assert!(p.next_watch().await.unwrap().is_none());
}
