use super::*;
use zephium_core::{
    areas::AreaRules,
    capture::{CaptureAgent, CaptureContext, CaptureReading, HomeCandidate},
    ids::{ResourceId, SpaceId},
    ports::store::{SystemStoreCall, SystemStoreReply, TaskCommit, TaskStoreCall, TaskWrite},
    projects::ProjectSummary,
    resources::*,
    tasks::reducer::{self, Actor, BoundSession, TaskChange, TaskSnapshot},
};

pub struct Authority<'a> {
    pub actor: Actor,
    pub bound: Option<BoundSession<'a>>,
}

impl Authority<'_> {
    pub fn person() -> Self {
        Self {
            actor: Actor::You,
            bound: None,
        }
    }
}

fn project_agents_off(row: &mut TaskRow) {
    if row.owner != TaskOwner::You {
        row.next_action = Some("Agents are off".into());
        row.live = None;
    }
}

impl ProfileSystem<'_> {
    pub(super) fn agents_enabled(&self) -> bool {
        zephium_core::preferences::ai_enabled(|key| self.store.app_setting(key))
    }

    pub fn resource_call(
        &self,
        call: ResourceCall,
        names: &[(SpaceId, String)],
        done: ResourceDone,
    ) {
        if let ResourceCall::Mutate { command } = call {
            return done(
                self.admit(*command, Authority::person(), names)
                    .unwrap_or_else(|error| ResourceResponse::Error { error }),
            );
        }
        if !call.validate() {
            return done(ResourceResponse::Error {
                error: ResourceError::Invalid,
            });
        }
        if matches!(call, ResourceCall::Get { .. }) && !self.tasks_enabled() {
            return self.store.resource_call(self.profile, call, Box::new(move |response| {
                if matches!(&response,ResourceResponse::Record {record} if record.draft.kind()==ResourceKind::Task) {
                    done(ResourceResponse::Error {error:ResourceError::NotFound});
                } else { done(response); }
            }));
        }
        let hidden = match &call {
            ResourceCall::GetTask { .. } | ResourceCall::TaskActivity { .. } => {
                Some(ResourceResponse::Error {
                    error: ResourceError::NotFound,
                })
            }
            ResourceCall::ListTasks { .. } => Some(ResourceResponse::TaskPage(TaskPage {
                sections: vec![],
                next: None,
                counts: Default::default(),
            })),
            ResourceCall::TaskOverview { .. } => Some(ResourceResponse::TaskOverview {
                projects: vec![],
                counts: Default::default(),
            }),
            ResourceCall::List { query } if query.kind == ResourceKind::Task => {
                Some(ResourceResponse::Page {
                    items: vec![],
                    next: None,
                })
            }
            _ => None,
        };
        if let Some(response) = hidden {
            if self.store.app_setting("tasks.enabled").as_deref() == Some("false") {
                return done(response);
            }
        }
        let done: ResourceDone = if matches!(
            call,
            ResourceCall::GetTask { .. } | ResourceCall::ListTasks { .. }
        ) && !self.agents_enabled()
        {
            Box::new(move |mut response| {
                match &mut response {
                    ResourceResponse::TaskPage(page) => {
                        for row in page.sections.iter_mut().flat_map(|s| &mut s.rows) {
                            project_agents_off(row);
                        }
                    }
                    ResourceResponse::TaskDetail { detail } => project_agents_off(&mut detail.row),
                    _ => {}
                }
                done(response);
            })
        } else {
            done
        };
        self.store.resource_call(self.profile, call, done);
    }

    pub fn projects(&self) -> Result<Vec<ProjectSummary>, ResourceError> {
        self.projects_on(today())
    }

    fn projects_on(&self, day: Date) -> Result<Vec<ProjectSummary>, ResourceError> {
        match self.resource(ResourceCall::TaskOverview {
            today: day.to_string(),
        })? {
            ResourceResponse::TaskOverview { projects, .. } => Ok(projects),
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn capture_parse(
        &self,
        input: &zephium_ipc::system::CaptureParseV1,
        names: impl IntoIterator<Item = (SpaceId, String)>,
        acp: Vec<String>,
    ) -> Result<zephium_ipc::system::CaptureReadingV1, ResourceError> {
        if !input.validate() {
            return Err(ResourceError::Invalid);
        }
        let line = input.text.lines().next().unwrap_or("");
        let home_token = line.split_whitespace().any(|w| w.starts_with(['#', '+']));
        if !home_token && input.context.area.is_none() {
            return super::capture::read(input, vec![], Default::default(), acp);
        }
        let mut homes: Vec<_> = names
            .into_iter()
            .map(|(id, label)| HomeCandidate::Area { id, label })
            .collect();
        let areas = if input.context.area.is_some() || line.contains('@') {
            let SystemStoreReply::Areas(areas) = self.system(SystemStoreCall::ListAreas)? else {
                return Err(ResourceError::Unavailable);
            };
            areas
        } else {
            vec![]
        };
        if input
            .context
            .area
            .is_some_and(|id| !areas.iter().any(|a| a.space == id))
        {
            return Err(ResourceError::NotFound);
        }
        let projects = if home_token || input.context.project.is_some() {
            self.projects_on(input.today)?
        } else {
            vec![]
        };
        if input.context.project.is_some_and(|id| {
            !projects
                .iter()
                .any(|p| p.project.id == id && Some(p.project.area) == input.context.area)
        }) {
            return Err(ResourceError::NotFound);
        }
        homes.extend(projects.into_iter().map(|p| HomeCandidate::Project {
            id: p.project.id,
            area: p.project.area,
            label: p.project.draft.title,
        }));
        let defaults = areas
            .into_iter()
            .filter_map(|a| Some((a.space, a.default_agent?)))
            .collect();
        super::capture::read(input, homes, defaults, acp)
    }

    pub fn record(&self, id: &str) -> Result<ResourceRecord, ResourceError> {
        match self.resource(ResourceCall::Get { id: id.into() })? {
            ResourceResponse::Record { record } => Ok(record),
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn detail(&self, id: &str) -> Result<Box<zephium_core::tasks::TaskDetail>, ResourceError> {
        match self.resource(ResourceCall::GetTask { id: id.into() })? {
            ResourceResponse::TaskDetail { mut detail } => {
                if !self.agents_enabled() {
                    project_agents_off(&mut detail.row);
                }
                Ok(detail)
            }
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn admit(
        &self,
        command: ResourceCommand,
        authority: Authority<'_>,
        names: &[(SpaceId, String)],
    ) -> Result<ResourceResponse, ResourceError> {
        self.admit_at_revision(command, authority, names, None)
    }

    pub(crate) fn admit_at_revision(
        &self,
        command: ResourceCommand,
        authority: Authority<'_>,
        names: &[(SpaceId, String)],
        revision: Option<&str>,
    ) -> Result<ResourceResponse, ResourceError> {
        use ResourceIntent::*;
        let call = ResourceCall::Mutate {
            command: Box::new(command),
        };
        if !call.validate() {
            return Err(ResourceError::Invalid);
        }
        let ResourceCall::Mutate { command } = call else {
            unreachable!()
        };
        let original = *command;
        let mut command = original.clone();
        let tasks_enabled = self.tasks_enabled();
        let target = match &command.intent {
            UpdateTask { id, .. }
            | CompleteTask { id, .. }
            | Trash { id, .. }
            | Restore { id, .. } => Some(id),
            StartAgent { task }
            | StopAgent { task }
            | Comment { task, .. }
            | Link { task, .. }
            | Unlink { task, .. }
            | PromoteStep { task, .. } => Some(task),
            _ => None,
        };
        if let Actor::AgentBound { session } = &authority.actor {
            if !authority.bound.as_ref().is_some_and(|b| {
                b.session == session && target.and_then(|s| ResourceId::parse(s)) == Some(b.home)
            }) {
                return Err(ResourceError::NotYourTask);
            }
        }
        let task_command = matches!(&command.intent, CaptureTask { .. } | CreateTasks { .. })
            || matches!(&command.intent,Create{draft} if draft.kind()==ResourceKind::Task)
            || target.is_some();
        if task_command && tasks_enabled {
            if let SystemStoreReply::Resource(response) =
                self.task_store(TaskStoreCall::Receipt(Box::new(original.clone())))?
            {
                return Ok(*response);
            }
        }
        if let CaptureTask {
            text,
            today,
            now,
            context,
        } = &command.intent
        {
            if !tasks_enabled {
                return Err(ResourceError::TasksOff);
            }
            let input = zephium_ipc::system::CaptureParseV1 {
                text: text.clone(),
                today: *today,
                now: now.to_string(),
                context: context.clone(),
            };
            let reading = self.capture_parse(&input, names.iter().cloned(), vec![])?;
            command.intent = Create {
                draft: capture_draft(&reading.reading, context)?,
            };
        }
        let mut record = None;
        let (draft, change) = match &command.intent {
            Create { draft } if draft.kind() == ResourceKind::Task => {
                (draft.clone(), TaskChange::Created)
            }
            UpdateTask { id, .. }
            | CompleteTask { id, .. }
            | StartAgent { task: id }
            | StopAgent { task: id }
            | PromoteStep { task: id, .. }
            | Comment { task: id, .. }
            | Link { task: id, .. }
            | Unlink { task: id, .. } => {
                let r = self.record(id)?;
                if revision.is_some_and(|expected| r.revision != expected) {
                    return Err(ResourceError::Conflict);
                }
                if r.trashed {
                    return Err(ResourceError::NotFound);
                }
                let change = match &command.intent {
                    UpdateTask { set, expect, .. } => TaskChange::Fields {
                        set: set.clone(),
                        expect: expect.clone(),
                    },
                    CompleteTask {
                        expect_revision, ..
                    } => {
                        if expect_revision
                            .as_ref()
                            .is_some_and(|rev| rev != &r.revision)
                        {
                            return Err(ResourceError::Conflict);
                        }
                        TaskChange::Complete
                    }
                    StartAgent { .. } => TaskChange::StartAgent,
                    StopAgent { .. } => TaskChange::StopAgent,
                    PromoteStep { step, .. } => TaskChange::PromoteStep { step: step.clone() },
                    Comment { text, .. } => TaskChange::Comment {
                        text: text.clone(),
                        on_github: false,
                    },
                    Link { url, title, .. } => TaskChange::Link(zephium_core::tasks::TaskLink {
                        id: ResourceId::generate(),
                        kind: if std::path::Path::new(url).is_absolute() {
                            zephium_core::tasks::LinkKind::File
                        } else if zephium_core::github::parse(url).is_some() {
                            zephium_core::tasks::LinkKind::Github
                        } else {
                            zephium_core::tasks::LinkKind::Page
                        },
                        target: url.clone(),
                        title: title.clone().unwrap_or_default(),
                        created_at: now(),
                    }),
                    Unlink { link, .. } => {
                        TaskChange::Unlink(ResourceId::parse(link).ok_or(ResourceError::Invalid)?)
                    }
                    _ => unreachable!(),
                };
                let draft = r.draft.clone();
                record = Some(r);
                (draft, change)
            }
            _ => {
                if matches!(authority.actor, Actor::AgentBound { .. }) {
                    return Err(ResourceError::NotYourTask);
                }
                if !tasks_enabled
                    && matches!(
                        &command.intent,
                        CreateProject { .. }
                            | UpdateProject { .. }
                            | TrashProject { .. }
                            | RestoreProject { .. }
                            | CreateTasks { .. }
                    )
                {
                    return Err(ResourceError::TasksOff);
                }
                if matches!(&command.intent, Replace{draft,..} if draft.kind()==ResourceKind::Task)
                {
                    return Err(ResourceError::Invalid);
                }
                if let CreateTasks { drafts, .. } = &command.intent {
                    let mut writes = Vec::with_capacity(drafts.len());
                    for draft in drafts {
                        let outcome = self.reduce(
                            ResourceId::generate(),
                            draft.clone(),
                            TaskChange::Created,
                            Authority {
                                actor: authority.actor.clone(),
                                bound: None,
                            },
                            tasks_enabled,
                        )?;
                        writes.push(task_write(None, outcome));
                    }
                    return self.commit(TaskCommit {
                        command: Some(original),
                        writes,
                        claim: None,
                        answer: None,
                    });
                }
                if let Trash {
                    id,
                    expected_revision,
                }
                | Restore {
                    id,
                    expected_revision,
                } = &command.intent
                {
                    let r = self.record(id)?;
                    if r.draft.kind() == ResourceKind::Task {
                        if !tasks_enabled {
                            return Err(ResourceError::TasksOff);
                        }
                        if r.revision != *expected_revision {
                            return Err(ResourceError::Conflict);
                        }
                        {
                            let id = ResourceId::parse(id).ok_or(ResourceError::Invalid)?;
                            let outcome = self.reduce(
                                id,
                                r.draft,
                                if matches!(command.intent, Trash { .. }) {
                                    TaskChange::Trash
                                } else {
                                    TaskChange::Restore
                                },
                                authority,
                                true,
                            )?;
                            return self.commit(TaskCommit {
                                command: Some(original),
                                writes: vec![task_write(Some(r.revision), outcome)],
                                claim: None,
                                answer: None,
                            });
                        }
                    }
                }
                return self.resource(ResourceCall::Mutate {
                    command: Box::new(command),
                });
            }
        };
        let id = match &record {
            Some(r) => ResourceId::parse(&r.id).ok_or(ResourceError::Invalid)?,
            None => ResourceId::generate(),
        };
        let mut outcome = self.reduce(id, draft, change, authority, tasks_enabled)?;
        if let CaptureTask { context, .. } = &original.intent {
            if let Some(page) = context
                .page
                .as_ref()
                .filter(|page| zephium_core::github::parse(&page.url).is_some())
            {
                outcome.effects.push(reducer::TaskEffect::AddLink(TaskLink {
                    id: ResourceId::generate(),
                    kind: LinkKind::Github,
                    target: page.url.clone(),
                    title: page.title.clone(),
                    created_at: now(),
                }));
            }
        }
        self.commit(TaskCommit {
            command: Some(original),
            writes: vec![task_write(record.map(|r| r.revision), outcome)],
            claim: None,
            answer: None,
        })
    }

    pub(super) fn task_store(
        &self,
        call: TaskStoreCall,
    ) -> Result<SystemStoreReply, ResourceError> {
        self.system(SystemStoreCall::Tasks(call))
    }

    pub(super) fn commit(&self, commit: TaskCommit) -> Result<ResourceResponse, ResourceError> {
        match self.task_store(TaskStoreCall::Commit(Box::new(commit)))? {
            SystemStoreReply::Committed(response, events) => {
                if events.is_empty() {
                    super::events::EVENTS.tasks_changed(self.profile);
                }
                for event in events {
                    super::events::EVENTS.publish(self.profile, event);
                }
                super::coordinator::wake();
                Ok(*response)
            }
            SystemStoreReply::Resource(response) => Ok(*response),
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub(super) fn reduce(
        &self,
        id: ResourceId,
        draft: ResourceDraft,
        change: TaskChange,
        authority: Authority<'_>,
        tasks_enabled: bool,
    ) -> Result<reducer::Outcome, ResourceError> {
        let ResourceContent::Task { area, .. } = &draft.content else {
            return Err(ResourceError::Invalid);
        };
        let settings = area.map(|area| self.area(area)).transpose()?;
        let rules = AreaRules::default();
        let context = reducer::Context {
            now: now(),
            today: today(),
            rules: settings.as_ref().map_or(&rules, |s| &s.rules),
            ai_enabled: zephium_core::preferences::ai_enabled(|k| self.store.app_setting(k)),
            tasks_enabled,
            private: false,
            bound: authority.bound,
            github_source: None,
            default_agent: settings.as_ref().and_then(|s| s.default_agent.as_ref()),
            local_instant: &super::reminders::local_instant,
        };
        let github = if matches!(
            &change,
            TaskChange::Fields { .. }
                | TaskChange::Complete
                | TaskChange::Link(_)
                | TaskChange::Comment {
                    on_github: true,
                    ..
                }
        ) {
            let SystemStoreReply::Links(links) = self.task_store(TaskStoreCall::Links(id))? else {
                return Err(ResourceError::Unavailable);
            };
            links
        } else {
            vec![]
        };
        Ok(reducer::apply(
            &TaskSnapshot { id, draft, github },
            change,
            authority.actor,
            &context,
        )?)
    }
}

pub(super) fn task_write(expected: Option<String>, outcome: reducer::Outcome) -> TaskWrite {
    let reminder = match &outcome.next.draft.content {
        ResourceContent::Task {
            reminders,
            due_date,
            due_time,
            completed: false,
            ..
        } if outcome
            .effects
            .contains(&reducer::TaskEffect::ScheduleReminders) =>
        {
            super::reminders::next(
                reminders,
                due_date.as_deref().and_then(|d| d.parse().ok()),
                due_time.as_deref(),
                now().saturating_sub(1),
            )
        }
        _ => None,
    };
    TaskWrite {
        expected,
        outcome,
        reminder,
        finished_turn: None,
    }
}

pub fn capture_draft(
    reading: &CaptureReading,
    context: &CaptureContext,
) -> Result<ResourceDraft, ResourceError> {
    if !reading.ambiguities.is_empty() {
        return Err(ResourceError::Conflict);
    }
    let agent = match &reading.agent {
        Some(CaptureAgent::Selected(a)) => Some(a.clone()),
        Some(CaptureAgent::NeedsAgent) => return Err(ResourceError::NeedsAgent),
        None => None,
    };
    Ok(ResourceDraft {
        title: reading.title.clone(),
        related: vec![],
        pinned: false,
        content: ResourceContent::Task {
            details: TaskDetails {
                priority: reading.priority,
                ..Default::default()
            },
            description: reading.notes.clone(),
            completed: false,
            due_date: reading.date.map(|d| d.to_string()),
            due_time: reading.time.clone(),
            status: reading.state(),
            owner: reading.owner,
            origin: TaskOrigin::Capture,
            area: reading.area,
            project: reading.project,
            agent,
            next_action: None,
            repeat: reading.repeat,
            reminders: vec![],
            context: context.page.clone(),
            sort_key: None,
            work: None,
        },
    })
}
