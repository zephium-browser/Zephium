use super::*;
use std::sync::mpsc::sync_channel;
use std::time::Duration;
use zephium_core::{
    ids::ResourceId,
    resources::*,
    work::{
        desk::{DeskCall, DeskContents, DeskReply},
        port::{WorkReply, WorkRequest},
        WorkAreaId, WorkCommandId, WorkError,
    },
};

struct ProjectedTask {
    value: Value,
    finished: bool,
}

impl Context<'_> {
    fn environment(
        &self,
        call: WorkEnvironmentCall,
        browser_available: bool,
        note_available: bool,
    ) -> Result<WorkEnvironmentReply> {
        let reply = self
            .shell
            .desk_store(
                self.scope.profile,
                WorkRequest::Environment {
                    call,
                    space_available: true,
                    browser_available,
                    note_available,
                },
            )
            .map_err(|e| match e {
                WorkError::Conflict => Error::Conflict,
                WorkError::NotFound => Error::NotFound,
                WorkError::Invalid => Error::Invalid,
                WorkError::Capacity => Error::Busy,
                _ => Error::Unavailable,
            })?;
        match reply {
            WorkReply::Environment(r) => Ok(r),
            _ => Err(Error::Unavailable),
        }
    }
    pub(super) fn desk(&self) -> Result<Box<WorkEnvironmentSnapshot>> {
        let WorkEnvironmentReply::Page { selected, .. } = self.environment(
            WorkEnvironmentCall::List {
                space: self.scope.space,
                after: None,
                limit: 1,
            },
            false,
            false,
        )?
        else {
            return Err(Error::Unavailable);
        };
        match self.environment(
            WorkEnvironmentCall::Read {
                id: selected.ok_or(Error::NotFound)?,
            },
            false,
            false,
        )? {
            WorkEnvironmentReply::Snapshot { snapshot }
                if snapshot.profile == self.scope.profile && snapshot.space == self.scope.space =>
            {
                Ok(snapshot)
            }
            _ => Err(Error::Conflict),
        }
    }
    pub(super) fn optional_desk(&self) -> Result<Option<Box<WorkEnvironmentSnapshot>>> {
        match self.desk() {
            Ok(d) => Ok(Some(d)),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub(super) fn ensure_desk(&mut self) -> Result<()> {
        self.shell
            .desk_ensure(self.scope.profile, self.scope.space)
            .map(|_| ())
            .map_err(|_| Error::Unavailable)
    }
    fn changed(&self, desk: &WorkEnvironmentSnapshot) {
        (self.shell.emit)(super::super::Projection::WorkEnvironmentChanged(
            zephium_ipc::work::WorkEnvironmentChangedV1 {
                profile: self.caller.profile.id.clone(),
                environment: desk.id,
            },
        ));
    }
    fn edit(
        &self,
        desk: &WorkEnvironmentSnapshot,
        edit: WorkEnvironmentEdit,
    ) -> Result<Box<WorkEnvironmentSnapshot>> {
        let tab = matches!(&edit,WorkEnvironmentEdit::Add{reference:WorkEnvironmentReference::Browser{tab},..} if self.shell.profile_of_item(*tab)==Some(self.scope.profile));
        let note = matches!(&edit,WorkEnvironmentEdit::Add{reference:WorkEnvironmentReference::Resource{resource},..} if self.note_read(&resource.to_string()).is_ok());
        let reply = self.environment(
            WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent: WorkEnvironmentIntent::Edit {
                    id: desk.id,
                    expected: desk.revision,
                    edit,
                },
            },
            tab,
            note,
        )?;
        if let WorkEnvironmentReply::Applied { snapshot, .. } = reply {
            self.changed(&snapshot);
            Ok(snapshot)
        } else {
            Err(Error::Unavailable)
        }
    }
    pub(super) fn place(
        &self,
        desk: &WorkEnvironmentSnapshot,
        t: &Target,
        reference: WorkEnvironmentReference,
    ) -> Result<Value> {
        let area = t
            .task
            .as_deref()
            .map(|id| WorkAreaId::parse(id).ok_or(Error::Invalid))
            .transpose()?;
        let updated = self.edit(desk, WorkEnvironmentEdit::Add { area, reference })?;
        let added = updated
            .elements
            .iter()
            .find(|entry| !desk.elements.iter().any(|e| e.id == entry.id))
            .ok_or(Error::Conflict)?;
        Ok(json!({"id":added.id}))
    }
    fn checklist(
        &self,
        desk: &WorkEnvironmentSnapshot,
        target: &Target,
        text: &str,
    ) -> Result<Value> {
        use zephium_core::work::desk::{DeskAttachmentEdit, DeskCall, DeskReply, DeskThingKind};
        use zephium_core::work::{artifact::WorkArtifactDataV1, objects::WorkListStyleV1};
        let items = text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|title| serde_json::from_value(json!({"title":title})))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Error::Invalid)?;
        let record = self.mutate(ResourceIntent::Create {
            draft: ResourceDraft {
                title: "Checklist".into(),
                related: vec![],
                pinned: false,
                content: ResourceContent::Object {
                    object: WorkObjectV1 {
                        version: 1,
                        data: WorkArtifactDataV1::List {
                            style: WorkListStyleV1::Todo,
                            items,
                        },
                        evidence: vec![],
                        provenance: None,
                    },
                },
            },
        })?;
        let resource = ResourceId::parse(&record.id).ok_or(Error::Unavailable)?;
        let reply = self.shell.desk_store(
            self.scope.profile,
            WorkRequest::Desk {
                space_available: true,
                call: DeskCall::CanvasAttachment {
                    id: desk.id,
                    space: self.scope.space,
                    command: WorkCommandId::generate(),
                    edit: DeskAttachmentEdit::Add {
                        resource_kind: DeskThingKind::Checklist,
                        resource,
                        at: None,
                    },
                    note: Ok(false),
                },
            },
        );
        let fresh = self.desk()?;
        if fresh.id != desk.id {
            return Err(Error::Conflict);
        }
        let element=fresh.elements.iter().find(|e|matches!(e.reference,WorkEnvironmentReference::DeskResource{resource:r,..} if r==resource));
        let Some(element) = element else {
            self.mutate(ResourceIntent::Trash {
                id: record.id,
                expected_revision: record.revision,
            })?;
            return Err(
                if matches!(reply, Ok(WorkReply::Desk(DeskReply::CanvasApplied { .. }))) {
                    Error::Conflict
                } else {
                    Error::Unavailable
                },
            );
        };
        if let Some(area) = &target.task {
            self.edit(
                &fresh,
                WorkEnvironmentEdit::AssignArea {
                    element: element.id,
                    area: Some(WorkAreaId::parse(area).ok_or(Error::Invalid)?),
                },
            )?;
        } else {
            self.changed(&fresh)
        }
        Ok(json!({"id":element.id}))
    }
    fn record(&self, call: ResourceCall) -> Result<ResourceRecord> {
        if !call.validate() {
            return Err(Error::Invalid);
        }
        let (tx, rx) = sync_channel(1);
        let profile = self.scope.profile;
        let notify = self.services.resource_changed.clone();
        self.shell.store.resource_call(
            profile,
            call,
            Box::new(move |v| {
                if let ResourceResponse::Applied { record, .. } = &v {
                    notify(profile, record)
                }
                let _ = tx.send(v);
            }),
        );
        match rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| Error::Unavailable)?
        {
            ResourceResponse::Record { record } | ResourceResponse::Applied { record, .. } => {
                Ok(record)
            }
            ResourceResponse::Error { error } => Err(match error {
                ResourceError::Conflict => Error::Conflict,
                ResourceError::Invalid => Error::Invalid,
                ResourceError::NotFound => Error::NotFound,
                ResourceError::Capacity => Error::Busy,
                _ => Error::Unavailable,
            }),
            _ => Err(Error::Unavailable),
        }
    }
    fn mutate(&self, intent: ResourceIntent) -> Result<ResourceRecord> {
        self.record(ResourceCall::Mutate {
            command: Box::new(ResourceCommand {
                version: 1,
                request_id: ResourceId::generate().to_string(),
                intent,
            }),
        })
    }
    pub(super) fn linked(&self, area: &WorkArea) -> Result<ResourceRecord> {
        let r = self.record(ResourceCall::Get {
            id: area.task.ok_or(Error::NotFound)?.to_string(),
        })?;
        if r.trashed || r.draft.kind() != ResourceKind::Task {
            return Err(Error::NotFound);
        }
        Ok(r)
    }
    pub(super) fn discard_start_task(&self, id: WorkAreaId) -> Result<()> {
        let desk = self.desk()?;
        let area = desk
            .areas
            .iter()
            .find(|a| a.id == id)
            .ok_or(Error::Conflict)?;
        self.remove_task(&desk, area)
    }
    fn remove_task(&self, d: &WorkEnvironmentSnapshot, area: &WorkArea) -> Result<()> {
        let r = self.linked(area)?;
        let trashed = self.mutate(ResourceIntent::Trash {
            id: r.id,
            expected_revision: r.revision,
        })?;
        if let Err(error) = self.edit(d, WorkEnvironmentEdit::RemoveArea { area: area.id }) {
            let fresh = self.desk()?;
            if fresh.id != d.id || fresh.areas.iter().any(|a| a.id == area.id) {
                self.mutate(ResourceIntent::Restore {
                    id: trashed.id,
                    expected_revision: trashed.revision,
                })?;
                return Err(error);
            }
        }
        Ok(())
    }
    pub(super) fn create_task(
        &self,
        d: &WorkEnvironmentSnapshot,
        p: &ct::CreateTask,
    ) -> Result<Value> {
        let actor = if self.caller.kind == ClientKind::Cli {
            TaskOwner::You
        } else {
            TaskOwner::Agent
        };
        let owner = match p.owner {
            Some(ct::Owner::Agent) => TaskOwner::Agent,
            Some(ct::Owner::You) => TaskOwner::You,
            None => actor,
        };
        let record = self.mutate(ResourceIntent::Create {
            draft: ResourceDraft {
                title: p.title.as_str().into(),
                related: vec![],
                pinned: false,
                content: ResourceContent::Task {
                    description: String::new(),
                    next_action: p.next.as_ref().map(|n| n.as_str().to_owned()),
                    completed: false,
                    due_date: p.due.as_ref().map(|d| d.as_str().into()),
                    due_time: None,
                    status: TaskState::Ready,
                    owner,
                    origin: if actor == TaskOwner::You {
                        TaskOrigin::You
                    } else {
                        TaskOrigin::Agent { session: None }
                    },
                    area: Some(self.scope.space),
                    project: None,
                    agent: None,
                    repeat: None,
                    reminders: vec![],
                    context: None,
                    work: None,
                    sort_key: None,
                    details: Default::default(),
                },
            },
        })?;
        let resource = ResourceId::parse(&record.id).ok_or(Error::Unavailable)?;
        let proposal = self.edit(
            d,
            WorkEnvironmentEdit::CreateArea {
                title: record.draft.title.clone(),
                task: Some(resource),
            },
        );
        let verified = match proposal {
            Ok(desk) => desk,
            Err(e) => {
                let fresh = self.desk()?;
                if fresh.id != d.id {
                    return Err(Error::Conflict);
                }
                if !fresh.areas.iter().any(|a| a.task == Some(resource)) {
                    self.mutate(ResourceIntent::Trash {
                        id: record.id,
                        expected_revision: record.revision,
                    })?;
                    return Err(e);
                }
                fresh
            }
        };
        let area = verified
            .areas
            .iter()
            .find(|a| a.task == Some(resource))
            .ok_or(Error::Conflict)?;
        self.task_value(d, area, &record, &[]).map(|r| r.value)
    }
    fn contents(&self, desk: &WorkEnvironmentSnapshot) -> Result<Box<DeskContents>> {
        match self.shell.desk_store(
            self.scope.profile,
            WorkRequest::Desk {
                space_available: true,
                call: DeskCall::Contents { id: desk.id },
            },
        ) {
            Ok(WorkReply::Desk(DeskReply::Contents(c)))
                if c.id == desk.id && c.space == self.scope.space =>
            {
                Ok(c)
            }
            _ => Err(Error::Unavailable),
        }
    }

    fn page(
        &self,
        reference: &WorkEnvironmentReference,
        contents: Option<&DeskContents>,
    ) -> Option<Value> {
        let (title, host) = match reference {
            WorkEnvironmentReference::Link { url, title } => {
                (title, url::Url::parse(url).ok()?.host_str()?.to_owned())
            }
            WorkEnvironmentReference::Browser { tab } => {
                let state = self.shell.items.tab(*tab)?;
                (&state.title, state.url.as_ref()?.host_str()?.to_owned())
            }
            WorkEnvironmentReference::DeskPage { page } => {
                let row = contents?.pages.iter().find(|p| p.id == *page)?;
                (&row.title, row.host.clone())
            }
            _ => return None,
        };
        Some(json!({"title":title, "host":host}))
    }

    fn thing_title(
        &self,
        reference: &WorkEnvironmentReference,
        contents: Option<&DeskContents>,
    ) -> String {
        use WorkEnvironmentReference::*;
        match reference {
            Link { title, .. } => title.clone(),
            Folder { name, .. } => name.clone(),
            Browser { tab } => self
                .shell
                .items
                .tab(*tab)
                .map(|t| t.title.clone())
                .unwrap_or_default(),
            DeskPage { page } => contents
                .and_then(|c| c.pages.iter().find(|p| p.id == *page))
                .map(|p| p.title.clone())
                .unwrap_or_default(),
            Search { search } => contents
                .and_then(|c| c.searches.iter().find(|s| s.id == *search))
                .map(|s| s.text.clone())
                .unwrap_or_default(),
            Resource { resource } | DeskResource { resource, .. } => {
                let id = resource.to_string();
                self.record(ResourceCall::Get { id: id.clone() })
                    .map(|r| r.draft.title)
                    .or_else(|_| self.note_read(&id).map(|n| n.summary.title))
                    .unwrap_or_default()
            }
            Objective { objective } => match self
                .shell
                .desk_store(self.scope.profile, WorkRequest::Read { id: *objective })
            {
                Ok(WorkReply::Snapshot(p)) => p.objective.chars().take(120).collect(),
                _ => String::new(),
            },
            Artifact {
                objective,
                execution,
                artifact,
            }
            | Subject {
                objective,
                execution,
                artifact,
                ..
            }
            | Finding {
                objective,
                execution,
                artifact,
                ..
            }
            | Source {
                objective,
                execution,
                artifact,
                ..
            } => {
                match self.shell.desk_store(
                    self.scope.profile,
                    WorkRequest::RuntimeRead { id: *objective },
                ) {
                    Ok(WorkReply::Runtime(p)) => p
                        .executions
                        .iter()
                        .find(|r| r.id == *execution)
                        .and_then(|r| r.artifacts.iter().find(|a| a.id == *artifact))
                        .map(|a| a.title.clone())
                        .unwrap_or_default(),
                    _ => String::new(),
                }
            }
        }
    }

    fn all_tasks(&self, d: &WorkEnvironmentSnapshot) -> Result<Vec<Value>> {
        Ok(self.task_rows(d)?.into_iter().map(|r| r.value).collect())
    }

    fn task_rows(&self, d: &WorkEnvironmentSnapshot) -> Result<Vec<ProjectedTask>> {
        let sessions = self.session_metadata()?;
        d.areas
            .iter()
            .filter(|a| a.task.is_some())
            .filter_map(|a| match self.linked(a) {
                Ok(r) => Some(self.task_value(d, a, &r, &sessions)),
                Err(Error::NotFound) => None,
                Err(e) => Some(Err(e)),
            })
            .collect()
    }
    fn session_metadata(&self) -> Result<Vec<app::SessionSummary>> {
        if !self
            .caller
            .scopes
            .iter()
            .any(|(s, _)| s == zephium_control::Scope::AgentsRead)
        {
            return Ok(vec![]);
        }
        self.sessions(self.caller.task.as_deref())
    }
    fn needs(&self) -> Result<Vec<Value>> {
        if !self
            .caller
            .scopes
            .allows(zephium_control::Scope::NeedsRead, None)
        {
            return Ok(vec![]);
        }
        let asks = self
            .services
            .agents
            .needs(&self.agent_caller())
            .map_err(error)?;
        let (confirms, pairs) = self.services.needs.snapshot(self.scope.profile);
        Ok(asks.into_iter().map(|n|json!({"id":n.request,"kind":"agent","summary":n.summary,"task":n.task,"session":n.session})).chain(confirms.into_iter().map(|c|json!({"id":c.id,"kind":"confirm","summary":c.detail}))).chain(pairs.into_iter().map(|p|json!({"id":p.id,"kind":"pair","summary":p.name}))).collect())
    }
    pub(super) fn desk_action(&mut self, a: &Action, t: &Target) -> Result<Value> {
        if let Action::TimeRead(p) = a {
            return self.time(p.range);
        }
        if matches!(a, Action::NeedsList(_)) {
            return Ok(Value::Array(self.needs()?));
        }
        if matches!(a, Action::TasksCreate(_) | Action::DeskAdd(_)) {
            self.ensure_desk()?
        }
        let Some(d) = self.optional_desk()? else {
            return match a {
                Action::DeskRead(_) => Ok(json!({"space":self.scope.space,"cards":[],"things":[]})),
                Action::TasksList(_) => Ok(json!({"tasks":[]})),
                Action::Status(_) => Ok(
                    json!({"profile":self.caller.profile.id,"space":self.scope.space,"app_version":self.services.version,"running":0,"due_today":0,"needs_you":self.needs()?.len()}),
                ),
                Action::Today(_) => Ok(
                    json!({"running":[],"finished":[],"due":[],"needs_you":self.needs()?,"time":if self.caller.scopes.allows(zephium_control::Scope::TimeRead,None){self.time(ct::TimeRange::Today).ok()}else{None}}),
                ),
                Action::SearchLocal(p) => self.search(None, p),
                _ => Err(Error::NotFound),
            };
        };

        let area = || {
            d.areas
                .iter()
                .find(|a| Some(a.id.to_string()) == t.task)
                .ok_or(Error::NotFound)
        };
        match a {
            Action::TasksCreate(p) => self.create_task(&d, p),
            Action::TasksUpdate(p) => {
                let area = area()?;
                let mut r = self.linked(area)?;
                if p.expect_revision
                    .is_some_and(|v| v.to_string() != r.revision)
                {
                    return Err(Error::Conflict);
                }
                let rename = p
                    .title
                    .as_ref()
                    .is_some_and(|title| title.as_str() != area.title);
                let original = rename.then(|| r.draft.clone());
                let ResourceContent::Task {
                    next_action,
                    status,
                    completed,
                    due_date,
                    due_time,
                    ..
                } = &mut r.draft.content
                else {
                    return Err(Error::NotFound);
                };
                if let Some(title) = &p.title {
                    r.draft.title = title.as_str().into()
                }
                if let Some(next) = &p.next {
                    *next_action = (!next.as_str().is_empty()).then(|| next.as_str().into())
                }
                if let ct::DueChange::Set(date) = &p.due {
                    *due_date = date.as_ref().map(|v| v.as_str().into());
                    if date.is_none() {
                        *due_time = None
                    }
                }
                if let Some(state) = p.state {
                    *status = match state {
                        ct::EditableState::Done => TaskState::Done,
                        ct::EditableState::Waiting => TaskState::Waiting,
                        ct::EditableState::Todo => TaskState::Ready,
                    };
                    *completed = *status == TaskState::Done
                }
                let r = self.mutate(ResourceIntent::Replace {
                    id: r.id,
                    expected_revision: r.revision,
                    draft: r.draft,
                })?;
                if let Some(original) = original {
                    let title = r.draft.title.clone();
                    if let Err(error) = self.edit(
                        &d,
                        WorkEnvironmentEdit::RenameArea {
                            area: area.id,
                            title: title.clone(),
                        },
                    ) {
                        let fresh = self.desk()?;
                        if fresh.id != d.id
                            || !fresh
                                .areas
                                .iter()
                                .any(|a| a.id == area.id && a.title == title)
                        {
                            self.mutate(ResourceIntent::Replace {
                                id: r.id,
                                expected_revision: r.revision,
                                draft: original,
                            })?;
                            return Err(error);
                        }
                    }
                } else {
                    self.changed(&d);
                }
                self.task_value(&d, area, &r, &self.session_metadata()?)
                    .map(|r| r.value)
            }
            Action::TasksDelete(_) => {
                let area = area()?;
                self.remove_task(&d, area)?;
                Ok(json!({"ok":true}))
            }
            Action::DeskFocus(_) => {
                let area = area()?;
                self.linked(area)?;
                let mut view = d.view.clone();
                view.focus = Some(WorkStageFocus::Area { area: area.id });
                match self.environment(
                    WorkEnvironmentCall::Checkpoint {
                        id: d.id,
                        expected: d.view.revision,
                        view,
                    },
                    false,
                    false,
                )? {
                    WorkEnvironmentReply::Checkpointed { snapshot, .. } => {
                        if let Some(effects) = self.shell.show_home() {
                            self.shell.apply(effects);
                        } else {
                            return Err(Error::Unavailable);
                        }
                        self.changed(&snapshot);
                        Ok(json!({"ok":true}))
                    }
                    _ => Err(Error::Unavailable),
                }
            }
            Action::DeskAdd(p) => match p.kind {
                ct::DeskKind::Page => {
                    let url = p.url.as_ref().ok_or(Error::Invalid)?.as_str();
                    let parsed = url::Url::parse(url).map_err(|_| Error::Invalid)?;
                    self.place(
                        &d,
                        t,
                        WorkEnvironmentReference::Link {
                            url: url.into(),
                            title: parsed.host_str().ok_or(Error::Invalid)?.into(),
                        },
                    )
                }
                ct::DeskKind::Note => {
                    let r =
                        self.create_note(p.text.as_ref().map_or("", ct::NoteText::as_str), None)?;
                    self.place(
                        &d,
                        t,
                        WorkEnvironmentReference::Resource {
                            resource: ResourceId::parse(&r.id).ok_or(Error::Invalid)?,
                        },
                    )
                }
                ct::DeskKind::Checklist => {
                    self.checklist(&d, t, p.text.as_ref().map_or("", ct::NoteText::as_str))
                }
            },
            Action::TasksRead(_) => {
                let area = area()?;
                let r = self.linked(area)?;
                let sessions = self.session_metadata()?;
                let mut v = self.task_value(&d, area, &r, &sessions)?.value;
                let ResourceContent::Task {
                    description,
                    details,
                    ..
                } = &r.draft.content
                else {
                    return Err(Error::NotFound);
                };
                v["description"] = json!(description);
                v["steps"] = json!(details
                    .steps
                    .iter()
                    .map(|s| json!({"title":s.title,"done":s.completed}))
                    .collect::<Vec<_>>());
                v["notes"] = Value::Array(self.task_notes(&d, area.id)?);
                let members = d.elements.iter().filter(|e| e.area == Some(area.id));
                let contents = members
                    .clone()
                    .any(|e| matches!(e.reference, WorkEnvironmentReference::DeskPage { .. }))
                    .then(|| self.contents(&d))
                    .transpose()?;
                v["pages"] = Value::Array(
                    members
                        .filter_map(|e| self.page(&e.reference, contents.as_deref()))
                        .collect(),
                );
                v["sessions"] = json!(sessions
                    .iter()
                    .filter(|s| s.task == area.id.to_string())
                    .map(agent_value)
                    .collect::<Vec<_>>());
                Ok(v)
            }
            Action::TasksList(p) => {
                let rows = self.all_tasks(&d)?;
                let rows = rows
                    .into_iter()
                    .filter(|v| {
                        p.owner.is_none_or(|s| json!(s) == v["owner"])
                            && p.state.is_none_or(|s| json!(s) == v["state"])
                    })
                    .collect::<Vec<_>>();
                let start = match &p.cursor {
                    None => 0,
                    Some(id) => {
                        rows.iter()
                            .position(|r| r["id"] == id.as_str())
                            .ok_or(Error::Invalid)?
                            + 1
                    }
                };
                let end = (start + p.limit.0 as usize).min(rows.len());
                let cursor = (end < rows.len()).then(|| &rows[end - 1]["id"]);
                Ok(json!({"tasks":&rows[start..end],"cursor":cursor}))
            }
            Action::DeskRead(_) => {
                let tasks = self.all_tasks(&d)?;
                let focus = d.view.focus.as_ref().and_then(|f| match f {
                    WorkStageFocus::Area { area } => Some(area.to_string()),
                    _ => None,
                });
                let cards = tasks
                    .iter()
                    .map(|r| json!({"task":r["id"],"title":r["title"],"state":r["state"]}))
                    .collect::<Vec<_>>();
                let contents = d
                    .elements
                    .iter()
                    .any(|e| {
                        matches!(
                            e.reference,
                            WorkEnvironmentReference::DeskPage { .. }
                                | WorkEnvironmentReference::Search { .. }
                        )
                    })
                    .then(|| self.contents(&d))
                    .transpose()?;
                let things = d.elements.iter().map(|e| {
                    let kind = json!(e.reference)["kind"].take();
                    json!({"id":e.id, "kind":kind, "title":self.thing_title(&e.reference, contents.as_deref())})
                }).collect::<Vec<_>>();
                Ok(
                    json!({"space":self.scope.space,"stage":tasks.iter().find(|r|focus.as_deref()==r["id"].as_str()),"cards":cards,"things":things}),
                )
            }
            Action::Status(_) | Action::Today(_) => {
                let rows = self.task_rows(&d)?;
                let today = jiff::Zoned::now().date().to_string();
                let due = rows
                    .iter()
                    .map(|r| &r.value)
                    .filter(|r| r["due"] == today && r["state"] != "done")
                    .collect::<Vec<_>>();
                let running = rows
                    .iter()
                    .map(|r| &r.value)
                    .filter(|r| r["state"] == "running")
                    .collect::<Vec<_>>();
                let needs = self.needs()?;
                if matches!(a, Action::Status(_)) {
                    return Ok(
                        json!({"profile":self.caller.profile.id,"space":self.scope.space,"app_version":self.services.version,"running":running.len(),"due_today":due.len(),"needs_you":needs.len()}),
                    );
                }
                let finished = rows
                    .iter()
                    .filter(|r| r.finished)
                    .map(|r| &r.value)
                    .collect::<Vec<_>>();
                Ok(
                    json!({"running":running,"needs_you":needs,"due":due,"finished":finished,"time":if self.caller.scopes.allows(zephium_control::Scope::TimeRead,None){self.time(ct::TimeRange::Today).ok()}else{None}}),
                )
            }
            Action::SearchLocal(p) => self.search(Some(&d), p),
            _ => Err(Error::Invalid),
        }
    }
    fn search(&self, d: Option<&WorkEnvironmentSnapshot>, p: &ct::LocalSearch) -> Result<Value> {
        let want = |k| p.kinds.as_ref().is_none_or(|v| v.contains(&k));
        let query = p.query.as_str().to_lowercase();
        let mut hits = vec![];
        if want(ct::SearchKind::Task) {
            for r in d
                .map(|d| self.all_tasks(d))
                .transpose()?
                .unwrap_or_default()
            {
                if r["title"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&query))
                {
                    hits.push(json!({"kind":"task","id":r["id"],"title":r["title"]}))
                }
            }
        }
        if want(ct::SearchKind::Note) {
            for r in self.note_page(&query, None, p.limit.0 as u16)?.0 {
                hits.push(json!({"kind":"note","id":r.id,"title":r.title,"snippet":r.preview}));
            }
        }
        if want(ct::SearchKind::Tab) {
            for id in self.shell.space_tab_order(self.scope.space) {
                let r = self.tab(id)?;
                if ["title", "host"].iter().any(|k| {
                    r[k].as_str()
                        .is_some_and(|s| s.to_lowercase().contains(&query))
                }) {
                    hits.push(json!({"kind":"tab","id":id,"title":r["title"],"host":r["host"]}))
                }
            }
        }
        if want(ct::SearchKind::History) {
            for h in self
                .shell
                .store
                .search_history(self.scope.profile, &query, p.limit.0)
            {
                if let Ok(url) = url::Url::parse(&h.url) {
                    if !h.title.to_lowercase().contains(&query)
                        && !url
                            .host_str()
                            .is_some_and(|host| host.to_lowercase().contains(&query))
                    {
                        continue;
                    }
                    hits.push(json!({"kind":"history","id":h.last_visit.to_string(),"title":h.title,"host":url.host_str()}))
                }
            }
        }
        hits.truncate(p.limit.0 as usize);
        Ok(Value::Array(hits))
    }
    fn time(&self, range: ct::TimeRange) -> Result<Value> {
        let days = if range == ct::TimeRange::Week { 7 } else { 1 };
        let day = super::super::time::local_day(jiff::Timestamp::now().as_millisecond())
            - i64::from(days - 1);
        let (tx, rx) = sync_channel(1);
        let (fx, fr) = sync_channel(1);
        if !self.shell.store.time_report(
            self.scope.profile,
            zephium_core::time::TimeQuery {
                from_hour: day * 24,
                bucket_hours: 24,
                buckets: days,
                site: None,
            },
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
        ) || !self.shell.store.focus_days(
            day,
            days,
            Box::new(move |v| {
                let _ = fx.send(v);
            }),
        ) {
            return Err(Error::Unavailable);
        }
        let report = rx
            .recv_timeout(Duration::from_secs(2))
            .ok()
            .flatten()
            .ok_or(Error::Unavailable)?;
        let focus = fr
            .recv_timeout(Duration::from_secs(2))
            .ok()
            .flatten()
            .ok_or(Error::Unavailable)?;
        Ok(
            json!({"range":range,"focus_min":focus.iter().map(|b|b.focused_ms).sum::<i64>()/60000,"total_min":report.buckets.iter().map(|b|b.browse_ms+b.work_ms).sum::<i64>()/60000,"sites":report.sites.into_iter().take(20).map(|s|json!({"host":s.site,"min":s.spent_ms/60000})).collect::<Vec<_>>()}),
        )
    }
}

impl Context<'_> {
    fn task_value(
        &self,
        desk: &WorkEnvironmentSnapshot,
        area: &WorkArea,
        r: &ResourceRecord,
        sessions: &[app::SessionSummary],
    ) -> Result<ProjectedTask> {
        let ResourceContent::Task {
            next_action,
            completed,
            due_date,
            owner,
            status,
            ..
        } = &r.draft.content
        else {
            return Err(Error::NotFound);
        };
        let attached = sessions
            .iter()
            .filter(|s| s.task == area.id.to_string())
            .collect::<Vec<_>>();
        let latest_agent = attached
            .iter()
            .filter_map(|s| {
                let at = s
                    .updated_at
                    .parse::<jiff::Timestamp>()
                    .ok()?
                    .as_millisecond();
                Some((u64::try_from(at).ok()?, s.finished))
            })
            .max_by_key(|(at, _)| *at);
        let mut latest_work = None;
        let mut needs = attached.iter().any(|s| {
            matches!(
                s.state.0,
                zephium_agents::State::NeedsYou { .. } | zephium_agents::State::Failed(_)
            )
        });
        let mut running = attached.iter().any(|s| {
            matches!(
                s.state.0,
                zephium_agents::State::Working { .. } | zephium_agents::State::Starting(_)
            )
        });
        for item in desk.elements.iter().filter(|e| e.area == Some(area.id)) {
            let WorkEnvironmentReference::Objective { objective } = item.reference else {
                continue;
            };
            use zephium_core::work::{runtime::WorkExecutionStatus as Status, WorkAuthoringStatus};
            let projection = match self.shell.desk_store(
                self.scope.profile,
                WorkRequest::RuntimeRead { id: objective },
            ) {
                Ok(WorkReply::Runtime(p)) => p,
                Err(WorkError::NotFound) => continue,
                _ => return Err(Error::Unavailable),
            };
            let last = projection.executions.last();
            let at = last.map_or(objective.timestamp_ms(), |r| {
                r.artifacts
                    .iter()
                    .map(|a| a.id.timestamp_ms())
                    .fold(r.id.timestamp_ms(), u64::max)
            });
            if latest_work.is_none_or(|(last_at, _)| at >= last_at) {
                latest_work = Some((at, last.is_some_and(|r| r.status == Status::Completed)));
            }
            let mut live = false;
            for run in projection
                .executions
                .iter()
                .filter(|r| !r.status.terminal() && !projection.interrupted.contains(&r.id))
            {
                live = true;
                needs |= run.steps.iter().any(|step| step.waiting_for_human());
            }
            running |= live;
            needs |= last.is_some_and(|r| {
                matches!(r.status, Status::Failed | Status::Interrupted)
                    || projection.interrupted.contains(&r.id)
            });
            needs |= !live
                && (projection.work.status == WorkAuthoringStatus::NeedsInput
                    || last.is_some_and(|r| r.status == Status::NeedsReview));
        }
        let state = if needs {
            "needs_you"
        } else if running {
            "running"
        } else if *completed || *status == TaskState::Done {
            "done"
        } else if *status == TaskState::Waiting {
            "waiting"
        } else {
            "todo"
        };
        let latest = latest_work
            .into_iter()
            .chain(latest_agent)
            .max_by_key(|(at, _)| *at);
        let finished = latest.is_some_and(|(at, done)| {
            done && self
                .services
                .visits
                .since(self.scope.profile, desk.id, area.id)
                .is_some_and(|seen| at > seen)
        });
        Ok(ProjectedTask {
            finished,
            value: json!({"id":area.id,"space":self.scope.space,"title":r.draft.title,"state":state,"owner":if *owner==TaskOwner::You{"you"}else{"agent"},"next":next_action.as_deref().unwrap_or_default(),"due":due_date,"revision":r.revision.parse::<u64>().map_err(|_|Error::Unavailable)?,"updated_at":r.updated_at,"sessions":attached.iter().map(|s|&s.id).collect::<Vec<_>>()}),
        })
    }
}
