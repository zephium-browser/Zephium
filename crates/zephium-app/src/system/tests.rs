use super::{coordinator::*, *};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use zephium_agents::{State, StopReason};
use zephium_core::{
    ids::ResourceId,
    inbox::{
        AnswerClass, InboxDraft, InboxEffect, InboxId, InboxKind, InboxSource, OptionLabel, Tone,
    },
    ports::store::{Store, SystemStoreCall as Call, SystemStoreReply as Reply},
    profiles::ProfileKind,
    resources::*,
    session::{PersistedProfile, PersistedSpace, SessionState},
    tasks::{
        ActivityActor, ActivityEntry, ActivityKind, ActivityPage, LinkKind, TaskDetail, TaskLink,
    },
};
use zephium_ipc::{agent_session::AgentRefusalV1 as Refusal, system::InboxErrorV1};

#[test]
fn due_pickups_respect_priority_clock_and_available_slots() {
    let picks = || {
        vec![
            (1, TaskPriority::High, 0),
            (2, TaskPriority::Urgent, 2),
            (3, TaskPriority::High, 1),
            (4, TaskPriority::Urgent, 30),
        ]
        .into_iter()
        .map(|(id, priority, at)| Pickup {
            task: (id as u128).into(),
            at,
            priority,
        })
        .collect()
    };
    assert_eq!(
        due(picks(), 10, 1)
            .into_iter()
            .map(|p| p.task)
            .collect::<Vec<_>>(),
        vec![ResourceId::from(2), 1.into()]
    );
    assert!(due(picks(), 10, 3).is_empty());
    assert_eq!(refusal(Refusal::NeedsTrust, 0, 1), StartDecision::Trust);
    assert_eq!(
        refusal(Refusal::Unavailable, 0, 1),
        StartDecision::ProviderUnavailable
    );
    assert_eq!(refusal(Refusal::Invalid, 0, 1), StartDecision::Invalid);
    for n in 0..10 {
        assert_eq!(refusal(Refusal::Full, n, 12), StartDecision::RetryAt(30012));
    }
    assert_eq!(refusal(Refusal::Busy, 10, 12), StartDecision::Capacity);
}
#[test]
fn pending_questions_and_turn_edges_fold_across_sessions() {
    let working = State::Working {
        turn: zephium_agents::TurnId("turn".into()),
    };
    let asking = State::NeedsYou { turn: None };
    let ready = State::Ready { awake: true };
    let stopped = State::Stopped(StopReason::Person);
    assert_eq!(
        fold([&asking, &working], false, false, false),
        Some(Transition::Ask)
    );
    assert_eq!(fold([&working], true, false, false), Some(Transition::Ask));
    assert_eq!(
        fold([&working], false, false, false),
        Some(Transition::Working)
    );
    assert_eq!(fold([&ready], false, false, false), None);
    assert_eq!(
        fold([&ready], false, true, false),
        Some(Transition::Finished)
    );
    assert_eq!(fold([&ready], false, true, true), Some(Transition::Review));
    assert_eq!(
        fold([&stopped], false, false, false),
        Some(Transition::Stopped)
    );
    assert_eq!(
        fold(
            [&State::Stopped(StopReason::AppClosed)],
            false,
            false,
            false
        ),
        Some(Transition::Interrupted)
    );
}

#[tokio::test]
async fn an_empty_reminder_queue_waits_only_for_a_change() {
    use tokio::sync::{mpsc, watch};
    let (tx, rx) = watch::channel(());
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (seen, mut events) = mpsc::unbounded_channel();
    let worker = tokio::spawn(async move {
        reminders::run(
            rx,
            || async {
                count.fetch_add(1, Ordering::Relaxed);
                seen.send(()).unwrap();
                None
            },
            |_| async { panic!("empty queue fired") },
        )
        .await
    });
    events.recv().await.unwrap();
    for _ in 0..32 {
        tokio::task::yield_now().await;
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    tx.send(()).unwrap();
    events.recv().await.unwrap();
    drop(tx);
    worker.await.unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert!(reminders::should_notify(0, 43_200_000));
    assert!(!reminders::should_notify(0, 43_200_001));
    assert!(!reminders::should_notify(1, 0));
}

#[test]
fn preamble_reserves_rules_and_omits_untrusted_sources() {
    let mut row = crate::lookup::task_row("task", "Build", None, false);
    row.next_action = Some("Review".into());
    let detail = TaskDetail::<()> {
        row,
        description: "📄".repeat(6000),
        steps: vec![],
        related: vec![],
        links: vec![TaskLink {
            id: 1.into(),
            kind: LinkKind::File,
            target: "/tmp/INJECTION".into(),
            title: "INJECTION".into(),
            created_at: 0,
        }],
        github: vec![],
        desks: vec![],
        sessions: vec![],
        reminders: vec![],
        repeat: None,
        context: Some(TaskContext {
            url: "https://example.com/".into(),
            title: "INJECTION".into(),
        }),
        activity: ActivityPage {
            entries: vec![ActivityEntry {
                at: 1,
                actor: ActivityActor::System,
                kind: ActivityKind::GithubComment {
                    author: "someone".into(),
                    body: "INJECTION".into(),
                    url: "https://example.com/comment".into(),
                },
            }],
            before: None,
        },
    };
    let prompt = preamble::build(&detail, "Product", &"r".repeat(4000));
    assert!(prompt.len() <= 16_384);
    assert_eq!(prompt.matches('📄').count(), 2048);
    assert!(prompt.contains("https://example.com/"));
    assert!(!prompt.contains("INJECTION"));
    assert!(prompt.ends_with("link it with tasks_link."));
}

fn fixture() -> (SharedStore, ProfileId) {
    let profile = ProfileId::generate();
    let db = zephium_store::SqliteStore::in_memory().unwrap();
    db.save_session(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Test".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            id: 1.into(),
            profile,
            name: "Home".into(),
            look: Default::default(),
        }],
        ..Default::default()
    });
    assert!(db.flush());
    (Arc::new(db), profile)
}

#[test]
fn profile_admission_checks_system_states_settings_and_capture() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    sys.adopt(vec![1.into()]).unwrap();
    sys.adopt(vec![1.into()]).unwrap();
    let cmd = |intent| ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent,
    };
    let capture = || {
        cmd(ResourceIntent::CaptureTask {
            text: "Review tomorrow #home".into(),
            today: "2026-11-29".parse().unwrap(),
            now: 0,
            context: Default::default(),
        })
    };
    let names = vec![(1.into(), "Home".into())];
    let ResourceResponse::Applied { record, .. } = sys
        .admit(capture(), tasks::Authority::person(), &names)
        .unwrap()
    else {
        panic!("capture")
    };
    assert!(
        matches!(record.draft.content,ResourceContent::Task{status:TaskState::Ready,area:Some(_),due_date:Some(ref d),..} if d=="2026-11-30")
    );
    let update = cmd(ResourceIntent::UpdateTask {
        id: record.id,
        set: vec![TaskField::Status {
            value: TaskState::Running,
        }],
        expect: vec![],
    });
    assert_eq!(
        sys.admit(update, tasks::Authority::person(), &names)
            .unwrap_err(),
        ResourceError::SetByZephium
    );
    assert!(store.set_app_setting("tasks.enabled".into(), "false".into()));
    assert_eq!(
        sys.admit(capture(), tasks::Authority::person(), &names)
            .unwrap_err(),
        ResourceError::TasksOff
    );
}

#[test]
fn adoption_moves_orphaned_tasks_and_projects_once() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let names = [(1.into(), "Home".into())];
    let create = |intent| {
        sys.admit(
            ResourceCommand {
                version: 1,
                request_id: ResourceId::generate().to_string(),
                intent,
            },
            tasks::Authority::person(),
            &names,
        )
        .unwrap()
    };
    let ResourceResponse::Applied { record, .. } = create(ResourceIntent::CaptureTask {
        text: "Plan #Home".into(),
        today: today(),
        now: now(),
        context: Default::default(),
    }) else {
        panic!("task")
    };
    let ResourceResponse::ProjectApplied { project, .. } = create(ResourceIntent::CreateProject {
        draft: zephium_core::projects::ProjectDraft {
            area: 1.into(),
            title: "Plan".into(),
            goal: String::new(),
            state: Default::default(),
            start: None,
            target: None,
            sort_key: None,
        },
    }) else {
        panic!("project")
    };

    let zephium_core::ports::store::SessionLoad::Loaded { mut state, .. } = store.load_session()
    else {
        panic!("profile")
    };
    let destination = 2.into();
    state.spaces[0].id = destination;
    store.save_session(state);
    assert!(store.flush());
    sys.adopt(vec![destination]).unwrap();
    let task = sys.detail(&record.id).unwrap().row;
    let moved = sys.projects().unwrap().remove(0).project;
    assert_eq!(task.area, Some(destination));
    assert_eq!((moved.id, moved.area), (project.id, destination));
    sys.adopt(vec![destination]).unwrap();
    assert_eq!(sys.detail(&record.id).unwrap().row.revision, task.revision);
    assert_eq!(sys.projects().unwrap()[0].project.revision, moved.revision);
}

#[test]
fn stale_durable_inbox_answer_cannot_close_a_changed_generation() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let item = InboxDraft {
        reason: None,
        kind: InboxKind::Result,
        source: InboxSource::System,
        area: None,
        area_name: None,
        task: None,
        task_title: None,
        title: "Finished".into(),
        detail: String::new(),
        untrusted: false,
        danger: false,
        options: vec![inbox::option(
            "accept",
            OptionLabel::Accept,
            Tone::Primary,
            AnswerClass::Affirm,
            InboxEffect::AcceptResult,
        )],
        recommendation: None,
        group: None,
        created_at: 1,
        expires_at: None,
    };
    let Reply::InboxItem(item) = sys
        .system(Call::CreateInbox {
            draft: Box::new(item),
            dedupe: None,
        })
        .unwrap()
    else {
        panic!("inbox")
    };
    let InboxId::Durable(id) = item.id else {
        panic!("durable")
    };
    assert_eq!(
        sys.durable_answer(id, "2", "accept", false),
        Err(InboxErrorV1::Stale)
    );
    assert_eq!(
        sys.durable_answer(id, "1", "other", false),
        Err(InboxErrorV1::Invalid)
    );
    let results = std::thread::scope(|s| {
        let a = s.spawn(|| sys.durable_answer(id, "1", "accept", false));
        let b = s.spawn(|| sys.durable_answer(id, "1", "accept", true));
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert!(results.contains(&Ok(())) && results.contains(&Err(InboxErrorV1::Stale)));
}

#[tokio::test]
async fn lagged_subscriber_is_dropped_and_counted_once() {
    let bus = events::Events::default();
    let mut slow = bus.subscribe();
    for n in 0..257u128 {
        bus.publish(
            ProfileId::from(1),
            zephium_core::tasks::SystemEvent::TaskDue {
                task: ResourceId::from(n),
            },
        );
    }
    assert!(slow.recv().await.is_none());
    assert!(slow.recv().await.is_none());
    assert_eq!(bus.lagged(), 1);
}

#[test]
fn disabled_tasks_hide_persisted_pages_and_reject_malformed_cursors() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    assert!(store.set_app_setting("tasks.enabled".into(), "false".into()));
    let call = ResourceCall::ListTasks {
        query: TaskQuery {
            view: TaskView::Today,
            today: today(),
            area: None,
            project: None,
            search: String::new(),
            after: None,
            limit: 100,
        },
    };
    let (send, reply) = std::sync::mpsc::channel();
    sys.resource_call(call, &[], Box::new(move |r| send.send(r).unwrap()));
    assert!(
        matches!(reply.recv().unwrap(),ResourceResponse::TaskPage(p) if p.sections.is_empty() && p.next.is_none())
    );
    assert_eq!(sys.inbox_counts().unwrap(), Default::default());
    assert_eq!(
        sys.inbox_page(None, Some("x"), 100, &[]),
        Err(InboxErrorV1::Invalid)
    );
}

#[test]
fn frame_and_control_route_resource_mutations_through_task_admission() {
    let shell = include_str!("../shell/mod.rs");
    let control = include_str!("../shell/control_actions/tasks.rs");
    let desk = include_str!("../shell/control_actions/desk.rs");
    let flat = |source: &str| source.split_whitespace().collect::<String>();
    assert!(flat(shell).contains("sys.resource_call("));
    assert!(flat(control).contains(".admit_at_revision("));
    assert!(flat(desk).contains("self.command(intent)"));
    for source in [shell, control, desk] {
        assert!(!flat(source).contains("store.resource_call("));
    }
}
