use super::*;
use std::time::Instant;
use zephium_core::{
    areas::AreaDisposal,
    ports::store::{SystemStoreCall as Call, SystemStoreReply as Reply},
};

fn fixture() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    configure(&db).unwrap();
    migrations::apply(&mut db, &migrations::PROFILE[..48]).unwrap();
    db
}
fn id(n: u128) -> String {
    ResourceId::from(n).to_string()
}
fn seed(
    db: &Connection,
    n: u128,
    state: &str,
    inbox: bool,
    list: Option<&str>,
    description: &str,
    agent: bool,
) {
    let actor = if agent { "agent" } else { "user" };
    let title = format!("Fixture {n}");
    let date = match n % 4 {
        0 => None,
        1 => Some("2026-11-29"),
        2 => Some("2026-11-26"),
        _ => Some("2026-12-02"),
    };
    let body = serde_json::json!({"title":title,"pinned":false,"related":[],"content":{"kind":"task","details":{"list":list,"inbox":inbox,"priority":"medium","steps":[],"deadline":null,"duration":25,"completed_at":null},"description":description,"completed":state=="done","due_date":date,"status":state,"assignee":actor,"origin":actor}});
    db.prepare_cached("INSERT INTO user_resources(id,kind,revision,title,completed,pinned,trashed,created_at,updated_at,body,search_text,status,assignee,origin,task_list,task_inbox,task_priority,due_date,task_duration) VALUES(?1,'task',7,?2,?3,0,0,12,18,?4,?2,?5,?6,?6,?7,?8,'medium',?9,25)").unwrap()
        .execute(params![id(n),title,state=="done",body.to_string(),state,actor,list,inbox,date]).unwrap();
}
fn desk(db: &Connection, space: u128, n: u128, task: u128) {
    db.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,?3,'{}')",params![id(n),id(space),serde_json::json!({"title":"Desk","areas":[{"id":id(n+100),"task":id(task)}]}).to_string()]).unwrap();
}
#[test]
fn v48_preserves_receipts_bodies_and_desk_identity_through_both_upgrades() {
    let mut db = fixture();
    db.execute(
        "INSERT INTO task_lists(id,title,revision) VALUES(?1,'Launch',3)",
        [id(40)],
    )
    .unwrap();
    db.execute(
        "INSERT INTO task_list_receipts VALUES('create',zeroblob(32),?1,1)",
        [id(40)],
    )
    .unwrap();
    seed(&db, 1, "active", false, Some(&id(40)), "Ship it", true);
    seed(&db, 2, "blocked", false, None, "Two\nlines", true);
    seed(&db, 3, "open", true, None, "Keep this note", false);
    seed(&db, 4, "done", true, None, "Completed", false);
    seed(&db, 5, "open", false, None, "", false);
    db.execute(
        "UPDATE user_resources SET body='{broken' WHERE id=?1",
        [id(5)],
    )
    .unwrap();
    desk(&db, 80, 20, 1);
    desk(&db, 81, 21, 2);
    db.execute("INSERT INTO agent_sessions(id,space,task,provider,program,origin,folder,title,mode,state,created_at,updated_at) VALUES(?1,?2,?3,'codex','fixture','new','/tmp','Session','edits','{}','0','0')",params![id(30),id(81),id(121)]).unwrap();
    migrations::apply(&mut db, &migrations::PROFILE[..50]).unwrap();
    for (n, state, area, owner, description, next) in [
        (
            1,
            TaskState::Ready,
            Some(80),
            TaskOwner::Agent,
            "",
            Some("Ship it"),
        ),
        (
            2,
            TaskState::Waiting,
            Some(81),
            TaskOwner::Agent,
            "Two\nlines",
            None,
        ),
        (
            3,
            TaskState::Inbox,
            None,
            TaskOwner::You,
            "Keep this note",
            None,
        ),
    ] {
        let r = get(&db, &id(n)).unwrap().unwrap();
        assert_eq!((r.revision.as_str(), r.updated_at.as_str()), ("8", "18"));
        let ResourceContent::Task {
            status,
            owner: o,
            area: a,
            next_action,
            description: d,
            project,
            ..
        } = r.draft.content
        else {
            panic!()
        };
        assert_eq!(
            (status, o, a, d.as_str(), next_action.as_deref()),
            (state, owner, area.map(Into::into), description, next)
        );
        assert_eq!(project, (n == 1).then(|| 40.into()));
    }
    assert_eq!(
        db.query_row(
            "SELECT project_id FROM project_receipts WHERE request_id='create'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        id(40)
    );
    assert_eq!(
        db.query_row("SELECT home_task FROM agent_sessions", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        id(2)
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM resource_titles_fts WHERE resource_titles_fts MATCH 'Fixture'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM task_activity WHERE kind='created'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        db.query_row(
            "SELECT body FROM user_resources WHERE task_unreadable=1",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "{broken"
    );
    assert!(get(&db, &id(5)).is_err());
    let objects = |db: &Connection| {
        db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
            r.get::<_, u32>(0)
        })
        .unwrap()
    };
    let n50 = objects(&db);
    migrations::apply(&mut db, &migrations::PROFILE[..51]).unwrap();
    let n51 = objects(&db);
    assert_eq!((n50, n51), (271, 283));
    migrations::apply(&mut db, &migrations::PROFILE[..52]).unwrap();
    assert_eq!(objects(&db), 294);
    migrations::apply(&mut db, &migrations::PROFILE[..53]).unwrap();
    assert_eq!(objects(&db), 294);
    migrations::apply(&mut db, &migrations::PROFILE[..54]).unwrap();
    assert_eq!(objects(&db), 313);
    migrations::apply(&mut db, &migrations::PROFILE[..55]).unwrap();
    assert_eq!(objects(&db), 317);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    assert_eq!(objects(&db), 334);
    assert!(matches!(
        areas::run(
            &mut db,
            Call::Adopt {
                first: 80.into(),
                areas: vec![80.into(), 81.into()]
            }
        )
        .unwrap(),
        Reply::Applied
    ));
    assert!(matches!(
        get(&db, &id(4)).unwrap().unwrap().draft.content,
        ResourceContent::Task {
            status: TaskState::Done,
            ..
        }
    ));
    assert_eq!(
        migrations::validate_current(&db, migrations::PROFILE).unwrap(),
        56
    );
}
#[test]
fn disposal_rolls_back_then_moves_or_trashes_every_dependent() {
    let mut db = fixture();
    seed(&db, 1, "open", false, None, "", false);
    desk(&db, 80, 20, 1);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    db.execute(
        "INSERT INTO projects(id,title,revision,area) VALUES(?1,'Launch',1,?2)",
        params![id(40), id(80)],
    )
    .unwrap();
    let dispose = |db: &mut Connection, area: u128, disposal| {
        areas::run(
            db,
            Call::DisposeArea {
                area: area.into(),
                disposal,
            },
        )
    };
    db.execute_batch("CREATE TEMP TRIGGER fail_move BEFORE UPDATE ON projects BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
    assert!(dispose(&mut db, 80, AreaDisposal::MoveTo(81.into())).is_err());
    assert!(dispose(&mut db, 80, AreaDisposal::Trash).is_err());
    let home = |db: &Connection| {
        db.query_row("SELECT task_area,trashed FROM user_resources", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
        })
        .unwrap()
    };
    assert_eq!(home(&db), (id(80), false));
    db.execute_batch("DROP TRIGGER fail_move").unwrap();
    dispose(&mut db, 80, AreaDisposal::MoveTo(81.into())).unwrap();
    assert_eq!(home(&db), (id(81), false));
    dispose(&mut db, 81, AreaDisposal::Trash).unwrap();
    assert_eq!(home(&db), (id(81), true));
    assert!(db
        .query_row("SELECT deleted FROM projects", [], |r| r.get::<_, bool>(0))
        .unwrap());
}
#[test]
fn large_profile_migration_and_indexed_pages() {
    let mut db = fixture();
    db.execute(
        "INSERT INTO task_lists(id,title,revision) VALUES(?1,'Fixture',1)",
        [id(40000)],
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    let project = id(40000);
    for n in 1..=10000 {
        seed(
            &tx,
            n,
            if n % 5 == 0 { "blocked" } else { "open" },
            false,
            (n % 3 == 0).then_some(project.as_str()),
            "Migration fixture",
            n % 5 == 0,
        )
    }
    tx.commit().unwrap();
    let start = Instant::now();
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    eprintln!("10000-task v48 to v51 {:?}", start.elapsed());
    areas::run(
        &mut db,
        Call::Adopt {
            first: 1.into(),
            areas: vec![1.into()],
        },
    )
    .unwrap();
    for (sql, index) in [
        (coordination::DUE_PICKUP, "user_tasks_pickup"),
        (coordination::DUE_REMINDER, "user_tasks_reminder"),
    ] {
        let mut plan = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let steps = plan
            .query_map([0], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            steps
                .iter()
                .any(|s| s.contains("SEARCH") && s.contains(index)),
            "{steps:?}"
        );
    }
    let open = "kind='task' AND task_unreadable=0 AND trashed=0";
    let manual = "ifnull(sort_key,char(127)),id";
    let day = format!("day_due,ifnull(due_time,'24:00'),priority_rank,{manual}");
    for (index, filter, order) in [
        (
            "task_day",
            "completed=0 AND day_due>='2026-11-29'",
            day.as_str(),
        ),
        (
            "task_person_day",
            "completed=0 AND day_due='2026-11-29' AND task_owner IN ('you','both')",
            day.as_str(),
        ),
        (
            "task_area_state",
            "task_area='a' AND task_project IS NULL AND status='ready'",
            manual,
        ),
        (
            "task_project_state",
            "task_project='p' AND status='ready'",
            manual,
        ),
        (
            "task_agent_state",
            "task_owner IN ('agent','both') AND status='ready'",
            manual,
        ),
    ] {
        let plan = format!(
            "EXPLAIN QUERY PLAN SELECT id FROM user_resources INDEXED BY {index}
                           WHERE {open} AND {filter} ORDER BY {order} LIMIT 100"
        );
        let steps: Vec<String> = db
            .prepare(&plan)
            .unwrap()
            .query_map([], |r| r.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(
            steps
                .iter()
                .any(|step| step.contains("SEARCH") && step.contains(index)),
            "{steps:?}"
        );
        assert!(
            !steps.iter().any(|step| step.contains("TEMP B-TREE")),
            "{steps:?}"
        );
    }
    for view in [
        TaskView::Today,
        TaskView::Upcoming { days: 14 },
        TaskView::Area,
        TaskView::Project,
        TaskView::AgentWork,
    ] {
        let q = TaskQuery {
            view,
            today: "2026-11-29".parse().unwrap(),
            area: (view == TaskView::Area).then(|| 1.into()),
            project: (view == TaskView::Project).then(|| 40000.into()),
            search: String::new(),
            after: None,
            limit: 100,
        };
        let mut times = vec![];
        let mut max_bytes = 0;
        for _ in 0..20 {
            let start = Instant::now();
            let ResourceResponse::TaskPage(p) = task_query::list(&db, q.clone()).unwrap() else {
                panic!()
            };
            times.push(start.elapsed());
            assert_eq!(p.sections.iter().map(|s| s.rows.len()).sum::<usize>(), 100);
            let reply: ResourceResponse = ResourceResponse::TaskPage(p);
            let bytes = json(&reply).unwrap().len();
            assert!(bytes < 65536);
            max_bytes = max_bytes.max(bytes);
        }
        times.sort();
        eprintln!("{view:?} 100 rows, {max_bytes} bytes, p95 {:?}", times[18]);
    }
    let mut times = vec![];
    for _ in 0..20 {
        let start = Instant::now();
        let counts = task_query::counts(&db, "2026-11-29").unwrap();
        times.push(start.elapsed());
        assert!(counts.today > 0)
    }
    times.sort();
    eprintln!("counts p95 {:?}", times[18]);
}

#[test]
fn capacity_and_delete_triggers_keep_usage_links_and_inbox_consistent() {
    let mut db = fixture();
    seed(&db, 1, "open", false, None, "", false);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let task = id(1);
    let tx = db.transaction().unwrap();
    for n in 0..500 {
        tx.execute("INSERT INTO task_activity(task,at_ms,actor,kind,body) VALUES(?1,?2,'you','comment','{}')",params![task,n]).unwrap();
    }
    assert_eq!(tx.query_row("SELECT count(*),count(*) FILTER(WHERE kind='created'),min(at_ms) FILTER(WHERE kind='comment') FROM task_activity",[],|r|Ok((r.get::<_,u32>(0)?,r.get::<_,u32>(1)?,r.get::<_,i64>(2)?))).unwrap(),(500,1,1));
    tx.execute("UPDATE task_activity_usage SET bytes=67108864", [])
        .unwrap();
    assert!(tx.execute("INSERT INTO task_activity(task,at_ms,actor,kind,body) VALUES(?1,600,'you','comment','{\"long\":true}')",[&task]).is_err());
    tx.execute("UPDATE task_activity_usage SET bytes=(SELECT sum(length(CAST(body AS BLOB))) FROM task_activity)",[]).unwrap();
    for n in 0..512 {
        tx.execute(
            "INSERT INTO projects(id,title,revision,area) VALUES(?1,'P',1,?2)",
            params![id(n + 20), id(2000 + n / 128)],
        )
        .unwrap();
    }
    assert!(tx
        .execute(
            "INSERT INTO projects(id,title,revision) VALUES(?1,'P',1)",
            [id(555)]
        )
        .is_err());
    assert!(tx
        .execute(
            "UPDATE projects SET area=?2 WHERE id=?1",
            params![id(20), id(2001)]
        )
        .is_err());
    for n in 0..32 {
        tx.execute(
            "INSERT INTO task_links(task,id,kind,target,created_ms) VALUES(?1,?2,'page',?3,0)",
            params![task, id(n + 50), format!("https://example.com/{n}")],
        )
        .unwrap();
    }
    assert!(tx.execute("INSERT INTO task_links(task,id,kind,target,created_ms) VALUES(?1,?2,'page','https://example.org/',0)",params![task,id(90)]).is_err());
    for n in 0..1000 {
        tx.execute("INSERT INTO inbox_items(id,task,kind,revision,body,state,created_ms) VALUES(?1,?2,'update',1,'{}','open',1)",params![id(1000+n),task]).unwrap();
    }
    assert!(tx.execute("INSERT INTO inbox_items(id,kind,revision,body,state,created_ms) VALUES(?1,'update',1,'{}','open',1)",[id(3000)]).is_err());
    tx.execute("DELETE FROM user_resources WHERE id=?1", [task])
        .unwrap();
    for table in ["task_links", "task_activity"] {
        assert_eq!(
            tx.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            0
        )
    }
    assert_eq!(
        tx.query_row("SELECT bytes FROM task_activity_usage", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    assert_eq!(tx.query_row("SELECT count(*) FROM inbox_items WHERE task IS NULL AND state='expired' AND closed_ms IS NOT NULL",[],|r|r.get::<_,u32>(0)).unwrap(),1000);
}
#[test]
fn github_queue_coalesces_fields_and_refuses_stale_settlement() {
    use zephium_core::github::{GithubError, GithubField, GithubState};
    let mut db = fixture();
    seed(&db, 1, "open", false, None, "", false);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let task = id(1);
    let tx = db.transaction().unwrap();
    task_links::add(&tx, &task, "https://github.com/Owner/Repo/pull/12", None)
        .unwrap()
        .unwrap();
    let link = github::links(&tx, &task).unwrap().pop().unwrap().id;
    tx.commit().unwrap();
    let update = zephium_core::ports::store::GithubSnapshot {
        node: Some("issue-node".into()),
        title: "Merge".into(),
        state: GithubState::Closed,
        state_reason: Some("completed".into()),
        draft: false,
        author: None,
        remote_updated: "2026-11-29".into(),
        last_comment: Some("comment-node".into()),
        synced_ms: 10,
    };
    assert!(github::update(&db, &link, &update).unwrap());
    assert_eq!(
        github::Database(&mut db)
            .sync_state(&link)
            .unwrap()
            .unwrap()
            .last_comment
            .as_deref(),
        Some("comment-node")
    );
    assert!(!github::update(
        &db,
        &link,
        &zephium_core::ports::store::GithubSnapshot {
            synced_ms: 9,
            ..update
        }
    )
    .unwrap());
    let gh = github::Database(&mut db);
    assert!(gh.enqueue(&link, GithubField::Title, "first", 5).unwrap());
    let old = gh.pending(5, 1).unwrap().pop().unwrap();
    assert!(gh.enqueue(&link, GithubField::Title, "second", 5).unwrap());
    assert!(!gh.settle(&old).unwrap());
    for _ in 0..2 {
        gh.enqueue(&link, GithubField::Comment, "yes", 6).unwrap();
    }
    let rows = gh.pending(10, 10).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(gh.retry(&rows[0], 20, None).unwrap());
    assert!(!gh.settle(&rows[0]).unwrap());
    assert_eq!(gh.pending(10, 10).unwrap().len(), 2);
    assert!(gh
        .retry(&rows[1], 20, Some(GithubError::Forbidden))
        .unwrap());
    let failed = gh.failed(&link, 0, 10).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].failure.as_deref(), Some("forbidden"));
    assert!(gh.settle(&failed[0]).unwrap());
    db.execute("DELETE FROM task_links WHERE id=?1", [link])
        .unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM github_outbox", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
}

#[test]
fn github_inbound_rolls_back_late_failures_and_deduplicates_after_activity_pruning() {
    use zephium_core::{
        github::GithubState,
        ports::store::{GithubSnapshot, IncomingGithubChange, TaskStoreCall, TaskWrite},
        tasks::reducer::{Outcome, Settlement, TaskEffect, TaskSnapshot},
    };
    let mut db = fixture();
    seed(&db, 1, "open", true, None, "", false);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let task = ResourceId::from(1);
    let url = "https://github.com/owner/repo/issues/2";
    let tx = db.transaction().unwrap();
    task_links::add(&tx, &task.to_string(), url, None)
        .unwrap()
        .unwrap();
    tx.commit().unwrap();
    let link = github::links(&db, &task.to_string()).unwrap().remove(0);
    let record = get(&db, &task.to_string()).unwrap().unwrap();
    let original_title = record.draft.title.clone();
    let mut draft = record.draft;
    draft.title = "Renamed".into();
    let actor = ActivityActor::GitHub {
        login: "mira".into(),
    };
    let change = || IncomingGithubChange {
        task,
        link: ResourceId::parse(&link.id).unwrap(),
        expected_updated: None,
        expected_comment: None,
        expected_synced: None,
        snapshot: GithubSnapshot {
            node: Some("N".into()),
            title: "Renamed".into(),
            state: GithubState::Open,
            state_reason: None,
            draft: false,
            author: Some("mira".into()),
            remote_updated: "2026-11-29T11:00:00Z".into(),
            last_comment: Some("C".into()),
            synced_ms: 12,
        },
        write: Some(TaskWrite {
            expected: Some(record.revision.clone()),
            reminder: None,
            finished_turn: None,
            outcome: Outcome {
                settlement: Settlement::Immediate,
                next: TaskSnapshot {
                    id: task,
                    draft: draft.clone(),
                    github: vec![link.item.clone()],
                },
                effects: vec![TaskEffect::Disarm],
                activity: vec![ActivityEntry {
                    actor: actor.clone(),
                    at: 12,
                    kind: ActivityKind::GithubEvent {
                        event: GithubEventKind::Renamed,
                    },
                }],
            },
        }),
        comments: vec![(
            "C".into(),
            ActivityEntry {
                actor: actor.clone(),
                at: 11,
                kind: ActivityKind::GithubComment {
                    author: "mira".into(),
                    body: "body".into(),
                    url: format!("{url}#issuecomment-1"),
                },
            },
        )],
    };
    let mut malformed = change();
    malformed.comments[0].0 = "invalid/node".into();
    assert!(!Call::Tasks(TaskStoreCall::CommitGithub(Box::new(malformed))).validate());
    let mut echo = change();
    echo.write
        .as_mut()
        .unwrap()
        .outcome
        .effects
        .push(TaskEffect::GithubWrite {
            field: zephium_core::github::GithubField::Title,
        });
    assert!(!Call::Tasks(TaskStoreCall::CommitGithub(Box::new(echo))).validate());
    let run = |db: &mut Connection, change| {
        coordination::run(db, 1.into(), TaskStoreCall::CommitGithub(Box::new(change)))
    };
    db.execute(
        "UPDATE user_resources SET task_pickup_ms=42 WHERE id=?1",
        [task.to_string()],
    )
    .unwrap();
    db.execute_batch("CREATE TEMP TRIGGER fail_cursor BEFORE UPDATE ON github_links BEGIN SELECT RAISE(ABORT,'injected'); END").unwrap();
    assert!(run(&mut db, change()).is_err());
    let counts = |db: &Connection| {
        db.query_row("SELECT (SELECT count(*) FROM task_activity WHERE actor='github'), (SELECT count(*) FROM github_seen_comments), task_pickup_ms FROM user_resources",[],|r| Ok((r.get::<_,u32>(0)?,r.get::<_,u32>(1)?,r.get::<_,Option<i64>>(2)?))).unwrap()
    };
    let current = get(&db, &task.to_string()).unwrap().unwrap();
    assert_eq!(
        (current.revision, current.draft.title),
        (record.revision.clone(), original_title)
    );
    assert_eq!(counts(&db), (0, 0, Some(42)));
    assert_eq!(
        github::links(&db, &task.to_string()).unwrap()[0].synced_at,
        None
    );
    db.execute_batch("DROP TRIGGER fail_cursor").unwrap();
    let mut stale = change();
    stale.write.as_mut().unwrap().expected = Some("999".into());
    assert!(matches!(
        run(&mut db, stale).unwrap(),
        Reply::Error(ResourceError::Conflict)
    ));
    let mut wrong_task = change();
    wrong_task.task = ResourceId::from(2);
    assert!(matches!(
        run(&mut db, wrong_task).unwrap(),
        Reply::Error(ResourceError::NotFound)
    ));
    assert_eq!(counts(&db), (0, 0, Some(42)));

    assert!(matches!(
        run(&mut db, change()).unwrap(),
        Reply::Committed(..)
    ));
    let applied = get(&db, &task.to_string()).unwrap().unwrap();
    assert_eq!(
        applied.revision,
        (record.revision.parse::<u64>().unwrap() + 1).to_string()
    );
    assert_eq!(applied.draft.title, "Renamed");
    assert_eq!(counts(&db), (2, 1, None));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM task_activity WHERE actor_ref='mira' AND actor='github'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        2
    );
    assert!(
        matches!(run(&mut db,change()).unwrap(),Reply::Resource(r) if matches!(*r, ResourceResponse::Acknowledged))
    );
    let mut obsolete = change();
    obsolete.snapshot.title = "Stale".into();
    assert!(matches!(
        run(&mut db, obsolete).unwrap(),
        Reply::Error(ResourceError::Conflict)
    ));

    db.execute("DELETE FROM task_activity WHERE kind='github_comment'", [])
        .unwrap();
    let mut overlap = change();
    overlap.expected_updated = Some(overlap.snapshot.remote_updated.clone());
    overlap.expected_synced = Some(12);
    overlap.expected_comment = Some("C".into());
    overlap.snapshot.remote_updated = "2026-11-29T12:00:00Z".into();
    overlap.snapshot.synced_ms = 13;
    let write = overlap.write.as_mut().unwrap();
    write.expected = Some(applied.revision.clone());
    write.outcome.activity.clear();
    write.outcome.effects.clear();
    assert!(matches!(run(&mut db, overlap).unwrap(), Reply::Applied));
    assert_eq!(
        get(&db, &task.to_string()).unwrap().unwrap().revision,
        applied.revision
    );
    assert_eq!(counts(&db), (1, 1, None));
    assert_eq!(
        github::links(&db, &task.to_string()).unwrap()[0].synced_at,
        Some(13)
    );
    db.execute("DELETE FROM user_resources WHERE id=?1", [task.to_string()])
        .unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM github_seen_comments", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
}

#[test]
fn notification_lookup_refuses_unrelated_sources_and_malformed_keys() {
    let mut db = fixture();
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let item = ResourceId::from(42);
    for (source, key) in [
        ("system", "gh:12:2026-11-29T11:00:00Z"),
        ("github", "gh:../12:2026-11-29T11:00:00Z"),
        ("github", "gh::2026-11-29T11:00:00Z"),
        ("github", "gh:12:invalidZ"),
        ("github", "other:12:2026-11-29T11:00:00Z"),
    ] {
        db.execute("INSERT OR REPLACE INTO inbox_items(id,kind,revision,body,dedupe,state,created_ms) VALUES(?1,'update',1,?2,?3,'open',1)",
            params![item.to_string(),serde_json::json!({"source":{"kind":source}}).to_string(),key]).unwrap();
        assert_eq!(
            github::Database(&mut db).notification_thread(item).unwrap(),
            None
        );
    }
}

#[test]
fn inbox_pages_are_stable_and_answers_compare_generations() {
    use zephium_core::{inbox::*, ports::store::InboxClose};
    let mut db = fixture();
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let draft = |title: &str, at| InboxDraft {
        reason: None,
        kind: InboxKind::Update,
        source: InboxSource::System,
        area: None,
        area_name: None,
        task: None,
        task_title: None,
        title: title.into(),
        detail: String::new(),
        untrusted: false,
        danger: false,
        options: vec![],
        recommendation: None,
        group: None,
        created_at: at,
        expires_at: None,
    };
    let mut ids = vec![];
    for (i, title) in ["old", "middle", "new"].into_iter().enumerate() {
        let call = || Call::CreateInbox {
            draft: Box::new(draft(title, i as i64)),
            dedupe: Some(title.into()),
        };
        let Reply::InboxItem(item) = areas::run(&mut db, call()).unwrap() else {
            panic!()
        };
        let Reply::InboxItem(replay) = areas::run(&mut db, call()).unwrap() else {
            panic!()
        };
        assert_eq!(item, replay);
        let InboxId::Durable(id) = item.id else {
            panic!()
        };
        ids.push(id);
    }
    let page = |after, section| Call::InboxPage {
        section,
        after,
        limit: 1,
    };
    let Reply::InboxPage { items, next } = areas::run(&mut db, page(None, None)).unwrap() else {
        panic!()
    };
    assert_eq!(items[0].title, "new");
    assert!(matches!(
        areas::run(
            &mut db,
            Call::CloseInbox {
                id: ids[2],
                expected_revision: 2,
                state: InboxClose::Answered
            }
        )
        .unwrap(),
        Reply::Error(ResourceError::Conflict)
    ));
    assert!(matches!(
        areas::run(
            &mut db,
            Call::CloseInbox {
                id: ids[2],
                expected_revision: 1,
                state: InboxClose::Answered
            }
        )
        .unwrap(),
        Reply::Applied
    ));
    assert!(matches!(
        areas::run(&mut db, page(next.clone(), Some(InboxKind::Result))).unwrap(),
        Reply::Error(ResourceError::Invalid)
    ));
    let Reply::InboxPage { items, .. } = areas::run(&mut db, page(next, None)).unwrap() else {
        panic!()
    };
    assert_eq!(items[0].title, "middle");
    let mut foreign = draft("Unknown task", 0);
    foreign.task = Some(999.into());
    assert!(matches!(
        areas::run(
            &mut db,
            Call::CreateInbox {
                draft: Box::new(foreign),
                dedupe: None
            }
        )
        .unwrap(),
        Reply::Error(ResourceError::NotFound)
    ));
}
#[test]
fn task_batch_has_one_receipt_and_rolls_back_on_a_late_failure() {
    let mut db = fixture();
    seed(&db, 1, "open", true, None, "Capture", false);
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let draft = get(&db, &id(1)).unwrap().unwrap().draft;
    let mut second = draft.clone();
    second.related.push(id(555));
    let command = |last| ResourceCommand {
        request_id: "request-batch-of-tasks".into(),
        version: 1,
        intent: ResourceIntent::CreateTasks {
            drafts: vec![draft.clone(), last],
            source: MakeTasksSource::Checklist { resource: 1.into() },
        },
    };
    assert!(matches!(
        mutate(&mut db, 1.into(), command(second)).unwrap(),
        ResourceResponse::Error {
            error: ResourceError::NotFound
        }
    ));
    assert_eq!(
        db.query_row("SELECT count(*) FROM user_resources", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        1
    );
    let apply = |db: &mut Connection| match mutate(db, 1.into(), command(draft.clone())).unwrap() {
        ResourceResponse::TasksCreated { records, .. } => records,
        _ => panic!(),
    };
    let first = apply(&mut db);
    assert_eq!(first.len(), 2);
    assert_eq!(first, apply(&mut db));
    assert_eq!(
        db.query_row("SELECT count(*) FROM user_resource_receipts", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        1
    );
}

#[test]
fn corrupted_area_settings_are_refused_without_mutation() {
    let mut db = fixture();
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    db.execute("INSERT INTO areas VALUES(?1,1,'[]',0)", [id(1)])
        .unwrap();
    assert!(areas::run(&mut db, Call::GetArea { space: 1.into() }).is_err());
    let body: String = db
        .query_row("SELECT body FROM areas", [], |r| r.get(0))
        .unwrap();
    assert_eq!(body, "[]");
}

#[test]
fn activity_cursor_is_accepted_by_the_port_and_bound_to_its_task() {
    let mut db = fixture();
    for n in [1, 2] {
        seed(&db, n, "open", true, None, "", false);
    }
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    task_activity::append(
        &db,
        &id(1),
        &ActivityEntry {
            at: 15000,
            actor: ActivityActor::You,
            kind: ActivityKind::Comment {
                text: "Done reviewing".into(),
                untrusted: false,
            },
        },
    )
    .unwrap();
    let ResourceResponse::TaskActivity { page } =
        task_activity::page(&db, &id(1), None, 1).unwrap()
    else {
        panic!()
    };
    let cursor = page.before.unwrap();
    assert!(ResourceCall::TaskActivity {
        task: id(1),
        before: Some(cursor.clone()),
        limit: 1
    }
    .validate());
    let ResourceResponse::TaskActivity { page } =
        task_activity::page(&db, &id(1), Some(&cursor), 1).unwrap()
    else {
        panic!()
    };
    assert!(matches!(page.entries[0].kind, ActivityKind::Created { .. }));
    assert!(matches!(
        task_activity::page(&db, &id(2), Some(&cursor), 1).unwrap(),
        ResourceResponse::Error {
            error: ResourceError::Invalid
        }
    ));
}

#[test]
fn empty_profile_areas_are_lazy_scoped_and_revisioned() {
    use zephium_core::areas::{AreaField, AreaRules, AreaSettings};

    let mut hub = Hub::in_memory().unwrap();
    let profile = ProfileId::from(1);
    let space = SpaceId::from(10);
    hub.registry.insert(profile);
    hub.session_scopes.insert((profile, space));
    let Reply::Area(defaults) = hub.system_call(profile, Call::GetArea { space }) else {
        panic!()
    };
    assert_eq!(defaults, AreaSettings::new(space));
    assert_eq!(
        hub.profile_conn(profile)
            .unwrap()
            .query_row("SELECT count(*) FROM areas", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        0
    );
    let update = || Call::UpdateArea {
        space,
        expected_revision: 0,
        set: vec![AreaField::Rules(AreaRules {
            text: "Review before sending".into(),
            ..Default::default()
        })],
    };
    let Reply::Area(updated) = hub.system_call(profile, update()) else {
        panic!()
    };
    assert_eq!(updated.revision, 1);
    assert_eq!(updated.rules.text, "Review before sending");
    assert!(matches!(
        hub.system_call(profile, update()),
        Reply::Error(ResourceError::Conflict)
    ));
    assert!(matches!(
        hub.system_call(profile, Call::GetArea { space: 11.into() }),
        Reply::Error(ResourceError::NotFound)
    ));
    let Reply::Areas(areas) = hub.system_call(profile, Call::ListAreas) else {
        panic!()
    };
    assert_eq!(areas, vec![updated]);
}

#[test]
fn area_picker_pages_and_desk_counts_stay_with_their_owner() {
    let mut hub = Hub::in_memory().unwrap();
    let profile = ProfileId::from(1);
    let space = SpaceId::from(10);
    hub.registry.insert(profile);
    hub.session_scopes.insert((profile, space));
    let db = hub.profile_conn(profile).unwrap();
    desk(db, 10, 20, 1);
    desk(db, 10, 21, 1);
    desk(db, 11, 22, 1);
    for (n, area, deleted) in [(31, 10, 0), (32, 10, 1), (33, 11, 0), (34, 10, 0)] {
        db.execute("INSERT INTO projects(id,area,title,state,revision,deleted,created_ms,updated_ms) VALUES(?1,?2,'Ship','active',1,?3,1,1)", params![id(n),id(area),deleted]).unwrap();
    }
    assert!(matches!(
        hub.system_call(profile, Call::DeskCount { space }),
        Reply::DeskCount(2)
    ));
    assert!(matches!(
        hub.system_call(profile, Call::DeskCount { space: 11.into() }),
        Reply::Error(ResourceError::NotFound)
    ));
    let page = |after, limit| Call::AreaProjects {
        space,
        after,
        limit,
    };
    let Reply::AreaProjects { items, next } = hub.system_call(profile, page(None, 1)) else {
        panic!("first page")
    };
    assert_eq!(items.len(), 1);
    assert_eq!(next, Some(31.into()));
    let Reply::AreaProjects { items, next } = hub.system_call(profile, page(next, 1)) else {
        panic!("second page")
    };
    assert_eq!(items[0].id, 34.into());
    assert_eq!(next, None);
    for call in [page(Some(33.into()), 1), page(None, 0), page(None, 101)] {
        assert!(matches!(
            hub.system_call(profile, call),
            Reply::Error(ResourceError::Invalid)
        ));
    }
    let db = hub.profile_conn(profile).unwrap();
    let title = format!("P{}Z", "\t".repeat(1022));
    for n in 50..100 {
        db.execute(
            "INSERT INTO projects(id,area,title,revision) VALUES(?1,?2,?3,1)",
            params![id(n), space.to_string(), title],
        )
        .unwrap();
    }
    let mut after = None;
    let mut total = 0;
    let mut max_bytes = 0;
    loop {
        let Reply::AreaProjects { items, next } = hub.system_call(profile, page(after, 100)) else {
            panic!("bounded page")
        };
        let count = items.len();
        let reply = zephium_ipc::system::AreaReplyV1::Projects { items, next };
        let bytes = json(&reply).unwrap().len();
        assert!(bytes <= 65536 && count > 0);
        max_bytes = max_bytes.max(bytes);
        total += count;
        if next.is_none() {
            break;
        }
        after = next;
    }
    assert_eq!(total, 52);
    eprintln!("52 project picker rows: max {max_bytes} bytes");
}

#[test]
fn session_working_view_looks_up_only_the_owning_profile() {
    let mut hub = Hub::in_memory().unwrap();
    let profile = ProfileId::from(1);
    let other = ProfileId::from(2);
    hub.registry.extend([profile, other]);
    hub.profile_conn(profile).unwrap().execute(
        "INSERT INTO agent_sessions(id,space,task,provider,program,origin,folder,title,mode,state,created_at,updated_at) VALUES(?1,?2,NULL,'codex','fixture','new','/tmp','Session','edits','{}','0','0')",
        params![id(30), id(10)]
    ).unwrap();
    assert_eq!(
        hub.session_database(profile)
            .unwrap()
            .working_view(&id(30))
            .unwrap(),
        Some((id(10), None))
    );
    assert_eq!(
        hub.session_database(other)
            .unwrap()
            .working_view(&id(30))
            .unwrap(),
        None
    );
    assert_eq!(
        hub.session_database(profile)
            .unwrap()
            .working_view("bad")
            .unwrap(),
        None
    );
}

#[test]
fn task_rows_page_large_contexts_and_omit_invalid_destinations() {
    let mut db = fixture();
    for n in 1..=30 {
        seed(&db, n, "open", false, None, "", false);
    }
    migrations::apply(&mut db, migrations::PROFILE).unwrap();
    let url = format!("https://example.org/{}", "p".repeat(8000));
    db.execute(
        "UPDATE user_resources SET context_url=?1, context_title=?2",
        params![url, "\"".repeat(1024)],
    )
    .unwrap();
    db.execute(
        "UPDATE user_resources SET context_url='javascript:bad' WHERE id=?1",
        [id(30)],
    )
    .unwrap();
    let mut query = TaskQuery {
        view: TaskView::Search,
        today: "2026-11-29".parse().unwrap(),
        area: None,
        project: None,
        search: String::new(),
        limit: 100,
        after: None,
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut pages = 0;
    let mut max_bytes = 0;
    loop {
        let ResourceResponse::TaskPage(page) = task_query::list(&db, query.clone()).unwrap() else {
            panic!("task page")
        };
        let bytes = json(&page).unwrap().len();
        assert!(bytes < 65536);
        max_bytes = max_bytes.max(bytes);
        pages += 1;
        for row in page.sections.iter().flat_map(|s| &s.rows) {
            assert!(seen.insert(row.id));
            let wire = serde_json::to_value(row).unwrap();
            assert_eq!(wire["duration"], 25);
            if row.id == 30.into() {
                assert!(wire.get("context").is_none());
            } else {
                assert_eq!(wire["context"]["url"], url);
            }
        }
        query.after = page.next;
        if query.after.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 30);
    assert!(pages > 1);
    eprintln!("30 context rows: {pages} pages, max {max_bytes} bytes");
}
