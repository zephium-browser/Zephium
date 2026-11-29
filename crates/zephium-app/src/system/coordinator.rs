use super::{
    now,
    tasks::{task_write, Authority},
    ProfileSystem,
};
use crate::{
    agent_sessions::{AgentSessions, Scope},
    control::ControlNeeds,
    SharedStore,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};
use tokio::sync::watch;
use zephium_core::{
    ids::{ProfileId, SpaceId},
    inbox::*,
    ports::store::{SystemStoreReply as Reply, TaskClock, TaskCommit, TaskStoreCall as Call},
    resources::{ResourceContent, ResourceError, ResourceIntent, ResourceRecord, TaskField},
    tasks::{
        reducer::{Actor, Outcome, TaskChange, TaskEffect},
        ActivityActor, ActivityEntry, ActivityKind, AgentLabel, LinkKind, SessionOutcome,
        SystemEvent, TaskLink,
    },
};

use zephium_agents::{State, StopReason};
use zephium_core::{
    ids::ResourceId,
    tasks::{TaskPriority, TaskState},
};
use zephium_ipc::agent_session::AgentRefusalV1 as Refusal;

pub struct Pickup {
    pub task: ResourceId,
    pub priority: TaskPriority,
    pub at: i64,
}
pub fn due(mut pickups: Vec<Pickup>, now: i64, running: usize) -> Vec<Pickup> {
    pickups.retain(|p| p.at <= now);
    pickups.sort_unstable_by_key(|p| (std::cmp::Reverse(p.priority as u8), p.at, p.task));
    pickups.truncate(3usize.saturating_sub(running));
    pickups
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartDecision {
    Trust,
    ProviderUnavailable,
    RetryAt(i64),
    Capacity,
    Invalid,
}
pub fn refusal(reason: Refusal, retries: u8, now: i64) -> StartDecision {
    match reason {
        Refusal::NeedsTrust => StartDecision::Trust,
        Refusal::Provider | Refusal::Unavailable => StartDecision::ProviderUnavailable,
        Refusal::Full | Refusal::Busy if retries < 10 => {
            StartDecision::RetryAt(now.saturating_add(30_000))
        }
        Refusal::Full | Refusal::Busy => StartDecision::Capacity,
        _ => StartDecision::Invalid,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    Working,
    Ask,
    Finished,
    Review,
    Stopped,
    Interrupted,
}
impl Transition {
    pub fn state(self) -> TaskState {
        match self {
            Self::Working => TaskState::Running,
            Self::Ask | Self::Interrupted | Self::Review => TaskState::NeedsYou,
            Self::Stopped => TaskState::Ready,
            Self::Finished => TaskState::Done,
        }
    }
}

pub fn fold<'a>(
    states: impl IntoIterator<Item = &'a State>,
    needs_answer: bool,
    finished_turn: bool,
    review: bool,
) -> Option<Transition> {
    if needs_answer {
        return Some(Transition::Ask);
    }
    let mut working = false;
    let mut stopped = false;
    let mut interrupted = false;
    let mut ready = false;
    for state in states {
        match state {
            State::NeedsYou { .. } => return Some(Transition::Ask),
            State::Working { .. } | State::Starting(_) | State::Stopping => working = true,
            State::Stopped(StopReason::Person) => stopped = true,
            State::Stopped(_) | State::Failed(_) => interrupted = true,
            State::Ready { .. } => ready = true,
        }
    }
    if working {
        Some(Transition::Working)
    } else if ready && finished_turn {
        Some(if review {
            Transition::Review
        } else {
            Transition::Finished
        })
    } else if interrupted {
        Some(Transition::Interrupted)
    } else if stopped {
        Some(Transition::Stopped)
    } else {
        None
    }
}

static CHANGES: std::sync::LazyLock<tokio::sync::watch::Sender<()>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(()).0);

pub fn wake() {
    CHANGES.send_replace(());
}

type Result<T> = std::result::Result<T, ResourceError>;
pub(crate) struct FinishedTurn {
    pub session: String,
    pub turn: zephium_agents::TurnId,
    pub provider: AgentLabel,
    pub summary: String,
    pub files: u32,
    pub make_tasks: bool,
    pub prs: Vec<zephium_core::github::GithubItem>,
    pub at: Option<String>,
}

#[derive(Default)]
pub(crate) struct HomeState {
    pub sessions: Vec<(Scope, String, State)>,
    pub ask: Option<String>,
    pub finished: Vec<FinishedTurn>,
}

fn option(id: &str, label: OptionLabel, effect: InboxEffect) -> InboxOption {
    let class = match label {
        OptionLabel::Accept | OptionLabel::Resume | OptionLabel::TrustAndStart => {
            AnswerClass::Affirm
        }
        OptionLabel::TakeBack => AnswerClass::Negate,
        _ => AnswerClass::Neutral,
    };
    InboxOption {
        id: id.into(),
        label,
        tone: if class == AnswerClass::Affirm {
            Tone::Primary
        } else {
            Tone::Neutral
        },
        class,
        once: true,
        effect,
    }
}

fn decision(row: &ResourceRecord, title: &str, options: Vec<InboxOption>) -> InboxDraft {
    let ResourceContent::Task { area, .. } = row.draft.content else {
        unreachable!()
    };
    InboxDraft {
        kind: InboxKind::NeedsYou,
        area,
        task: ResourceId::parse(&row.id),
        task_title: Some(row.draft.title.clone()),
        area_name: None,
        source: InboxSource::System,
        title: title.chars().take(200).collect(),
        reason: None,
        detail: String::new(),
        untrusted: false,
        danger: false,
        recommendation: options.first().map(|o| Recommendation {
            option: o.id.clone(),
            reason: String::new(),
            by: RecommendedBy::System,
        }),
        options,
        group: None,
        created_at: now(),
        expires_at: None,
    }
}
fn take_back(task: ResourceId) -> InboxOption {
    option(
        "take_back",
        OptionLabel::TakeBack,
        InboxEffect::TaskTakeBack { task },
    )
}

impl ProfileSystem<'_> {
    fn transition(
        &self,
        row: &ResourceRecord,
        state: TaskState,
        next: Option<Option<String>>,
    ) -> Result<Outcome> {
        let mut set = vec![TaskField::Status { value: state }];
        if let Some(text) = next {
            set.push(TaskField::Next { text });
        }
        self.reduce(
            ResourceId::parse(&row.id).ok_or(ResourceError::Invalid)?,
            row.draft.clone(),
            TaskChange::Fields {
                set,
                expect: vec![],
            },
            Authority {
                actor: Actor::Coordinator,
                bound: None,
            },
            self.tasks_enabled(),
        )
    }
    fn settle(
        &self,
        row: ResourceRecord,
        outcome: Outcome,
        claim: Option<ResourceId>,
        completed: Option<&FinishedTurn>,
    ) -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut write = task_write(Some(row.revision), outcome);
        write.finished_turn = completed.map(|t| {
            Sha256::new()
                .chain_update(t.session.as_bytes())
                .chain_update([0])
                .chain_update(t.turn.0.as_bytes())
                .finalize()
                .into()
        });
        self.commit(TaskCommit {
            command: None,
            writes: vec![write],
            claim,
            answer: None,
        })?;
        Ok(())
    }
    fn finish(
        &self,
        row: &ResourceRecord,
        turn: &FinishedTurn,
        outcome: &mut Outcome,
    ) -> Result<()> {
        let task = outcome.next.id;
        let title = format!("{} finished {}", turn.provider.label, row.draft.title);
        let mut options = vec![
            option("accept", OptionLabel::Accept, InboxEffect::AcceptResult),
            option(
                "reply",
                OptionLabel::Reply,
                InboxEffect::Reply {
                    session: turn.session.clone(),
                },
            ),
        ];
        if turn.make_tasks {
            options.push(option(
                "make_tasks",
                OptionLabel::MakeTasks,
                InboxEffect::MakeTasks,
            ));
        }
        let mut result = decision(row, &title, options);
        result.kind = InboxKind::Result;
        result.source = InboxSource::Agent {
            session: turn.session.clone(),
            provider: turn.provider.clone(),
        };
        result.untrusted = true;
        result.detail = if turn.files == 0 {
            turn.summary.clone()
        } else {
            format!("{}\n\nFiles changed: {}", turn.summary, turn.files)
        };
        result.group = Some(GroupKey::Session {
            session: turn.session.clone(),
        });
        outcome.activity.push(ActivityEntry {
            at: now(),
            actor: ActivityActor::Agent {
                session: turn.session.clone(),
                provider: turn.provider.kind,
            },
            kind: ActivityKind::Session {
                session: turn.session.clone(),
                summary: turn.summary.clone(),
                files: turn.files,
                outcome: SessionOutcome::Finished,
            },
        });
        outcome
            .effects
            .push(TaskEffect::Event(SystemEvent::AgentFinished {
                task,
                session: turn.session.clone(),
            }));
        let detail = self.detail(&row.id)?;
        let mut linked_pr = detail
            .github
            .iter()
            .find(|l| l.item.kind == zephium_core::github::GithubKind::Pull)
            .map(|l| {
                format!(
                    "https://github.com/{}/{}/pull/{}",
                    l.item.owner, l.item.repo, l.item.number
                )
            });
        if let Some(area) = detail.row.area.filter(|_| !turn.prs.is_empty()) {
            let settings = self.area(area)?;
            let remaining = zephium_core::github::MAX_GITHUB_LINKS_PER_TASK
                .saturating_sub(detail.github.len())
                .min(32usize.saturating_sub(detail.links.len()));
            for item in turn
                .prs
                .iter()
                .filter(|item| {
                    !detail.github.iter().any(|l| l.item == **item)
                        && settings.connections.repos.iter().any(|r| {
                            r.owner.eq_ignore_ascii_case(&item.owner)
                                && r.repo.eq_ignore_ascii_case(&item.repo)
                        })
                })
                .take(remaining)
            {
                let url = format!(
                    "https://github.com/{}/{}/pull/{}",
                    item.owner, item.repo, item.number
                );
                linked_pr.get_or_insert_with(|| url.clone());
                outcome.effects.push(TaskEffect::AddLink(TaskLink {
                    id: ResourceId::generate(),
                    kind: LinkKind::Github,
                    target: url,
                    title: String::new(),
                    created_at: now(),
                }));
            }
        }
        if let Some(url) = linked_pr {
            result.detail.push_str("\n\n");
            result.detail.push_str(&url);
        }
        outcome
            .effects
            .push(TaskEffect::CreateInbox(Box::new(result)));
        for link in detail.github.iter().filter(|l| {
            l.item.kind == zephium_core::github::GithubKind::Pull
                && l.state == Some(zephium_core::github::GithubState::Open)
        }) {
            let id = ResourceId::parse(&link.id).ok_or(ResourceError::Invalid)?;
            let mut merge = option("merge", OptionLabel::Merge, InboxEffect::Merge { link: id });
            merge.tone = Tone::Danger;
            let mut item = decision(
                row,
                &format!("Merge {}?", link.title),
                vec![
                    option(
                        "review",
                        OptionLabel::ReviewOnGithub,
                        InboxEffect::ReviewOnGithub { link: id },
                    ),
                    merge,
                    option("later", OptionLabel::Later, InboxEffect::Dismiss),
                ],
            );
            item.untrusted = true;
            outcome
                .effects
                .push(TaskEffect::CreateInbox(Box::new(item)));
        }
        Ok(())
    }

    pub(super) fn fold_home(
        &self,
        task: ResourceId,
        home: &HomeState,
        terminal: Option<&State>,
        control: Option<&str>,
        prior: &mut HashMap<(ProfileId, ResourceId), (TaskState, Option<String>)>,
        recover: bool,
    ) -> Result<bool> {
        let row = self.record(&task.to_string())?;
        let ResourceContent::Task {
            status,
            ref next_action,
            area: Some(area),
            ..
        } = row.draft.content
        else {
            return Ok(false);
        };
        if row.trashed {
            return Ok(false);
        }
        let key = (self.profile, task);
        let ask = home.ask.as_deref().or(control);
        let review = self.area(area)?.rules.review_finished;
        let transition = fold(
            home.sessions.iter().map(|s| &s.2).chain(terminal),
            ask.is_some(),
            !home.finished.is_empty(),
            review,
        )
        .or_else(|| (recover && home.sessions.is_empty()).then_some(Transition::Interrupted));
        if matches!(
            transition,
            Some(Transition::Stopped | Transition::Interrupted)
        ) && !recover
            && !matches!(status, TaskState::Running | TaskState::NeedsYou)
        {
            return Ok(false);
        }
        let restore = prior.get(&key).cloned();
        let (mut target, next) = match transition {
            Some(Transition::Ask) => {
                prior
                    .entry(key)
                    .or_insert_with(|| (status, next_action.clone()));
                (
                    TaskState::NeedsYou,
                    Some(Some(format!(
                        "Answer: {}",
                        single_line(ask.unwrap_or("Agent request"), 120)
                    ))),
                )
            }
            Some(Transition::Working) => (TaskState::Running, restore.clone().map(|p| p.1)),
            Some(Transition::Stopped) => (
                TaskState::Ready,
                Some(Some("Stopped. Start again when you're ready".into())),
            ),
            Some(Transition::Interrupted) => {
                let latest = self.detail(&row.id)?.sessions.into_iter().next();
                let agent = latest
                    .as_ref()
                    .map_or("Agent", |s| s.provider.label.as_str());
                let reason = match terminal {
                    Some(State::Failed(f)) => crate::agent_sessions::task_failure(f).message,
                    Some(State::Stopped(StopReason::ProfileDeleted)) => {
                        "The profile was removed".into()
                    }
                    _ => "Zephium closed".into(),
                };
                let reason = if reason.is_empty() {
                    "The agent timed out"
                } else {
                    &reason
                };
                (
                    TaskState::NeedsYou,
                    Some(Some(format!("{agent} stopped: {reason}"))),
                )
            }
            Some(Transition::Review) => (
                TaskState::NeedsYou,
                Some(Some("Review the agent's result".into())),
            ),
            Some(Transition::Finished) => (TaskState::Done, Some(None)),
            None => match restore.clone() {
                Some((s, n)) => (s, Some(n)),
                None => return Ok(false),
            },
        };
        let finished = matches!(transition, Some(Transition::Finished | Transition::Review));
        if finished
            && status == TaskState::Ready
            && matches!(
                &row.draft.content,
                ResourceContent::Task {
                    repeat: Some(_),
                    ..
                }
            )
        {
            target = TaskState::Ready;
        }
        if status == target
            && next.as_ref().is_none_or(|n| n == next_action)
            && !finished
            && !recover
        {
            if transition != Some(Transition::Ask) {
                prior.remove(&key);
            }
            return Ok(false);
        }
        let interrupted = if transition == Some(Transition::Interrupted) {
            next.as_ref().and_then(Option::as_deref).map(str::to_owned)
        } else {
            None
        };
        let mut outcome = self.transition(&row, target, next)?;
        if transition == Some(Transition::Stopped) {
            outcome.effects.push(TaskEffect::Disarm);
        }
        if let Some(title) = interrupted {
            let mut options = vec![];
            if let Some(session) = self.detail(&row.id)?.sessions.first() {
                options.push(option(
                    "resume",
                    OptionLabel::Resume,
                    InboxEffect::ResumeAgent {
                        task,
                        session: session.session.clone(),
                    },
                ));
            }
            options.extend([
                option(
                    "restart",
                    OptionLabel::StartFresh,
                    InboxEffect::RestartAgent { task },
                ),
                take_back(task),
            ]);
            outcome
                .effects
                .push(TaskEffect::CreateInbox(Box::new(decision(
                    &row, &title, options,
                ))));
        }
        if transition == Some(Transition::Review) {
            let mut item = decision(
                &row,
                "Review the agent's result",
                vec![
                    option(
                        "accept",
                        OptionLabel::Accept,
                        InboxEffect::TaskDone { task },
                    ),
                    take_back(task),
                ],
            );
            item.reason = Some(InboxReason::ReviewFinished);
            outcome
                .effects
                .push(TaskEffect::CreateInbox(Box::new(item)));
        }
        let completed = home.finished.last().filter(|_| finished);
        if let Some(turn) = completed {
            self.finish(&row, turn, &mut outcome)?;
        }
        self.settle(row, outcome, None, completed)?;
        if transition != Some(Transition::Ask) {
            prior.remove(&key);
        }
        Ok(finished)
    }

    async fn pickup(
        &self,
        agents: &AgentSessions,
        areas: &[(SpaceId, String)],
        folder: Option<&PathBuf>,
    ) -> Result<bool> {
        let claim = ResourceId::generate();
        let Reply::Due(Some(p)) = self.task_store(Call::ClaimPickup { now: now(), claim })? else {
            return Ok(false);
        };
        let space = p.area.ok_or(ResourceError::Invalid)?;
        let owner = Scope {
            profile: self.profile,
            space,
        };
        let name = areas
            .iter()
            .find(|(id, _)| *id == space)
            .map_or("", |(_, n)| n);
        let launch = if let Some(session) = p.resume.clone() {
            agents
                .resume_for_task(owner, p.task, &session, claim)
                .await
                .map(|()| session)
        } else {
            agents
                .start_claimed(owner, p.task, name, folder.cloned(), Some(claim))
                .await
        };
        let started = launch.as_ref().ok().cloned();
        if let Err(e) = self.settle_pickup(&p, claim, launch) {
            if let Some(id) = started {
                agents
                    .stop(owner, &id)
                    .await
                    .map_err(|_| ResourceError::Unavailable)?;
            }
            return Err(e);
        }
        Ok(true)
    }
    pub(super) fn settle_pickup(
        &self,
        p: &zephium_core::ports::store::DueTask,
        claim: ResourceId,
        launch: crate::agent_sessions::Result<String>,
    ) -> Result<()> {
        let space = p.area.ok_or(ResourceError::Invalid)?;
        let row = self.record(&p.task.to_string())?;
        let ResourceContent::Task { agent, .. } = &row.draft.content else {
            return Err(ResourceError::Invalid);
        };
        let task = p.task;
        let outcome = match launch {
            Ok(session) => {
                let mut o = self.transition(&row, TaskState::Running, None)?;
                o.effects.push(TaskEffect::Disarm);
                o.activity.push(ActivityEntry {
                    at: now(),
                    actor: ActivityActor::System,
                    kind: ActivityKind::Session {
                        session,
                        summary: String::new(),
                        files: 0,
                        outcome: SessionOutcome::Started,
                    },
                });
                o
            }
            Err(r) => {
                let settings = self.area(space)?;
                let selected = agent.as_ref().or(settings.default_agent.as_ref());
                let provider = selected.map_or("Agent", |a| match a.provider {
                    zephium_core::tasks::AgentProviderKind::Codex => "Codex",
                    zephium_core::tasks::AgentProviderKind::Claude => "Claude Code",
                    _ => "Agent",
                });
                let mut options = vec![];
                let mut detail = String::new();
                let (state, title) = match refusal(r, p.retries, now()) {
                    StartDecision::RetryAt(at) => {
                        self.task_store(Call::RetryPickup { task, claim, at })?;
                        return Ok(());
                    }
                    StartDecision::Trust => {
                        let folder = selected
                            .and_then(|a| a.folder)
                            .and_then(|id| settings.connections.folders.iter().find(|f| f.id == id))
                            .or(settings.connections.folders.first());
                        if let Some(f) = folder.filter(|f| f.path.chars().count() <= 1000) {
                            detail = f.path.clone();
                            options.push(option(
                                "trust",
                                OptionLabel::TrustAndStart,
                                InboxEffect::TrustFolderAndStart { task, folder: f.id },
                            ));
                        }
                        options.push(option(
                            "folder",
                            OptionLabel::Text("Choose folder…".into()),
                            InboxEffect::OpenSettings {
                                section: SettingsSection::Connections,
                            },
                        ));
                        (
                            TaskState::NeedsYou,
                            format!(
                                "Trust {} for {provider}?",
                                folder.map_or("the folder", |f| &f.name)
                            ),
                        )
                    }
                    StartDecision::ProviderUnavailable => {
                        options.push(option(
                            "settings",
                            OptionLabel::OpenSettings,
                            InboxEffect::OpenSettings {
                                section: SettingsSection::Agents,
                            },
                        ));
                        (TaskState::Waiting, format!("{provider} isn't available"))
                    }
                    StartDecision::Capacity => {
                        (TaskState::Waiting, "Agent capacity is full".into())
                    }
                    StartDecision::Invalid => {
                        (TaskState::Waiting, "Couldn't start the agent".into())
                    }
                };
                options.push(take_back(task));
                let mut o = self.transition(&row, state, Some(Some(single_line(&title, 280))))?;
                let mut item = decision(&row, &title, options);
                item.detail = detail;
                o.effects.push(TaskEffect::CreateInbox(Box::new(item)));
                o
            }
        };
        self.settle(row, outcome, Some(claim), None)
    }
}

fn single_line(s: &str, limit: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkerProfile {
    pub profile: ProfileId,
    pub areas: Vec<(SpaceId, String)>,
}

type Profiles = std::sync::Arc<[WorkerProfile]>;

pub struct Roster {
    profiles: watch::Receiver<Profiles>,
    observed: Option<watch::Sender<Profiles>>,
}

impl Roster {
    pub fn watched(profiles: watch::Receiver<Profiles>) -> (Self, watch::Receiver<Profiles>) {
        let (observed, progress) = watch::channel(profiles.borrow().clone());
        (
            Self {
                profiles,
                observed: Some(observed),
            },
            progress,
        )
    }
}

impl From<watch::Receiver<Profiles>> for Roster {
    fn from(profiles: watch::Receiver<Profiles>) -> Self {
        Self {
            profiles,
            observed: None,
        }
    }
}

pub enum Settlement {
    Operation(zephium_ipc::OperationDisposition),
    Receipt(zephium_ipc::OperationDisposition),
}

pub async fn run(
    store: SharedStore,
    agents: std::sync::Arc<AgentSessions>,
    controls: std::sync::Arc<ControlNeeds>,
    roster: impl Into<Roster>,
    home: Option<PathBuf>,
    notify: impl Fn(ProfileId, ResourceId, &str),
    settled: impl Fn(ProfileId, Settlement),
) -> Result<()> {
    let Roster {
        mut profiles,
        observed,
    } = roster.into();
    let (_area_sender, mut area_requests) = super::area_stops::register();
    let mut area_stops = Vec::new();
    let area_settled = |p, op| settled(p, Settlement::Operation(op));
    let mut changes = CHANGES.subscribe();
    let mut restored = HashSet::new();
    let mut prior = HashMap::new();
    let mut dirty = HashMap::new();
    let mut failures = HashMap::<ProfileId, u8>::new();
    loop {
        changes.borrow_and_update();
        let active = profiles.borrow_and_update().clone();
        if let Some(seen) = &observed {
            seen.send_if_modified(|prior| {
                if std::sync::Arc::ptr_eq(prior, &active) {
                    return false;
                }
                *prior = active.clone();
                true
            });
        }
        super::area_stops::advance(&mut area_stops, &active, &agents, &area_settled).await;
        dirty.extend(agents.changed_tasks());
        dirty.retain(|(p, _), _| active.iter().any(|a| a.profile == *p));
        failures.retain(|p, _| active.iter().any(|a| a.profile == *p));
        let mut next = None;
        restored.retain(|p| active.iter().any(|a| a.profile == *p));
        prior.retain(|(p, _), _| active.iter().any(|a| a.profile == *p));
        for ctx in active.iter() {
            let profile = ctx.profile;
            let areas = &ctx.areas;
            let sys = ProfileSystem {
                store: &store,
                profile,
            };
            let result: Result<()> = async {
                let enabled = sys.tasks_enabled();
                let ai = sys.agents_enabled();
                if !enabled || !ai {
                    sys.task_store(Call::DisarmPickups)?;
                }
                loop {
                    let Reply::Settlements(operations) = sys.task_store(Call::TakeSettlements)?
                    else {
                        return Err(ResourceError::Unavailable);
                    };
                    let more = operations.len() == 64;
                    for (operation_id, applied) in operations {
                        use zephium_ipc::{
                            OperationDisposition, OperationOutcome, OperationReason,
                        };
                        let (outcome, reason) = if applied {
                            (OperationOutcome::Applied, OperationReason::MutationApplied)
                        } else {
                            (
                                OperationOutcome::Rejected,
                                OperationReason::NativeDispatchRejected,
                            )
                        };
                        settled(
                            profile,
                            Settlement::Receipt(OperationDisposition {
                                operation_id,
                                outcome,
                                reason,
                            }),
                        );
                    }
                    if !more {
                        break;
                    }
                }
                if !enabled {
                    return Ok(());
                }
                if let Reply::Stop(Some(cmd)) = sys.task_store(Call::PendingStop)? {
                    let id = match &cmd.command.intent {
                        ResourceIntent::Trash { id, .. }
                        | ResourceIntent::CompleteTask { id, .. }
                        | ResourceIntent::UpdateTask { id, .. }
                        | ResourceIntent::StopAgent { task: id } => id,
                        _ => return Err(ResourceError::Invalid),
                    };
                    let task = ResourceId::parse(id).ok_or(ResourceError::Invalid)?;
                    let state = agents.home_state(profile, task);
                    if state.sessions.is_empty() {
                        if let Some(answer) = cmd.answer {
                            sys.apply_task_answer(
                                answer.item,
                                &answer.generation.to_string(),
                                &answer.option,
                                false,
                            )
                            .map_err(|_| ResourceError::Conflict)?;
                        } else {
                            sys.admit(cmd.command, Authority::person(), areas)?;
                        }
                    } else {
                        for (owner, id, state) in state.sessions {
                            if state != State::Stopping {
                                agents
                                    .stop(owner, &id)
                                    .await
                                    .map_err(|_| ResourceError::Unavailable)?;
                            }
                        }
                    }
                    dirty.remove(&(profile, task));
                }
                let controls = controls.inbox(profile);
                let mut homes: HashSet<_> = controls
                    .iter()
                    .filter_map(|c| c.task)
                    .chain(
                        prior
                            .keys()
                            .filter_map(|(p, t)| (*p == profile).then_some(*t)),
                    )
                    .collect();
                homes.extend(
                    dirty
                        .keys()
                        .filter_map(|(p, t)| (*p == profile).then_some(*t)),
                );
                if !restored.contains(&profile) {
                    let mut after = String::new();
                    loop {
                        let Reply::Recover(rows) = sys.task_store(Call::Recover { after })? else {
                            return Err(ResourceError::Unavailable);
                        };
                        let Some(last) = rows.last() else { break };
                        after = last.to_string();
                        for task in rows {
                            let state = agents.home_state(profile, task);
                            if state.sessions.is_empty() && !homes.contains(&task) {
                                sys.fold_home(task, &state, None, None, &mut prior, true)?;
                            }
                        }
                    }
                    restored.insert(profile);
                }
                for task in homes {
                    let state = agents.home_state(profile, task);
                    let control = controls
                        .iter()
                        .find(|c| c.task == Some(task))
                        .map(|c| c.title.as_str());
                    let terminal = dirty.get(&(profile, task)).and_then(Option::as_ref);
                    match sys.fold_home(task, &state, terminal, control, &mut prior, false) {
                        Ok(true) => agents.acknowledge_turns(profile, &state.finished),
                        Ok(false) | Err(ResourceError::NotFound) => {}
                        Err(ResourceError::Conflict) => continue,
                        Err(e) => return Err(e),
                    }
                    dirty.remove(&(profile, task));
                }
                if ai && agents.coordinated_count(profile) < 3 {
                    if let Reply::Earliest(Some(at)) =
                        sys.task_store(Call::Earliest(TaskClock::Pickup))?
                    {
                        if at <= now() {
                            match sys.pickup(&agents, areas, home.as_ref()).await {
                                Ok(_) | Err(ResourceError::Conflict) => wake(),
                                Err(e) => return Err(e),
                            }
                        } else {
                            earlier(&mut next, at);
                        }
                    }
                }
                if let Reply::Earliest(Some(at)) =
                    sys.task_store(Call::Earliest(TaskClock::Reminder))?
                {
                    if at <= now() {
                        sys.deliver_reminder_at(now(), &notify)?;
                        wake();
                    } else {
                        earlier(&mut next, at);
                    }
                }
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    failures.remove(&profile);
                }
                Err(_) => {
                    restored.remove(&profile);
                    let attempts = failures.entry(profile).or_default();
                    if *attempts < 5 {
                        earlier(&mut next, now().saturating_add(1000_i64 << *attempts));
                        *attempts += 1;
                    }
                }
            }
        }
        let deadline = async {
            if let Some(at) = next {
                tokio::time::sleep(Duration::from_millis(at.saturating_sub(now()).max(0) as u64))
                    .await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            _ = deadline => {},
            _ = changes.changed() => {},
            Some(request) = area_requests.recv() => super::area_stops::accept(&mut area_stops, request, &area_settled),
            p = profiles.changed() => if p.is_err() {
                super::area_stops::shutdown(area_stops, &mut area_requests, &area_settled);
                return Ok(());
            }
        }
    }
}
fn earlier(next: &mut Option<i64>, at: i64) {
    *next = Some(next.map_or(at, |n| n.min(at)));
}
