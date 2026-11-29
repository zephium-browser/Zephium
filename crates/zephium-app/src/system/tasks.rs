use super::*;
use zephium_core::{
    areas::AreaRules,
    capture::{self, CaptureAgent, CaptureCatalog, CaptureContext, CaptureReading, HomeCandidate},
    ids::{ResourceId, SpaceId},
    ports::store::{SystemStoreCall, SystemStoreReply},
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

impl ProfileSystem<'_> {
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
        self.store.resource_call(self.profile, call, done);
    }

    pub fn projects(&self) -> Result<Vec<ProjectSummary>, ResourceError> {
        match self.resource(ResourceCall::TaskOverview {
            today: today().to_string(),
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
    ) -> Result<CaptureReading, ResourceError> {
        if !input.validate() {
            return Err(ResourceError::Invalid);
        }
        let mut homes: Vec<_> = names
            .into_iter()
            .map(|(id, label)| HomeCandidate::Area { id, label })
            .collect();
        let SystemStoreReply::Areas(areas) = self.system(SystemStoreCall::ListAreas)? else {
            return Err(ResourceError::Unavailable);
        };
        if input
            .context
            .area
            .is_some_and(|id| !areas.iter().any(|a| a.space == id))
        {
            return Err(ResourceError::NotFound);
        }
        let projects = self.projects()?;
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
        Ok(capture::parse(
            &input.text,
            input.today,
            input.now.parse().map_err(|_| ResourceError::Invalid)?,
            &input.context,
            &CaptureCatalog::new(homes, defaults, acp),
        )?)
    }

    pub fn record(&self, id: &str) -> Result<ResourceRecord, ResourceError> {
        match self.resource(ResourceCall::Get { id: id.into() })? {
            ResourceResponse::Record { record } => Ok(record),
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn detail(&self, id: &str) -> Result<Box<zephium_core::tasks::TaskDetail>, ResourceError> {
        match self.resource(ResourceCall::GetTask { id: id.into() })? {
            ResourceResponse::TaskDetail { detail } => Ok(detail),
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
        let mut command = *command;
        let tasks_enabled = self.tasks_enabled();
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
                draft: capture_draft(&reading, context)?,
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
                        kind: if zephium_core::github::parse(url).is_some() {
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
                        check_effects(&outcome)?;
                    }
                }
                if let Trash { id, .. } | Restore { id, .. } = &command.intent {
                    if !tasks_enabled && self.record(id)?.draft.kind() == ResourceKind::Task {
                        return Err(ResourceError::TasksOff);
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
        let outcome = self.reduce(id, draft, change, authority, tasks_enabled)?;
        check_effects(&outcome)?;
        if let Create { draft } = &mut command.intent {
            *draft = outcome.next.draft.clone();
        }
        if matches!(command.intent, UpdateTask { .. } | CompleteTask { .. }) {
            let r = record.ok_or(ResourceError::NotFound)?;
            command.intent = Replace {
                id: r.id,
                expected_revision: r.revision,
                draft: outcome.next.draft,
            };
        }
        let response = self.resource(ResourceCall::Mutate {
            command: Box::new(command),
        })?;
        if let ResourceResponse::Applied { record, .. } = &response {
            for effect in outcome.effects {
                if let reducer::TaskEffect::Event(mut event) = effect {
                    if let zephium_core::tasks::SystemEvent::TaskCreated { task, .. } = &mut event {
                        *task =
                            ResourceId::parse(&record.id).ok_or(ResourceError::OutcomeUnknown)?;
                    }
                    super::events::EVENTS.publish(self.profile, event);
                }
            }
        }
        Ok(response)
    }

    fn reduce(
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
        Ok(reducer::apply(
            &TaskSnapshot {
                id,
                draft,
                github: vec![],
            },
            change,
            authority.actor,
            &context,
        )?)
    }
}

fn check_effects(outcome: &reducer::Outcome) -> Result<(), ResourceError> {
    use reducer::TaskEffect;
    use zephium_core::tasks::{ActivityActor, ActivityKind};
    if outcome.deferred()
        || outcome.activity.iter().any(|a| {
            a.actor != ActivityActor::You
                || matches!(a.kind, ActivityKind::CompletedOccurrence { .. })
        })
    {
        return Err(ResourceError::Unavailable);
    }
    let has_reminders = matches!(&outcome.next.draft.content,ResourceContent::Task{reminders,..} if !reminders.is_empty());
    for effect in &outcome.effects {
        match effect {
            TaskEffect::Event(_)
            | TaskEffect::Disarm
            | TaskEffect::AddLink(_)
            | TaskEffect::RemoveLink(_) => (),
            TaskEffect::ScheduleReminders if !has_reminders => (),
            _ => return Err(ResourceError::Unavailable),
        }
    }
    Ok(())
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
