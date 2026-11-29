use super::{reducer::*, *};
use crate::{
    areas::AreaRules,
    github,
    ids::{ResourceId, SpaceId},
    resources::{ResourceContent, ResourceDraft, TaskField},
};
use serde_json::json;
fn date(s: &str) -> Date {
    s.parse().unwrap()
}
fn agent() -> TaskAgent {
    TaskAgent {
        provider: AgentProviderKind::Codex,
        acp_agent: None,
        model: None,
        folder: None,
    }
}
fn task(status: TaskState, owner: TaskOwner) -> TaskSnapshot {
    TaskSnapshot {
        id: 1.into(),
        github: vec![github::parse("https://github.com/org/repo/issues/1").unwrap()],
        draft: ResourceDraft {
            title: "Ship".into(),
            pinned: false,
            related: vec![],
            content: ResourceContent::Task {
                details: TaskDetails::default(),
                description: "Notes".into(),
                completed: status.closed(),
                due_date: None,
                due_time: None,
                status,
                owner,
                origin: TaskOrigin::You,
                area: (status != TaskState::Inbox).then_some(SpaceId::from(2)),
                project: None,
                agent: (owner != TaskOwner::You).then(agent),
                next_action: None,
                repeat: None,
                reminders: vec![],
                context: None,
                sort_key: None,
                work: None,
            },
        },
    }
}
fn context(rules: &AreaRules) -> Context<'_> {
    Context {
        rules,
        now: 900,
        today: date("2026-12-02"),
        ai_enabled: true,
        tasks_enabled: true,
        private: false,
        bound: Some(BoundSession {
            session: "s",
            home: 1.into(),
            provider: AgentProviderKind::Codex,
        }),
        github_source: None,
        default_agent: None,
        local_instant: &|_, _| Some(1234),
    }
}
fn fields(set: Vec<TaskField>) -> TaskChange {
    TaskChange::Fields {
        set,
        expect: vec![],
    }
}
fn bound() -> Actor {
    Actor::AgentBound {
        session: "s".into(),
    }
}
fn status(o: &Outcome) -> TaskState {
    let ResourceContent::Task { status, .. } = o.next.draft.content else {
        panic!()
    };
    status
}
fn states() -> [TaskState; 7] {
    use TaskState::*;
    [Inbox, Ready, Running, Waiting, NeedsYou, Done, Cancelled]
}
#[test]
fn state_actor_transition_matrix() {
    use TaskState::*;
    let rules = AreaRules::default();
    for from in states() {
        let t = task(from, TaskOwner::Agent);
        let mut cx = context(&rules);
        cx.github_source = t.github.first();
        for to in states() {
            for actor in [
                Actor::You,
                Actor::Cli,
                Actor::McpGlobal,
                bound(),
                Actor::Coordinator,
                Actor::GitHub {
                    login: "mira".into(),
                },
            ] {
                let remote = matches!(actor, Actor::GitHub { .. });
                let person = matches!(actor, Actor::You | Actor::Cli | Actor::McpGlobal);
                let expected = if matches!(to, Running | NeedsYou) && actor != Actor::Coordinator {
                    Err(TaskRefusal::SetByZephium)
                } else if (actor == bound() && matches!(to, Inbox | Cancelled))
                    || (remote && !matches!(to, Done | Cancelled | Ready))
                {
                    Err(TaskRefusal::NotYourTask)
                } else if from == Inbox && to != Inbox {
                    Err(TaskRefusal::NeedsArea)
                } else if remote && matches!(from, Running | NeedsYou) {
                    Ok(from)
                } else {
                    Ok(to)
                };
                let out = apply(
                    &t,
                    fields(vec![TaskField::Status { value: to }]),
                    actor.clone(),
                    &cx,
                );
                assert_eq!(
                    out.as_ref().map(status).map_err(|e| *e),
                    expected,
                    "{from:?} → {to:?} by {actor:?}"
                );
                if let Ok(out) = out {
                    if person
                        && matches!(from, Running | NeedsYou)
                        && matches!(to, Ready | Waiting | Done | Cancelled)
                    {
                        assert!(out.deferred());
                        assert_eq!(out.effects.first(), Some(&TaskEffect::StopSessions))
                    }
                    if remote && matches!(from, Running | NeedsYou) {
                        assert!(out
                            .effects
                            .iter()
                            .any(|e| matches!(e, TaskEffect::CreateInbox(_))));
                    }
                }
            }
        }
    }
}
#[test]
fn private_scope_preconditions_and_agent_refusals() {
    let t = task(TaskState::Running, TaskOwner::Agent);
    let rules = AreaRules::default();
    let mut cx = context(&rules);
    for f in [
        TaskField::Owner {
            owner: TaskOwner::Both,
            agent: None,
        },
        TaskField::Home {
            area: Some(2.into()),
            project: None,
        },
        TaskField::Description {
            value: "Replaced".into(),
        },
        TaskField::Title {
            value: "New".into(),
        },
        TaskField::Priority {
            value: TaskPriority::Urgent,
        },
    ] {
        assert_eq!(
            apply(&t, fields(vec![f]), bound(), &cx).unwrap_err(),
            TaskRefusal::NotYourTask
        )
    }
    assert!(apply(
        &t,
        fields(vec![TaskField::Description {
            value: "Notes\nMore".into()
        }]),
        bound(),
        &cx
    )
    .is_ok());
    assert_eq!(
        apply(
            &t,
            fields(vec![TaskField::Description {
                value: "Notes".repeat(4000)
            }]),
            bound(),
            &cx
        )
        .unwrap_err(),
        TaskRefusal::Invalid
    );
    assert_eq!(
        apply(
            &t,
            TaskChange::Complete,
            Actor::GitHub { login: "m".into() },
            &cx
        )
        .unwrap_err(),
        TaskRefusal::NotYourTask
    );
    cx.bound.as_mut().unwrap().home = 9.into();
    assert_eq!(
        apply(&t, TaskChange::Complete, bound(), &cx).unwrap_err(),
        TaskRefusal::NotYourTask
    );
    let change = TaskChange::Fields {
        set: vec![TaskField::Title {
            value: "Renamed".into(),
        }],
        expect: vec![TaskField::Title {
            value: "Old".into(),
        }],
    };
    assert_eq!(
        apply(&t, change, Actor::You, &cx).unwrap_err(),
        TaskRefusal::Conflict
    );
    cx.tasks_enabled = false;
    assert_eq!(
        apply(&t, TaskChange::Complete, Actor::You, &cx).unwrap_err(),
        TaskRefusal::TasksOff
    );
    cx.private = true;
    assert_eq!(
        apply(&t, TaskChange::Complete, Actor::You, &cx).unwrap_err(),
        TaskRefusal::Private
    )
}
#[test]
fn home_agent_and_field_invariants() {
    let t = task(TaskState::Inbox, TaskOwner::You);
    let rules = AreaRules::default();
    let cx = context(&rules);
    let out = apply(
        &t,
        fields(vec![TaskField::Home {
            area: Some(2.into()),
            project: Some(3.into()),
        }]),
        Actor::You,
        &cx,
    )
    .unwrap();
    assert_eq!(status(&out), TaskState::Ready);
    assert_eq!(
        apply(
            &out.next,
            fields(vec![TaskField::Status {
                value: TaskState::Inbox
            }]),
            Actor::You,
            &cx
        )
        .unwrap_err(),
        TaskRefusal::NeedsArea
    );
    for f in [
        TaskField::Next {
            text: Some("a\nb".into()),
        },
        TaskField::Next {
            text: Some("a".repeat(281)),
        },
        TaskField::Owner {
            owner: TaskOwner::You,
            agent: Some(agent()),
        },
        TaskField::Reminders {
            value: vec![
                Reminder::At {
                    date: cx.today,
                    time: "09:00".into()
                };
                4
            ],
        },
        TaskField::Reminders {
            value: vec![Reminder::BeforeDue { minutes: 0 }],
        },
        TaskField::Owner {
            owner: TaskOwner::Agent,
            agent: Some(TaskAgent {
                acp_agent: Some("other".into()),
                ..agent()
            }),
        },
    ] {
        assert_eq!(
            apply(&t, fields(vec![f]), Actor::You, &cx).unwrap_err(),
            TaskRefusal::Invalid
        )
    }
    assert!(Reminder::BeforeDue { minutes: 10080 }.validate(Some("09:00")));
    assert!(!Reminder::BeforeDue { minutes: 10081 }.validate(Some("09:00")));
    assert!(!Reminder::At {
        date: cx.today,
        time: "24:00".into()
    }
    .validate(None));
}
fn rule(unit: RepeatUnit) -> Repeat {
    Repeat {
        every: 1,
        unit,
        weekdays: 0,
        month_day: None,
        from: RepeatFrom::Due,
        until: None,
    }
}
#[test]
fn recurrence_calendar_and_bounds() {
    let mut r = rule(RepeatUnit::Month);
    r.month_day = Some(31);
    assert_eq!(
        r.next_after(date("2028-01-31"), date("2028-02-28")),
        Some(date("2028-02-29"))
    );
    assert_eq!(
        r.next_after(date("2027-02-28"), date("2027-02-28")),
        Some(date("2027-03-31"))
    );
    let mut r = rule(RepeatUnit::Week);
    r.every = 2;
    r.weekdays = 5;
    let due = date("2026-11-30");
    assert_eq!(r.next_after(due, due), Some(date("2026-12-02")));
    r.until = Some(date("2026-12-14"));
    assert_eq!(r.next_after(due, date("2026-12-12")), r.until);
    assert_eq!(r.next_after(due, r.until.unwrap()), None);
    let mut r = rule(RepeatUnit::Day);
    r.every = 5;
    r.from = RepeatFrom::Completion;
    assert_eq!(
        r.next_after(due, date("2026-12-02")),
        Some(date("2026-12-07"))
    );
    for every in [0, 366] {
        r.every = every;
        assert_eq!(r.next_after(due, due), None)
    }
    for year in [1, 4, 99, 100, 400, 1900, 2000, 2028, 9999] {
        for month in 1..=12 {
            let d = Date::new(year, month, 1).unwrap();
            assert_eq!(d.add_days(0), Some(d));
            assert_eq!(d.add_days(1).unwrap().add_days(-1), Some(d))
        }
    }
    assert!(date("0001-01-01").add_days(-1).is_none());
    assert!(date("9999-12-31").add_days(1).is_none());
}
#[test]
fn repeating_completion_review_and_pickup_edges() {
    let mut t = task(TaskState::Ready, TaskOwner::Agent);
    let ResourceContent::Task {
        due_date,
        repeat,
        details,
        ..
    } = &mut t.draft.content
    else {
        panic!()
    };
    *due_date = Some("2026-11-30".into());
    *repeat = Some(rule(RepeatUnit::Week));
    details.steps.push(TaskStep {
        id: "step-0000000000001".into(),
        title: "Review".into(),
        completed: true,
    });
    let mut rules = AreaRules::default();
    let cx = context(&rules);
    let out = apply(&t, TaskChange::Complete, bound(), &cx).unwrap();
    let ResourceContent::Task {
        due_date, details, ..
    } = &out.next.draft.content
    else {
        panic!()
    };
    assert_eq!(due_date.as_deref(), Some("2026-12-07"));
    assert!(!details.steps[0].completed);
    assert!(out.effects.contains(&TaskEffect::ArmPickup { at: 1234 }));
    assert!(out.effects.contains(&TaskEffect::ScheduleReminders));
    assert!(out
        .activity
        .iter()
        .any(|a| matches!(a.kind, ActivityKind::CompletedOccurrence { .. })));
    let changed = apply(
        &t,
        fields(vec![TaskField::Next {
            text: Some("Check".into()),
        }]),
        bound(),
        &cx,
    )
    .unwrap();
    assert!(!changed
        .effects
        .iter()
        .any(|e| matches!(e, TaskEffect::ArmPickup { .. })));
    rules.review_finished = true;
    let out = apply(&t, TaskChange::Complete, bound(), &context(&rules)).unwrap();
    assert_eq!(status(&out), TaskState::NeedsYou);
    assert!(out
        .effects
        .iter()
        .any(|e| matches!(e,TaskEffect::CreateInbox(d) if d.durable())));
    let mut cx = context(&rules);
    cx.ai_enabled = false;
    assert_eq!(
        apply(&t, TaskChange::StartAgent, Actor::You, &cx).unwrap_err(),
        TaskRefusal::AgentsOff
    );
    for (enabled, start_on_ready, owner, state, arms) in [
        (true, true, TaskOwner::Agent, TaskState::Ready, true),
        (true, false, TaskOwner::Agent, TaskState::Ready, false),
        (true, true, TaskOwner::Both, TaskState::Ready, false),
        (true, true, TaskOwner::Agent, TaskState::Waiting, false),
    ] {
        rules.start_on_ready = start_on_ready;
        let mut cx = context(&rules);
        cx.ai_enabled = enabled;
        let out = apply(&task(state, owner), TaskChange::Created, Actor::You, &cx).unwrap();
        assert_eq!(
            out.effects.contains(&TaskEffect::ArmPickup { at: 900 }),
            arms
        );
    }
    let out = apply(
        &task(TaskState::Running, TaskOwner::Agent),
        TaskChange::StopAgent,
        Actor::You,
        &context(&rules),
    )
    .unwrap();
    assert!(out.effects.contains(&TaskEffect::Disarm));
    assert!(out.deferred());
}
#[test]
fn legacy_serde_and_query_bounds() {
    for (old, expected) in [
        ("open", TaskState::Ready),
        ("active", TaskState::Ready),
        ("blocked", TaskState::Waiting),
    ] {
        let mut raw = json!({"kind":"task","description":"","completed":false,"due_date":null,"status":old,"assignee":"user","origin":"agent"});
        let content: ResourceContent = serde_json::from_value(raw.clone()).unwrap();
        assert!(
            matches!(content,ResourceContent::Task{status,owner:TaskOwner::You,origin:TaskOrigin::Agent{session:None},..} if status==expected)
        );
        raw["unrecognized"] = json!(true);
        assert!(serde_json::from_value::<ResourceContent>(raw).is_err());
    }
    let q = TaskQuery {
        view: TaskView::Upcoming { days: 31 },
        today: date("2026-12-02"),
        area: None,
        project: None,
        search: "é".repeat(100),
        after: None,
        limit: 100,
    };
    assert!(q.validate());
    assert!(!TaskQuery {
        limit: 101,
        ..q.clone()
    }
    .validate());
    assert!(!TaskQuery {
        view: TaskView::Project,
        ..q.clone()
    }
    .validate());
    assert!(!TaskQuery {
        view: TaskView::Upcoming { days: 0 },
        ..q
    }
    .validate());
    assert!(serde_json::from_str::<ResourceId>("\"bad\"").is_err());
}

#[test]
fn promoting_a_step_creates_a_related_task_and_removes_only_that_step() {
    let mut t = task(TaskState::Ready, TaskOwner::You);
    let ResourceContent::Task {
        details, project, ..
    } = &mut t.draft.content
    else {
        panic!()
    };
    *project = Some(3.into());
    details.steps.push(TaskStep {
        id: "step-0000000000001".into(),
        title: "Review sources".into(),
        completed: true,
    });
    let change = TaskChange::PromoteStep {
        step: details.steps[0].id.clone(),
    };
    let rules = AreaRules::default();
    let cx = context(&rules);
    assert_eq!(
        apply(&t, change.clone(), bound(), &cx).unwrap_err(),
        TaskRefusal::NotYourTask
    );
    let out = apply(&t, change.clone(), Actor::You, &cx).unwrap();
    assert_eq!(
        apply(&out.next, change, Actor::You, &cx).unwrap_err(),
        TaskRefusal::NotFound
    );
    let TaskEffect::CreateSubtask(child) = &out.effects[0] else {
        panic!()
    };
    assert!(child.validate());
    assert_eq!(child.related, [t.id.to_string()]);
    assert!(
        matches!(child.content,ResourceContent::Task{area:Some(a),project:Some(p),status:TaskState::Ready,..} if a==2.into()&&p==3.into())
    );
}

#[test]
fn revisions_and_timestamps_round_trip_without_javascript_rounding() {
    let mut area = crate::areas::AreaSettings::new(1.into());
    area.revision = 9_007_199_254_740_993;
    let mut raw = serde_json::to_value(&area).unwrap();
    assert_eq!(raw["revision"], "9007199254740993");
    assert_eq!(
        serde_json::from_value::<crate::areas::AreaSettings>(raw.clone()).unwrap(),
        area
    );
    raw["revision"] = json!("01");
    assert!(serde_json::from_value::<crate::areas::AreaSettings>(raw).is_err());
    let entry = ActivityEntry {
        at: i64::MIN,
        actor: ActivityActor::System,
        kind: ActivityKind::Stopped,
    };
    let raw = serde_json::to_value(&entry).unwrap();
    assert_eq!(raw["at"], i64::MIN.to_string());
    assert_eq!(serde_json::from_value::<ActivityEntry>(raw).unwrap(), entry);
}
