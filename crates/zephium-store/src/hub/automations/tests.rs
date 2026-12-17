use super::*;
use crate::{hub::configure, migrations};
use zephium_core::work::WorkEnvironmentId;

fn draft() -> AutomationDraft {
    AutomationDraft {
        summary: String::new(),
        name: "Release digest".into(),
        enabled: true,
        trigger: AutomationTrigger::V1(TriggerV1::Schedule {
            hour: 9,
            minute: 0,
            weekdays: vec![],
        }),
        recipe: AutomationRecipe::V1 {
            instruction: "Summarize".into(),
            desk: WorkEnvironmentId::from(2),
        },
        grants: vec![AutomationGrant {
            origin: "https://example.com".into(),
            scope: AutomationScope::SignedInRead,
        }],
        location: RunLocation::Local,
    }
}
fn profile(version: usize) -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    configure(&db).unwrap();
    migrations::apply(&mut db, &migrations::PROFILE[..51]).unwrap();
    db.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,'{}','{}')",params![WorkEnvironmentId::from(2).to_string(),SpaceId::from(1).to_string()]).unwrap();
    migrations::apply(&mut db, &migrations::PROFILE[..version]).unwrap();
    db
}
fn fixture() -> (Connection, Automation) {
    let db = profile(migrations::PROFILE.len());
    let Response::User(AutomationReply::Saved { automation }) = user(
        &db,
        1.into(),
        AutomationCall::Create { draft: draft() },
        100,
    )
    .unwrap() else {
        panic!()
    };
    (db, automation)
}
fn claim(db: &Connection, a: &Automation, now: i64) -> Attempt {
    let Response::Clocks(mut clocks) = run(db, Operation::Clocks).unwrap() else {
        panic!()
    };
    let c = clocks.pop().unwrap();
    let Response::Attempt(job) = run(
        db,
        Operation::Claim {
            area: a.area,
            id: a.id,
            revision: c.revision,
            cursor: c.cursor,
            now,
            task_date: None,
        },
    )
    .unwrap() else {
        panic!()
    };
    job
}
fn complete(db: &Connection, job: Attempt, outcome: Completion, now: i64) -> Response {
    run(
        db,
        Operation::Finish {
            area: job.automation.area,
            id: job.automation.id,
            revision: job.automation.revision,
            run: job.run.id,
            outcome: Box::new(outcome),
            elapsed_ms: now.saturating_sub(job.run.started_at).max(0) as u64,
            now,
        },
    )
    .unwrap()
}
fn output(s: &str) -> Completion {
    Completion {
        output: Some(s.into()),
        ..Default::default()
    }
}
fn count(db: &Connection, sql: &str) -> usize {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn queued_run_coalesces_stale_run_cannot_publish_or_change_grants() {
    let (db, a) = fixture();
    for _ in 0..2 {
        assert!(matches!(
            user(&db, a.area, AutomationCall::RunNow { id: a.id }, 110).unwrap(),
            Response::User(AutomationReply::Run { .. })
        ))
    }
    assert_eq!(count(&db, "SELECT count(*) FROM automation_runs"), 1);
    let attempt = claim(&db, &a, 120);
    assert_eq!(attempt.run.status, AutomationStatus::Running);
    let mut invalid = draft();
    invalid.enabled = false;
    let AutomationRecipe::V1 { desk, .. } = &mut invalid.recipe;
    *desk = WorkEnvironmentId::from(99);
    assert!(matches!(
        user(
            &db,
            a.area,
            AutomationCall::Update {
                id: a.id,
                revision: 1,
                draft: invalid
            },
            121
        )
        .unwrap(),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::NotFound
        })
    ));
    let toggle = |revision| AutomationCall::SetEnabled {
        id: a.id,
        revision,
        enabled: false,
    };
    assert!(matches!(
        user(&db, a.area, toggle(2), 121).unwrap(),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::Conflict
        })
    ));
    assert!(matches!(
        user(&db, 3.into(), toggle(1), 122).unwrap(),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::NotFound
        })
    ));
    assert!(matches!(
        user(&db, a.area, toggle(1), 101).unwrap(),
        Response::User(AutomationReply::Saved { .. })
    ));
    assert!(matches!(
        complete(&db, attempt, output("stale"), 124),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::Conflict
        })
    ));
    assert!(matches!(
        user(&db, a.area, AutomationCall::RunNow { id: a.id }, 125).unwrap(),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::Disabled
        })
    ));
    assert_eq!(count(&db, "SELECT count(*) FROM inbox_items"), 0);
    let run: AutomationRun = db
        .query_row("SELECT body FROM automation_runs", [], |r| {
            decode(r.get_ref(0)?.as_str()?)
        })
        .unwrap();
    assert_eq!(run.finished_at, Some(120));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM automation_runs WHERE status='failed'"
        ),
        1
    );
}
#[test]
fn result_versions_and_needs_you_share_atomic_settlement_with_bounded_history() {
    let (db, a) = fixture();
    for (t, text, changed) in [(200, "one", true), (300, "one", false), (400, "two", true)] {
        assert!(
            matches!(complete(&db,claim(&db,&a,t),output(text),t+1),Response::Settled{inbox,notify_result} if inbox==changed && notify_result==changed)
        );
    }
    for (version, expected) in [(Some(1), "one"), (None, "two")] {
        assert!(
            matches!(user(&db,a.area,AutomationCall::Result{id:a.id,version},500).unwrap(),Response::User(AutomationReply::Result{value:Some(v)}) if v.object==a.output && v.text==expected)
        );
    }
    let job = claim(&db, &a, 501);
    let id = job.run.id;
    assert!(matches!(
        complete(&db, job, waiting(), 502),
        Response::Settled {
            inbox: true,
            notify_result: false
        }
    ));
    assert!(matches!(run(&db,Operation::Clocks).unwrap(), Response::Clocks(c) if c.is_empty()));
    assert!(
        matches!(user(&db,a.area,AutomationCall::RunNow{id:a.id},503).unwrap(),Response::User(AutomationReply::Run{run}) if run.id==id && run.finished_at.is_none())
    );
    let (item, rev) = waiting_item(&db);
    let deny = || SystemStoreCall::CloseInbox {
        id: item,
        expected_revision: rev,
        state: zephium_core::ports::store::InboxClose::Dismissed,
    };
    assert!(matches!(
        inbox::run(&db, deny()).unwrap(),
        SystemStoreReply::Applied
    ));
    assert!(matches!(
        inbox::run(&db, deny()).unwrap(),
        SystemStoreReply::Error(_)
    ));
    assert!(
        matches!(user(&db,a.area,AutomationCall::Runs{id:a.id,before:None},504).unwrap(),Response::User(AutomationReply::Runs{items,..}) if items[0].error==Some(AutomationRefusal::Denied))
    );
    for t in 0..MAX_RUNS {
        let now = 600 + t as i64;
        complete(&db, claim(&db, &a, now), Completion::default(), now);
    }
    assert_eq!(count(&db, "SELECT count(*) FROM automation_runs"), MAX_RUNS);
    assert_eq!(
        count(&db, "SELECT count(*) FROM inbox_items WHERE kind='result'"),
        2
    );
    assert!(
        matches!(user(&db,a.area,AutomationCall::Result{id:a.id,version:None},900).unwrap(),Response::User(AutomationReply::Result{value:Some(v)}) if v.text=="two")
    );
    assert!(matches!(
        user(
            &db,
            a.area,
            AutomationCall::Delete {
                id: a.id,
                revision: 1
            },
            910
        )
        .unwrap(),
        Response::User(AutomationReply::Deleted)
    ));
    assert_eq!(count(&db, "SELECT count(*) FROM automation_runs"), 0);
}

#[test]
fn recover_fails_an_interrupted_attempt_and_preserves_a_queued_request() {
    let (db, a) = fixture();
    let job = claim(&db, &a, 200);
    run(&db, Operation::Recover).unwrap();
    assert!(matches!(
        complete(&db, job, output("late"), 300),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::Conflict
        })
    ));
    user(&db, a.area, AutomationCall::RunNow { id: a.id }, 400).unwrap();
    run(&db, Operation::Recover).unwrap();
    let Response::Clocks(c) = run(&db, Operation::Clocks).unwrap() else {
        panic!()
    };
    assert!(c[0].queued);
}

#[test]
fn deleting_the_recipe_desk_expires_its_waiting_request() {
    let (db, a) = fixture();
    complete(&db, claim(&db, &a, 500), waiting(), 501);
    db.execute("DELETE FROM work_environments", []).unwrap();
    assert_eq!(count(&db, "SELECT count(*) FROM automations"), 0);
    assert_eq!(count(&db, "SELECT count(*) FROM inbox_items WHERE state='expired' AND closed_ms IS NOT NULL AND dedupe IS NULL"), 1);
}

#[test]
fn profile_capacity_and_pagination_bound_large_recipes() {
    let (db, a) = fixture();
    let mut draft = draft();
    let AutomationRecipe::V1 { instruction, .. } = &mut draft.recipe;
    *instruction = "x".repeat(4096);
    for _ in 1..MAX_AUTOMATIONS {
        user(
            &db,
            a.area,
            AutomationCall::Create {
                draft: draft.clone(),
            },
            100,
        )
        .unwrap();
    }
    let Err(error) = user(&db, a.area, AutomationCall::Create { draft }, 100) else {
        panic!()
    };
    assert_eq!(
        super::super::areas::sql_error(error),
        zephium_core::resources::ResourceError::Capacity
    );
    let mut ids = std::collections::BTreeSet::new();
    let mut after = None;
    loop {
        let Response::User(reply) = user(&db, a.area, AutomationCall::List { after }, 101).unwrap()
        else {
            panic!()
        };
        assert!(json(&reply).unwrap().len() <= 65536);
        let AutomationReply::List { items, next, times } = reply else {
            panic!()
        };
        assert!(!items.is_empty());
        assert_eq!(
            times.iter().map(|t| t.automation).collect::<Vec<_>>(),
            items.iter().map(|a| a.id).collect::<Vec<_>>()
        );
        for item in items {
            assert!(ids.insert(item.id));
        }
        after = next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(ids.len(), MAX_AUTOMATIONS);
}

#[test]
fn list_carries_each_automations_newest_run_without_its_diff() {
    let (db, a) = fixture();
    let listed = |db: &Connection| {
        let Response::User(AutomationReply::List { times, .. }) =
            user(db, a.area, AutomationCall::List { after: None }, 900).unwrap()
        else {
            panic!()
        };
        times
    };
    assert!(
        matches!(&listed(&db)[..], [t] if t.automation == a.id && t.last_run.is_none() && t.next_run.is_none())
    );
    complete(&db, claim(&db, &a, 200), output("one"), 201);
    let job = claim(&db, &a, 300);
    let newest = job.run.id;
    complete(&db, job, output("two words"), 301);
    let Response::User(AutomationReply::Runs { items, .. }) = user(
        &db,
        a.area,
        AutomationCall::Runs {
            id: a.id,
            before: None,
        },
        900,
    )
    .unwrap() else {
        panic!()
    };
    assert!(items[0].diff.is_some());
    let times = listed(&db);
    let run = times[0].last_run.as_ref().unwrap();
    assert_eq!(run.id, newest);
    assert_eq!(run.diff, None);
    assert_eq!(
        run.summary,
        AutomationSummary::Output {
            excerpt: "two words".into()
        }
    );
}

fn waiting() -> Completion {
    Completion {
        error: Some(AutomationRefusal::ApprovalRequired),
        pending: Some(PendingStep {
            process: 1.into(),
            tab: 2.into(),
            url: "https://example.com".into(),
            epoch: 3,
            read: 4,
            target: 5,
            verb: "click".into(),
            value: None,
            label: "Send reply".into(),
        }),
        ..Default::default()
    }
}
fn waiting_item(db: &Connection) -> (ResourceId, u64) {
    db.query_row(
        "SELECT id,revision FROM inbox_items WHERE kind='needs_you' AND state='open'",
        [],
        |r| Ok((parse(r.get(0)?)?, r.get(1)?)),
    )
    .unwrap()
}
#[test]
fn approval_resumes_the_exact_run_once_with_its_remaining_budgets() {
    let (db, a) = fixture();
    let job = claim(&db, &a, 200);
    let id = job.run.id;
    let check = Operation::Check {
        area: a.area,
        authority: job.authority,
        read: true,
    };
    assert!(matches!(run(&db, check).unwrap(), Response::Applied));
    complete(&db, job, waiting(), 210);
    let (item, rev) = waiting_item(&db);
    assert!(matches!(
        inbox::run(
            &db,
            SystemStoreCall::CloseInbox {
                id: item,
                expected_revision: rev,
                state: zephium_core::ports::store::InboxClose::Answered
            }
        )
        .unwrap(),
        SystemStoreReply::Applied
    ));
    let resumed = claim(&db, &a, 400);
    assert_eq!(resumed.run.id, id);
    assert_eq!(resumed.approved.as_ref().unwrap().label, "Send reply");
    assert_eq!(resumed.remaining_ms, MAX_RUN_SECONDS * 1000 - 10);
    for _ in 1..MAX_RUN_PAGES {
        assert!(matches!(
            run(
                &db,
                Operation::Check {
                    area: a.area,
                    authority: resumed.authority,
                    read: true
                }
            )
            .unwrap(),
            Response::Applied
        ));
    }
    assert!(matches!(
        run(
            &db,
            Operation::Check {
                area: a.area,
                authority: resumed.authority,
                read: true
            }
        )
        .unwrap(),
        Response::User(AutomationReply::Error {
            error: AutomationRefusal::Capacity
        })
    ));
    run(&db, Operation::Recover).unwrap();
    assert!(active(&db, a.id).unwrap().is_none());
}
#[test]
fn edit_revokes_current_step_and_reapproval_cannot_revive_old_runs() {
    let (db, a) = fixture();
    complete(&db, claim(&db, &a, 190), output("earlier grant"), 191);
    let old = claim(&db, &a, 200);
    assert_eq!(old.previous_output.as_deref(), Some("earlier grant"));
    let mut draft = a.draft.clone();
    let AutomationRecipe::V1 { instruction, .. } = &mut draft.recipe;
    *instruction = "Changed".into();
    let Response::User(AutomationReply::Saved { automation: edited }) = user(
        &db,
        a.area,
        AutomationCall::Update {
            id: a.id,
            revision: a.revision,
            draft,
        },
        201,
    )
    .unwrap() else {
        panic!()
    };
    assert!(!edited.draft.enabled);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM automations WHERE grant_hash IS NOT NULL"
        ),
        0
    );
    user(
        &db,
        a.area,
        AutomationCall::SetEnabled {
            id: a.id,
            revision: edited.revision,
            enabled: true,
        },
        202,
    )
    .unwrap();
    let new = claim(&db, &edited, 203);
    assert_ne!(a.grant_digest(), new.automation.grant_digest());
    assert!(new.previous_output.is_none());
    for (authority, area) in [(old.authority, a.area), (new.authority, 99.into())] {
        assert!(matches!(
            run(
                &db,
                Operation::Check {
                    area,
                    authority,
                    read: false
                }
            )
            .unwrap(),
            Response::User(AutomationReply::Error {
                error: AutomationRefusal::Interrupted
            })
        ));
    }
}

#[test]
fn legacy_enabled_automation_requires_approval_and_keeps_its_result() {
    let (fresh, a) = fixture();
    let mut legacy = profile(52);
    legacy.execute("INSERT INTO automations(id,area,desk,revision,body,cursor_ms,result_version) VALUES (?1,?2,?3,1,?4,100,1)",
        params![a.id.to_string(),a.area.to_string(),WorkEnvironmentId::from(2).to_string(),json(&a).unwrap()]).unwrap();
    legacy
        .execute(
            "INSERT INTO automation_versions VALUES(?1,1,'original')",
            [a.id.to_string()],
        )
        .unwrap();
    let run = claim(&fresh, &a, 200).run;
    legacy
        .execute(
            "INSERT INTO automation_runs(id,automation,status,body) VALUES(?1,?2,'running',?3)",
            params![run.id.to_string(), a.id.to_string(), json(&run).unwrap()],
        )
        .unwrap();

    migrations::apply(&mut legacy, migrations::PROFILE).unwrap();
    assert!(!record(&legacy, a.id).unwrap().unwrap().draft.enabled);
    assert!(
        matches!(super::run(&legacy,Operation::Clocks).unwrap(), Response::Clocks(c) if c.is_empty())
    );
    assert!(
        matches!(user(&legacy,a.area,AutomationCall::Runs{id:a.id,before:None},220).unwrap(),
        Response::User(AutomationReply::Runs{items,..}) if items[0].error==Some(AutomationRefusal::Interrupted))
    );
    assert!(
        matches!(user(&legacy,a.area,AutomationCall::Result{id:a.id,version:None},220).unwrap(),
        Response::User(AutomationReply::Result{value:Some(v)}) if v.object==a.output && v.version==1 && v.text=="original" && v.data.is_none())
    );
}
