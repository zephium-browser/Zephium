use super::*;
use crate::inbox::InboxReason;
use crate::{
    areas::AreaRules,
    github::{GithubField, GithubItem, GithubKind},
    ids::ResourceId,
    inbox::{
        AnswerClass, InboxDraft, InboxEffect, InboxKind, InboxOption, InboxSource, OptionLabel,
        Recommendation, RecommendedBy, Tone,
    },
    resources::{ResourceContent, ResourceDraft, TaskField},
};
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TaskRefusal {
    Invalid,
    NotFound,
    Conflict,
    SetByZephium,
    NeedsArea,
    NeedsAgent,
    AgentsOff,
    TasksOff,
    Private,
    Capacity,
    NotYourTask,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Actor {
    You,
    Cli,
    McpGlobal,
    AgentBound {
        session: String,
    },
    Coordinator,
    #[serde(rename = "github")]
    GitHub {
        login: String,
    },
}
impl Actor {
    fn person(&self) -> bool {
        matches!(self, Self::You | Self::Cli | Self::McpGlobal)
    }
}
pub struct BoundSession<'a> {
    pub session: &'a str,
    pub home: ResourceId,
    pub provider: AgentProviderKind,
}
pub struct Context<'a> {
    pub now: Timestamp,
    pub today: Date,
    pub rules: &'a AreaRules,
    pub ai_enabled: bool,
    pub tasks_enabled: bool,
    pub private: bool,
    pub bound: Option<BoundSession<'a>>,
    pub github_source: Option<&'a GithubItem>,
    pub default_agent: Option<&'a TaskAgent>,
    pub local_instant: &'a dyn Fn(Date, &str) -> Option<Timestamp>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSnapshot {
    pub id: ResourceId,
    pub draft: ResourceDraft,
    pub github: Vec<GithubItem>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskChange {
    Created,
    Fields {
        set: Vec<TaskField>,
        expect: Vec<TaskField>,
    },
    Complete,
    StartAgent,
    StopAgent,
    Trash,
    Restore,
    Comment {
        text: String,
        on_github: bool,
    },
    PromoteStep {
        step: String,
    },
    Link(TaskLink),
    Unlink(ResourceId),
    RefreshPickup,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ResolveReason {
    Closed,
    Moved,
    Resumed,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskEffect {
    ArmPickup { at: Timestamp },
    ReschedulePickup { at: Timestamp },
    Disarm,
    StopSessions,
    StartSession,
    ScheduleReminders,
    GithubWrite { field: GithubField },
    ResolveInbox { reason: ResolveReason },
    CreateInbox(Box<InboxDraft>),
    Event(SystemEvent),
    CreateSubtask(Box<ResourceDraft>),
    AddLink(TaskLink),
    RemoveLink(ResourceId),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settlement {
    Immediate,
    AfterSessionsStop,
    AfterAgentStart,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub settlement: Settlement,
    pub next: TaskSnapshot,
    pub effects: Vec<TaskEffect>,
    pub activity: Vec<ActivityEntry>,
}
impl Outcome {
    pub fn deferred(&self) -> bool {
        self.settlement != Settlement::Immediate
    }
}
fn activity_actor(
    task: &TaskSnapshot,
    actor: &Actor,
    cx: &Context<'_>,
) -> Result<ActivityActor, TaskRefusal> {
    Ok(match actor {
        Actor::You | Actor::Cli | Actor::McpGlobal => ActivityActor::You,
        Actor::Coordinator => ActivityActor::System,
        Actor::AgentBound { session } => {
            let b = cx
                .bound
                .as_ref()
                .filter(|b| b.home == task.id && b.session == session)
                .ok_or(TaskRefusal::NotYourTask)?;
            ActivityActor::Agent {
                session: session.clone(),
                provider: b.provider,
            }
        }
        Actor::GitHub { login } => {
            if !cx
                .github_source
                .is_some_and(|link| task.github.contains(link))
            {
                return Err(TaskRefusal::NotYourTask);
            }
            ActivityActor::GitHub {
                login: login.clone(),
            }
        }
    })
}
fn allowed(change: &TaskChange, actor: &Actor) -> bool {
    match actor {
        Actor::AgentBound { .. } => matches!(
            change,
            TaskChange::Complete
                | TaskChange::Fields { .. }
                | TaskChange::Link(_)
                | TaskChange::Comment {
                    on_github: false,
                    ..
                }
        ),
        Actor::GitHub { .. } => matches!(
            change,
            TaskChange::Complete
                | TaskChange::Fields { .. }
                | TaskChange::Comment {
                    on_github: false,
                    ..
                }
        ),
        Actor::Coordinator => true,
        _ => !matches!(change, TaskChange::RefreshPickup),
    }
}
fn checked_field(
    f: &TaskField,
    actor: &Actor,
    description: &str,
    cx: &Context<'_>,
) -> Result<(), TaskRefusal> {
    if matches!(
        f,
        TaskField::Status {
            value: TaskState::Running | TaskState::NeedsYou
        }
    ) && *actor != Actor::Coordinator
    {
        return Err(TaskRefusal::SetByZephium);
    }
    if matches!(actor, Actor::AgentBound { .. })
        && !match f {
            TaskField::Status { value } => matches!(
                value,
                TaskState::Ready | TaskState::Waiting | TaskState::Done
            ),
            TaskField::Next { .. } | TaskField::Steps { .. } => true,
            TaskField::Description { value } => value.starts_with(description),
            _ => false,
        }
    {
        return Err(TaskRefusal::NotYourTask);
    }
    if matches!(actor, Actor::GitHub { .. })
        && !matches!(
            f,
            TaskField::Title { .. }
                | TaskField::Status {
                    value: TaskState::Done | TaskState::Cancelled | TaskState::Ready
                }
        )
    {
        return Err(TaskRefusal::NotYourTask);
    }
    if matches!(
        f,
        TaskField::Owner {
            owner: TaskOwner::Agent | TaskOwner::Both,
            ..
        }
    ) && !cx.ai_enabled
    {
        return Err(TaskRefusal::AgentsOff);
    }
    Ok(())
}
fn field_name(f: &TaskField) -> Option<FieldName> {
    Some(match f {
        TaskField::Title { .. } => FieldName::Title,
        TaskField::Description { .. } => FieldName::Description,
        TaskField::Status { .. } => return None,
        TaskField::Schedule { .. } => FieldName::Schedule,
        TaskField::Deadline { .. } => FieldName::Deadline,
        TaskField::Duration { .. } => FieldName::Duration,
        TaskField::Home { .. } => FieldName::Home,
        TaskField::Owner { .. } => FieldName::Owner,
        TaskField::Next { .. } => FieldName::Next,
        TaskField::Repeat { .. } => FieldName::Repeat,
        TaskField::Reminders { .. } => FieldName::Reminders,
        TaskField::Priority { .. } => FieldName::Priority,
        TaskField::Steps { .. } => FieldName::Steps,
        TaskField::Pinned { .. } => FieldName::Pinned,
        TaskField::Position { .. } => FieldName::Position,
    })
}
fn decision(
    task: &TaskSnapshot,
    cx: &Context<'_>,
    reason: InboxReason,
    author: Option<String>,
) -> TaskEffect {
    let ResourceContent::Task { area, .. } = task.draft.content else {
        unreachable!()
    };
    let (kind, options, recommendation) = if reason == InboxReason::ReviewFinished {
        let accept = InboxOption {
            id: "accept".into(),
            label: OptionLabel::Accept,
            tone: Tone::Primary,
            class: AnswerClass::Affirm,
            once: true,
            effect: InboxEffect::TaskDone { task: task.id },
        };
        let take_back = InboxOption {
            id: "take_back".into(),
            label: OptionLabel::TakeBack,
            tone: Tone::Neutral,
            class: AnswerClass::Negate,
            once: true,
            effect: InboxEffect::TaskTakeBack { task: task.id },
        };
        (
            InboxKind::NeedsYou,
            vec![accept, take_back],
            Some(Recommendation {
                option: "accept".into(),
                reason: String::new(),
                by: RecommendedBy::System,
            }),
        )
    } else {
        (
            InboxKind::Update,
            vec![InboxOption {
                id: "dismiss".into(),
                label: OptionLabel::Dismiss,
                tone: Tone::Neutral,
                class: AnswerClass::Neutral,
                once: true,
                effect: InboxEffect::Dismiss,
            }],
            None,
        )
    };
    let source = match &reason {
        InboxReason::GithubState { item, .. } => InboxSource::GitHub {
            repo: format!("{}/{}", item.owner, item.repo),
            author,
        },
        InboxReason::ReviewFinished | InboxReason::AutomationRun { .. } => InboxSource::System,
    };
    let untrusted = matches!(source, InboxSource::GitHub { .. });
    TaskEffect::CreateInbox(Box::new(InboxDraft {
        kind,
        source,
        area,
        area_name: None,
        task: Some(task.id),
        task_title: Some(task.draft.title.clone()),
        title: task.draft.title.trim().chars().take(200).collect(),
        reason: Some(reason),
        detail: String::new(),
        untrusted,
        danger: false,
        options,
        recommendation,
        group: None,
        created_at: cx.now,
        expires_at: None,
    }))
}
pub fn apply(
    task: &TaskSnapshot,
    change: TaskChange,
    actor: Actor,
    cx: &Context<'_>,
) -> Result<Outcome, TaskRefusal> {
    if cx.private {
        return Err(TaskRefusal::Private);
    }
    if !cx.tasks_enabled {
        return Err(TaskRefusal::TasksOff);
    }
    let who = activity_actor(task, &actor, cx)?;
    if !allowed(&change, &actor) {
        return Err(TaskRefusal::NotYourTask);
    }
    let ResourceContent::Task {
        status: old,
        owner: old_owner,
        area: old_area,
        description,
        origin,
        details: old_details,
        ..
    } = &task.draft.content
    else {
        return Err(TaskRefusal::Invalid);
    };
    if !task.draft.validate() {
        return Err(TaskRefusal::Invalid);
    }
    let mut next = task.clone();
    let mut effects = vec![];
    let mut activity = vec![];
    let mut log = |kind| {
        activity.push(ActivityEntry {
            at: cx.now,
            actor: who.clone(),
            kind,
        })
    };
    let updating = matches!(change, TaskChange::Fields { .. } | TaskChange::Complete);
    let created = change == TaskChange::Created;
    let start = change == TaskChange::StartAgent;
    let stop = change == TaskChange::StopAgent;
    let fields = match change {
        TaskChange::Created => {
            checked_field(&TaskField::Status { value: *old }, &actor, description, cx)?;
            checked_field(
                &TaskField::Owner {
                    owner: *old_owner,
                    agent: None,
                },
                &actor,
                description,
                cx,
            )?;
            log(ActivityKind::Created {
                origin: origin.clone(),
            });
            effects.push(TaskEffect::Event(SystemEvent::TaskCreated {
                task: task.id,
                area: *old_area,
                origin: origin.clone(),
            }));
            vec![]
        }
        TaskChange::Fields { set, expect } => {
            if set.is_empty() || !TaskField::distinct(&set) || !TaskField::distinct(&expect) {
                return Err(TaskRefusal::Invalid);
            }
            if !expect.iter().all(|f| f.holds(&task.draft)) {
                return Err(TaskRefusal::Conflict);
            }
            set
        }
        TaskChange::Complete => vec![TaskField::Status {
            value: TaskState::Done,
        }],
        TaskChange::StopAgent => {
            if !matches!(
                old,
                TaskState::Ready | TaskState::Running | TaskState::NeedsYou
            ) || (*old == TaskState::Ready && *old_owner == TaskOwner::You)
            {
                return Err(TaskRefusal::Invalid);
            }
            log(ActivityKind::Stopped);
            vec![TaskField::Status {
                value: TaskState::Ready,
            }]
        }
        TaskChange::StartAgent => {
            if !cx.ai_enabled {
                return Err(TaskRefusal::AgentsOff);
            }
            if *old != TaskState::Ready {
                return Err(TaskRefusal::Invalid);
            }
            let ResourceContent::Task { agent, .. } = &task.draft.content else {
                unreachable!()
            };
            if *old_owner == TaskOwner::You || agent.as_ref().or(cx.default_agent).is_none() {
                return Err(TaskRefusal::NeedsAgent);
            }
            log(ActivityKind::PickupRequested);
            vec![]
        }
        TaskChange::Comment { text, on_github } => {
            if !valid_comment(&text) {
                return Err(TaskRefusal::Invalid);
            }
            if on_github {
                if task.github.is_empty() {
                    return Err(TaskRefusal::NotFound);
                }
                effects.push(TaskEffect::GithubWrite {
                    field: GithubField::Comment,
                })
            }
            log(ActivityKind::Comment {
                text,
                untrusted: matches!(actor, Actor::AgentBound { .. } | Actor::GitHub { .. }),
            });
            vec![]
        }
        TaskChange::PromoteStep { step } => {
            let index = old_details
                .steps
                .iter()
                .position(|s| s.id == step)
                .ok_or(TaskRefusal::NotFound)?;
            let mut steps = old_details.steps.clone();
            let title = steps.remove(index).title;
            let ResourceContent::Task { project, .. } = task.draft.content else {
                unreachable!()
            };
            let child = ResourceDraft {
                title,
                pinned: false,
                related: vec![task.id.to_string()],
                content: ResourceContent::Task {
                    area: *old_area,
                    project,
                    details: TaskDetails::default(),
                    description: String::new(),
                    completed: false,
                    due_date: None,
                    due_time: None,
                    status: if old_area.is_some() {
                        TaskState::Ready
                    } else {
                        TaskState::Inbox
                    },
                    owner: TaskOwner::You,
                    origin: TaskOrigin::You,
                    agent: None,
                    next_action: None,
                    repeat: None,
                    reminders: vec![],
                    context: None,
                    sort_key: None,
                    work: None,
                },
            };
            effects.push(TaskEffect::CreateSubtask(Box::new(child)));
            vec![TaskField::Steps { value: steps }]
        }
        TaskChange::Link(mut link) => {
            if link.kind != LinkKind::File {
                if let Some(item) = crate::github::parse(&link.target) {
                    if task.github.contains(&item) {
                        return Err(TaskRefusal::Conflict);
                    }
                    if task.github.len() >= crate::github::MAX_GITHUB_LINKS_PER_TASK {
                        return Err(TaskRefusal::Capacity);
                    }
                    link.kind = LinkKind::Github;
                }
            }
            if !link.validate() {
                return Err(TaskRefusal::Invalid);
            }
            log(ActivityKind::Linked {
                link_kind: link.kind,
            });
            effects.push(TaskEffect::AddLink(link));
            vec![]
        }
        TaskChange::Unlink(link) => {
            log(ActivityKind::Unlinked { link });
            effects.push(TaskEffect::RemoveLink(link));
            vec![]
        }
        TaskChange::Restore => {
            effects.push(TaskEffect::ScheduleReminders);
            vec![]
        }
        TaskChange::Trash => {
            effects.extend([TaskEffect::StopSessions, TaskEffect::Disarm]);
            log(ActivityKind::Stopped);
            vec![]
        }
        TaskChange::RefreshPickup => vec![],
    };
    for f in &fields {
        checked_field(f, &actor, description, cx)?;
        f.apply(&mut next.draft)
    }
    if updating && fields.iter().all(|f| f.holds(&task.draft)) {
        return Ok(Outcome {
            settlement: Settlement::Immediate,
            next,
            effects,
            activity,
        });
    }
    if let Actor::GitHub { login } = &actor {
        if let Some(value) = fields.iter().find_map(|f| match f {
            TaskField::Status { value }
                if matches!(old, TaskState::NeedsYou | TaskState::Running) =>
            {
                Some(*value)
            }
            _ => None,
        }) {
            if !next.draft.validate() {
                return Err(TaskRefusal::Invalid);
            }
            let item = cx.github_source.ok_or(TaskRefusal::NotYourTask)?.clone();
            let event = match (value, item.kind) {
                (TaskState::Ready, _) => GithubEventKind::Reopened,
                (TaskState::Done, GithubKind::Pull) => GithubEventKind::Merged,
                _ => GithubEventKind::Closed,
            };
            effects.push(decision(
                task,
                cx,
                InboxReason::GithubState {
                    item,
                    status: value,
                },
                Some(login.clone()),
            ));
            log(ActivityKind::GithubEvent { event });
            return Ok(Outcome {
                settlement: Settlement::Immediate,
                next: task.clone(),
                effects,
                activity,
            });
        }
    }
    for field in fields
        .iter()
        .filter(|f| !f.holds(&task.draft))
        .filter_map(field_name)
    {
        log(ActivityKind::Field {
            field,
            before: field.value(&task.draft),
            after: field.value(&next.draft),
        });
    }
    let ResourceContent::Task {
        status,
        completed,
        owner,
        area,
        project,
        repeat,
        due_date,
        due_time,
        details,
        ..
    } = &mut next.draft.content
    else {
        unreachable!()
    };
    let explicit_state = fields.iter().any(|f| matches!(f, TaskField::Status { .. }));
    if explicit_state
        && *status == TaskState::Inbox
        && !fields.iter().any(|f| matches!(f, TaskField::Home { .. }))
    {
        *area = None;
    }
    if !explicit_state && old_area != area {
        if area.is_none() {
            *status = TaskState::Inbox
        } else if *old == TaskState::Inbox {
            *status = TaskState::Ready
        }
    }
    if (area.is_none() && (*status != TaskState::Inbox || project.is_some()))
        || (area.is_some() && *status == TaskState::Inbox)
    {
        return Err(TaskRefusal::NeedsArea);
    }
    let finishing = explicit_state && *status == TaskState::Done && *old != TaskState::Done;
    let stopping = (actor.person()
        && matches!(old, TaskState::Running | TaskState::NeedsYou)
        && !matches!(status, TaskState::Running | TaskState::NeedsYou))
        || (stop && matches!(old, TaskState::Running | TaskState::NeedsYou));
    if stopping {
        effects.insert(0, TaskEffect::StopSessions)
    }
    let mut rolled = false;
    if finishing && matches!(actor, Actor::AgentBound { .. }) && cx.rules.review_finished {
        *status = TaskState::NeedsYou;
        effects.push(decision(task, cx, InboxReason::ReviewFinished, None))
    } else if let Some(rule) = repeat
        .as_ref()
        .filter(|_| finishing && !matches!(actor, Actor::GitHub { .. }))
    {
        let due = due_date
            .as_deref()
            .and_then(|d| d.parse().ok())
            .ok_or(TaskRefusal::Invalid)?;
        if !rule.validate() {
            return Err(TaskRefusal::Invalid);
        }
        if let Some(date) = rule.next_after(due, cx.today) {
            *status = TaskState::Ready;
            *due_date = Some(date.to_string());
            for step in &mut details.steps {
                step.completed = false
            }
            rolled = true;
            log(ActivityKind::CompletedOccurrence { date: due });
        }
    }
    *completed = status.closed();
    if *completed && (created || !old.closed()) {
        details.completed_at = Some(cx.now.to_string())
    } else if !*completed {
        details.completed_at = None
    } else {
        details.completed_at.clone_from(&old_details.completed_at)
    }
    if old != status {
        log(ActivityKind::State {
            from: *old,
            to: *status,
        });
        effects.push(TaskEffect::Event(SystemEvent::TaskStateChanged {
            task: task.id,
            from: *old,
            to: *status,
            actor: who.clone(),
        }));
    }
    if area != old_area {
        log(ActivityKind::Moved {
            from_area: *old_area,
            to_area: *area,
        })
    }
    for f in fields.iter().filter(|f| !f.holds(&task.draft)) {
        if matches!(f, TaskField::Title { .. }) && actor.person() && !task.github.is_empty() {
            effects.push(TaskEffect::GithubWrite {
                field: GithubField::Title,
            })
        }
    }
    if actor.person()
        && old != status
        && (old.closed() || status.closed())
        && task.github.iter().any(|l| l.kind == GithubKind::Issue)
    {
        effects.push(TaskEffect::GithubWrite {
            field: GithubField::State,
        })
    }
    if *old == TaskState::NeedsYou && matches!(status, TaskState::Ready | TaskState::Running) {
        effects.push(TaskEffect::ResolveInbox {
            reason: ResolveReason::Resumed,
        });
    }
    if old != status && status.closed() {
        effects.push(TaskEffect::ResolveInbox {
            reason: ResolveReason::Closed,
        })
    }
    if rolled
        || created
        || old.closed() != status.closed()
        || fields
            .iter()
            .any(|f| matches!(f, TaskField::Schedule { .. } | TaskField::Reminders { .. }))
    {
        effects.push(TaskEffect::ScheduleReminders)
    }
    let ready_edge = matches!(
        old,
        TaskState::Inbox | TaskState::Waiting | TaskState::Done | TaskState::Cancelled
    ) && old != status;
    let arm = ready_edge || created || rolled || start || old_owner != owner;
    let reschedule = fields
        .iter()
        .any(|f| matches!(f, TaskField::Schedule { .. }));
    if start && (*owner == TaskOwner::Both || !cx.rules.start_on_ready) {
        effects.insert(0, TaskEffect::StartSession)
    } else if *owner == TaskOwner::Agent
        && *status == TaskState::Ready
        && cx.rules.start_on_ready
        && cx.ai_enabled
        && !stop
        && (!stopping || rolled)
        && (arm || reschedule)
    {
        let at = match due_date {
            Some(d) => (cx.local_instant)(
                d.parse().map_err(|_| TaskRefusal::Invalid)?,
                due_time.as_deref().unwrap_or("00:00"),
            )
            .ok_or(TaskRefusal::Invalid)?,
            None => cx.now,
        };
        let at = at.max(cx.now);
        effects.push(if arm {
            TaskEffect::ArmPickup { at }
        } else {
            TaskEffect::ReschedulePickup { at }
        });
    } else if *owner != TaskOwner::Agent
        || *status != TaskState::Ready
        || !cx.ai_enabled
        || !cx.rules.start_on_ready
        || stopping
        || stop
    {
        effects.push(TaskEffect::Disarm)
    }
    if !next.draft.validate() {
        return Err(TaskRefusal::Invalid);
    }
    Ok(Outcome {
        settlement: if stopping {
            Settlement::AfterSessionsStop
        } else if start {
            Settlement::AfterAgentStart
        } else {
            Settlement::Immediate
        },
        next,
        effects,
        activity,
    })
}
