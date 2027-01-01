use super::*;
use zephium_core::{
    item::{Placement, SpaceSection},
    profiles::ProfileKind,
    session::{PersistedItem, PersistedKind, PersistedProfile, PersistedSpace, SessionState},
    work::environment::WorkEnvironmentSnapshot,
};

fn before_aged(db: &Connection) {
    db.execute_batch(
        "DROP TABLE rows_used; DROP TABLE found_pictures; DROP TABLE subjects_offered;
        DROP INDEX steps_single;
        PRAGMA user_version=74;",
    )
    .unwrap();
    crate::migrations::verify_product(db).unwrap();
}
fn before_steps(db: &Connection) {
    before_aged(db);
    for trigger in [
        "laid",
        "placed",
        "tied",
        "untied",
        "row_named",
        "named",
        "titled",
    ] {
        db.execute_batch(&format!("DROP TRIGGER step_{trigger};"))
            .unwrap();
    }
    db.execute_batch(
        "DROP TABLE step_now; DROP TABLE step_changes; DROP TABLE steps;
        UPDATE placements SET ordinal=ordinal/4294967296;",
    )
    .unwrap();
    let window = include_str!("window.sql");
    let (_, undo) = window.split_once("CREATE TABLE canvas_undo").unwrap();
    let (undo, _) = undo.split_once(';').unwrap();
    db.execute_batch(&format!(
        "CREATE TABLE canvas_undo{undo}; {} PRAGMA user_version=73;",
        include_str!("library.sql").lines().next().unwrap()
    ))
    .unwrap();
    crate::migrations::verify_product(db).unwrap();
}
fn before_lists(db: &Connection) {
    before_steps(db);
    db.execute_batch("ALTER TABLE projects DROP COLUMN ink; PRAGMA user_version=72;")
        .unwrap();
    crate::migrations::verify_product(db).unwrap();
}
fn before_time(db: &Connection) {
    before_lists(db);
    db.execute_batch("ALTER TABLE pages DROP COLUMN local_pdf; PRAGMA user_version=71;")
        .unwrap();
    crate::migrations::verify_product(db).unwrap();
    db.execute_batch(
        "DROP TRIGGER end_question; DROP TABLE outside_questions; PRAGMA user_version=70;",
    )
    .unwrap();
    crate::migrations::verify_product(db).unwrap();
    db.execute_batch(
        "DROP TABLE kept_pictures; ALTER TABLE canvas_undo DROP COLUMN at; PRAGMA user_version=69;",
    )
    .unwrap();
    db.execute_batch("DROP TABLE remote_work; DROP TABLE stop_requests; DROP TABLE assignments; DROP TABLE planner_events; DROP TABLE work_limit; DROP INDEX run_time; DROP INDEX run_active; DROP INDEX run_long; DROP INDEX run_end; DROP INDEX run_place; DROP INDEX work_tasks; DROP INDEX work_days; DROP INDEX one_task_per_run; PRAGMA user_version=68;").unwrap();
    crate::migrations::verify_product(db).unwrap();
    db.execute_batch("DROP TABLE watches; PRAGMA user_version=67;")
        .unwrap();
    crate::migrations::verify_product(db).unwrap();
    db.execute_batch("DROP TABLE workspace_hours; DROP TABLE focus_sessions; DROP TABLE focus_options; PRAGMA user_version=66;").unwrap();
    crate::migrations::verify_product(db).unwrap();
}
fn before_planner(db: &Connection) {
    before_time(db);
    db.execute_batch("DROP TRIGGER planner_times; DROP VIEW task_times; DROP TABLE task_alerts; DROP TABLE task_undo; DROP INDEX planner_decisions; DROP INDEX planner_latest; DROP INDEX planner_today; DROP INDEX planner_upcoming; DROP INDEX planner_any; DROP INDEX planner_some; DROP INDEX planner_done; DROP INDEX planner_project;
 ALTER TABLE projects DROP COLUMN headings;
 ALTER TABLE user_resources DROP COLUMN task_run;
 ALTER TABLE user_resources DROP COLUMN labels;
 ALTER TABLE user_resources DROP COLUMN heading;
 ALTER TABLE user_resources DROP COLUMN someday;
 ALTER TABLE user_resources DROP COLUMN today_order;
 ALTER TABLE user_resources DROP COLUMN upcoming_order;
 ALTER TABLE user_resources DROP COLUMN anytime_order;
 ALTER TABLE user_resources DROP COLUMN someday_order;
 ALTER TABLE user_resources DROP COLUMN done_order;
 ALTER TABLE user_resources DROP COLUMN project_order;
 PRAGMA user_version=65;").unwrap();
    crate::migrations::verify_product(db).unwrap();
}
fn before_home(db: &Connection) {
    before_planner(db);
    db.execute_batch("DROP TABLE space_home; DROP TABLE app_pages; DROP TABLE workflow_occurrences;
        DROP INDEX outline_order; ALTER TABLE placements DROP COLUMN kept; ALTER TABLE placements DROP COLUMN ordinal;
        DROP INDEX one_today; CREATE UNIQUE INDEX one_today ON workspaces(day) WHERE day IS NOT NULL AND removed=0 AND archived=0;
        PRAGMA user_version=64;").unwrap();
    crate::migrations::verify_product(db).unwrap();
}

pub(super) fn day() -> Date {
    "2026-12-16".parse().unwrap()
}
fn scope() -> Scope {
    Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: None,
    }
}
pub(super) fn snapshot(store: &ProductStore, s: Scope, today: Date) -> Snapshot {
    let View::Snapshot(view) = store.read(s, today, Query::Snapshot).unwrap() else {
        panic!()
    };
    *view
}

fn apply(store: &mut ProductStore, s: Scope, d: Date, intent: Intent) -> Operation {
    let rev = revision(&store.db, s.profile).unwrap();
    store.apply(s, rev, d, 100 + rev, intent).unwrap()
}

pub(super) fn setup() -> (tempfile::TempDir, ProductStore, Scope) {
    let dir = tempfile::tempdir().unwrap();
    let mut s = scope();
    let path = dir.path().join(format!("product-{}.sqlite", s.profile));
    migrate::create(&path, s.profile, None, std::sync::Arc::new(|| true)).unwrap();
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    apply(
        &mut store,
        s,
        day(),
        Intent::SaveSpace(Space {
            id: s.space,
            name: "Studio".into(),
            order: 0,
            look: Default::default(),
            context: "Notes".into(),
        }),
    );
    let op = apply(&mut store, s, day(), Intent::Today);
    s.workspace = Some(op.workspace.unwrap());
    (dir, store, s)
}
fn search(db: &mut ProductStore, s: Scope, query: &str) -> CardId {
    let op = apply(
        db,
        s,
        day(),
        Intent::Open {
            content: Open::Search(query.into()),
            origin: Origin::Field,
        },
    );
    let Change::Card(_, id) = op.changes[0] else {
        panic!()
    };
    id
}

#[test]
fn undo_survives_reopen_and_retains_origin_and_personal_geometry() {
    let (dir, mut store, s) = setup();
    let root = search(&mut store, s, "islands");
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::Open {
            content: Open::Page {
                url: "https://example.org/".into(),
                title: "One".into(),
            },
            origin: Origin::Search(root),
        },
    );
    let Change::Card(_, id) = op.changes[0] else {
        panic!()
    };
    apply(
        &mut store,
        s,
        day(),
        Intent::PageChanged {
            card: id,
            url: "https://example.org/later".into(),
            title: "Later".into(),
        },
    );
    let View::Card(Some(updated)) = store.read(s, day(), Query::Card(id)).unwrap() else {
        panic!()
    };
    assert_eq!(updated.title, "Later");
    let bounds = Bounds {
        x: -50,
        y: 42,
        width: 550,
        height: 400,
    };
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::Place {
            card: id,
            bounds,
            by: PlacedBy::Person,
        },
    );
    assert!(store
        .apply(
            s,
            op.revision,
            day(),
            200,
            Intent::Place {
                card: id,
                bounds: Bounds { x: 0, ..bounds },
                by: PlacedBy::System
            }
        )
        .is_err());
    let before = snapshot(&store, s, day()).canvas.unwrap();
    assert_eq!(before.groups.len(), 1);
    let op = apply(&mut store, s, day(), Intent::Remove(id));
    assert_eq!(snapshot(&store, s, day()).canvas.unwrap().cards.len(), 1);
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    assert_eq!(
        store.apply(s, op.revision - 1, day(), 201, Intent::UndoRemove(id)),
        Err(Error::Conflict)
    );
    apply(&mut store, s, day(), Intent::UndoRemove(id));
    let after = snapshot(&store, s, day()).canvas.unwrap();
    let card = after.cards.iter().find(|c| c.id == id).unwrap();
    assert_eq!(card.bounds, bounds);
    assert_eq!(card.origin, Origin::Search(root));
    assert_eq!(
        card.kind,
        before.cards.iter().find(|c| c.id == id).unwrap().kind
    );
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::Move {
            cards: vec![root, id],
            to: Destination::New {
                space: s.space,
                name: "Trip".into(),
            },
        },
    );
    let Change::Workspace(new) = *op.changes.last().unwrap() else {
        panic!()
    };
    let moved = snapshot(
        &store,
        Scope {
            workspace: Some(new),
            ..s
        },
        day(),
    )
    .canvas
    .unwrap();
    assert_eq!(moved.cards.len(), 2);
    assert!(snapshot(&store, s, day()).canvas.unwrap().cards.is_empty());
}

#[test]
fn today_carries_live_references_once_and_keeps_searchable_history() {
    let (_dir, mut store, s) = setup();
    let old = search(&mut store, s, "old search");
    let live = search(&mut store, s, "live search");
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::StartRun {
            owner: Owner::Agent,
            title: "Look".into(),
            cards: vec![live],
        },
    );
    let Change::Task(run) = op.changes[0] else {
        panic!()
    };
    let tomorrow = day().add_days(1).unwrap();
    let first = apply(&mut store, s, tomorrow, Intent::Today);
    let again = apply(&mut store, s, tomorrow, Intent::Today);
    assert_eq!(again.workspace, first.workspace);
    assert_eq!(again.revision, first.revision);
    let snap = snapshot(&store, s, tomorrow);
    assert_eq!(snap.active.len(), 1);
    let w = snap.active[0].id;
    let new = Scope {
        workspace: Some(w),
        ..s
    };
    let prior = snap.canvas.unwrap();
    assert_eq!(prior.cards.len(), 2);
    assert!(prior.cards.iter().any(|c| c.id == old));
    let current = snapshot(&store, new, tomorrow).canvas.unwrap();
    assert_eq!(current.cards.len(), 1);
    assert_eq!(current.cards[0].id, live);
    let View::Workspaces(hits) = store
        .read(s, tomorrow, Query::FindWorkspaces("old search".into()))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(hits[0].id, s.workspace.unwrap());
    assert_eq!(
        tasks::task(&store.db, run).unwrap().context.workspace,
        Some(w)
    );
    apply(
        &mut store,
        new,
        tomorrow,
        Intent::SetRun {
            run,
            state: TaskState::Done,
            result: None,
        },
    );
    assert_eq!(
        tasks::attention(&store.db, s.space, tomorrow).unwrap(),
        vec![Attention::Review(run)]
    );
    assert_eq!(
        snapshot(&store, new, tomorrow)
            .canvas
            .unwrap()
            .tasks_changed_since_open,
        vec![run]
    );
    let View::Days(past) = store.read(s, tomorrow, Query::Days).unwrap() else {
        panic!()
    };
    // The day itself is not over, and the searches name the one that is.
    assert_eq!(past.len(), 1);
    assert_eq!(
        (past[0].workspace, past[0].day),
        (s.workspace.unwrap(), day())
    );
    let took = |of: &Took| {
        (
            of.name.clone(),
            matches!(of.of, TookPlace::Row(_)),
            of.began,
        )
    };
    assert_eq!(
        past[0].about.iter().map(took).collect::<Vec<_>>(),
        [
            ("old search".into(), true, Some(old)),
            ("live search".into(), true, Some(live))
        ]
    );
    apply(&mut store, new, tomorrow, Intent::Today);
    let next = tomorrow.add_days(1).unwrap();
    apply(&mut store, new, next, Intent::Today);
    let latest = snapshot(&store, new, next).active[0].id;
    assert!(snapshot(
        &store,
        Scope {
            workspace: Some(latest),
            ..s
        },
        next
    )
    .canvas
    .unwrap()
    .cards
    .is_empty());
}

#[test]
fn migration_preserves_session_and_desk_and_rolls_back_bad_profile() {
    let source = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let s = scope();
    let w = WorkspaceId::generate();
    let tab = ItemId::generate();
    let state = SessionState {
        profiles: vec![PersistedProfile {
            id: s.profile,
            name: "Local".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            id: s.space,
            profile: s.profile,
            name: "Area".into(),
            look: Default::default(),
        }],
        items: vec![PersistedItem {
            id: tab,
            parent: None,
            placement: Placement::Space {
                space: s.space,
                section: SpaceSection::Today,
            },
            kind: PersistedKind::Tab {
                url: "https://example.org/".into(),
                title: "Page".into(),
                zoom: 1.,
                last_active_ms: None,
                desk: None,
            },
        }],
        active_space: Some(s.space),
        active_item: Some(tab),
        ..Default::default()
    };
    let mut hub = crate::hub::Hub::open(source.path().to_path_buf()).unwrap();
    hub.save(&state).unwrap();
    let db = hub.profile_conn(s.profile).unwrap();
    let legacy = ResourceId::generate();
    db.execute("INSERT INTO user_resources(id,kind,revision,title,completed,due_date,pinned,trashed,created_at,updated_at,body,search_text,status,task_owner,task_priority,task_duration)
      VALUES(?1,'task',1,'Read',0,'2026-12-16',0,0,1,1,?2,'Read','inbox','you','high',45)",
      params![legacy.to_string(),r#"{"title":"Read","pinned":false,"related":[],"content":{"kind":"task","description":"Original note","completed":false,"due_date":"2026-12-16","details":{"priority":"high","duration":45}}}"#]).unwrap();
    let desk = WorkEnvironmentSnapshot::create(w, s.profile, s.space, "Project".into()).unwrap();
    db.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,?3,?4)",
        params![w.to_string(),s.space.to_string(),json(&desk).unwrap(),json(&desk.view).unwrap()]).unwrap();
    db.execute(
        "INSERT INTO desk_searches VALUES('0000000000000001',?1,'needle','other','web',1,'{}')",
        [w.to_string()],
    )
    .unwrap();
    db.execute("INSERT INTO desk_pages(id,environment_id,search_id,tab_id,url,title,host,opened_ms) VALUES(?1,?2,'0000000000000001',?3,'https://example.org/','Page','example.org',1)",
        params![ItemId::generate().to_string(),w.to_string(),tab.to_string()]).unwrap();
    let memory = ResourceId::generate();
    db.execute(
        "INSERT INTO work_memories(id,text,kind,created_ms) VALUES(?1,'Old note','fact',1)",
        [memory.to_string()],
    )
    .unwrap();
    let path = dest.path().join(format!("product-{}.sqlite", s.profile));
    let good = json(&desk).unwrap();
    db.execute("UPDATE work_environments SET body='{}'", [])
        .unwrap();
    assert!(migrate::create(
        &path,
        s.profile,
        Some(source.path()),
        std::sync::Arc::new(|| true)
    )
    .is_err());
    assert!(!path.exists());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        56
    );
    db.execute("UPDATE work_environments SET body=?1", [good])
        .unwrap();
    migrate::create(
        &path,
        s.profile,
        Some(source.path()),
        std::sync::Arc::new(|| true),
    )
    .unwrap();
    let mut store = ProductStore::open(dest.path(), s.profile, None).unwrap();
    let imported = planner::detail(&store.db, s.space, legacy).unwrap();
    assert_eq!(imported.notes, "Original note");
    assert_eq!(imported.plan.duration, Some(45));
    assert_eq!(
        imported.plan.priority,
        zephium_core::tasks::TaskPriority::High
    );
    assert_eq!(imported.due, Some(day()));
    apply(
        &mut store,
        s,
        day(),
        Intent::Correct(memory, "Corrected".into()),
    );
    assert_eq!(
        workflows::knowledge(&store.db).unwrap()[0].text,
        "Corrected"
    );
    apply(&mut store, s, day(), Intent::Forget(memory));
    assert!(workflows::knowledge(&store.db).unwrap().is_empty());
    let view = snapshot(
        &store,
        Scope {
            workspace: Some(w),
            ..s
        },
        day(),
    );
    assert_eq!(view.active.len(), 1);
    assert_eq!(view.active[0].name, "Project");
    let c = view.canvas.unwrap();
    assert_eq!(c.cards.len(), 2);
    let page = c
        .cards
        .iter()
        .find(|c| c.kind == CardKind::Page(tab))
        .unwrap();
    assert!(matches!(page.origin, Origin::Search(_)));
    assert!(db.prepare("SELECT * FROM desk_pages").is_ok());
    assert!(store.db.prepare("SELECT * FROM desk_pages").is_err());
}

#[test]
fn an_import_before_the_first_space_is_claimed_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = scope();
    let path = dir.path().join(format!("product-{}.sqlite", s.profile));
    migrate::create(&path, s.profile, None, std::sync::Arc::new(|| true)).unwrap();
    let old = filesystem::open_database(&path).unwrap();
    let w = Workflow {
        id: ResourceId::generate(),
        name: "Fruit".into(),
        command: "/fruit".into(),
        steps: vec![Step::Visit("https://fruit.example/".into())],
        collects: vec![],
        schedule: None,
    };
    old.execute(
        "INSERT INTO workflows(id,command,definition) VALUES(?1,?2,?3)",
        params![w.id.to_string(), w.command, json(&w).unwrap()],
    )
    .unwrap();
    drop(old);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    for order in [0, 1] {
        apply(
            &mut store,
            s,
            day(),
            Intent::SaveSpace(Space {
                id: s.space,
                name: format!("Space {order}"),
                order,
                look: Default::default(),
                context: String::new(),
            }),
        );
        let View::Workflows(list) = store.read(s, day(), Query::Workflows).unwrap() else {
            panic!()
        };
        if order == 0 {
            assert_eq!(list, vec![w.clone()]);
        } else {
            assert!(list.is_empty());
        }
        s.space = SpaceId::generate();
    }
}

#[test]
fn a_failed_refresh_retains_the_picture_and_cannot_complete_a_different_watch() {
    use image::{DynamicImage, ImageFormat};
    let (_dir, mut store, s) = setup();
    let at = PagePlace {
        url: "https://example.org/item".into(),
        selector: "#price".into(),
        quote: "Price".into(),
    };
    let task = ResourceId::generate();
    let id = ResourceId::generate();
    let piece = ResourceId::generate();
    let workflow = Workflow {
        id,
        name: "Prices".into(),
        command: "/prices".into(),
        steps: vec![Step::Read(at.clone())],
        collects: vec![Collection {
            id: piece,
            name: "Price".into(),
            at: at.clone(),
        }],
        schedule: None,
    };
    apply(&mut store, s, day(), Intent::SaveWorkflow(workflow.clone()));
    apply(
        &mut store,
        s,
        day(),
        Intent::SaveTask(Box::new(Task {
            id: task,
            title: "Check".into(),
            notes: "Price".into(),
            due: Some(day()),
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            context: TaskContext {
                owner: Owner::Person,
                workspace: s.workspace,
                cards: vec![],
                source: Some(at.clone()),
                watch: Some(Watch {
                    at: at.clone(),
                    condition: Condition::Below(900),
                }),
            },
            state: TaskState::Ready,
            run: false,
            review: false,
        })),
    );
    let mut image = std::io::Cursor::new(Vec::new());
    DynamicImage::new_rgba8(2, 2)
        .write_to(&mut image, ImageFormat::Png)
        .unwrap();
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::ImportMedia {
            name: "price.png".into(),
            bytes: image.into_inner(),
        },
    );
    let Change::Resource(picture) = op.changes[0] else {
        panic!()
    };
    let page = apply(
        &mut store,
        s,
        day(),
        Intent::Open {
            content: Open::Page {
                url: at.url.clone(),
                title: "Market".into(),
            },
            origin: Origin::Field,
        },
    );
    let Change::Card(_, source) = page.changes[0] else {
        panic!()
    };
    let start = Intent::StartRun {
        owner: Owner::Workflow(id),
        title: "Price".into(),
        cards: vec![source],
    };
    let op = apply(&mut store, s, day(), start.clone());
    let Change::Task(run) = op.changes[1] else {
        panic!()
    };
    let mut captured = Piece {
        previous: None,
        id: piece,
        picture,
        value: "899".into(),
        captured_ms: 100,
        stale: false,
    };
    apply(
        &mut store,
        s,
        day(),
        Intent::SetRun {
            run,
            state: TaskState::Done,
            result: Some(ResultBoard {
                shows: vec![],
                came: None,
                picture: None,
                summary: "Price".into(),
                pieces: vec![captured.clone()],
            }),
        },
    );
    let cards = snapshot(&store, s, day()).canvas.unwrap().cards;
    assert_eq!(cards.len(), 3);
    assert!(cards
        .iter()
        .filter(|c| c.id != source)
        .all(|c| c.origin == Origin::Card(source)));
    assert!(cards.iter().any(|c| c.kind == CardKind::Piece(piece)));
    assert!(cards.iter().any(|c| c.kind == CardKind::WorkflowBoard(id)));
    let other = Scope {
        space: SpaceId::generate(),
        workspace: None,
        ..s
    };
    apply(
        &mut store,
        other,
        day(),
        Intent::SaveSpace(Space {
            id: other.space,
            name: "Other".into(),
            order: 1,
            look: Default::default(),
            context: String::new(),
        }),
    );
    for query in [
        Query::Piece(piece),
        Query::Resource(picture),
        Query::Workflow(id),
        Query::Task(run),
        Query::RunResult(run),
        Query::RunSays(run),
    ] {
        assert_eq!(store.read(other, day(), query), Err(Error::Missing));
    }
    assert_eq!(
        store.read(other, day(), Query::Workflows).unwrap(),
        View::Workflows(vec![])
    );
    let mut other_flow = workflow.clone();
    other_flow.id = ResourceId::generate();
    other_flow.collects[0].id = ResourceId::generate();
    apply(&mut store, other, day(), Intent::SaveWorkflow(other_flow));
    let op = apply(&mut store, s, day(), start);
    let Change::Task(second) = op.changes[1] else {
        panic!()
    };
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::SetRun {
            run: second,
            state: TaskState::NeedsYou,
            result: None,
        },
    );
    let View::WindowTasks(rows) = store.read(other, day(), Query::WindowTasks).unwrap() else {
        panic!()
    };
    let done = rows.iter().find(|r| r.task.id == run).unwrap();
    assert_eq!(done.space, Some((s.space, "Studio".into())));
    assert_eq!(done.outcome.as_ref().unwrap().picture, Some(picture));
    let waiting = rows.iter().find(|r| r.task.id == second).unwrap();
    assert_eq!(waiting.space, done.space);
    assert_eq!(waiting.task.state, TaskState::NeedsYou);
    assert!(waiting.outcome.is_none());
    captured.stale = true;
    assert_eq!(
        store.read(s, day(), Query::Piece(piece)).unwrap(),
        View::Piece(captured.clone())
    );
    assert_eq!(
        tasks::attention(&store.db, s.space, day()).unwrap(),
        vec![
            Attention::Decision(second),
            Attention::Review(run),
            Attention::Due(task)
        ]
    );
    let wrong = PagePlace {
        selector: "#other".into(),
        ..at.clone()
    };
    assert_eq!(
        store.apply(
            s,
            op.revision,
            day(),
            201,
            Intent::Observe {
                task,
                at: wrong,
                value: Observation::Number(899)
            }
        ),
        Err(Error::Invalid)
    );
    apply(
        &mut store,
        s,
        day(),
        Intent::Observe {
            task,
            at,
            value: Observation::Number(899),
        },
    );
    assert_eq!(
        tasks::task(&store.db, task).unwrap().state,
        TaskState::NeedsYou
    );
    apply(&mut store, s, day(), Intent::Complete(task));
    assert_eq!(tasks::task(&store.db, task).unwrap().state, TaskState::Done);

    // A resumed workflow cannot supply its own baseline for the price change.
    captured.stale = false;
    captured.value = "849".into();
    captured.previous = Some("1250".into());
    apply(
        &mut store,
        s,
        day(),
        Intent::SetRun {
            run: second,
            state: TaskState::Done,
            result: Some(ResultBoard {
                shows: vec![],
                came: None,
                picture: None,
                summary: "Price".into(),
                pieces: vec![captured.clone()],
            }),
        },
    );
    captured.previous = Some("899".into());
    assert_eq!(
        store.read(s, day(), Query::Piece(piece)).unwrap(),
        View::Piece(captured)
    );
}

#[test]
fn cascading_undo_keeps_prior_deletions_and_the_replacement_day() {
    let (dir, mut store, s) = setup();
    let root = search(&mut store, s, "islands");
    let rev = snapshot(&store, s, day()).revision;
    assert_eq!(
        store.apply(s, rev, day(), 42, Intent::RemoveSpace),
        Err(Error::Invalid)
    );
    let other = Scope {
        space: 3.into(),
        workspace: None,
        ..s
    };
    let mut second = snapshot(&store, s, day()).spaces.remove(0);
    second.id = other.space;
    apply(&mut store, other, day(), Intent::SaveSpace(second));
    let old = Scope {
        workspace: apply(&mut store, s, day(), Intent::CreateWorkspace("Old".into())).workspace,
        ..s
    };
    apply(&mut store, old, day(), Intent::RemoveWorkspace);
    apply(&mut store, s, day(), Intent::RemoveSpace);
    assert_eq!(store.read(s, day(), Query::Card(root)), Err(Error::Missing));
    assert_eq!(
        store
            .read(other, day(), Query::FindWorkspaces("islands".into()))
            .unwrap(),
        View::Workspaces(vec![])
    );
    let replacement = apply(&mut store, other, day(), Intent::Today).workspace;
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    apply(&mut store, s, day(), Intent::UndoRemoveSpace);
    assert_ne!(replacement, s.workspace);
    assert_eq!(
        apply(&mut store, s, day(), Intent::Today).workspace,
        s.workspace
    );
    assert_eq!(snapshot(&store, s, day()).canvas.unwrap().cards[0].id, root);
    assert_eq!(store.read(old, day(), Query::Snapshot), Err(Error::Missing));
    apply(&mut store, old, day(), Intent::UndoRemoveWorkspace);
    assert_eq!(
        snapshot(&store, old, day()).canvas.unwrap().workspace.name,
        "Old"
    );
}

#[test]
fn an_extension_page_opens_only_as_one_and_never_becomes_a_site() {
    let (_dir, mut store, s) = setup();
    let own = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/options.html";
    let open = |content| Intent::Open {
        content,
        origin: Origin::Field,
    };
    let title = String::new;
    let page = |url: &str| Open::Page {
        url: url.into(),
        title: title(),
    };
    let extension = |url: &str| Open::Extension {
        url: url.into(),
        title: title(),
    };
    for bad in [
        page(own),
        Open::Batch(vec![(page(own), None)]),
        extension("https://example.org/"),
        extension("chrome-extension://short/a.html"),
        extension("chrome://settings"),
    ] {
        let base = snapshot(&store, s, day()).revision;
        assert!(store.apply(s, base, day(), 1, open(bad)).is_err());
    }
    apply(&mut store, s, day(), open(extension(own)));
}

#[test]
fn stale_drags_conflict_only_on_the_same_card_and_open_is_atomic() {
    let (_dir, mut store, s) = setup();
    let root = search(&mut store, s, "islands");
    let base = snapshot(&store, s, day()).revision;
    let batch = |url: &str| Intent::Open {
        origin: Origin::Search(root),
        content: Open::Batch(vec![
            (Open::Search("a".into()), None),
            (
                Open::Page {
                    url: url.into(),
                    title: "b".into(),
                },
                None,
            ),
        ]),
    };
    assert_eq!(
        store.apply(s, base, day(), 99, batch("file:///bad")),
        Err(Error::Invalid)
    );
    apply(&mut store, s, day(), batch("https://example.org"));
    let bounds = Bounds {
        x: 8,
        y: 9,
        width: 50,
        height: 40,
    };
    let drag = Intent::Place {
        card: root,
        bounds,
        by: PlacedBy::Person,
    };
    store.apply(s, base, day(), 200, drag.clone()).unwrap();
    assert_eq!(store.apply(s, base, day(), 201, drag), Err(Error::Conflict));
    store
        .apply(s, base, day(), 202, Intent::Camera(Camera::default()))
        .unwrap();
    // Their last step goes back first, then the one before it.
    for left in [3, 1] {
        edit(&mut store, s, CanvasEdit::Undo);
        let canvas = snapshot(&store, s, day()).canvas.unwrap();
        assert_eq!(canvas.cards.len(), left);
        assert_ne!(canvas.cards[0].bounds, bounds);
    }
}

#[test]
fn a_subject_of_several_days_becomes_a_workspace_and_goes_back() {
    let (_dir, mut store, mut s) = setup();
    let there = |store: &ProductStore, s: Scope, day| {
        let canvas = snapshot(store, s, day).canvas.unwrap();
        canvas.cards.iter().map(|card| card.id).collect::<Vec<_>>()
    };
    let (mut rows, mut cards, mut days) = (Vec::new(), Vec::new(), Vec::new());
    let mut at = day();
    for n in 0..3 {
        if n > 0 {
            at = at.add_days(1).unwrap();
            s.workspace = apply(&mut store, s, at, Intent::Today).workspace;
        }
        let card = search(&mut store, s, "coffee grinder");
        search(&mut store, s, "trains to Gdynia");
        let canvas = snapshot(&store, s, at).canvas.unwrap();
        let card = canvas.cards.iter().find(|c| c.id == card).unwrap();
        rows.push((s.workspace.unwrap(), card.group));
        cards.push(card.id);
        days.push((s, there(&store, s, at)));
    }
    let asked = |store: &mut ProductStore| {
        let since = at.add_days(-1).unwrap();
        store
            .with_records(true, |tx| tx.asked_rows(s.space, since, at))
            .unwrap()
    };
    let before = asked(&mut store);
    let names: Vec<_> = before.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["coffee grinder", "trains to Gdynia"]);
    assert_eq!((before[0].workspace, before[0].row), rows[1]);
    let name = "Coffee grinder".to_owned();
    let gather = Intent::Gather { rows, name };
    let into = Scope {
        workspace: apply(&mut store, s, at, gather).workspace,
        ..s
    };
    assert!(days.iter().all(|(day, _)| day.workspace != into.workspace));
    let mut all = there(&store, into, at);
    all.sort();
    cards.sort();
    assert_eq!(all, cards);
    for (day, before) in &days {
        let left = there(&store, *day, at);
        assert_eq!(left.len() + 1, before.len());
    }
    // One undo is all of it, from where one sees it.
    store
        .edit(
            into,
            snapshot(&store, into, at).revision,
            at,
            9_000,
            CanvasEdit::Undo,
        )
        .unwrap();
    let is_there = |store: &ProductStore| {
        let known = snapshot(store, s, at);
        assert_eq!(known.removed_workspace, None);
        known.active.iter().any(|w| Some(w.id) == into.workspace)
    };
    assert!(!is_there(&store));
    for (day, before) in &days {
        assert_eq!(&there(&store, *day, at), before);
    }
    // And done again, and taken back from the day it was done on.
    for (edit, there) in [(CanvasEdit::Redo, true), (CanvasEdit::Undo, false)] {
        store
            .edit(s, snapshot(&store, s, at).revision, at, 9_500, edit)
            .unwrap();
        assert_eq!(is_there(&store), there);
    }
    let elsewhere = Intent::Gather {
        rows: vec![(WorkspaceId::generate(), GroupId::generate())],
        name: "Nothing".into(),
    };
    let now = snapshot(&store, s, at).revision;
    assert!(store.apply(s, now, at, 10_000, elsewhere).is_err());
}

#[test]
fn a_subject_is_offered_on_one_day_and_a_no_holds() {
    let (_dir, mut store, s) = setup();
    const DAY: i64 = 86_400_000;
    let mut may = |about: &str, day: i64, hour: i64| {
        let (today, now) = (day * DAY, day * DAY + hour * 3_600_000);
        store
            .with_records(true, |tx| tx.may_offer(s.space, about, today, now))
            .unwrap()
    };
    assert!(may("coffee grinder", 10, 9) && may("coffee grinder", 10, 17));
    assert!(!may("coffee grinder", 11, 9) && may("trains", 11, 9));
    store
        .with_records(true, |tx| tx.refuse_offer(s.space, "trains"))
        .unwrap();
    let mut may = |about: &str| {
        store
            .with_records(true, |tx| tx.may_offer(s.space, about, 11 * DAY, 12 * DAY))
            .unwrap()
    };
    assert!(!may("trains") && may("paint"));
    // Nobody asks for paint any more, and a search for trains is there.
    let trains = search(&mut store, s, "Trains");
    let lower = |words: &str| words.to_lowercase();
    let sweep = |store: &mut ProductStore, which: Option<Forgotten>| {
        store
            .with_records(true, |tx| tx.forget_offers(which.as_ref(), lower))
            .unwrap();
        let mut left = store
            .db
            .prepare("SELECT about FROM subjects_offered ORDER BY about")
            .unwrap();
        let left = left.query_map([], |r| r.get(0)).unwrap();
        left.collect::<Result<Vec<String>, _>>().unwrap()
    };
    assert_eq!(sweep(&mut store, None), ["trains"]);
    // Its page is taken out of the history by itself.
    let page = |words: &str| Forgotten::Page {
        url: format!("https://duckduckgo.com/?q={words}"),
        start: 0,
    };
    assert_eq!(sweep(&mut store, Some(page("paint"))), ["trains"]);
    assert!(sweep(&mut store, Some(page("Trains"))).is_empty());
    // It goes with the last search that says so.
    let offers = |store: &mut ProductStore| {
        store
            .with_records(true, |tx| tx.may_offer(s.space, "trains", 0, 5))
            .unwrap()
    };
    assert!(offers(&mut store));
    apply(&mut store, s, day(), Intent::Remove(trains));
    assert!(sweep(&mut store, None).is_empty());
    assert!(offers(&mut store));
    // Those words go with the history of that time.
    store
        .with_records(true, |tx| tx.forget_seen(&Forgotten::Between(0, 99 * DAY)))
        .unwrap();
    let left = "SELECT count(*) FROM subjects_offered";
    let left: i64 = store.db.query_row(left, [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_row_joins_another_one_of_its_own_workspace_only() {
    let (_dir, mut store, s) = setup();
    let one = search(&mut store, s, "islands");
    let two = search(&mut store, s, "ferries");
    let group = |store: &ProductStore, s: Scope, card: CardId| {
        let canvas = snapshot(store, s, day()).canvas.unwrap();
        canvas.cards.iter().find(|c| c.id == card).unwrap().group
    };
    let (from, into) = (group(&store, s, two), group(&store, s, one));
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::CreateWorkspace("Boats".into()),
    );
    let other = Scope {
        workspace: op.workspace,
        ..s
    };
    let third = search(&mut store, other, "boats");
    let away = group(&store, other, third);
    let rev = revision(&store.db, s.profile).unwrap();
    for (scope, from, into) in [(s, from, away), (s, away, into), (other, from, into)] {
        let join = Intent::Merge { from, into };
        assert!(store.apply(scope, rev, day(), 300, join).is_err());
    }
    apply(&mut store, s, day(), Intent::Merge { from, into });
    assert_eq!(group(&store, s, two), into);
    assert_eq!(group(&store, other, third), away);
}

#[test]
fn a_workspace_starts_unnamed_and_is_named_once() {
    let (_dir, mut store, s) = setup();
    let unnamed = Scope {
        workspace: apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace,
        ..s
    };
    assert_eq!(
        snapshot(&store, unnamed, day())
            .canvas
            .unwrap()
            .workspace
            .name,
        ""
    );
    for blank in ["  ", "\0"] {
        let rev = revision(&store.db, s.profile).unwrap();
        assert!(store
            .apply(s, rev, day(), 900, Intent::CreateWorkspace(blank.into()))
            .is_err());
        assert!(store
            .apply(
                unnamed,
                rev,
                day(),
                900,
                Intent::RenameWorkspace(blank.into())
            )
            .is_err());
    }
    apply(
        &mut store,
        unnamed,
        day(),
        Intent::RenameWorkspace("Lisbon".into()),
    );
    assert_eq!(
        snapshot(&store, unnamed, day())
            .canvas
            .unwrap()
            .workspace
            .name,
        "Lisbon"
    );
}

#[test]
fn window_reopens_in_manual_order_with_the_committed_note_and_camera() {
    let (dir, mut store, mut scope) = setup();
    let first = apply(
        &mut store,
        scope,
        day(),
        Intent::CreateWorkspace("One".into()),
    )
    .workspace
    .unwrap();
    let second = apply(
        &mut store,
        scope,
        day(),
        Intent::CreateWorkspace("Two".into()),
    )
    .workspace
    .unwrap();
    scope.workspace = Some(second);
    let mut edit = |e| {
        let base = revision(&store.db, scope.profile).unwrap();
        store.edit(scope, base, day(), 101, e).unwrap()
    };
    edit(CanvasEdit::Reorder {
        workspace: second,
        to: 1,
    });
    edit(CanvasEdit::Enter {
        leaving: None,
        sidebar: scope.space,
    });
    let op = edit(CanvasEdit::Note {
        note: None,
        text: String::new(),
    });
    let Change::Resource(note) = op.changes[0] else {
        panic!()
    };
    let update = || CanvasEdit::Note {
        note: Some(note),
        text: "First\n\nLast\n".into(),
    };
    edit(update());
    assert_eq!(
        store.edit(scope, op.revision, day(), 102, update()),
        Err(Error::Conflict)
    );
    let camera = Camera {
        x: -33,
        y: 102,
        zoom_milli: 720,
        at: None,
    };
    apply(&mut store, scope, day(), Intent::Camera(camera));
    drop(store);
    let store = ProductStore::open(dir.path(), scope.profile, None).unwrap();
    assert_eq!(store.resume().unwrap(), Some((scope.space, second)));
    let snap = snapshot(&store, scope, day());
    assert_eq!((snap.active[1].id, snap.active[2].id), (second, first));
    assert_eq!(snap.canvas.unwrap().workspace.camera, camera);
    let View::Resource(record) = store.read(scope, day(), Query::Resource(note)).unwrap() else {
        panic!()
    };
    let zephium_core::resources::ResourceContent::Note { document } = record.draft.content else {
        panic!()
    };
    assert_eq!(document.plain_text(), "First\n\nLast\n");
}

#[test]
fn what_one_agent_made_goes_over_to_the_one_that_goes_on() {
    let (_dir, mut store, scope) = setup();
    let mut edit = |edit: CanvasEdit| {
        let base = revision(&store.db, scope.profile).unwrap();
        store
            .edit(scope, base, day(), 123, edit)
            .map(|op| op.changes)
    };
    let made = |changes: Vec<Change>| {
        let mut made = changes.into_iter();
        made.find_map(|change| match change {
            Change::Card(_, id) => Some(id),
            _ => None,
        })
    };
    let mut agents = [None; 2];
    for card in &mut agents {
        let run = CanvasEdit::Intent(Intent::StartRun {
            owner: Owner::Agent,
            title: "Work".into(),
            cards: vec![],
        });
        let Change::Task(run) = edit(run).unwrap()[0] else {
            panic!()
        };
        *card = made(
            edit(CanvasEdit::Intent(Intent::Open {
                origin: Origin::Field,
                content: Open::Reference {
                    title: "Work".into(),
                    kind: CardKind::AgentSession(run),
                },
            }))
            .unwrap(),
        );
    }
    let [from, to] = agents.map(Option::unwrap);
    let note = edit(CanvasEdit::NoteBy(from, "What I found".into())).unwrap();
    let note = made(note).unwrap();
    edit(CanvasEdit::GoesOn { from, to }).unwrap();
    // Only one agent takes over from another.
    assert!(edit(CanvasEdit::GoesOn { from: to, to: note }).is_err());
    let card = canvas::card(&store.db, scope.workspace.unwrap(), note);
    assert_eq!(card.unwrap().unwrap().origin, Origin::Agent(to));
}

#[test]
fn a_note_is_as_high_as_its_words_take() {
    let (_dir, mut store, scope) = setup();
    let mut high = |text: String| {
        let base = revision(&store.db, scope.profile).unwrap();
        let note = CanvasEdit::Note { note: None, text };
        let op = store.edit(scope, base, day(), 123, note).unwrap();
        let mut made = op.changes.iter();
        let id = made.find_map(|change| match change {
            Change::Card(_, id) => Some(*id),
            _ => None,
        });
        let card = canvas::card(&store.db, scope.workspace.unwrap(), id.unwrap());
        card.unwrap().unwrap().bounds.height
    };
    let name = high("A name".into());
    let sentence = high(format!("A name\n\n{}", "word ".repeat(20)));
    assert!(sentence >= name + 4 * 22, "{name} {sentence}");
    assert_eq!(high("word ".repeat(4000)), 436);
    assert!(high(format!("A name\n{}", "word\n".repeat(400))) <= 448);
}

#[test]
fn an_older_note_goes_by_its_words_and_keeps_its_signs() {
    let (_dir, mut store, scope) = setup();
    let (signs, words) = ("The **blue glaze** by *Sunday*", "The blue glaze by Sunday");
    let text = format!("# {signs}\n\nAsk **Dad**");
    let base = revision(&store.db, scope.profile).unwrap();
    let note = CanvasEdit::Note { note: None, text };
    store.edit(scope, base, day(), 123, note).unwrap();
    let title = |store: &ProductStore| {
        let canvas = snapshot(store, scope, day()).canvas.unwrap();
        canvas.cards[0].title.clone()
    };
    assert_eq!(title(&store), words);
    // As it was written down before.
    store
        .db
        .execute("UPDATE cards SET title=?1", [signs])
        .unwrap();
    assert_eq!(title(&store), words);
    let found = canvas::field(&store.db).unwrap();
    assert!(found.iter().any(|entry| entry.title == words));
    assert!(found.iter().all(|entry| !entry.title.contains('*')));
    let kept: String = store
        .db
        .query_row("SELECT title FROM cards", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, signs);
    // What is no note keeps what its page is called.
    let page = CardKind::Page(ItemId::generate());
    assert_eq!(canvas::named(&page, signs.into()), signs);
}

#[test]
fn card_undo_after_reopen_restores_the_original_placement_as_one_step() {
    let (dir, mut store, scope) = setup();
    let edit = |store: &mut ProductStore, job| {
        let base = revision(&store.db, scope.profile).unwrap();
        store.edit(scope, base, day(), 123, job).unwrap()
    };
    let op = edit(
        &mut store,
        CanvasEdit::Note {
            note: None,
            text: "Keep".into(),
        },
    );
    let id = op
        .changes
        .iter()
        .find_map(|change| {
            if let Change::Card(_, id) = change {
                Some(*id)
            } else {
                None
            }
        })
        .unwrap();
    let read =
        |store: &ProductStore| canvas::card(&store.db, scope.workspace.unwrap(), id).unwrap();
    let original = read(&store).unwrap();
    let moved = Bounds {
        x: 200,
        ..original.bounds
    };
    edit(&mut store, CanvasEdit::Place(vec![(id, moved)]));
    // Growing with its words is no step of its own, and undoing the move
    // leaves the height the words need.
    edit(&mut store, CanvasEdit::Grow(id, (10, moved.height + 90)));
    edit(&mut store, CanvasEdit::Grow(id, (10, 10)));
    let moved = Bounds {
        height: moved.height + 90,
        ..moved
    };
    assert_eq!(read(&store).unwrap().bounds, moved);
    edit(&mut store, CanvasEdit::Remove(vec![id]));
    drop(store);
    let mut store = ProductStore::open(dir.path(), scope.profile, None).unwrap();
    assert!(read(&store).is_none());
    edit(&mut store, CanvasEdit::Undo);
    assert_eq!(read(&store).unwrap().bounds, moved);
    edit(&mut store, CanvasEdit::Undo);
    let restored = read(&store).unwrap();
    assert_eq!(
        (restored.bounds, restored.placed_by),
        (
            Bounds {
                height: moved.height,
                ..original.bounds
            },
            original.placed_by
        )
    );
    edit(&mut store, CanvasEdit::Undo);
    assert!(read(&store).is_none());
}

#[test]
fn pages_taken_into_an_empty_workspace_go_back_with_one_undo() {
    let (_dir, mut store, day_scope) = setup();
    let page = |store: &mut ProductStore, s: Scope, n: usize, origin: Origin| {
        let content = Open::Page {
            url: format!("https://example.org/{n}"),
            title: format!("Page {n}"),
        };
        let op = apply(store, s, day(), Intent::Open { content, origin });
        op.changes.iter().find_map(|c| match c {
            Change::Card(_, id) => Some(*id),
            _ => None,
        })
    };
    let made = |store: &mut ProductStore, name: &str| Scope {
        workspace: apply(
            store,
            day_scope,
            day(),
            Intent::CreateWorkspace(name.into()),
        )
        .workspace,
        ..day_scope
    };
    let first = page(&mut store, day_scope, 1, Origin::Field).unwrap();
    let second = page(&mut store, day_scope, 2, Origin::Field).unwrap();
    let unread = page(&mut store, day_scope, 3, Origin::External).unwrap();
    let other = made(&mut store, "Other");
    let third = page(&mut store, other, 4, Origin::Field).unwrap();
    let here = made(&mut store, "");
    let cards = |store: &ProductStore, s: Scope| snapshot(store, s, day()).canvas.unwrap().cards;
    let places = |store: &ProductStore, s: Scope| {
        let mut all: Vec<_> = cards(store, s).iter().map(|c| (c.id, c.bounds)).collect();
        all.sort_by_key(|c| c.0);
        all
    };
    let before = (places(&store, day_scope), places(&store, other));
    let at = |s: Scope| s.workspace.unwrap();

    // One that nobody has looked at yet doesn't come along.
    let base = revision(&store.db, here.profile).unwrap();
    let unread = CanvasEdit::TakeIn(vec![(at(day_scope), unread)], String::new());
    assert!(store.edit(here, base, day(), 300, unread).is_err());

    let all = vec![
        (at(day_scope), first),
        (at(day_scope), second),
        (at(other), third),
    ];
    edit(&mut store, here, CanvasEdit::TakeIn(all, "Trip".into()));
    let lie = cards(&store, here);
    assert_eq!(lie.len(), 3);
    // Beside each other, and each can be moved alone.
    assert!(lie.iter().all(|c| c.bounds.y == lie[0].bounds.y));
    assert!(lie[1..].iter().all(|c| c.group != lie[0].group));
    assert_eq!(cards(&store, day_scope).len(), 1);
    assert!(cards(&store, other).is_empty());
    let name = |store: &ProductStore| canvas::workspace(&store.db, at(here), None).unwrap().name;
    assert_eq!(name(&store), "Trip");

    // It goes on living there before it is taken back.
    apply(&mut store, here, day(), Intent::SetOpen(first, true));
    edit(&mut store, here, CanvasEdit::Undo);
    assert!(cards(&store, here).is_empty());
    assert_eq!(name(&store), "");
    assert_eq!((places(&store, day_scope), places(&store, other)), before);
}

#[test]
fn checkpoints_survive_reopen_and_reject_replay_or_scope_changes() {
    let (dir, mut store, s) = setup();
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::StartRun {
            owner: Owner::Agent,
            title: "Research".into(),
            cards: vec![],
        },
    );
    let Change::Task(run) = op.changes[0] else {
        panic!()
    };
    let save = |store: &mut ProductStore, scope: Scope, previous, generation: u64| {
        let bytes=serde_json::to_vec(&serde_json::json!({"key":{"profile":s.profile,"space":s.space,"workspace":s.workspace,"run":run},"generation":generation})).unwrap();
        store.edit(
            scope,
            0,
            day(),
            1,
            CanvasEdit::SaveRun {
                run,
                previous,
                bytes,
            },
        )
    };
    assert_eq!(save(&mut store, s, 0, 1).unwrap().revision, op.revision);
    assert_eq!(save(&mut store, s, 0, 1), Err(Error::Conflict));
    assert_eq!(save(&mut store, s, 1, 3), Err(Error::Invalid));
    assert_eq!(
        save(
            &mut store,
            Scope {
                profile: 3.into(),
                ..s
            },
            1,
            2
        ),
        Err(Error::Missing)
    );
    assert_eq!(
        save(
            &mut store,
            Scope {
                space: 3.into(),
                ..s
            },
            1,
            2
        ),
        Err(Error::Missing)
    );
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    save(&mut store, s, 1, 2).unwrap();
    assert_eq!(save(&mut store, s, 1, 2), Err(Error::Conflict));
}

#[test]
fn public_pages_keep_isolation_after_reopen_even_with_a_card_parent() {
    let (dir, mut store, s) = setup();
    let page = || Open::Page {
        url: "https://example.org/".into(),
        title: "Example".into(),
    };
    let root = apply(
        &mut store,
        s,
        day(),
        Intent::Open {
            content: page(),
            origin: Origin::Field,
        },
    );
    let Change::Card(_, parent) = root.changes[0] else {
        panic!()
    };
    let agent = apply(
        &mut store,
        s,
        day(),
        Intent::Open {
            content: page(),
            origin: Origin::Card(parent),
        },
    );
    let Change::Card(_, public) = agent.changes[0] else {
        panic!()
    };
    store
        .edit(
            s,
            agent.revision,
            day(),
            1,
            CanvasEdit::BrowseChild {
                parent,
                url: "https://example.org/".into(),
                title: "Child".into(),
            },
        )
        .unwrap();
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    store
        .edit(
            s,
            0,
            day(),
            1,
            CanvasEdit::AnonymousPages(Box::new(move |ids| tx.send(ids).unwrap())),
        )
        .unwrap();
    assert_eq!(rx.recv().unwrap(), vec![public]);
}

#[test]
fn external_pages_need_an_explicit_current_visit_to_use_sign_ins() {
    let (dir, mut store, s) = setup();
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::Open {
            origin: Origin::External,
            content: Open::Page {
                url: "https://example.org/".into(),
                title: "Article".into(),
            },
        },
    );
    let Change::Card(_, card) = op.changes[0] else {
        panic!()
    };
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let anonymous = |store: &mut ProductStore| {
        let (tx, rx) = std::sync::mpsc::channel();
        store
            .edit(
                s,
                0,
                day(),
                1,
                CanvasEdit::AnonymousPages(Box::new(move |ids| tx.send(ids).unwrap())),
            )
            .unwrap();
        rx.recv().unwrap()
    };
    assert_eq!(anonymous(&mut store), vec![card]);
    assert!(store
        .edit(
            s,
            op.revision,
            day(),
            2,
            CanvasEdit::Visit {
                card,
                changed: op.revision - 1
            }
        )
        .is_err());
    assert!(store
        .edit(
            s,
            op.revision,
            day(),
            2,
            CanvasEdit::BrowseChild {
                parent: card,
                url: "https://example.org/".into(),
                title: "Child".into()
            }
        )
        .is_err());
    assert_eq!(anonymous(&mut store), vec![card]);
    store
        .edit(
            s,
            op.revision,
            day(),
            3,
            CanvasEdit::Visit {
                card,
                changed: op.revision,
            },
        )
        .unwrap();
    assert!(anonymous(&mut store).is_empty());
}

#[test]
fn a_save_waits_while_someone_else_writes() {
    let (dir, mut store, s) = setup();
    let View::Snapshot(snap) = store.read(s, day(), Query::Snapshot).unwrap() else {
        panic!()
    };
    let path = dir.path().join(format!("product-{}.sqlite", s.profile));
    let (held, ready) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        held.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        db.execute_batch("ROLLBACK").unwrap();
    });
    ready.recv().unwrap();
    let note = CanvasEdit::Note {
        note: None,
        text: "kept".into(),
    };
    let saved = store.edit(s, snap.revision, day(), 2, note);
    other.join().unwrap();
    assert!(saved.is_ok(), "{:?}", saved.err());
}

#[test]
fn malformed_detail_rolls_back_the_canvas_change() {
    let (_dir, mut store, s) = setup();
    let before = store.read(s, day(), Query::Snapshot).unwrap();
    let View::Snapshot(ref snap) = before else {
        panic!()
    };
    let failed = store.edit_with_records(|tx| {
        tx.edit(
            s,
            snap.revision,
            day(),
            2,
            CanvasEdit::Note {
                note: None,
                text: "unsaved".into(),
            },
        )?;
        let rows = RecordRows::from([(
            (RecordTable::Proposals, ResourceId::generate(), 0),
            "bad json".into(),
        )]);
        tx.update_records(&RecordRows::new(), &rows)
    });
    assert!(failed.is_err());
    assert_eq!(store.read(s, day(), Query::Snapshot).unwrap(), before);
    assert!(store.read_records(s.profile).unwrap().is_empty());
}

#[test]
fn sidebar_undo_survives_reopen_in_removal_order_per_space() {
    let (dir, mut db, s) = setup();
    let other = Scope {
        space: 8.into(),
        workspace: None,
        ..s
    };
    let mut second = snapshot(&db, s, day()).spaces.remove(0);
    second.id = other.space;
    apply(&mut db, other, day(), Intent::SaveSpace(second));
    let mut remove = |scope, name: &str| {
        let workspace =
            apply(&mut db, scope, day(), Intent::CreateWorkspace(name.into())).workspace;
        apply(
            &mut db,
            Scope { workspace, ..scope },
            day(),
            Intent::RemoveWorkspace,
        );
        workspace
    };
    let first = remove(s, "One");
    let last = remove(s, "Two");
    let separate = remove(other, "Elsewhere");
    drop(db);
    let mut db = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let workspace = snapshot(&db, s, day()).removed_workspace;
    assert_eq!(workspace, last);
    apply(
        &mut db,
        Scope { workspace, ..s },
        day(),
        Intent::UndoRemoveWorkspace,
    );
    assert_eq!(snapshot(&db, s, day()).removed_workspace, first);
    assert_eq!(snapshot(&db, other, day()).removed_workspace, separate);
}

#[test]
fn older_notes_keep_their_identity_and_trashed_notes_stay_off_the_canvas() {
    let source = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let scope = scope();
    let mut hub = crate::hub::Hub::open(source.path().to_owned()).unwrap();
    hub.save(&SessionState {
        profiles: vec![PersistedProfile {
            id: scope.profile,
            name: "Local".into(),
            kind: ProfileKind::Named,
        }],
        spaces: vec![PersistedSpace {
            id: scope.space,
            profile: scope.profile,
            name: "Personal".into(),
            look: Default::default(),
        }],
        active_space: Some(scope.space),
        ..Default::default()
    })
    .unwrap();
    let note = ResourceId::generate();
    let db = hub.profile_conn(scope.profile).unwrap();
    for (id, trashed) in [(note, false), (ResourceId::generate(), true)] {
        db.execute(r#"INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text)
            VALUES(?1,'note',1,'Plans',1,?2,1,1,'{"title":"Plans","pinned":true,"content":{"kind":"note","document":{"version":1,"document":{"type":"doc","content":[{"type":"paragraph"}]}}},"related":[]}','plans')"#,params![id.to_string(),trashed]).unwrap();
    }
    drop(hub);
    let store = ProductStore::open(dest.path(), scope.profile, Some(source.path())).unwrap();
    let workspace = snapshot(&store, scope, day()).active[0].id;
    let canvas = snapshot(
        &store,
        Scope {
            workspace: Some(workspace),
            ..scope
        },
        day(),
    )
    .canvas
    .unwrap();
    assert_eq!(canvas.cards.len(), 1);
    assert_eq!(canvas.cards[0].kind, CardKind::Note(note));
    assert!(matches!(
        store.read(scope, day(), Query::Resource(note)),
        Ok(View::Resource(_))
    ));
}

#[test]
fn today_upgrades_v62_without_inventing_a_visit_and_accepts_a_clock_change() {
    let (dir, mut store, s) = setup();
    let w = s.workspace.unwrap();
    let op = apply(
        &mut store,
        s,
        day(),
        Intent::StartRun {
            owner: Owner::Agent,
            title: "Where to stay?".into(),
            cards: vec![],
        },
    );
    let Change::Task(run) = op.changes[0] else {
        panic!()
    };
    let bytes = serde_json::to_vec(&serde_json::json!({
        "key": {"profile":s.profile,"space":s.space,"workspace":w,"run":run},
        "generation":1, "version":1,
        "answer":{"blocks":[{"part":{"kind":"text","title":"Stay by the lake"}}]},
        "sources":[{"text":"Page contents"}]
    }))
    .unwrap();
    store
        .edit(
            s,
            op.revision,
            day(),
            1,
            CanvasEdit::SaveRun {
                run,
                previous: 0,
                bytes,
            },
        )
        .unwrap();
    apply(
        &mut store,
        s,
        day(),
        Intent::SetRun {
            run,
            state: TaskState::Done,
            result: None,
        },
    );
    before_home(&store.db);
    store.db.execute_batch("DROP TABLE field_drafts;").unwrap();
    store.db.execute_batch(include_str!("drafts.sql")).unwrap();
    store.db.execute_batch("DROP VIEW task_index; DROP VIEW other_tasks; DROP INDEX other_runs; DROP INDEX unseen_runs; DROP INDEX waiting_runs;
        DROP INDEX workspace_visits; ALTER TABLE workspaces DROP COLUMN last_visit_ms;
        PRAGMA user_version=62;").unwrap();
    let prior = include_str!("retire.sql");
    store
        .db
        .execute_batch(&prior[prior.find("CREATE VIEW task_index").unwrap()..])
        .unwrap();
    crate::migrations::verify_product(&store.db).unwrap();
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    assert_eq!(snapshot(&store, s, day()).canvas.unwrap().workspace.id, w);
    assert_eq!(
        store.read(s, day(), Query::Visits).unwrap(),
        View::Visits(vec![])
    );
    let rows = tasks::window(&store.db, s.space).unwrap();
    assert_eq!(
        rows.iter()
            .find(|row| row.task.id == run)
            .unwrap()
            .outcome
            .as_ref()
            .unwrap()
            .line,
        "Stay by the lake"
    );
    for (date, ms) in [
        (day(), 86_399_999),
        (day().add_days(1).unwrap(), 86_400_000),
        (day(), 70_000_000),
    ] {
        let rev = revision(&store.db, s.profile).unwrap();
        store.edit(s, rev, date, ms, CanvasEdit::Leave).unwrap();
        assert_eq!(
            store.read(s, date, Query::Visits).unwrap(),
            View::Visits(vec![(w, ms)])
        );
    }
}

#[test]
fn today_keeps_the_latest_twenty_by_completion_even_when_the_clock_goes_back() {
    let (_dir, mut store, s) = setup();
    let mut ids = Vec::new();
    for i in 0..203 {
        let op = apply(
            &mut store,
            s,
            day(),
            Intent::StartRun {
                owner: Owner::Agent,
                title: format!("Run {i}"),
                cards: vec![],
            },
        );
        let Change::Task(run) = op.changes[0] else {
            panic!()
        };
        ids.push(run);
        let state = match i {
            200 => TaskState::Cancelled,
            201 => TaskState::NeedsYou,
            202 => TaskState::Waiting,
            _ => TaskState::Done,
        };
        store
            .apply(
                s,
                op.revision,
                day(),
                1000 - i,
                Intent::SetRun {
                    run,
                    state,
                    result: (state == TaskState::Done).then(|| ResultBoard {
                        shows: vec![],
                        came: None,
                        summary: format!("Result\n  {i}"),
                        picture: None,
                        pieces: vec![],
                    }),
                },
            )
            .unwrap();
    }
    let before = std::time::Instant::now();
    let rows = tasks::window(&store.db, s.space).unwrap();
    eprintln!("200 finished runs: {:?}", before.elapsed());
    let results = rows
        .iter()
        .rev()
        .filter_map(|row| Some((row.task.id, row.outcome.as_ref()?)))
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 20);
    assert_eq!(results[0].0, ids[199]);
    assert_eq!(results[0].1.line, "Result 199");
    assert_eq!(results[0].1.finished_ms, Some(801));
    assert_eq!(results[19].0, ids[180]);
    assert!(tasks::task(&store.db, ids[0]).unwrap().review);
    apply(&mut store, s, day(), Intent::Reviewed(ids[199]));
    let rows = tasks::window(&store.db, s.space).unwrap();
    assert!(rows
        .iter()
        .any(|r| r.task.id == ids[179] && r.outcome.is_some()));
    // Once looked at it is no news, and what came of it is still known.
    let seen = rows.iter().find(|r| r.task.id == ids[199]).unwrap();
    assert!(seen.outcome.is_none());
    assert_eq!(seen.past.as_ref().unwrap().line, "Result 199");
    for (sql, indexes) in [
        (
            tasks::WINDOW_TASKS,
            &["unseen_runs", "waiting_runs", "other_runs"][..],
        ),
        (tasks::VISITS, &["workspace_visits"][..]),
    ] {
        let mut stmt = store
            .db
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let args = vec![s.space.to_string(); stmt.parameter_count()];
        let plan = stmt
            .query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>>>()
            .unwrap()
            .join("\n");
        eprintln!("{plan}");
        for index in indexes {
            assert!(plan.contains(index), "{plan}");
        }
    }
}

#[test]
fn existing_field_text_moves_to_the_first_window_only() {
    let (dir, store, scope) = setup();
    before_home(&store.db);
    store.db.execute_batch("DROP TABLE field_drafts;").unwrap();
    store.db.execute_batch(include_str!("drafts.sql")).unwrap();
    store.db.pragma_update(None, "user_version", 63).unwrap();
    store
        .db
        .execute(
            "INSERT INTO field_drafts(workspace,page,body) VALUES(?1,'','waiting')",
            [scope.workspace.unwrap().to_string()],
        )
        .unwrap();
    crate::migrations::verify_product(&store.db).unwrap();
    drop(store);
    let upgraded = ProductStore::open(dir.path(), scope.profile, None).unwrap();
    let (slot, body): (u8, String) = upgraded
        .db
        .query_row("SELECT slot,body FROM field_drafts", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!((slot, body), (0, "waiting".into()));
}

#[test]
fn pictures_of_pages_seen_long_ago_become_light() {
    let (_dir, mut store, ..) = setup();
    let all = i64::from(super::library::LARGE_PICTURES) + 5;
    let url = |n: i64| format!("https://example.org/{n}");
    let heavy = |store: &mut ProductStore| {
        let heavy = store.with_records(true, |tx| tx.heavy_pictures()).unwrap();
        heavy.into_iter().map(|(url, ..)| url).collect::<Vec<_>>()
    };
    for n in 0..all {
        // The second of them takes little room as it is.
        let body = vec![1; if n == 1 { 900 } else { 70 << 10 }];
        let kept = store.with_records(true, |tx| tx.keep_picture(&url(n), 100 + n, &body));
        kept.unwrap();
    }
    assert_eq!(heavy(&mut store), [url(0), url(2), url(3)]);
    store
        .with_records(true, |tx| tx.lighter_picture(&url(0), 100, &[2; 400]))
        .unwrap();
    // It was seen again in the meantime, and is as large as that now.
    store
        .with_records(true, |tx| tx.lighter_picture(&url(2), 90, &[2; 400]))
        .unwrap();
    assert_eq!(heavy(&mut store), [url(2), url(3), url(4)]);
    let kept = store.with_records(true, |tx| tx.kept_picture(&url(0)));
    assert_eq!(kept.unwrap().unwrap().len(), 400);
}

pub(super) fn edit(store: &mut ProductStore, s: Scope, change: CanvasEdit) -> Operation {
    let base = revision(&store.db, s.profile).unwrap();
    store.edit(s, base, day(), base + 100, change).unwrap()
}

#[test]
fn old_app_documents_move_from_a_checked_copy_without_losing_position_or_other_pages() {
    let (_source, mut store, mut s) = setup();
    s.workspace = apply(
        &mut store,
        s,
        day(),
        Intent::CreateWorkspace("www.example.org".into()),
    )
    .workspace;
    let app = ResourceId::generate();
    let mut ids = vec![];
    for i in 0..3 {
        let op = apply(
            &mut store,
            s,
            day(),
            Intent::Open {
                content: Open::Page {
                    url: format!("https://www.example.org/{i}"),
                    title: format!("Story {i}"),
                },
                origin: Origin::Field,
            },
        );
        let Change::Card(_, id) = op.changes[0] else {
            panic!()
        };
        ids.push(id);
    }
    apply(&mut store, s, day(), Intent::SetOpen(ids[1], true));
    edit(
        &mut store,
        s,
        CanvasEdit::Enter {
            sidebar: s.space,
            leaving: None,
        },
    );
    before_home(&store.db);
    store
        .db
        .execute(
            "INSERT INTO apps VALUES(?1,'Reading','https://www.example.org/',0)",
            [app.to_string()],
        )
        .unwrap();
    for id in &ids[..2] {
        store
            .db
            .execute(
                "UPDATE cards SET origin=?2 WHERE id=?1",
                params![id.to_string(), json(&Origin::App(app)).unwrap()],
            )
            .unwrap();
    }
    store
        .db
        .execute("UPDATE pages SET scroll=427,zoom=1.25", [])
        .unwrap();
    let copy = tempfile::tempdir().unwrap();
    let path = copy.path().join(format!("product-{}.sqlite", s.profile));
    store
        .db
        .backup(rusqlite::MAIN_DB, &path, rusqlite::backup::NO_PROGRESS)
        .unwrap();
    // Fail after the schema and placements have changed, then retry the same file.
    let bad = ResourceId::generate().to_string();
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("INSERT INTO apps VALUES(?1,'Invalid','',1)", [&bad])
            .unwrap();
    }
    assert!(ProductStore::open(copy.path(), s.profile, None).is_err());
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        crate::migrations::verify_product(&db).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            64
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM placements", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            3
        );
        db.execute("DELETE FROM apps WHERE id=?1", [&bad]).unwrap();
    }
    let upgraded = ProductStore::open(copy.path(), s.profile, None).unwrap();
    let snap = snapshot(&upgraded, s, day());
    let saved = &snap.home.pages[0];
    assert_eq!(saved.app, app);
    assert_eq!(saved.saved.url, "https://www.example.org/1");
    assert_eq!(saved.title, "Story 1");
    assert_eq!(
        saved.saved.position,
        PagePosition {
            scroll: 427,
            zoom_percent: 125
        }
    );
    assert_eq!(snap.home.app, Some(app));
    let canvas = snap.canvas.unwrap();
    assert!(canvas.workspace.name.is_empty());
    assert_eq!(canvas.outline, [ids[2]]);
    assert_eq!(canvas.cards.len(), 1);
    assert_eq!(canvas.groups.len(), 1);
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM placements", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        store
            .db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        64
    );
}

#[test]
fn an_occurrence_is_claimed_before_playback_even_across_a_restart() {
    let (dir, mut store, s) = setup();
    let workflow = Workflow {
        id: ResourceId::generate(),
        name: "Read".into(),
        command: "/read".into(),
        steps: vec![Step::Visit("https://example.org/".into())],
        collects: vec![],
        schedule: Some(Schedule {
            hour: 8,
            minute: 0,
            weekdays: vec![],
        }),
    };
    apply(&mut store, s, day(), Intent::SaveWorkflow(workflow.clone()));
    let claim = |date| CanvasEdit::ClaimWorkflow {
        workflow: workflow.clone(),
        day: date,
        minute: 480,
    };
    let yesterday = day().add_days(-1).unwrap();
    let first = edit(&mut store, s, claim(yesterday));
    assert_eq!(first.changes, [Change::Workflow(workflow.id)]);
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    assert!(edit(&mut store, s, claim(yesterday)).changes.is_empty());
    assert_eq!(
        edit(&mut store, s, claim(day())).revision,
        first.revision + 1
    );
    assert!(edit(&mut store, s, claim(yesterday)).changes.is_empty());
}

#[test]
fn an_agent_names_its_workspace_once_and_never_after_an_address_or_over_a_person() {
    let (_dir, mut store, mut s) = setup();
    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let name = |store: &ProductStore| snapshot(store, s, day()).canvas.unwrap().workspace.name;
    for (suggested, expected) in [
        ("www.wikipedia.org", ""),
        ("https://example.org/a", ""),
        ("Headphones under $300", "Headphones under $300"),
        ("Something else", "Headphones under $300"),
    ] {
        edit(&mut store, s, CanvasEdit::SuggestName(suggested.into()));
        assert_eq!(name(&store), expected);
    }
    apply(&mut store, s, day(), Intent::RenameWorkspace("Mine".into()));
    edit(&mut store, s, CanvasEdit::SuggestName("Again".into()));
    assert_eq!(name(&store), "Mine");
}

#[test]
fn different_searches_change_only_the_content_hint() {
    let (_dir, mut store, mut s) = setup();
    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let workspace = |store: &ProductStore| snapshot(store, s, day()).canvas.unwrap().workspace;
    search(&mut store, s, "Apple");
    assert_eq!(workspace(&store).hint.as_deref(), Some("Apple"));
    search(&mut store, s, "Lunar eclipse");
    let hint = workspace(&store).hint.unwrap();
    assert!(
        hint.starts_with("Searches, ") && !hint.contains('-'),
        "{hint}"
    );
    apply(
        &mut store,
        s,
        day(),
        Intent::RenameWorkspace("Apple".into()),
    );
    search(&mut store, s, "Maps");
    let named = workspace(&store);
    assert_eq!(named.name, "Apple");
    assert!(named.hint.is_none());
}

#[test]
fn a_workspace_says_what_its_first_pages_are_called() {
    let (_dir, mut store, s) = setup();
    for n in 1..=6 {
        let page = Intent::Open {
            content: Open::Page {
                url: format!("https://{n}.example/"),
                title: format!("Page {n}"),
            },
            origin: Origin::Field,
        };
        apply(&mut store, s, day(), page);
    }
    let pages = snapshot(&store, s, day()).canvas.unwrap().workspace.pages;
    let pages: Vec<_> = pages.iter().map(|page| &**page).collect();
    assert_eq!(pages, ["Page 1", "Page 2", "Page 3", "Page 4"]);
}

#[test]
fn names_are_spelled_as_found_and_leave_the_site_out() {
    let (_dir, mut store, mut s) = setup();
    let hint = |store: &ProductStore, s| {
        let canvas = snapshot(store, s, day()).canvas.unwrap();
        canvas.workspace.hint.map(|hint| hint.to_string())
    };
    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let ask = |store: &mut ProductStore| {
        let search = Intent::Open {
            content: Open::Search("orchard cafe".into()),
            origin: Origin::Field,
        };
        apply(store, s, day(), search)
    };
    // The first time the engine had a question of its own.
    ask(&mut store);
    assert_eq!(hint(&store, s).as_deref(), Some("orchard cafe"));
    let op = ask(&mut store);
    let Change::Card(_, card) = op.changes[0] else {
        panic!()
    };
    let finish = CanvasEdit::FinishSearch {
        card,
        opened: op.revision,
        title: "Orchard Café".into(),
        results: r#"{"v":1}"#.into(),
    };
    edit(&mut store, s, finish);
    assert_eq!(hint(&store, s).as_deref(), Some("Orchard Café"));
    for n in 0..2 {
        let page = Intent::Open {
            content: Open::Page {
                url: format!("https://orchard.example/{n}"),
                title: format!("Page {n}"),
            },
            origin: Origin::Result(card, n),
        };
        apply(&mut store, s, day(), page);
    }
    let named = snapshot(&store, s, day()).canvas.unwrap();
    assert_eq!(&*named.workspace.name, "Orchard Café");

    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let page = Intent::Open {
        content: Open::Page {
            url: "https://www.orchard-guide.org/pears".into(),
            title: "Pears in autumn | The Orchard Guide".into(),
        },
        origin: Origin::Field,
    };
    apply(&mut store, s, day(), page);
    assert_eq!(hint(&store, s).as_deref(), Some("Pears in autumn"));
}

#[test]
fn two_searches_are_kept_beside_each_other_and_noted_once() {
    let (_dir, mut store, s) = setup();
    let pair = [
        search(&mut store, s, "Moor tower"),
        search(&mut store, s, "Fenn tower"),
    ];
    let ties = |store: &ProductStore| {
        let canvas = snapshot(store, s, day()).canvas.unwrap();
        canvas.connections.clone()
    };
    edit(&mut store, s, CanvasEdit::Compare(pair, true));
    edit(&mut store, s, CanvasEdit::Compare(pair, true));
    assert_eq!(ties(&store), [(pair[0], pair[1])]);
    // It is about both, and written down once.
    for _ in 0..2 {
        let words = "# Moor tower and Fenn tower\n\n30 m".to_owned();
        edit(&mut store, s, CanvasEdit::KeepNote(pair[0], words));
    }
    let canvas = snapshot(&store, s, day()).canvas.unwrap();
    let is_note = |c: &&Card| matches!(c.kind, CardKind::Note(_));
    let notes: Vec<_> = canvas.cards.iter().filter(|c| is_note(c)).collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "Moor tower and Fenn tower");
    assert_eq!(notes[0].origin, Origin::Card(pair[0]));
    edit(&mut store, s, CanvasEdit::Compare(pair, false));
    assert!(ties(&store).is_empty());
}

#[test]
fn a_workspace_that_began_with_a_search_is_called_what_was_asked() {
    let (_dir, mut store, mut s) = setup();
    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let workspace = |store: &ProductStore| snapshot(store, s, day()).canvas.unwrap().workspace;
    search(&mut store, s, "Winter coats");
    search(&mut store, s, "Wool or down");
    for (title, name) in [("A shop", ""), ("Another shop", "Winter coats")] {
        apply(
            &mut store,
            s,
            day(),
            Intent::Open {
                content: Open::Page {
                    url: "https://example.org/".into(),
                    title: title.into(),
                },
                origin: Origin::Field,
            },
        );
        let now = workspace(&store);
        assert_eq!(now.name, name);
        if name.is_empty() {
            assert_eq!(now.hint.as_deref(), Some("Winter coats"));
        }
    }
}

#[test]
fn outline_and_name_follow_kept_content_not_geometry_or_agent_pages() {
    let (dir, mut store, mut s) = setup();
    s.workspace = apply(&mut store, s, day(), Intent::CreateWorkspace(String::new())).workspace;
    let open = |store: &mut ProductStore, content, origin| {
        let Change::Card(_, id) =
            apply(store, s, day(), Intent::Open { content, origin }).changes[0]
        else {
            panic!()
        };
        id
    };
    let page = |title: &str| Open::Page {
        url: "https://example.org/".into(),
        title: title.into(),
    };
    let a = open(&mut store, page("example.org"), Origin::Field);
    search(&mut store, s, "Never a name");
    let Change::Task(run) = apply(
        &mut store,
        s,
        day(),
        Intent::StartRun {
            owner: Owner::Agent,
            title: "Look".into(),
            cards: vec![],
        },
    )
    .changes[0] else {
        panic!()
    };
    let agent = open(
        &mut store,
        Open::Reference {
            kind: CardKind::AgentSession(run),
            title: "Look".into(),
        },
        Origin::Field,
    );
    let source = open(&mut store, page("Source"), Origin::Agent(agent));
    open(&mut store, page("Background"), Origin::Card(source));
    let canvas = snapshot(&store, s, day()).canvas.unwrap();
    assert_eq!(canvas.outline, [a, agent]);
    assert!(canvas.workspace.name.is_empty());
    let Change::Card(_, b) = edit(
        &mut store,
        s,
        CanvasEdit::BrowseChild {
            parent: a,
            url: "https://example.org/".into(),
            title: "Orchards".into(),
        },
    )
    .changes[0] else {
        panic!()
    };
    apply(
        &mut store,
        s,
        day(),
        Intent::SetRun {
            run,
            state: TaskState::Done,
            result: None,
        },
    );
    assert_eq!(snapshot(&store, s, day()).canvas.unwrap().outline, [a, b]);
    apply(&mut store, s, day(), Intent::Reviewed(run));
    edit(
        &mut store,
        s,
        CanvasEdit::ReorderRow {
            card: b,
            after: None,
        },
    );
    apply(
        &mut store,
        s,
        day(),
        Intent::PageChanged {
            card: b,
            url: "https://example.org/".into(),
            title: "A later title".into(),
        },
    );
    drop(store);
    let store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let canvas = snapshot(&store, s, day()).canvas.unwrap();
    assert_eq!(canvas.outline, [b, a]);
    assert_eq!(canvas.workspace.name, "Orchards");
    assert_eq!(canvas.cards.len(), 6);
}

fn personal(id: ResourceId) -> Task {
    Task {
        id,
        title: "Read notes".into(),
        notes: "A short note".into(),
        due: None,
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        plan: Default::default(),
        context: TaskContext {
            owner: Owner::Person,
            workspace: None,
            cards: vec![],
            source: None,
            watch: None,
        },
        state: TaskState::Ready,
        run: false,
        review: false,
    }
}

#[test]
#[ignore = "windowless list opening measurement"]
fn task_list_cost() {
    let (_dir, mut store, s) = setup();
    let tx = store.db.transaction().unwrap();
    let mut edit = Edit {
        db: &tx,
        media: &store.media,
        scope: s,
        today: day(),
        now: 1,
        next: 2,
        by: Author::Person,
        workspace: None,
        changes: vec![],
    };
    let id = ResourceId::generate();
    edit.plan(PlannerEdit::Project(TaskProject {
        id,
        title: "Launch".into(),
        notes: String::new(),
        headings: vec![],
        ink: 4,
    }))
    .unwrap();
    for i in 0..10000 {
        let mut task = personal(ResourceId::generate());
        match i % 5 {
            0 => task.due = Some(day()),
            1 => task.due = day().add_days(1),
            2 => task.state = TaskState::Done,
            3 => task.plan.someday = true,
            _ => {}
        }
        task.project = Some(id);
        edit.save_task(task).unwrap();
    }
    tx.commit().unwrap();
    let measure = |label: &str, work: &mut dyn FnMut() -> usize| {
        let mut times = vec![];
        let mut rows = 0;
        for _ in 0..21 {
            let at = std::time::Instant::now();
            rows = work();
            times.push(at.elapsed());
        }
        times.sort();
        eprintln!(
            "{label} {rows} rows median {:?}, p95 {:?}",
            times[10], times[19]
        );
    };
    measure("window", &mut || {
        tasks::window(&store.db, s.space).unwrap().len()
    });
    for list in [
        TaskList::Today,
        TaskList::Upcoming,
        TaskList::Anytime,
        TaskList::Someday,
        TaskList::Done,
        TaskList::Project(id),
    ] {
        measure(&format!("{list:?}"), &mut || {
            planner::list(&store.db, s, day(), list, 0, "")
                .unwrap()
                .rows
                .len()
        });
    }
}

#[test]
fn planner_upgrades_65_and_rolls_back_whole_selections() {
    use zephium_core::tasks::{TaskPriority, TaskStep};
    let (dir, mut store, s) = setup();
    let mut a = personal(ResourceId::generate());
    a.plan.duration = Some(45);
    a.plan.priority = TaskPriority::High;
    a.plan.steps.push(TaskStep {
        id: ResourceId::generate().to_string(),
        title: "Find address".into(),
        completed: true,
    });
    a.due_time = Some("09:00".into());
    a.plan
        .reminders
        .push(zephium_core::tasks::Reminder::BeforeDue { minutes: 30 });
    a.deadline = day().add_days(1);
    a.due = Some(day());
    apply(&mut store, s, day(), Intent::SaveTask(Box::new(a.clone())));
    before_planner(&store.db);
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    assert_eq!(planner::detail(&store.db, s.space, a.id).unwrap(), a);
    let ring = |store: &ProductStore, minute, heard| {
        let now = planner::reminders(&store.db, day(), minute, heard).unwrap();
        let due: Vec<_> = now.due.iter().map(|d| (d.task, d.time.clone())).collect();
        (now.say, due)
    };
    let half_past = vec![(a.id, "08:30".to_owned())];
    assert_eq!(ring(&store, 509, None), (None, vec![]));
    let said = Some(a.title.clone());
    assert_eq!(ring(&store, 520, None), (said, half_past.clone()));
    // Said once, and kept until the person deals with it.
    assert_eq!(ring(&store, 540, None), (None, half_past));
    assert_eq!(ring(&store, 541, Some(a.id)), (None, vec![]));
    assert_eq!(ring(&store, 542, None), (None, vec![]));
    let b = personal(ResourceId::generate());
    let change = |store: &mut ProductStore, action| {
        store.edit(
            s,
            revision(&store.db, s.profile).unwrap(),
            day(),
            201,
            CanvasEdit::Planner(action),
        )
    };
    change(&mut store, PlannerEdit::Add(vec![b.clone()], None)).unwrap();
    let list = |store: &ProductStore, list| {
        planner::list(&store.db, s, day(), list, 0, "")
            .unwrap()
            .rows
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(list(&store, TaskList::Today), vec![a.id]);
    assert!(planner::suggest(&store.db, s.space, day(), Some(40))
        .unwrap()
        .is_none());
    assert_eq!(
        planner::suggest(&store.db, s.space, day(), Some(45)).unwrap(),
        Some((a.title.clone(), Some(45), a.deadline))
    );
    assert!(change(
        &mut store,
        PlannerEdit::Change(vec![a.id, ResourceId::generate()], TaskChange::Remove)
    )
    .is_err());
    assert_eq!(planner::detail(&store.db, s.space, a.id).unwrap(), a);
    assert!(planner::detail(&store.db, SpaceId::generate(), a.id).is_err());
    let mut inserted = personal(ResourceId::generate());
    inserted.due = Some(day());
    change(
        &mut store,
        PlannerEdit::Add(vec![inserted.clone()], Some((TaskList::Today, a.id))),
    )
    .unwrap();
    assert_eq!(list(&store, TaskList::Today), vec![a.id, inserted.id]);
    change(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(list(&store, TaskList::Today), vec![a.id]);
    let ids = vec![a.id, b.id];
    change(
        &mut store,
        PlannerEdit::Change(ids.clone(), TaskChange::Someday),
    )
    .unwrap();
    assert_eq!(list(&store, TaskList::Someday).len(), 2);
    assert_eq!(
        planner::detail(&store.db, s.space, a.id).unwrap().deadline,
        a.deadline
    );
    let order = list(&store, TaskList::Someday);
    change(
        &mut store,
        PlannerEdit::Change(
            vec![order[1]],
            TaskChange::Before(TaskList::Someday, Some(order[0])),
        ),
    )
    .unwrap();
    assert_eq!(list(&store, TaskList::Someday), vec![order[1], order[0]]);
    change(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(list(&store, TaskList::Someday), order);
    change(&mut store, PlannerEdit::Change(ids, TaskChange::Remove)).unwrap();
    assert!(list(&store, TaskList::Someday).is_empty());
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    change(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(list(&store, TaskList::Someday), order);
    let id = order[0];
    assert!(list(&store, TaskList::All).contains(&id));
    change(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::MoveTo(TaskState::Running)),
    )
    .unwrap();
    assert_eq!(
        planner::detail(&store.db, s.space, id).unwrap().state,
        TaskState::Running
    );
    change(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Remove),
    )
    .unwrap();
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let trash = list(&store, TaskList::Trash);
    assert_eq!(trash.len(), 2);
    assert!(trash.contains(&id) && trash.contains(&inserted.id));
    assert!(!list(&store, TaskList::All).contains(&id));
    change(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Restore),
    )
    .unwrap();
    assert_eq!(list(&store, TaskList::Trash), vec![inserted.id]);
    // It comes back as it was, and giving up on it is not removing it.
    assert_eq!(
        planner::detail(&store.db, s.space, id).unwrap().state,
        TaskState::Running
    );
    change(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::MoveTo(TaskState::Cancelled)),
    )
    .unwrap();
    assert_eq!(list(&store, TaskList::Done), vec![id]);
    assert!(list(&store, TaskList::All).contains(&id));
    change(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(list(&store, TaskList::Someday), order);
    // It is the end of what has no day.
    let free = personal(ResourceId::generate());
    change(&mut store, PlannerEdit::Add(vec![free.clone()], None)).unwrap();
    assert_eq!(
        list(&store, TaskList::Anytime),
        [&[free.id], &order[..]].concat()
    );
}

#[test]
fn lists_get_a_colour_each_and_keep_what_is_in_them() {
    let (dir, mut store, s) = setup();
    let change = |store: &mut ProductStore, edit| {
        let base = revision(&store.db, s.profile).unwrap();
        store
            .edit(s, base, day(), 201, CanvasEdit::Planner(edit))
            .unwrap();
    };
    let lists = ["Flat", "Garden", "Print"].map(|title| TaskProject {
        id: ResourceId::generate(),
        title: title.into(),
        notes: String::new(),
        headings: vec!["First".into()],
        ink: 7,
    });
    for list in &lists {
        change(&mut store, PlannerEdit::Project(list.clone()));
    }
    let task = |project, days: Option<i32>, someday| {
        let mut task = personal(ResourceId::generate());
        (task.project, task.plan.someday) = (project, someday);
        task.due = days.and_then(|n| day().add_days(n));
        task
    };
    let garden = Some(lists[1].id);
    let tasks = vec![
        task(None, None, false),
        task(garden, None, false),
        task(garden, Some(-1), false),
        task(None, Some(0), false),
        task(None, Some(3), false),
        task(None, None, true),
    ];
    let loose = tasks[0].id;
    change(&mut store, PlannerEdit::Add(tasks, None));
    before_lists(&store.db);
    drop(store);

    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let kept = planner::projects(&store.db, s.space).unwrap();
    let told: Vec<_> = kept
        .iter()
        .map(|l| (l.title.as_str(), l.headings.len()))
        .collect();
    assert_eq!(told, [("Flat", 1), ("Garden", 1), ("Print", 1)]);
    let inks: std::collections::HashSet<_> = kept.iter().map(|l| l.ink).collect();
    assert_eq!(inks, [1, 2, 3].into());
    let mut blue = kept[0].clone();
    blue.ink = 9;
    change(&mut store, PlannerEdit::Project(blue.clone()));
    assert_eq!(planner::projects(&store.db, s.space).unwrap()[0], blue);

    let counts = planner::counts(&store.db, s.space, day()).unwrap();
    assert_eq!(
        counts,
        TaskCounts {
            inbox: 1,
            today: 2,
            upcoming: 1,
            someday: 1,
            projects: vec![(lists[1].id, 2)],
            days: vec![(day(), 1), (day().add_days(3).unwrap(), 1)],
        }
    );
    let inbox = planner::list(&store.db, s, day(), TaskList::Inbox, 0, "").unwrap();
    assert_eq!(inbox.rows.iter().map(|t| t.id).collect::<Vec<_>>(), [loose]);
}

#[test]
fn a_reminder_before_its_time_takes_the_place_of_the_last_one() {
    use zephium_core::tasks::Reminder::BeforeDue;
    let (_dir, mut store, s) = setup();
    let mut task = personal(ResourceId::generate());
    (task.due, task.due_time) = (Some(day()), Some("09:00".into()));
    let id = task.id;
    let mut change = |edit| {
        let base = revision(&store.db, s.profile).unwrap();
        store
            .edit(s, base, day(), 201, CanvasEdit::Planner(edit))
            .ok()?;
        let task = planner::detail(&store.db, s.space, id).unwrap();
        Some(task.plan.reminders)
    };
    let remind = |before| PlannerEdit::Change(vec![id], TaskChange::Remind(before));
    change(PlannerEdit::Add(vec![task], None)).unwrap();
    change(remind(Some(10))).unwrap();
    let kept = change(remind(Some(60))).unwrap();
    assert_eq!(kept, [BeforeDue { minutes: 60 }]);
    assert!(change(remind(None)).unwrap().is_empty());
    change(remind(Some(5))).unwrap();
    let free = change(PlannerEdit::Change(vec![id], TaskChange::Time(None))).unwrap();
    assert!(
        free.is_empty(),
        "without an hour there is nothing to be before"
    );
    assert!(change(remind(Some(5))).is_none());
}

#[test]
fn untimed_task_pin_and_promoted_step_follow_the_original() {
    let (_dir, mut store, s) = setup();
    let mut t = personal(ResourceId::generate());
    t.due = Some(day());
    let step = ResourceId::generate().to_string();
    t.plan.steps.push(zephium_core::tasks::TaskStep {
        id: step.clone(),
        title: "Ask Ada".into(),
        completed: false,
    });
    let change = |store: &mut ProductStore, action| {
        store.edit(
            s,
            revision(&store.db, s.profile).unwrap(),
            day(),
            201,
            CanvasEdit::Planner(action),
        )
    };
    change(&mut store, PlannerEdit::Add(vec![t.clone()], None)).unwrap();
    assert_eq!(
        planner::suggest(&store.db, s.space, day(), None).unwrap(),
        Some((t.title.clone(), None, None))
    );
    assert!(planner::suggest(&store.db, s.space, day(), Some(60))
        .unwrap()
        .is_none());
    change(
        &mut store,
        PlannerEdit::Pin(
            t.id,
            Bounds {
                x: 1,
                y: 2,
                width: 296,
                height: 76,
            },
        ),
    )
    .unwrap();
    assert!(canvas::snapshot(&store.db, s, day())
        .unwrap()
        .canvas
        .unwrap()
        .cards
        .iter()
        .any(|c| c.kind == CardKind::Task(t.id)));
    assert!(change(
        &mut store,
        PlannerEdit::Promote(Box::new(t.clone()), "missing".into())
    )
    .is_err());
    change(&mut store, PlannerEdit::Promote(Box::new(t.clone()), step)).unwrap();
    assert!(planner::detail(&store.db, s.space, t.id)
        .unwrap()
        .plan
        .steps
        .is_empty());
    assert_eq!(
        planner::list(&store.db, s, day(), TaskList::Today, 0, "")
            .unwrap()
            .rows
            .len(),
        2
    );
    change(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(planner::detail(&store.db, s.space, t.id).unwrap(), t);
    assert_eq!(
        planner::list(&store.db, s, day(), TaskList::Today, 0, "")
            .unwrap()
            .rows
            .len(),
        1
    );
    change(
        &mut store,
        PlannerEdit::Change(vec![t.id], TaskChange::Complete),
    )
    .unwrap();
    assert_eq!(
        planner::pin(&store.db, s.space, t.id)
            .unwrap()
            .unwrap()
            .state,
        TaskState::Done
    );
}

#[test]
fn from_66_notes_keep_their_identity_and_hours_follow_the_workspace() {
    use zephium_core::time::*;
    let (dir, mut store, s) = setup();
    let base = revision(&store.db, s.profile).unwrap();
    let op = store
        .edit(
            s,
            base,
            day(),
            42,
            CanvasEdit::Note {
                note: None,
                text: "# One\n\n二".into(),
            },
        )
        .unwrap();
    before_time(&store.db);
    drop(store);
    let mut store = ProductStore::open(dir.path(), s.profile, None).unwrap();
    let mut count = 0;
    store
        .canvas_notes(|r| {
            assert!(op
                .changes
                .contains(&Change::Resource(ResourceId::parse(&r.id).unwrap())));
            let zephium_core::resources::ResourceContent::Note { document } = r.draft.content
            else {
                panic!()
            };
            assert_eq!(document.plain_text(), "# One\n\n二");
            count += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(count, 1);
    let hour = HourTally {
        hour: 3,
        place: Place::Site("test.example".into()),
        tally: Tally {
            spent_ms: 5000,
            opens: 1,
        },
    };
    let q = TimeQuery {
        from_hour: 0,
        bucket_hours: 1,
        buckets: 24,
        site: None,
    };
    let w = s.workspace.unwrap();
    store
        .spend(w, std::slice::from_ref(&hour), 4 * HOUR_MS, 90)
        .unwrap();
    let task = ResourceId::generate();
    let round = Round {
        started: HOUR_MS,
        ended: HOUR_MS + 1500000,
        workspace: Some(w),
        task: Some(task),
    };
    store.finish_round(round.clone()).unwrap();
    store.finish_round(round).unwrap();
    let report = store.overview(q.clone(), Some(3), 4 * HOUR_MS).unwrap();
    assert_eq!(report.focused_today, 1500000);
    assert_eq!(
        store
            .db
            .query_row(
                "SELECT workspace,task FROM focus_sessions WHERE started_ms=?1",
                [HOUR_MS],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            )
            .unwrap(),
        (w.to_string(), task.to_string())
    );
    assert_eq!(report.workspaces[0].1, report.report.sites[0].spent_ms);
    store
        .edit_with_records(|tx| {
            let own = tx.today_by_workspace(s, 4 * HOUR_MS)?;
            assert_eq!(own.len(), 1);
            assert_eq!(own[0].1, 5000);
            let other = Scope {
                space: SpaceId::generate(),
                ..s
            };
            assert!(tx.today_by_workspace(other, 4 * HOUR_MS)?.is_empty());
            let foreign = Scope {
                profile: ProfileId::generate(),
                ..s
            };
            assert!(tx.today_by_workspace(foreign, 4 * HOUR_MS).is_err());
            assert!(tx.today_by_workspace(s, 24 * HOUR_MS)?.is_empty());
            Ok(())
        })
        .unwrap();
    assert!(store
        .overview(q.clone(), Some(4), 4 * HOUR_MS)
        .unwrap()
        .workspaces
        .is_empty());
    let mut private = ProductStore::private(dir.path(), s.profile).unwrap();
    assert!(private.clear_hours().is_err());
    store.spend(w, &[], 31 * 24 * HOUR_MS, 30).unwrap();
    let expired = store.overview(q.clone(), None, 4 * HOUR_MS).unwrap();
    assert!(expired.workspaces.is_empty() && expired.report.sites.is_empty());
    store
        .spend(w, std::slice::from_ref(&hour), 4 * HOUR_MS, 90)
        .unwrap();
    store.clear_hours().unwrap();
    let cleared = store.overview(q, None, 4 * HOUR_MS).unwrap();
    assert!(cleared.workspaces.is_empty() && cleared.report.sites.is_empty());
    assert_eq!(cleared.focused_today, 1500000);
    assert!(private.spend(w, &[hour], 4 * HOUR_MS, 90).is_err());
}

#[test]
fn calendar_edits_keep_the_deadline_and_the_week_is_half_open() {
    let (_dir, mut store, s) = setup();
    let mut t = personal(ResourceId::generate());
    t.deadline = Some(day());
    let id = t.id;
    let edit = |store: &mut ProductStore, action| {
        store.edit(
            s,
            revision(&store.db, s.profile).unwrap(),
            day(),
            201,
            CanvasEdit::Planner(action),
        )
    };
    edit(&mut store, PlannerEdit::Add(vec![t], None)).unwrap();
    let scheduled = day().add_days(6);
    edit(
        &mut store,
        PlannerEdit::Change(
            vec![id],
            TaskChange::Schedule(scheduled, Some("09:30".into())),
        ),
    )
    .unwrap();
    edit(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Duration(Some(45))),
    )
    .unwrap();
    assert!(edit(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Duration(Some(0)))
    )
    .is_err());
    let midnight = i64::from(day().epoch_days()) * 86_400_000;
    for ms in [midnight - 60_000, midnight, midnight + 7 * 86_400_000] {
        store
            .db
            .execute(
                "INSERT INTO focus_sessions VALUES(?1,?1+60000,0,60000,1,1,NULL,NULL)",
                [ms],
            )
            .unwrap();
    }
    let agenda = planner::calendar(&store.db, s, day()).unwrap();
    assert_eq!(agenda.events.len(), 1);
    assert_eq!(agenda.events[0].minute, 0);
    assert_eq!(agenda.tasks[0].minutes, Some(45));
    assert_eq!(agenda.tasks[0].time.as_deref(), Some("09:30"));
    assert_eq!(agenda.tasks[0].date, scheduled);
    let at = scheduled.unwrap();
    edit(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Span(at, "07:15".into(), 90)),
    )
    .unwrap();
    edit(
        &mut store,
        PlannerEdit::Change(vec![id], TaskChange::Complete),
    )
    .unwrap();
    // Several are put into a day at once, and taken out of it at once.
    let two = ["Order the frames", "Call the printer"].map(|title| {
        let mut task = personal(ResourceId::generate());
        task.title = title.into();
        let id = task.id;
        edit(&mut store, PlannerEdit::Add(vec![task], None)).unwrap();
        id
    });
    let times = vec![("10:00".to_owned(), 30), ("10:30".to_owned(), 60)];
    edit(
        &mut store,
        PlannerEdit::Change(two.to_vec(), TaskChange::Plan(at, times)),
    )
    .unwrap();
    let when = |store: &ProductStore, id| {
        let agenda = planner::calendar(&store.db, s, day()).unwrap();
        let task = agenda.tasks.into_iter().find(|t| t.id == id).unwrap();
        (task.time, task.minutes)
    };
    assert_eq!(when(&store, two[1]), (Some("10:30".into()), Some(60)));
    edit(&mut store, PlannerEdit::Undo).unwrap();
    assert_eq!(when(&store, two[0]), (None, None));
    assert_eq!(when(&store, two[1]), (None, None));
    // What was done stays on its day.
    let done = &planner::calendar(&store.db, s, day()).unwrap().tasks[0];
    assert_eq!(
        (done.time.as_deref(), done.minutes, done.done),
        (Some("07:15"), Some(90), true)
    );
    assert_eq!(
        planner::detail(&store.db, s.space, id).unwrap().deadline,
        Some(day())
    );
    // Another week has only what has no day yet.
    let before = planner::calendar(&store.db, s, day().add_days(-1).unwrap());
    let before = before.unwrap().tasks;
    assert!(before.iter().all(|task| two.contains(&task.id)));
}

#[test]
fn a_newer_product_is_refused_byte_for_byte() {
    let (dir, store, s) = setup();
    let path = dir.path().join(format!("product-{}.sqlite", s.profile));
    store
        .db
        .execute_batch("PRAGMA journal_mode=DELETE; PRAGMA user_version=999;")
        .unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();
    assert!(ProductStore::open(dir.path(), s.profile, None).is_err());
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn full_database_rolls_back_the_note_and_can_retry_at_the_same_revision() {
    let (_dir, mut store, s) = setup();
    let base = revision(&store.db, s.profile).unwrap();
    let limit = |db: &Connection, value: &str| {
        db.query_row(&format!("PRAGMA max_page_count={value}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    let pages: i64 = store
        .db
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    assert_eq!(limit(&store.db, &pages.to_string()), pages);
    let save = |store: &mut ProductStore| {
        store.edit(
            s,
            base,
            day(),
            123,
            CanvasEdit::Note {
                note: None,
                text: "a".repeat(60_000),
            },
        )
    };
    assert!(matches!(save(&mut store), Err(Error::Capacity)));
    assert_eq!(revision(&store.db, s.profile).unwrap(), base);
    limit(&store.db, "100000");
    save(&mut store).unwrap();
    assert_eq!(snapshot(&store, s, day()).canvas.unwrap().cards.len(), 1);
}

#[test]
fn work_time_keeps_both_edges_of_a_long_run_and_only_the_requested_hours() {
    let (_dir, mut store, s) = setup();
    let w = s.workspace.unwrap();
    let tx = store.db.transaction().unwrap();
    let context = json(&TaskContext {
        workspace: Some(w),
        owner: Owner::Agent,
        cards: vec![],
        source: None,
        watch: None,
    })
    .unwrap();
    let hour = 3_600_000;
    let now = 40_000_i64 * hour;
    let mut add=tx.prepare("INSERT INTO runs(id,title,context,state,started,finished) VALUES(?1,'Reading',?2,'done',?3,?4)").unwrap();
    for n in 0..40_000_i64 {
        add.execute(params![
            ResourceId::generate().to_string(),
            context,
            n * hour,
            (n + 1) * hour
        ])
        .unwrap();
    }
    let long = ResourceId::generate();
    add.execute(params![long.to_string(), context, 0, now + hour * 48])
        .unwrap();
    drop(add);
    tx.commit().unwrap();
    let start = std::time::Instant::now();
    for _ in 0..100 {
        let page = store
            .edit_with_records(|db| db.work_time(s, now, now + hour))
            .unwrap();
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].source, Proof::Run(long));
    }
    eprintln!(
        "100 one-hour reads over 40,001 runs took {:?}",
        start.elapsed()
    );
    assert!(store
        .edit_with_records(|db| db.work_time(s, now, now))
        .is_err());
    let other = Scope {
        space: SpaceId::generate(),
        ..s
    };
    assert!(store
        .edit_with_records(|db| db.work_time(other, now, now + hour))
        .unwrap()
        .rows
        .is_empty());
}

#[test]
fn full_database_preserves_the_last_agent_turn_and_retry_is_atomic() {
    let (_dir, mut store, _) = setup();
    let run = ResourceId::generate();
    store
        .with_records(true, |tx| tx.save_agent_item(run, 1, "{}"))
        .unwrap();
    let n: i64 = store
        .db
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    store
        .db
        .execute_batch(&format!("PRAGMA max_page_count={n}"))
        .unwrap();
    let append = |s: &mut ProductStore| {
        s.with_records(true, |tx| {
            tx.settle_agent_turn(run, 1, "true")?;
            tx.save_agent_item(
                run,
                2,
                &format!(r#"{{"detail":"{}"}}"#, "x".repeat(256 * 1024)),
            )
        })
    };
    assert!(matches!(append(&mut store), Err(Error::Capacity)));
    store
        .edit_with_records(|tx| {
            assert_eq!(tx.agent_entry(run, 1)?, "{}");
            assert_eq!(tx.agent_items(run, None, 50)?.len(), 1);
            Ok(())
        })
        .unwrap();
    store
        .db
        .execute_batch("PRAGMA max_page_count=100000")
        .unwrap();
    append(&mut store).unwrap();
    store
        .edit_with_records(|tx| {
            assert_eq!(tx.agent_items(run, None, 50)?.len(), 2);
            Ok(())
        })
        .unwrap();
}

#[test]
fn pages_opened_in_one_go_are_one_subject_and_a_search_or_a_pause_ends_it() {
    let (_dir, mut store, s) = setup();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.unwrap().as_millis() as i64;
    let mut at = |later: i64, content: Open| {
        let rev = revision(&store.db, s.profile).unwrap();
        let origin = Origin::Field;
        let open = Intent::Open { content, origin };
        let op = store.apply(s, rev, day(), now + later, open).unwrap();
        let Change::Card(w, id) = op.changes[0] else {
            panic!()
        };
        let of = "SELECT grouping FROM placements WHERE workspace=?1 AND card=?2";
        let of = store
            .db
            .query_row(of, [w.to_string(), id.to_string()], |r| r.get(0));
        of.unwrap()
    };
    let page = |url: &str| Open::Page {
        url: format!("https://{url}/"),
        title: String::new(),
    };
    let minute = 60_000;
    let first: String = at(1000, page("pottery.example"));
    assert_eq!(first, at(minute, page("kiln.example")));
    let both = Open::Batch(vec![
        (page("one.example"), None),
        (page("two.example"), None),
    ]);
    assert_eq!(first, at(minute, both));
    // After a long pause it is about something else, whatever it is.
    let later = at(40 * minute, page("kiln.example"));
    assert_ne!(first, later);

    let asked = at(minute, Open::Search("glaze".into()));
    assert_ne!(later, asked);
    let mail = at(minute, page("mail.example"));
    assert_ne!(asked, mail);
    assert_eq!(mail, at(minute, page("www.kiln.example")));
}
