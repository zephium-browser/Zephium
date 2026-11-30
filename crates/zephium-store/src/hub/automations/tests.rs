use super::*;
use crate::{hub::configure, migrations};
use zephium_core::work::WorkEnvironmentId;

fn draft() -> AutomationDraft {
    AutomationDraft {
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
        grants: vec![],
        location: RunLocation::Local,
    }
}
fn fixture() -> (Connection, Automation) {
    let mut db = Connection::open_in_memory().unwrap();
    configure(&db).unwrap();
    migrations::apply(&mut db, &migrations::PROFILE[..51]).unwrap();
    db.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,'{}','{}')",params![WorkEnvironmentId::from(2).to_string(),SpaceId::from(1).to_string()]).unwrap();
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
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
            outcome,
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
            matches!(complete(&db,claim(&db,&a,t),output(text),t+1),Response::Settled{inbox} if inbox==changed)
        );
    }
    for (version, expected) in [(Some(1), "one"), (None, "two")] {
        assert!(
            matches!(user(&db,a.area,AutomationCall::Result{id:a.id,version},500).unwrap(),Response::User(AutomationReply::Result{value:Some(v)}) if v.object==a.output && v.text==expected)
        );
    }
    for t in 0..2 {
        let waiting = Completion {
            error: Some(AutomationRefusal::ApprovalRequired),
            ..Default::default()
        };
        complete(&db, claim(&db, &a, 501 + t), waiting, 501 + t);
    }
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM inbox_items WHERE kind='needs_you' AND state='open'"
        ),
        1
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
    complete(
        &db,
        claim(&db, &a, 500),
        Completion {
            error: Some(AutomationRefusal::ApprovalRequired),
            ..Default::default()
        },
        501,
    );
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
        let AutomationReply::List { items, next } = reply else {
            panic!()
        };
        assert!(!items.is_empty());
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
