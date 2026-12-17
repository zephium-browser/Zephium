use super::*;
use crate::system::{self, tasks::Authority, ProfileSystem};
use zephium_core::{
    capture::{self, CaptureCatalog, CaptureReading},
    ids::ResourceId,
    projects::{Project, ProjectDraft, ProjectField},
    resources::*,
    tasks::{
        reducer::{Actor, BoundSession},
        AgentProviderKind, Date, TaskAgent,
    },
};
use zephium_ipc::system::CaptureParseV1;

macro_rules! map_variants {
    ($name:ident,$from:path,$to:path,$($variant:ident),+) => {
        fn $name(value:$from)->$to {
            use $from as Source;
            use $to as Target;
            match value {$(Source::$variant=>Target::$variant),+}
        }
    }
}
map_variants!(task_owner, ct::Owner, TaskOwner, You, Agent, Both);
map_variants!(
    priority,
    ct::Priority,
    TaskPriority,
    None,
    Low,
    Medium,
    High,
    Urgent
);
map_variants!(
    editable,
    ct::EditableState,
    TaskState,
    Ready,
    Waiting,
    Done,
    Cancelled
);
map_variants!(
    project_state,
    ct::ProjectState,
    zephium_core::projects::ProjectState,
    Planned,
    Active,
    Paused,
    Done
);
map_variants!(
    inbox_kind,
    ct::InboxKind,
    zephium_core::inbox::InboxKind,
    NeedsYou,
    Result,
    Update,
    Capture
);
map_variants!(
    agent_kind,
    zephium_ipc::agent_session::AgentProviderKindV1,
    AgentProviderKind,
    Codex,
    Claude,
    Acp
);

pub(super) fn resolve_name<'a>(
    name: &str,
    homes: impl Iterator<Item = (String, &'a str)>,
) -> Result<String> {
    let mut matches = Vec::new();
    for (id, label) in homes {
        if id.eq_ignore_ascii_case(name) {
            return Ok(id);
        }
        if label.eq_ignore_ascii_case(name)
            || id
                .get(..name.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            matches.push(id);
        }
    }
    match matches.len() {
        0 => Err(Error::NotFound),
        1 => Ok(matches.remove(0)),
        _ => Err(Error::Ambiguous {
            candidates: matches.into_iter().take(100).collect(),
        }),
    }
}

pub(super) fn err(e: ResourceError) -> Error {
    match e {
        ResourceError::NotFound => Error::NotFound,
        ResourceError::Conflict => Error::Conflict,
        ResourceError::NotYourTask => Error::Bound,
        ResourceError::Private => Error::Private,
        ResourceError::Capacity => Error::Busy,
        ResourceError::Unavailable | ResourceError::OutcomeUnknown => Error::Unavailable,
        _ => Error::Invalid,
    }
}

fn schedule(text: &ct::ScheduleText) -> Result<CaptureReading> {
    let reading = capture::parse(
        &format!("Task {}", text.as_str()),
        system::today(),
        system::now(),
        &Default::default(),
        &CaptureCatalog::default(),
    )
    .map_err(|_| Error::Invalid)?;
    if reading.title != "Task" {
        return Err(Error::Invalid);
    }
    Ok(reading)
}
fn date(text: &ct::ScheduleText) -> Result<Date> {
    text.as_str()
        .parse()
        .ok()
        .or_else(|| schedule(text).ok()?.date)
        .ok_or(Error::Invalid)
}
fn task_agent(p: &ct::Provider) -> Result<TaskAgent> {
    let (kind, acp) = match provider(p.as_str())? {
        zephium_agents::ProviderSel::Codex => (AgentProviderKind::Codex, None),
        zephium_agents::ProviderSel::Claude => (AgentProviderKind::Claude, None),
        zephium_agents::ProviderSel::Acp { preset_or_custom } => {
            (AgentProviderKind::Acp, Some(preset_or_custom))
        }
    };
    Ok(TaskAgent {
        provider: kind,
        acp_agent: acp,
        model: None,
        folder: None,
    })
}
fn project_value(p: &Project) -> Value {
    json!({"id":p.id,"area":p.area,"title":p.title,"goal":p.goal,"state":p.state,"start":p.start,"target":p.target,"revision":p.revision})
}
pub(super) fn record_value(r: &ResourceRecord) -> Result<Value> {
    let ResourceContent::Task {
        area,
        project,
        status,
        owner,
        next_action,
        due_date,
        due_time,
        details,
        repeat,
        ..
    } = &r.draft.content
    else {
        return Err(Error::NotFound);
    };
    Ok(json!({
        "id": r.id, "title": r.draft.title, "state": status, "owner": owner,
        "area": area, "space": area, "project": project, "priority": details.priority,
        "time": due_time, "due": due_date, "next": next_action, "repeat": repeat.map(repeat_label),
        "github": [], "revision": r.revision.parse::<u64>().map_err(|_| Error::Unavailable)?,
        "updated_at": r.updated_at, "sessions": [],
    }))
}

fn repeat_label(rule: zephium_core::tasks::Repeat) -> String {
    use zephium_core::tasks::RepeatUnit::*;
    let unit = match rule.unit {
        Day => "day",
        Week => "week",
        Month => "month",
        Year => "year",
    };
    if rule.every == 1 {
        format!("every {unit}")
    } else {
        format!("every {} {unit}s", rule.every)
    }
}

fn github_links(links: &[zephium_core::github::GithubLinkView]) -> Vec<Value> {
    links.iter().map(|link| {
        let item=&link.item;
        let kind = if item.kind == zephium_core::github::GithubKind::Pull { "pull" } else { "issues" };
        json!({ "url": format!("https://github.com/{}/{}/{kind}/{}",item.owner,item.repo,item.number), "state":link.state })
    }).collect()
}

impl Context<'_> {
    pub(super) fn system(&self) -> ProfileSystem<'_> {
        ProfileSystem {
            profile: self.scope.profile,
            store: &self.shell.store,
        }
    }
    fn names(&self) -> Vec<(SpaceId, String)> {
        self.shell
            .spaces
            .iter()
            .filter(|s| s.profile == self.scope.profile)
            .map(|s| (s.id, s.name.clone()))
            .collect()
    }
    fn project(&self, name: &ct::HomeName, area: Option<SpaceId>) -> Result<Project> {
        let projects = self.system().projects().map_err(err)?;
        let id = resolve_name(
            name.as_str(),
            projects
                .iter()
                .filter(|p| area.is_none_or(|a| p.project.area == a))
                .map(|p| (p.project.id.to_string(), p.project.title.as_str())),
        )?;
        projects
            .into_iter()
            .map(|p| p.project)
            .find(|p| p.id.to_string() == id)
            .ok_or(Error::NotFound)
    }

    pub(super) fn resolve_task(
        &self,
        prefix: &ct::Id,
        within: Resolution<'_>,
    ) -> Result<ResourceRecord> {
        let sys = self.system();
        let scoped = |r: &ResourceRecord| {
            !r.trashed
                && matches!(&r.draft.content, ResourceContent::Task{area,..} if self.caller.space.as_ref().is_none_or(|s|area.is_some_and(|a|a.to_string()==*s)))
                && within.task.is_none_or(|id| id == r.id)
        };
        let name = prefix.as_str();
        if ResourceId::parse(name).is_some() {
            match sys.record(name) {
                Ok(r) if scoped(&r) => return Ok(r),
                Ok(_) => return Err(Error::NotFound),
                Err(ResourceError::NotFound) => {}
                Err(e) => return Err(err(e)),
            }
        }
        let mut ids = Vec::new();
        if let Some(d) = self.optional_desk()? {
            for a in &d.areas {
                if let Some(id) = a
                    .task
                    .filter(|id| within.task.is_none_or(|t| t == id.to_string()))
                {
                    if a.id
                        .to_string()
                        .to_ascii_lowercase()
                        .starts_with(&name.to_ascii_lowercase())
                    {
                        ids.push(id.to_string());
                    }
                }
            }
        }
        if let Some(bound) = within.task {
            if bound
                .get(..name.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
            {
                ids.push(bound.into());
            }
        } else if name.len() < 26 {
            let mut after = None;
            loop {
                let ResourceResponse::Page { items, next } = sys
                    .resource(ResourceCall::List {
                        query: ResourceQuery {
                            completed: None,
                            kind: ResourceKind::Task,
                            search: String::new(),
                            trashed: false,
                            after,
                            limit: 100,
                        },
                    })
                    .map_err(err)?
                else {
                    return Err(Error::Unavailable);
                };
                for r in items {
                    if r.id
                        .get(..name.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(name))
                        && scoped(&sys.record(&r.id).map_err(err)?)
                    {
                        ids.push(r.id);
                    }
                }
                if next.is_none() || ids.len() >= 100 {
                    break;
                }
                after = next;
            }
        }
        ids.sort();
        ids.dedup();
        match &ids[..] {
            [id] => {
                let r = sys.record(id).map_err(err)?;
                if scoped(&r) {
                    Ok(r)
                } else {
                    Err(Error::NotFound)
                }
            }
            [] => Err(Error::NotFound),
            _ => Err(Error::Ambiguous { candidates: ids }),
        }
    }

    pub(super) fn command(&self, intent: ResourceIntent) -> Result<ResourceResponse> {
        self.command_at_revision(intent, None)
    }

    fn command_at_revision(
        &self,
        intent: ResourceIntent,
        revision: Option<&str>,
    ) -> Result<ResourceResponse> {
        let agent = if let Some(session) = self.caller.session.as_deref() {
            let home = self
                .caller
                .task
                .as_deref()
                .and_then(ResourceId::parse)
                .ok_or(Error::Bound)?;
            let rows = self.sessions(self.caller.task.as_deref())?;
            let row = rows
                .iter()
                .find(|r| r.id == session && r.task == home.to_string())
                .ok_or(Error::Bound)?;
            Some(BoundSession {
                session,
                home,
                provider: agent_kind(row.provider.clone()),
            })
        } else {
            None
        };
        let actor = match &agent {
            Some(b) => Actor::AgentBound {
                session: b.session.into(),
            },
            None if self.caller.kind == ClientKind::Cli => Actor::Cli,
            None => Actor::McpGlobal,
        };
        let response = self
            .system()
            .admit_at_revision(
                ResourceCommand {
                    version: 1,
                    request_id: ResourceId::generate().to_string(),
                    intent,
                },
                Authority {
                    actor,
                    bound: agent,
                },
                &self.names(),
                revision,
            )
            .map_err(err)?;
        if let ResourceResponse::Applied { record, .. } = &response {
            (self.services.resource_changed)(self.scope.profile, record);
        }
        Ok(response)
    }

    fn task_result(&self, intent: ResourceIntent) -> Result<Value> {
        match self.command(intent)? {
            ResourceResponse::Applied { record, .. } => record_value(&record),
            _ => Err(Error::Unavailable),
        }
    }

    fn list_row(&self, row: &TaskRow, sessions: &[app::SessionSummary]) -> Result<Value> {
        let id = row.id.to_string();
        let detail = (row.repeat || row.github.is_some())
            .then(|| self.system().detail(&id).map_err(err))
            .transpose()?;
        if detail
            .as_ref()
            .is_some_and(|d| d.row.revision != row.revision)
        {
            return Err(Error::Conflict);
        }
        let repeat = detail.as_ref().and_then(|d| d.repeat).map(repeat_label);
        let github = detail
            .as_ref()
            .map(|d| github_links(&d.github))
            .unwrap_or_default();
        Ok(json!({
            "id": id, "title":row.title,"state":row.status,"owner":row.owner,
            "area": row.area,"space":row.area,"project":row.project.as_ref().map(|p|p.id),
            "priority":row.priority,"time":row.due_time,"due":row.due_date,"next":row.next_action,
            "repeat":repeat,"github":github,"revision":row.revision.parse::<u64>().map_err(|_|Error::Unavailable)?,
            "updated_at":row.updated_at,"sessions":sessions.iter().filter(|s|s.task==id).map(|s|&s.id).collect::<Vec<_>>(),
        }))
    }

    fn task_page(
        &self,
        view: TaskView,
        area: Option<SpaceId>,
        project: Option<ResourceId>,
        after: Option<String>,
        limit: u16,
    ) -> Result<TaskPage> {
        match self
            .system()
            .resource(ResourceCall::ListTasks {
                query: TaskQuery {
                    view,
                    today: system::today(),
                    area,
                    project,
                    after,
                    limit,
                    search: String::new(),
                },
            })
            .map_err(err)?
        {
            ResourceResponse::TaskPage(p) => Ok(p),
            _ => Err(Error::Unavailable),
        }
    }

    fn visible_item(&self, item: &zephium_core::inbox::InboxItem) -> bool {
        self.caller
            .task
            .as_ref()
            .is_none_or(|id| item.task.is_some_and(|t| t.to_string() == *id))
            && self
                .caller
                .space
                .as_ref()
                .is_none_or(|id| item.area.is_some_and(|a| a.to_string() == *id))
    }

    fn live_inbox(&self) -> Result<Vec<zephium_core::inbox::InboxItem>> {
        let mut caller = self.agent_caller();
        caller.space.clone_from(&self.caller.space);
        let mut items = self.services.agents.inbox(&caller).map_err(error)?;
        items.extend(
            self.services
                .needs
                .inbox(self.scope.profile)
                .into_iter()
                .filter(|i| self.visible_item(i)),
        );
        Ok(items)
    }

    fn needs_count(&self) -> Result<u32> {
        if !self.caller.scopes.allows(
            zephium_control::Scope::NeedsRead,
            self.caller.task.as_deref(),
        ) {
            return Ok(0);
        }
        let mut count = self.live_inbox()?.len() as u32;
        let sys = self.system();
        if !sys.tasks_enabled() {
            return Ok(count);
        }
        if self.caller.task.is_none() && self.caller.space.is_none() {
            return Ok(count + sys.durable_inbox_counts().map_err(err)?.needs_you);
        }
        let mut after = None;
        loop {
            let (items, next) = sys
                .inbox_items(Some(zephium_core::inbox::InboxKind::NeedsYou), after, 100)
                .map_err(err)?;
            count += items.iter().filter(|item| self.visible_item(item)).count() as u32;
            if next.is_none() {
                return Ok(count);
            }
            after = next;
        }
    }

    pub(super) fn areas_list(&self) -> Result<Value> {
        let mut values = vec![];
        for (id, name) in self.names().into_iter().filter(|(id, _)| {
            self.caller
                .space
                .as_ref()
                .is_none_or(|s| s == &id.to_string())
        }) {
            let (counts, _) = self
                .system()
                .scoped_counts(id, self.caller.task.as_deref())
                .map_err(err)?;
            let open = counts.open;
            let needs = counts.needs_you;
            values.push(json!({"id":id,"name":name,"current":self.shell.windows.focused().is_some_and(|w|w.space==id),"open":open,"needs_you":needs}));
        }
        Ok(json!(values))
    }

    pub(super) fn task_action(&self, a: &Action, t: &Target) -> Result<Value> {
        use Action::*;
        let sys = self.system();
        let task = || t.task.clone().ok_or(Error::NotFound);
        let enabled = self.shell.store.app_setting("tasks.enabled").as_deref() != Some("false");
        match a {
            ProjectsList(p) => {
                let items = sys
                    .projects()
                    .map_err(err)?
                    .into_iter()
                    .filter(|pjt| {
                        enabled
                            && (p.area.is_none() && self.caller.space.is_none()
                                || pjt.project.area == self.scope.space)
                    })
                    .map(|p| project_value(&p.project))
                    .collect::<Vec<_>>();
                Ok(json!(items))
            }
            ProjectsCreate(_) | ProjectsUpdate(_) => {
                let intent = match a {
                    ProjectsCreate(p) => ResourceIntent::CreateProject {
                        draft: ProjectDraft {
                            area: self.scope.space,
                            title: p.title.as_str().into(),
                            goal: p.goal.as_ref().map_or("", |s| s.as_str()).into(),
                            state: Default::default(),
                            start: None,
                            target: p.target.as_ref().map(date).transpose()?,
                            sort_key: None,
                        },
                    },
                    ProjectsUpdate(p) => {
                        let current = self.project(
                            &p.project,
                            self.caller.space.as_ref().map(|_| self.scope.space),
                        )?;
                        let mut set = vec![];
                        if let Some(v) = &p.title {
                            set.push(ProjectField::Title {
                                value: v.as_str().into(),
                            });
                        }
                        if let Some(v) = &p.goal {
                            set.push(ProjectField::Goal {
                                value: v.as_str().into(),
                            });
                        }
                        if let Some(v) = p.state {
                            set.push(ProjectField::State {
                                value: project_state(v),
                            });
                        }
                        if p.start.is_some() || p.target.is_some() {
                            set.push(ProjectField::Dates {
                                start: p.start.as_ref().map(date).transpose()?.or(current.start),
                                target: p.target.as_ref().map(date).transpose()?.or(current.target),
                            });
                        }
                        ResourceIntent::UpdateProject {
                            id: current.id,
                            expected_revision: p.expect_revision.unwrap_or(current.revision),
                            set,
                        }
                    }
                    _ => unreachable!(),
                };
                match self.command(intent)? {
                    ResourceResponse::ProjectApplied { project, .. } => Ok(project_value(&project)),
                    _ => Err(Error::Unavailable),
                }
            }
            TasksCapture(p) => {
                let input = CaptureParseV1 {
                    text: p.text.as_str().into(),
                    today: system::today(),
                    now: system::now().to_string(),
                    context: Default::default(),
                };
                let reading = sys
                    .capture_parse(&input, self.names(), vec![])
                    .map_err(err)?;
                if !reading.reading.ambiguities.is_empty() {
                    return Ok(json!({"reading":reading}));
                }
                let draft =
                    system::tasks::capture_draft(&reading.reading, &input.context).map_err(err)?;
                let task = self.task_result(ResourceIntent::Create { draft })?;
                Ok(json!({"task":task,"reading":reading}))
            }
            TasksCreate(p) => {
                let area = (!matches!(p.state, Some(ct::InitialTaskState::Inbox)))
                    .then_some(self.scope.space);
                if area.is_none() && (p.area.is_some() || p.project.is_some()) {
                    return Err(Error::Invalid);
                }
                let repeat = p.repeat.as_ref().map(schedule).transpose()?;
                let due_date = p
                    .due
                    .as_ref()
                    .map(date)
                    .transpose()?
                    .or_else(|| repeat.as_ref().and_then(|r| r.date));
                let repeat = repeat.map(|r| r.repeat.ok_or(Error::Invalid)).transpose()?;
                let agent = p.agent.as_ref().map(task_agent).transpose()?;
                let project = p
                    .project
                    .as_ref()
                    .map(|name| self.project(name, area).map(|p| p.id))
                    .transpose()?;
                let draft = ResourceDraft {
                    title: p.title.as_str().into(),
                    related: vec![],
                    pinned: false,
                    content: ResourceContent::Task {
                        status: if area.is_some() {
                            TaskState::Ready
                        } else {
                            TaskState::Inbox
                        },
                        owner: p.owner.map(task_owner).unwrap_or(if agent.is_some() {
                            TaskOwner::Agent
                        } else {
                            TaskOwner::You
                        }),
                        agent,
                        area,
                        project,
                        completed: false,
                        repeat,
                        details: TaskDetails {
                            priority: p.priority.map(priority).unwrap_or_default(),
                            ..Default::default()
                        },
                        description: p.notes.as_ref().map_or("", |v| v.as_str()).into(),
                        origin: TaskOrigin::You,
                        due_date: due_date.map(|d| d.to_string()),
                        due_time: p.time.as_ref().map(|t| t.as_str().to_owned()),
                        next_action: p.next.as_ref().map(|v| v.as_str().into()),
                        reminders: vec![],
                        context: None,
                        sort_key: None,
                        work: None,
                    },
                };
                self.task_result(ResourceIntent::Create { draft })
            }
            TasksUpdate(p) => {
                let id = task()?;
                let r = sys.record(&id).map_err(err)?;
                if p.expect_revision
                    .is_some_and(|v| v.to_string() != r.revision)
                {
                    return Err(Error::Conflict);
                }
                let ResourceContent::Task {
                    area,
                    project,
                    agent,
                    owner,
                    due_time,
                    due_date,
                    ..
                } = &r.draft.content
                else {
                    return Err(Error::Invalid);
                };
                let mut set = vec![];
                if let Some(v) = &p.title {
                    set.push(TaskField::Title {
                        value: v.as_str().into(),
                    });
                }
                if let Some(v) = &p.notes {
                    set.push(TaskField::Description {
                        value: v.as_str().into(),
                    });
                }
                if let Some(v) = p.state {
                    set.push(TaskField::Status { value: editable(v) });
                }
                if let Some(v) = &p.next {
                    set.push(TaskField::Next {
                        text: Some(v.as_str().into()),
                    });
                }
                if let Some(v) = p.priority {
                    set.push(TaskField::Priority { value: priority(v) });
                }
                if p.owner.is_some() || p.agent.is_some() {
                    let owner = p.owner.map(task_owner).unwrap_or(*owner);
                    let selected = p
                        .agent
                        .as_ref()
                        .map(task_agent)
                        .transpose()?
                        .or_else(|| agent.clone().filter(|_| owner != TaskOwner::You));
                    set.push(TaskField::Owner {
                        owner,
                        agent: selected,
                    });
                }
                if p.area.is_some() || p.project.is_some() {
                    let dest = match &p.area {
                        Some(v) => Some(
                            SpaceId::parse(&resolve_name(
                                v.as_str(),
                                self.names()
                                    .iter()
                                    .map(|(id, n)| (id.to_string(), n.as_str())),
                            )?)
                            .ok_or(Error::Invalid)?,
                        ),
                        None => *area,
                    };
                    if self
                        .caller
                        .space
                        .as_ref()
                        .is_some_and(|s| dest.is_none_or(|a| a.to_string() != *s))
                    {
                        return Err(Error::Bound);
                    }
                    let project = p
                        .project
                        .as_ref()
                        .map(|v| self.project(v, dest).map(|p| p.id))
                        .transpose()?
                        .or(project.filter(|_| dest == *area));
                    set.push(TaskField::Home {
                        area: dest,
                        project,
                    });
                }
                if let Some(v) = &p.repeat {
                    set.push(TaskField::Repeat {
                        value: Some(schedule(v)?.repeat.ok_or(Error::Invalid)?),
                    });
                }
                if !p.due.unchanged() || p.time.is_some() {
                    let date = match &p.due {
                        ct::DueChange::Unchanged => due_date.clone(),
                        ct::DueChange::Set(v) => {
                            v.as_ref().map(date).transpose()?.map(|d| d.to_string())
                        }
                    };
                    let time = p
                        .time
                        .as_ref()
                        .map(|t| t.as_str().into())
                        .or_else(|| due_time.clone().filter(|_| date.is_some()));
                    set.push(TaskField::Schedule { date, time });
                }
                let response = self.command_at_revision(
                    ResourceIntent::UpdateTask {
                        id,
                        set,
                        expect: vec![],
                    },
                    Some(&r.revision),
                )?;
                match response {
                    ResourceResponse::Applied { record, .. } => record_value(&record),
                    _ => Err(Error::Unavailable),
                }
            }
            TasksDelete(_) => {
                let id = task()?;
                let r = sys.record(&id).map_err(err)?;
                self.command(ResourceIntent::Trash {
                    id,
                    expected_revision: r.revision,
                })?;
                Ok(json!({"ok":true}))
            }
            TasksLink(p) => {
                self.command(ResourceIntent::Link {
                    task: task()?,
                    url: p.url.as_str().into(),
                    title: None,
                })?;
                Ok(json!({"ok":true}))
            }
            TasksComment(p) => {
                self.command(ResourceIntent::Comment {
                    task: task()?,
                    text: p.text.as_str().into(),
                })?;
                Ok(json!({"ok":true}))
            }
            TasksRead(_) => {
                if !enabled {
                    return Err(Error::NotFound);
                }
                let id = task()?;
                let d = sys.detail(&id).map_err(err)?;
                let mut v = record_value(&sys.record(&id).map_err(err)?)?;
                v["description"] = json!(d.description);
                v["steps"] = json!(d
                    .steps
                    .iter()
                    .map(|s| json!({"title":s.title,"done":s.completed}))
                    .collect::<Vec<_>>());
                v["pages"] = json!(d
                    .links
                    .iter()
                    .filter_map(|l| {
                        let url = url::Url::parse(&l.target).ok()?;
                        Some(json!({"title":l.title,"host":url.host_str()?}))
                    })
                    .collect::<Vec<_>>());
                v["notes"] = json!(d
                    .related
                    .iter()
                    .filter(|r| r.kind == ResourceKind::Note)
                    .map(|r| json!({"id":r.id,"title":r.title,"updated_at":d.row.updated_at}))
                    .collect::<Vec<_>>());
                if let Some(desk) = self.optional_desk()? {
                    if let Some(area) = desk.areas.iter().find(|a| a.task == Some(d.row.id)) {
                        if let Some(pages) = v["pages"].as_array_mut() {
                            pages.extend(self.task_desk_pages(&desk, area.id)?);
                        }
                        if let Some(notes) = v["notes"].as_array_mut() {
                            notes.extend(self.task_notes(&desk, &id)?);
                        }
                    }
                }
                v["sessions"] = json!(self
                    .session_metadata()?
                    .iter()
                    .filter(|s| s.task == id)
                    .map(agent_value)
                    .collect::<Vec<_>>());
                v["github"] = json!(github_links(&d.github));
                Ok(v)
            }
            TasksList(p) => {
                if !enabled {
                    return Ok(json!({"tasks":[]}));
                }
                let area =
                    (p.area.is_some() || self.caller.space.is_some()).then_some(self.scope.space);
                let project = p
                    .project
                    .as_ref()
                    .map(|v| self.project(v, area).map(|p| p.id))
                    .transpose()?;
                let view = match p.view {
                    Some(ct::TaskView::Upcoming) => TaskView::Upcoming { days: 7 },
                    Some(ct::TaskView::Inbox) => TaskView::Inbox,
                    Some(ct::TaskView::Agents) => TaskView::AgentWork,
                    Some(ct::TaskView::Today) => TaskView::Today,
                    None if project.is_some() => TaskView::Project,
                    None => TaskView::Search,
                };
                let page = self.task_page(
                    view,
                    area,
                    project,
                    p.cursor.as_ref().map(|c| c.as_str().into()),
                    p.limit.0 as u16,
                )?;
                let sessions = self.session_metadata()?;
                let rows = page
                    .sections
                    .into_iter()
                    .flat_map(|s| s.rows)
                    .filter(|r| {
                        self.caller
                            .task
                            .as_ref()
                            .is_none_or(|id| r.id.to_string() == *id)
                            && p.state.is_none_or(|s| json!(s) == json!(r.status))
                            && p.owner.is_none_or(|o| json!(o) == json!(r.owner))
                    })
                    .map(|r| self.list_row(&r, &sessions))
                    .collect::<Result<Vec<_>>>()?;
                Ok(json!({"tasks":rows,"cursor":page.next}))
            }
            InboxList(_) | NeedsList(_) => {
                let kind = match a {
                    InboxList(p) => p.kind.map(inbox_kind),
                    _ => Some(zephium_core::inbox::InboxKind::NeedsYou),
                };
                let live = self.live_inbox()?;
                let mut values = Vec::new();
                let mut cursor = None;
                loop {
                    let zephium_ipc::system::InboxReplyV1::Page { sections, next, .. } = sys
                        .inbox_page(kind, cursor.as_deref(), 100, &live)
                        .map_err(|_| Error::Unavailable)?
                    else {
                        return Err(Error::Unavailable);
                    };
                    for item in sections
                        .into_iter()
                        .flat_map(|s| s.groups)
                        .flat_map(|g| g.members)
                    {
                        if !self.visible_item(&item) {
                            continue;
                        }
                        let labels = item
                            .options
                            .iter()
                            .map(|o| match &o.label {
                                zephium_core::inbox::OptionLabel::Text(s) => s.clone(),
                                label => {
                                    json!(label).as_str().unwrap_or_default().replace('_', " ")
                                }
                            })
                            .collect::<Vec<_>>();
                        values.push(json!({
                            "kind": item.kind, "title": item.title,
                            "detail": {"text": item.detail, "untrusted": item.untrusted},
                            "task": item.task,"area":item.area, "options":labels,
                        }));
                        if values.len() == 100 {
                            break;
                        }
                    }
                    if next.is_none() || values.len() == 100 {
                        break;
                    }
                    cursor = next;
                }
                Ok(json!(values))
            }
            Today(_) | Status(_) => {
                let needs = self.needs_count()?;
                if !enabled {
                    return Ok(if matches!(a, Status(_)) {
                        json!({"profile":self.scope.profile,"space":self.scope.space,"app_version":self.services.version,"running":0,"needs_you":needs,"due_today":0})
                    } else {
                        json!({"sections":[],"needs_you":needs})
                    });
                }
                if matches!(a, Status(_))
                    && (self.caller.space.is_some() || self.caller.task.is_some())
                {
                    let (counts, running) = sys
                        .scoped_counts(self.scope.space, self.caller.task.as_deref())
                        .map_err(err)?;
                    return Ok(
                        json!({"profile": self.scope.profile,"space":self.scope.space,"app_version":self.services.version,"running":running,"needs_you":needs,"due_today":counts.today}),
                    );
                }
                let page = self.task_page(
                    TaskView::Today,
                    self.caller.space.as_ref().map(|_| self.scope.space),
                    None,
                    None,
                    100,
                )?;
                if matches!(a, Status(_)) {
                    return Ok(
                        json!({"profile":self.scope.profile,"space":self.scope.space,"app_version":self.services.version,"running":page.counts.running,"needs_you":needs,"due_today":page.counts.today}),
                    );
                }
                let sessions = self.session_metadata()?;
                let sections = page
                    .sections
                    .iter()
                    .map(|s| {
                        let rows = s
                            .rows
                            .iter()
                            .filter(|r| {
                                self.caller
                                    .task
                                    .as_deref()
                                    .is_none_or(|id| r.id.to_string() == id)
                            })
                            .map(|r| self.list_row(r, &sessions))
                            .collect::<Result<Vec<_>>>()?;
                        let total = if self.caller.task.is_some() {
                            rows.len() as u32
                        } else {
                            s.total
                        };
                        Ok(json!({"key":s.key,"total":total,"rows":rows}))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(json!({"sections":sections,"needs_you":needs}))
            }
            _ => Err(Error::Invalid),
        }
    }
}
