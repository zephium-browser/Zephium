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

pub(super) fn fixture() -> (SharedStore, ProfileId) {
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
    assert_eq!(sys.durable_inbox_counts().unwrap(), Default::default());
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

#[test]
fn repeated_completion_rearms_once_and_replays_the_original_receipt() {
    use zephium_core::{
        ports::store::{TaskClock, TaskStoreCall as Q},
        tasks::{Repeat, RepeatFrom, RepeatUnit},
    };
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let reading = zephium_core::capture::parse(
        "Build",
        today(),
        now(),
        &zephium_core::capture::CaptureContext {
            area: Some(1.into()),
            ..Default::default()
        },
        &Default::default(),
    )
    .unwrap();
    let mut draft = tasks::capture_draft(&reading, &Default::default()).unwrap();
    let ResourceContent::Task {
        owner,
        repeat,
        due_date,
        ..
    } = &mut draft.content
    else {
        unreachable!()
    };
    *owner = TaskOwner::Agent;
    *due_date = Some(today().to_string());
    *repeat = Some(Repeat {
        every: 1,
        from: RepeatFrom::Due,
        unit: RepeatUnit::Day,
        weekdays: 0,
        month_day: None,
        until: None,
    });
    let cmd = |intent| ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent,
    };
    let admit = |command| sys.admit(command, tasks::Authority::person(), &[]);
    let ResourceResponse::Applied { record, .. } =
        admit(cmd(ResourceIntent::Create { draft })).unwrap()
    else {
        panic!("created")
    };
    let original = cmd(ResourceIntent::CompleteTask {
        id: record.id.clone(),
        expect_revision: Some(record.revision),
    });
    let ResourceResponse::Applied { record: done, .. } = admit(original.clone()).unwrap() else {
        panic!("rolled")
    };
    let date = today().add_days(1).unwrap();
    assert!(
        matches!(done.draft.content,ResourceContent::Task{status:TaskState::Ready,ref due_date,..} if due_date.as_deref()==Some(&date.to_string()))
    );
    let at = reminders::local_instant(date, "00:00").unwrap();
    assert!(
        matches!(sys.task_store(Q::Earliest(TaskClock::Pickup)),Ok(Reply::Earliest(Some(a))) if a==at)
    );
    assert!(
        matches!(admit(original.clone()).unwrap(),ResourceResponse::Applied{applied_revision,..} if applied_revision==done.revision)
    );
    let task = ResourceId::parse(&record.id).unwrap();
    let claim = ResourceId::generate();
    assert!(matches!(
        sys.task_store(Q::ClaimPickup { now: at - 1, claim }),
        Ok(Reply::Due(None))
    ));
    assert!(
        matches!(sys.task_store(Q::ClaimPickup{now:at,claim}),Ok(Reply::Due(Some(p))) if p.task==task)
    );
    assert!(matches!(
        sys.task_store(Q::ClaimPickup { now: at, claim }),
        Ok(Reply::Due(None))
    ));
    assert!(matches!(
        sys.task_store(Q::RetryPickup {
            task,
            claim: ResourceId::generate(),
            at
        }),
        Err(ResourceError::Conflict)
    ));
    assert!(matches!(
        sys.task_store(Q::RetryPickup {
            task,
            claim,
            at: at + 30_000
        }),
        Ok(Reply::Applied)
    ));
    sys.task_store(Q::DisarmPickups).unwrap();
    assert!(matches!(
        sys.task_store(Q::Earliest(TaskClock::Pickup)),
        Ok(Reply::Earliest(None))
    ));
    let mut reused = original;
    reused.intent = ResourceIntent::StopAgent { task: record.id };
    assert_eq!(admit(reused).unwrap_err(), ResourceError::Conflict);
}

#[test]
fn rejected_inbox_effect_rolls_back_task_activity_and_receipt() {
    use zephium_core::{
        ports::store::{TaskCommit, TaskStoreCall as Q},
        tasks::reducer::{TaskChange, TaskEffect},
    };
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let cmd = ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent: ResourceIntent::CaptureTask {
            text: "Build #Home".into(),
            today: today(),
            now: now(),
            context: Default::default(),
        },
    };
    let ResourceResponse::Applied { record, .. } = sys
        .admit(
            cmd,
            tasks::Authority::person(),
            &[(1.into(), "Home".into())],
        )
        .unwrap()
    else {
        panic!("capture")
    };
    let text = "finished".to_owned();
    let task = ResourceId::parse(&record.id).unwrap();
    let cmd = ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent: ResourceIntent::Comment {
            task: record.id.clone(),
            text: text.clone(),
        },
    };
    let mut outcome = sys
        .reduce(
            task,
            record.draft,
            TaskChange::Comment {
                text,
                on_github: false,
            },
            tasks::Authority::person(),
            true,
        )
        .unwrap();
    outcome
        .effects
        .push(TaskEffect::CreateInbox(Box::new(InboxDraft {
            kind: InboxKind::Result,
            source: InboxSource::System,
            task: Some(task),
            title: String::new(),
            area: None,
            area_name: None,
            task_title: None,
            reason: None,
            detail: String::new(),
            untrusted: false,
            danger: false,
            options: vec![],
            recommendation: None,
            group: None,
            created_at: now(),
            expires_at: None,
        })));
    let before = sys.detail(&record.id).unwrap().activity.entries;
    let result = sys.commit(TaskCommit {
        command: Some(cmd.clone()),
        writes: vec![tasks::task_write(Some(record.revision.clone()), outcome)],
        claim: None,
        answer: None,
    });
    assert_eq!(result.unwrap_err(), ResourceError::Invalid);
    assert_eq!(sys.record(&record.id).unwrap().revision, record.revision);
    assert_eq!(sys.detail(&record.id).unwrap().activity.entries, before);
    assert!(matches!(
        sys.task_store(Q::Receipt(Box::new(cmd))),
        Ok(Reply::Applied)
    ));
}

#[test]
fn reminder_wake_settles_before_delivery_and_advances_missed_repeats() {
    use zephium_core::{
        ports::store::{TaskClock, TaskStoreCall as Q},
        tasks::{Reminder, Repeat, RepeatFrom, RepeatUnit},
    };
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let date = today().add_days(1).unwrap();
    let reading = zephium_core::capture::parse(
        "Check",
        today(),
        now(),
        &zephium_core::capture::CaptureContext {
            area: Some(1.into()),
            ..Default::default()
        },
        &Default::default(),
    )
    .unwrap();
    let mut draft = tasks::capture_draft(&reading, &Default::default()).unwrap();
    let ResourceContent::Task {
        due_date,
        due_time,
        repeat,
        reminders,
        ..
    } = &mut draft.content
    else {
        unreachable!()
    };
    *due_date = Some(date.to_string());
    *due_time = Some("09:00".into());
    *repeat = Some(Repeat {
        every: 1,
        unit: RepeatUnit::Day,
        from: RepeatFrom::Due,
        until: None,
        weekdays: 0,
        month_day: None,
    });
    reminders.push(Reminder::BeforeDue { minutes: 0 });
    let cmd = ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent: ResourceIntent::Create { draft },
    };
    let ResourceResponse::Applied { record, .. } =
        sys.admit(cmd, tasks::Authority::person(), &[]).unwrap()
    else {
        unreachable!()
    };
    let at = reminders::local_instant(date, "09:00").unwrap();
    let fired = AtomicUsize::new(0);
    let notify = |p, id: ResourceId, _: &str| {
        assert_eq!(p, profile);
        assert_eq!(id.to_string(), record.id);
        fired.fetch_add(1, Ordering::Relaxed);
    };
    let wake = at + 43_200_000;
    for t in [at - 1, wake, wake] {
        sys.deliver_reminder_at(t, &notify).unwrap();
    }
    assert_eq!(fired.load(Ordering::Relaxed), 1);
    let tomorrow = reminders::local_instant(date.add_days(1).unwrap(), "09:00").unwrap();
    assert!(
        matches!(sys.task_store(Q::Earliest(TaskClock::Reminder)),Ok(Reply::Earliest(Some(t))) if t==tomorrow)
    );
    sys.deliver_reminder_at(tomorrow + 43_200_001, &notify)
        .unwrap();
    assert_eq!(fired.load(Ordering::Relaxed), 1);
    assert!(
        matches!(sys.task_store(Q::Earliest(TaskClock::Reminder)),Ok(Reply::Earliest(Some(t))) if t>tomorrow)
    );
}

#[test]
fn pickup_failures_settle_as_decisions_and_busy_retries_are_bounded() {
    use zephium_core::ports::store::{TaskClock, TaskStoreCall as Q};
    for refusal in [
        Refusal::NeedsTrust,
        Refusal::Provider,
        Refusal::Unavailable,
        Refusal::Invalid,
        Refusal::Full,
        Refusal::Busy,
    ] {
        let (store, profile) = fixture();
        let sys = ProfileSystem {
            store: &store,
            profile,
        };
        let task = create_agent_task(&sys);
        let area = sys.area(1.into()).unwrap();
        sys.update_area(
            area.space,
            area.revision,
            vec![zephium_core::areas::AreaField::DefaultAgent(Some(
                TaskAgent {
                    provider: AgentProviderKind::Codex,
                    acp_agent: None,
                    folder: None,
                    model: None,
                },
            ))],
        )
        .unwrap();
        let start = ResourceCommand {
            version: 1,
            request_id: ResourceId::generate().to_string(),
            intent: ResourceIntent::StartAgent {
                task: task.to_string(),
            },
        };
        assert!(matches!(
            sys.admit(start.clone(), tasks::Authority::person(), &[]),
            Ok(ResourceResponse::Deferred { .. })
        ));
        let mut at = now();
        let retries = if matches!(refusal, Refusal::Full | Refusal::Busy) {
            10
        } else {
            0
        };
        for count in 0..=retries {
            let claim = ResourceId::generate();
            let Reply::Due(Some(p)) = sys.task_store(Q::ClaimPickup { now: at, claim }).unwrap()
            else {
                panic!("armed")
            };
            assert_eq!((p.task, p.retries), (task, count));
            sys.settle_pickup(&p, claim, Err(refusal.clone())).unwrap();
            if count < retries {
                let Reply::Earliest(Some(t)) =
                    sys.task_store(Q::Earliest(TaskClock::Pickup)).unwrap()
                else {
                    panic!("retry")
                };
                assert!(t >= now() - 1000 + 30_000);
                at = t;
                assert_eq!(sys.durable_inbox_counts().unwrap().needs_you, 0);
            }
        }
        assert!(matches!(
            sys.task_store(Q::Earliest(TaskClock::Pickup)),
            Ok(Reply::Earliest(None))
        ));
        assert_eq!(sys.durable_inbox_counts().unwrap().needs_you, 1);
        let row = sys.detail(&task.to_string()).unwrap().row;
        assert_eq!(
            row.status,
            if refusal == Refusal::NeedsTrust {
                TaskState::NeedsYou
            } else {
                TaskState::Waiting
            }
        );
        assert!(row.next_action.is_some());
        assert!(
            matches!(sys.task_store(Q::TakeSettlements), Ok(Reply::Settlements(ops)) if ops == [(start.request_id.clone(),false)])
        );
        assert!(
            matches!(sys.task_store(Q::TakeSettlements), Ok(Reply::Settlements(ops)) if ops.is_empty())
        );
        assert_eq!(
            sys.admit(start, tasks::Authority::person(), &[])
                .unwrap_err(),
            ResourceError::Unavailable
        );
    }
}

fn create_agent_task(sys: &ProfileSystem<'_>) -> ResourceId {
    let reading = zephium_core::capture::parse(
        "Build",
        today(),
        now(),
        &zephium_core::capture::CaptureContext {
            area: Some(1.into()),
            ..Default::default()
        },
        &Default::default(),
    )
    .unwrap();
    let mut draft = tasks::capture_draft(&reading, &Default::default()).unwrap();
    let ResourceContent::Task { owner, .. } = &mut draft.content else {
        panic!("task")
    };
    *owner = TaskOwner::Agent;
    let cmd = ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent: ResourceIntent::Create { draft },
    };
    let ResourceResponse::Applied { record, .. } =
        sys.admit(cmd, tasks::Authority::person(), &[]).unwrap()
    else {
        unreachable!()
    };
    ResourceId::parse(&record.id).unwrap()
}

#[test]
fn recovery_never_restarts_an_interrupted_task_and_live_asks_fold_across_its_sessions() {
    use zephium_core::ports::store::{TaskClock, TaskStoreCall as Q};
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let task = create_agent_task(&sys);
    let claim = ResourceId::generate();
    let Reply::Due(Some(p)) = sys
        .task_store(Q::ClaimPickup { now: now(), claim })
        .unwrap()
    else {
        unreachable!()
    };
    sys.settle_pickup(&p, claim, Ok(ResourceId::generate().to_string()))
        .unwrap();
    let mut prior = Default::default();
    let mut state = HomeState::default();
    sys.fold_home(task, &state, None, None, &mut prior, true)
        .unwrap();
    assert_eq!(
        sys.detail(&task.to_string()).unwrap().row.status,
        TaskState::NeedsYou
    );
    assert_eq!(sys.durable_inbox_counts().unwrap().needs_you, 1);
    assert!(
        matches!(sys.task_store(Q::Recover{after:String::new()}),Ok(Reply::Recover(r)) if r.is_empty())
    );
    assert!(matches!(
        sys.task_store(Q::Earliest(TaskClock::Pickup)),
        Ok(Reply::Earliest(None))
    ));
    let scope = crate::ImportDestination {
        profile,
        space: 1.into(),
    };
    state.sessions = vec![
        (
            scope,
            "one".into(),
            State::Working {
                turn: zephium_agents::TurnId("one".into()),
            },
        ),
        (scope, "two".into(), State::NeedsYou { turn: None }),
    ];
    state.ask = Some("Use these files?".into());
    sys.fold_home(task, &state, None, None, &mut prior, false)
        .unwrap();
    let before = sys.record(&task.to_string()).unwrap().revision;
    sys.fold_home(task, &state, None, None, &mut prior, false)
        .unwrap();
    assert_eq!(sys.record(&task.to_string()).unwrap().revision, before);
    state.sessions.pop();
    state.ask = None;
    sys.fold_home(task, &state, None, None, &mut prior, false)
        .unwrap();
    assert_eq!(
        sys.detail(&task.to_string()).unwrap().row.status,
        TaskState::Running
    );
    let session = ResourceId::generate().to_string();
    state.sessions = vec![(scope, session.clone(), State::Ready { awake: true })];
    state.finished.push(FinishedTurn {
        session,
        turn: zephium_agents::TurnId("last".into()),
        provider: AgentLabel {
            kind: AgentProviderKind::Codex,
            label: "Codex".into(),
            acp_agent: None,
        },
        summary: "Finished".into(),
        files: 0,
        make_tasks: false,
        prs: vec![],
        at: None,
    });
    sys.fold_home(task, &state, None, None, &mut prior, false)
        .unwrap();
    let revision = sys.record(&task.to_string()).unwrap().revision;
    sys.fold_home(task, &state, None, None, &mut prior, false)
        .unwrap();
    assert_eq!(sys.record(&task.to_string()).unwrap().revision, revision);
    assert_eq!(sys.durable_inbox_counts().unwrap().results, 1);
}

#[test]
fn actor_rechecks_area_allowance_after_admission() {
    use crate::control::Confirmation;
    use zephium_control::{
        catalog::{types::Profile, Name},
        ports::{Caller, ClientKind, Target},
        wire::Error,
    };
    use zephium_core::areas::{Allowance, AreaField, AreaRules};
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let area = 1.into();
    sys.adopt(vec![area]).unwrap();
    let ResourceResponse::Applied { record, .. } = sys
        .admit(
            ResourceCommand {
                version: 1,
                request_id: ResourceId::generate().to_string(),
                intent: ResourceIntent::CaptureTask {
                    text: "Review #Home".into(),
                    today: today(),
                    now: now(),
                    context: Default::default(),
                },
            },
            tasks::Authority::person(),
            &[(area, "Home".into())],
        )
        .unwrap()
    else {
        panic!("task")
    };
    let caller = Caller {
        client: ResourceId::generate().to_string(),
        label: "Agent".into(),
        kind: ClientKind::Session,
        profile: Profile {
            id: profile.to_string(),
            name: "Personal".into(),
        },
        scopes: serde_json::from_value(serde_json::json!([
            format!("act@task:{}", record.id),
            format!("tabs.write@task:{}", record.id)
        ]))
        .unwrap(),
        task: Some(record.id.clone()),
        space: Some(area.to_string()),
        session: Some(ResourceId::generate().to_string()),
        permission_tool: false,
    };
    let target = Target {
        task: caller.task.clone(),
        space: caller.space.clone(),
        ..Default::default()
    };
    let action = Name::TabsClose
        .parse(serde_json::json!({"tab":ResourceId::generate()}))
        .unwrap();
    let rules = AreaRules {
        allow: [Allowance::ClosePages].into(),
        ..Default::default()
    };
    let allowed = sys
        .update_area(
            area,
            sys.area(area).unwrap().revision,
            vec![AreaField::Rules(rules)],
        )
        .unwrap();
    assert!(Confirmation::AreaRule
        .recheck(&sys, &caller, &action, &target)
        .is_ok());
    sys.update_area(
        area,
        allowed.revision,
        vec![AreaField::Rules(Default::default())],
    )
    .unwrap();
    assert_eq!(
        Confirmation::AreaRule.recheck(&sys, &caller, &action, &target),
        Err(Error::ConfirmDeclined)
    );
    assert!(Confirmation::Standard
        .recheck(&sys, &caller, &action, &target)
        .is_ok());
}

#[test]
fn page_capture_commits_the_github_link_once_with_the_task() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let url = "https://github.com/owner/repo/pull/12";
    let command = ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent: ResourceIntent::CaptureTask {
            text: "Review change".into(),
            today: today(),
            now: now(),
            context: zephium_core::capture::CaptureContext {
                page: Some(TaskContext {
                    url: url.into(),
                    title: "Review".into(),
                }),
                selection: Some("Selected text".into()),
                ..Default::default()
            },
        },
    };
    let run = || {
        sys.admit(command.clone(), tasks::Authority::person(), &[])
            .unwrap()
    };
    let reply = run();
    let ResourceResponse::Applied { record: replay, .. } = run() else {
        panic!("capture replay")
    };
    let ResourceResponse::Applied { record, .. } = reply else {
        panic!("capture")
    };
    assert_eq!(record.id, replay.id);
    let detail = sys.detail(&record.id).unwrap();
    assert_eq!(detail.github.len(), 1);
    assert_eq!(detail.links.len(), 1);
    assert_eq!(detail.links[0].kind, LinkKind::Github);
    assert_eq!(detail.links[0].target, url);
}

#[test]
fn github_update_answers_commit_the_task_link_and_close_together() {
    let (store, profile) = fixture();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let update = |url: &str, effect| {
        let draft = InboxDraft {
            kind: InboxKind::Update,
            reason: None,
            source: InboxSource::GitHub {
                repo: "org/repo".into(),
                author: None,
            },
            area: Some(1.into()),
            area_name: None,
            task: None,
            task_title: None,
            title: "Review the change".into(),
            detail: url.into(),
            untrusted: true,
            danger: false,
            options: vec![inbox::option(
                "answer",
                OptionLabel::MakeTask,
                Tone::Neutral,
                AnswerClass::Neutral,
                effect,
            )],
            recommendation: None,
            group: None,
            created_at: 1,
            expires_at: None,
        };
        let Reply::InboxItem(item) = sys
            .system(Call::CreateInbox {
                draft: Box::new(draft),
                dedupe: None,
            })
            .unwrap()
        else {
            panic!("update")
        };
        let InboxId::Durable(id) = item.id else {
            panic!("durable")
        };
        id
    };
    let make = InboxEffect::MakeTaskFromUpdate;
    let url = "https://github.com/org/repo/pull/1";
    let id = update(url, make.clone());
    assert_eq!(
        sys.durable_answer(id, "2", "answer", false),
        Err(InboxErrorV1::Stale)
    );
    sys.durable_answer(id, "1", "answer", false).unwrap();
    assert!(sys.durable_answer(id, "1", "answer", false).is_err());
    let ResourceResponse::TaskPage(page) = sys
        .resource(ResourceCall::ListTasks {
            query: TaskQuery {
                view: TaskView::Area,
                today: today(),
                area: Some(1.into()),
                project: None,
                search: String::new(),
                after: None,
                limit: 100,
            },
        })
        .unwrap()
    else {
        panic!("page")
    };
    let rows = page
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    let task = rows[0].id;
    let detail = || sys.detail(&task.to_string()).unwrap();
    assert_eq!(detail().links[0].target, url);
    assert_eq!(rows[0].title, "Review the change");
    assert!(matches!(
        sys.record(&task.to_string()).unwrap().draft.content,
        ResourceContent::Task {
            origin: TaskOrigin::GitHub,
            ..
        }
    ));
    let linked = update(
        "https://github.com/org/repo/issues/2",
        InboxEffect::LinkUpdateTo { task },
    );
    sys.durable_answer(linked, "1", "answer", false).unwrap();
    let picked = update("https://github.com/org/repo/issues/3", make.clone());
    assert!(sys.link_update_to(picked, "1", 999.into()).is_err());
    sys.link_update_to(picked, "1", task).unwrap();
    assert_eq!(detail().github.len(), 3);
    let revision = detail().row.revision;
    let duplicate = update(url, make.clone());
    assert!(sys.durable_answer(duplicate, "1", "answer", false).is_err());
    assert_eq!(sys.durable_item(duplicate).unwrap().generation, "1");
    assert_eq!(detail().row.revision, revision);
    for url in ["file:///tmp/1", "https://github.com/other/repo/issues/1"] {
        let id = update(url, make.clone());
        assert_eq!(
            sys.durable_answer(id, "1", "answer", false),
            Err(InboxErrorV1::Invalid)
        );
        assert!(sys.durable_item(id).is_ok());
    }
    assert!(store.set_app_setting("tasks.enabled".into(), "false".into()));
    assert_eq!(
        sys.link_update_to(duplicate, "1", task),
        Err(InboxErrorV1::NotFound)
    );
}

#[test]
fn capture_home_names_match_persisted_project_and_saved_task() {
    let (store, profile) = fixture();
    let system = ProfileSystem {
        store: &store,
        profile,
    };
    let names = [(1.into(), "Home Office".to_owned())];
    let admit = |intent| {
        system.admit(
            ResourceCommand {
                version: 1,
                request_id: ResourceId::generate().to_string(),
                intent,
            },
            tasks::Authority::person(),
            &names,
        )
    };
    let project = |title: &str| {
        let ResourceResponse::ProjectApplied { project, .. } =
            admit(ResourceIntent::CreateProject {
                draft: zephium_core::projects::ProjectDraft {
                    area: 1.into(),
                    title: title.into(),
                    goal: String::new(),
                    state: Default::default(),
                    start: None,
                    target: None,
                    sort_key: None,
                },
            })
            .unwrap()
        else {
            panic!("project")
        };
        project.id
    };
    let id = project("Spring Release");
    project("Spring Cleaning");
    let literal = project("C++ Manual");
    let day = "2026-11-30".parse().unwrap();
    let parse = |text: &str| {
        system.capture_parse(
            &zephium_ipc::system::CaptureParseV1 {
                text: text.into(),
                today: day,
                now: "0".into(),
                context: Default::default(),
            },
            names.iter().cloned(),
            vec![],
        )
    };
    let input = "📦 Review #HOME +spring-r tomorrow";
    let start = std::time::Instant::now();
    let result = parse(input).unwrap();
    eprintln!(
        "profile capture parse including in-memory store reads: {:?}",
        start.elapsed()
    );
    assert_eq!(
        (result.area_name.as_deref(), result.project_name.as_deref()),
        (Some("Home Office"), Some("Spring Release"))
    );
    let reading = result.reading;
    assert_eq!(
        (reading.area, reading.project, reading.title.as_str()),
        (Some(1.into()), Some(id), "📦 Review")
    );
    let span = reading
        .spans
        .iter()
        .find(|s| s.kind == zephium_core::capture::SpanKind::Project)
        .unwrap();
    let units: Vec<_> = input.encode_utf16().collect();
    assert_eq!(
        String::from_utf16(&units[usize::from(span.start_utf16)..usize::from(span.end_utf16)])
            .unwrap(),
        "+spring-r"
    );
    let ResourceResponse::Applied { record, .. } = admit(ResourceIntent::CaptureTask {
        text: input.into(),
        today: day,
        now: 0,
        context: Default::default(),
    })
    .unwrap() else {
        panic!("task")
    };
    assert!(
        matches!(record.draft.content, ResourceContent::Task { area:Some(area),project:Some(p),..} if area==1.into() && p==id)
    );
    for text in ["Review +missing #unknown", "Review +\"Spring Release"] {
        assert_eq!(parse(text).unwrap().reading.title, text);
    }
    assert_eq!(
        parse("Read +\"C++ Man\"").unwrap().reading.project,
        Some(literal)
    );
    let punctuation = parse("Review +spring-r, then ship @codex").unwrap().reading;
    assert_eq!(punctuation.title, "Review, then ship");
    assert_eq!(punctuation.owner, TaskOwner::Agent);
    let schedule = parse("Review in +spring-r 2 days").unwrap().reading;
    assert_eq!(schedule.title, "Review");
    assert_eq!(schedule.date, day.add_days(2));
    assert!(schedule
        .spans
        .windows(2)
        .all(|p| p[0].end_utf16 <= p[1].start_utf16));
    let ambiguous = parse("Review +spr").unwrap();
    assert_eq!(ambiguous.reading.title, "Review +spr");
    assert_eq!(ambiguous.reading.ambiguities[0].candidates.len(), 2);
    assert_eq!(ambiguous.project_name, None);
    assert_eq!(parse(&"x".repeat(2001)), Err(ResourceError::Invalid));
}

#[test]
fn captured_task_trash_checks_creation_revision_and_replays_once() {
    let (store, profile) = fixture();
    let system = ProfileSystem {
        store: &store,
        profile,
    };
    let command = |intent| ResourceCommand {
        version: 1,
        request_id: ResourceId::generate().to_string(),
        intent,
    };
    let admit = |cmd| system.admit(cmd, tasks::Authority::person(), &[]);
    let ResourceResponse::Applied { record, .. } = admit(command(ResourceIntent::CaptureTask {
        text: "Review draft".into(),
        today: today(),
        now: 0,
        context: Default::default(),
    }))
    .unwrap() else {
        panic!("capture")
    };
    let trash = |revision| {
        command(ResourceIntent::Trash {
            id: record.id.clone(),
            expected_revision: revision,
        })
    };
    assert_eq!(
        admit(trash("42".into())).unwrap_err(),
        ResourceError::Conflict
    );
    let undo = trash(record.revision);
    let ResourceResponse::Applied {
        record: trashed,
        applied_revision,
        ..
    } = admit(undo.clone()).unwrap()
    else {
        panic!("trash")
    };
    assert!(trashed.trashed);
    let ResourceResponse::Applied {
        record: replay,
        applied_revision: revision,
        ..
    } = admit(undo).unwrap()
    else {
        panic!("replay")
    };
    assert_eq!((replay, revision), (trashed, applied_revision));
}
