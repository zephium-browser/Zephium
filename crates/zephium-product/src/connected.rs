//! Host for zephium-control's authenticated server. No profile-wide legacy
//! operations, arbitrary navigation scripts, effect approvals or client-chosen identities.
use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use zephium_control::{
    catalog::{
        types::Id,
        workspace::{Edit, Match, Read},
        Action, CATALOG_VERSION,
    },
    ports::{
        Access, ActionHost, Caller, Execution, PermissionAnswer, ProfileEvent, Resolution, Target,
    },
    wire::{Error as Refusal, Permission},
    Scope as Right,
};
use zephium_core::{resources::ResourceContent, work::context::WorkContextTabV1};

type Reply<T> = Result<T, Refusal>;
fn refusal(e: Error) -> Refusal {
    match e {
        Error::Missing => Refusal::NotFound,
        Error::Invalid => Refusal::Invalid,
        Error::Conflict => Refusal::Conflict,
        Error::Unavailable => Refusal::Unavailable,
        Error::Capacity => Refusal::TooLarge,
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub client: String,
    pub space: SpaceId,
    pub change: bool,
    pub pages: bool,
    pub workflows: Vec<ResourceId>,
}

struct LiveGrant {
    grant: Grant,
    generation: ResourceId,
    cancel: watch::Sender<bool>,
}
impl Drop for LiveGrant {
    fn drop(&mut self) {
        self.cancel.send_replace(true);
    }
}

type Grants = BTreeMap<(String, SpaceId), LiveGrant>;

/// Run through the native Runner with no pre-approved steps. Cancel and drain
/// on either grant loss. The caller receives a queued receipt, never success.
pub struct WorkflowRequest {
    scope: Scope,
    workflow: Workflow,
    cancel: watch::Receiver<bool>,
    access: Access,
    product: ProductService,
}

impl WorkflowRequest {
    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    /// The host runs Runner::run(id, &[], cancel) for this scope. Never pass
    /// approvals from another run. A withdrawn grant must still settle the run.
    pub async fn drive<T, F: Future<Output = T>>(
        mut self,
        run: impl FnOnce(Scope, ResourceId, watch::Receiver<bool>) -> F,
    ) -> Reply<T> {
        let id = self.workflow.id;
        let View::Workflow(current) = self
            .product
            .read(self.scope, Query::Workflow(id))
            .await
            .map_err(refusal)?
        else {
            return Err(Refusal::NotFound);
        };
        if current.workflow != self.workflow {
            return Err(Refusal::Conflict);
        }
        let caller = self
            .access
            .borrow_and_update()
            .clone()
            .ok_or(Refusal::Unauthorized)?;
        if let Some(task) = caller.task.as_deref() {
            let id = ResourceId::parse(task).ok_or(Refusal::Bound)?;
            let View::Task(t) = self
                .product
                .read(self.scope, Query::Task(id))
                .await
                .map_err(refusal)?
            else {
                return Err(Refusal::Bound);
            };
            if t.context.workspace != self.scope.workspace || t.state.closed() {
                return Err(Refusal::Bound);
            }
        }
        if *self.cancel.borrow()
            || !caller
                .scopes
                .allows(Right::DeskWrite, caller.task.as_deref())
        {
            return Err(Refusal::Scope);
        }
        let (stop, cancel) = watch::channel(false);
        let work = run(self.scope, id, cancel);
        tokio::pin!(work);
        tokio::select! {
            biased;
            _=self.cancel.changed()=>{},
            _=self.access.changed()=>{},
            result=&mut work=>return Ok(result),
        }
        stop.send_replace(true);
        work.await;
        Err(Refusal::Scope)
    }
}

/// The native owner revalidates the live document before returning redacted
/// text. For an answer use the H2 document, never its raw checkpoint or sources.
#[async_trait::async_trait]
pub trait CardReader: Send + Sync {
    async fn read(&self, scope: Scope, card: CardId, changed: Revision) -> Result<String, Error>;
}

#[derive(Clone)]
pub struct WorkspaceControl {
    admit: fn(authority::Caller, &authority::Ask) -> authority::Decision,
    reader: Option<Arc<dyn CardReader>>,
    answers: Option<Arc<dyn CardReader>>,
    profile: ProfileId,
    product: ProductService,
    grants: Arc<Mutex<Grants>>,
    changes: watch::Sender<u64>,
    workflows: mpsc::Sender<WorkflowRequest>,
}

impl WorkspaceControl {
    pub(super) fn profile(&self) -> ProfileId {
        self.profile
    }
    pub fn new(
        profile: ProfileId,
        product: ProductService,
        admit: fn(authority::Caller, &authority::Ask) -> authority::Decision,
    ) -> (Self, mpsc::Receiver<WorkflowRequest>) {
        let (workflows, rx) = mpsc::channel(16);
        (
            Self {
                admit,
                reader: None,
                answers: None,
                profile,
                product,
                grants: Default::default(),
                changes: watch::channel(0).0,
                workflows,
            },
            rx,
        )
    }

    pub fn with_reader(mut self, reader: Arc<dyn CardReader>) -> Self {
        self.answers = Some(reader.clone());
        self.reader = Some(reader);
        self
    }

    pub fn with_answers(mut self, reader: Arc<dyn CardReader>) -> Self {
        self.answers = Some(reader);
        self
    }

    /// The trusted profile owner supplies the exact client ID from ClientRegistry.
    pub async fn grant(&self, grant: Grant) -> Reply<()> {
        if ResourceId::parse(&grant.client).is_none() || grant.workflows.len() > 64 {
            return Err(Refusal::Invalid);
        }
        let scope = Scope {
            profile: self.profile,
            space: grant.space,
            workspace: None,
        };
        if !self
            .product
            .snapshot(scope)
            .await
            .map_err(refusal)?
            .spaces
            .iter()
            .any(|s| s.id == scope.space)
        {
            return Err(Refusal::NotFound);
        }
        let mut grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        let key = (grant.client.clone(), grant.space);
        if grants.len() >= 1024 && !grants.contains_key(&key) {
            return Err(Refusal::Busy);
        }
        grants.insert(
            key,
            LiveGrant {
                grant,
                generation: ResourceId::generate(),
                cancel: watch::channel(false).0,
            },
        );
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
        Ok(())
    }

    pub fn notify_access(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn grant_changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }
    pub fn grants(&self) -> Reply<Vec<Grant>> {
        Ok(self
            .grants
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .values()
            .map(|g| g.grant.clone())
            .collect())
    }

    pub fn revoke(&self, client: String, space: SpaceId) -> Reply<()> {
        self.grants
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .remove(&(client, space));
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
        Ok(())
    }

    fn resolve_grant(&self, caller: &Caller, a: &Action, grants: &Grants) -> Reply<Target> {
        if caller.profile.id != self.profile.to_string() {
            return Err(Refusal::ProfileClosed);
        }
        let (space, workspace) = match a {
            Action::Whoami(_)
            | Action::WorkspaceInspect(zephium_control::catalog::workspace::Inspect {
                request: Read::Spaces,
            }) => {
                return if (self.admit)(
                    authority::Caller::Outside {
                        client: &caller.client,
                        grant: None,
                    },
                    &authority::Ask::Identity,
                ) == authority::Decision::Allowed
                {
                    Ok(Target::default())
                } else {
                    Err(Refusal::Scope)
                }
            }
            Action::WorkspaceInspect(p) => match &p.request {
                Read::Workspaces { space } => (space, None),
                Read::Cards {
                    space, workspace, ..
                }
                | Read::Note {
                    space, workspace, ..
                }
                | Read::Answer {
                    space, workspace, ..
                }
                | Read::Tasks {
                    space, workspace, ..
                }
                | Read::Knowledge {
                    space, workspace, ..
                }
                | Read::Skills { space, workspace }
                | Read::Workflows { space, workspace } => (space, Some(workspace)),
                Read::Spaces => return Err(Refusal::Invalid),
            },
            Action::WorkspacePage(p) => (&p.space, Some(&p.workspace)),
            Action::WorkspaceChange(p) => (&p.space, p.workspace.as_ref()),
            Action::WorkspaceWatch(p) => (&p.space, Some(&p.workspace)),
            _ => return Err(Refusal::Scope),
        };
        let space = SpaceId::parse(space.as_str()).ok_or(Refusal::Invalid)?;
        if caller
            .space
            .as_ref()
            .is_some_and(|s| s != &space.to_string())
        {
            return Err(Refusal::Bound);
        }
        let access = grants
            .get(&(caller.client.clone(), space))
            .ok_or(Refusal::Scope)?;
        let ask = match a {
            Action::WorkspacePage(_) => authority::Ask::Page(space),
            Action::WorkspaceChange(edit) => match &edit.request {
                Edit::Run { workflow } => authority::Ask::Start(space, resource(workflow)?),
                Edit::CreateWorkspace { .. }
                | Edit::OpenPage { .. }
                | Edit::Note { .. }
                | Edit::Connect { .. }
                | Edit::Task { .. }
                | Edit::ProposeCheck { .. }
                | Edit::Propose { .. } => authority::Ask::Change(space),
            },
            Action::WorkspaceWatch(_) | Action::WorkspaceInspect(_) => authority::Ask::Read(space),
            _ => return Err(Refusal::Scope),
        };
        let g = &access.grant;
        let caller_grant = authority::Grant {
            client: &g.client,
            space: g.space,
            pages: g.pages,
            change: g.change,
            workflows: &g.workflows,
        };
        if (self.admit)(
            authority::Caller::Outside {
                client: &caller.client,
                grant: Some(caller_grant),
            },
            &ask,
        ) != authority::Decision::Allowed
        {
            return Err(Refusal::Scope);
        }
        let resource = workspace
            .map(|id| WorkspaceId::parse(id.as_str()).ok_or(Refusal::Invalid))
            .transpose()?;
        Ok(Target {
            space: Some(space.to_string()),
            resource: resource.map(|id| id.to_string()),
            document: Some(access.generation.to_string()),
            task: caller.task.clone(),
            ..Default::default()
        })
    }

    fn dispatch(
        &self,
        w: &mut Worker,
        c: &Caller,
        a: &Action,
        target: &Target,
        auth: Access,
        committing: bool,
    ) -> Reply<Value> {
        let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        if self.resolve_grant(c, a, &grants)? != *target {
            return Err(Refusal::Conflict);
        }
        if matches!(a, Action::Whoami(_)) {
            return Ok(
                json!({"catalog_version":CATALOG_VERSION,"client":c.client,"kind":c.kind,"label":c.label,"profile":c.profile,"scopes":c.scopes,"task":c.task,"space":c.space}),
            );
        }
        let space = match &target.space {
            Some(s) => SpaceId::parse(s).ok_or(Refusal::Invalid)?,
            None => {
                let scope = Scope {
                    profile: self.profile,
                    space: 0.into(),
                    workspace: None,
                };
                let snapshot = w.snapshot(scope).map_err(refusal)?;
                let rows = snapshot
                    .spaces
                    .iter()
                    .filter(|s| {
                        grants.contains_key(&(c.client.clone(), s.id))
                            && c.space.as_ref().is_none_or(|id| *id == s.id.to_string())
                    })
                    .map(|s| json!({"kind":"space","id":s.id,"title":label(&s.name)}))
                    .collect();
                return reply(0, rows, false);
            }
        };
        let g = grants
            .get(&(c.client.clone(), space))
            .ok_or(Refusal::Scope)?;
        let scope = Scope {
            profile: self.profile,
            space,
            workspace: target.resource.as_deref().and_then(WorkspaceId::parse),
        };
        let snapshot = w.snapshot(scope).map_err(refusal)?;
        if !snapshot.spaces.iter().any(|s| s.id == space) {
            return Err(Refusal::NotFound);
        }
        let permit = |right| {
            if c.scopes.allows(right, c.task.as_deref()) {
                Ok(())
            } else {
                Err(Refusal::Scope)
            }
        };
        let revision = snapshot.canvas.as_ref().map_or(snapshot.revision, |v| {
            w.records
                .revision(scope, &g.grant.workflows, v.workspace.changed)
        });
        if let Some(task) = &c.task
            && matches!(a, Action::WorkspaceChange(_))
        {
            let id = ResourceId::parse(task).ok_or(Refusal::Bound)?;
            let View::Task(t) = w.read(scope, Query::Task(id)).map_err(refusal)? else {
                return Err(Refusal::Bound);
            };
            if t.context.workspace != scope.workspace || t.state.closed() {
                return Err(Refusal::Bound);
            }
        }
        let mut rows = Vec::new();
        match a {
            Action::WorkspaceWatch(p) => {
                if p.after < revision {
                    rows.push(json!({"kind":"changed","changed":revision}))
                }
            }
            Action::WorkspacePage(p) => {
                let card = w.card(scope, card(&p.card)?).map_err(refusal)?;
                let CardKind::Page(id) = card.kind else {
                    return Err(Refusal::NotFound);
                };
                let View::Page { title, url, .. } =
                    w.read(scope, Query::Page(id)).map_err(refusal)?
                else {
                    return Err(Refusal::NotFound);
                };
                let page = WorkContextTabV1::from_page(&title, &url).ok_or(Refusal::Private)?;
                if committing
                    && let Some(run) = c.session.as_deref().and_then(ResourceId::parse)
                    && let Some(record) = w.records.sessions.get_mut(&run)
                    && record.session.scope == scope
                {
                    record.page_used(card.id, card.changed).map_err(refusal)?;
                }
                rows.push(json!({"kind":"page","id":card.id,"title":label(&page.title),"text":page.host,"changed":card.changed}));
            }
            Action::WorkspaceInspect(p) => match &p.request {
                Read::Spaces => return Err(Refusal::Invalid),
                Read::Workspaces { .. } => {
                    for v in snapshot.active.iter().filter(|v| v.space == space) {
                        rows.push(json!({"kind":"workspace","id":v.id,"title":label(&v.name),"changed":v.changed}))
                    }
                }
                Read::Cards { after, .. } => {
                    let canvas = snapshot.canvas.ok_or(Refusal::NotFound)?;
                    let start = match after {
                        Some(id) => {
                            canvas
                                .cards
                                .iter()
                                .position(|v| v.id.to_string() == id.as_str())
                                .ok_or(Refusal::NotFound)?
                                + 1
                        }
                        None => 0,
                    };
                    for v in canvas.cards.iter().skip(start).take(101) {
                        let kind = match v.kind {
                            CardKind::Page(_) => "page",
                            CardKind::Note(_) => "note",
                            CardKind::Answer(_) => "answer",
                            CardKind::Calendar => "calendar",
                            CardKind::Table(_) => "table",
                            CardKind::Image(_) => "image",
                            CardKind::File(_) => "file",
                            CardKind::Search(_) => "search",
                            CardKind::AgentSession(_) | CardKind::Objective(_) => "agent",
                            CardKind::Piece(_) => "piece",
                            CardKind::WorkflowBoard(_) => "board",
                            CardKind::Artifact { .. } => "result",
                            CardKind::Task(_) => "task",
                        };
                        let title = match v.kind {
                            CardKind::Page(_)
                                if !g.grant.pages || !c.scopes.allows(Right::PagesRead, None) =>
                            {
                                None
                            }
                            CardKind::Note(_) if !c.scopes.allows(Right::NotesRead, None) => None,
                            _ => label(&v.title),
                        };
                        rows.push(json!({"id":v.id,"kind":kind,"title":title,"changed":v.changed}))
                    }
                }
                Read::Note { card: id, .. } | Read::Answer { card: id, .. } => {
                    let item = w.card(scope, card(id)?).map_err(refusal)?;
                    let key = match (&p.request, item.kind) {
                        (Read::Note { .. }, CardKind::Note(k)) => {
                            permit(Right::NotesRead)?;
                            k
                        }
                        (Read::Answer { .. }, CardKind::Answer(k)) => k,
                        _ => return Err(Refusal::NotFound),
                    };
                    if matches!(item.origin, Origin::Agent(_))
                        && matches!(p.request, Read::Answer { .. })
                    {
                        if self.answers.is_none() {
                            return Err(Refusal::Unavailable);
                        }
                        return reply(
                            revision,
                            vec![
                                json!({"kind":"answer","id":item.id,"title":label(&item.title),"changed":item.changed}),
                            ],
                            false,
                        );
                    }
                    let View::Resource(r) = w.read(scope, Query::Resource(key)).map_err(refusal)?
                    else {
                        return Err(Refusal::NotFound);
                    };
                    let body = match r.draft.content {
                        ResourceContent::Note { document } => document.plain_text(),
                        ResourceContent::Object { object } => object.data.plain_text(),
                        _ => return Err(Refusal::NotFound),
                    };
                    if !safe(&body, 65536) {
                        return Err(Refusal::Private);
                    }
                    rows.push(json!({"kind":"content","id":item.id,"title":label(&item.title),"text":body,"changed":item.changed}));
                }
                Read::Tasks { after, .. } => {
                    permit(Right::TasksRead)?;
                    let mut after = after.as_ref().map(resource).transpose()?;
                    loop {
                        let View::Tasks(tasks) =
                            w.read(scope, Query::Tasks { after }).map_err(refusal)?
                        else {
                            return Err(Refusal::Unavailable);
                        };
                        let last = tasks.len() < 100;
                        after = tasks.last().map(|t| t.id);
                        for t in tasks
                            .into_iter()
                            .filter(|t| t.context.workspace == scope.workspace)
                        {
                            rows.push(json!({"kind":if t.run{"run"}else{"task"},"id":t.id,"title":label(&t.title),"state":t.state,"text":t.due.map(|d|d.to_string()),
                                "plan":if t.run {None} else {Some(task_fields(&t))},
                                "order":w.records.tasks.get(&t.id).map_or(0,|r|r.order),"owner":owner(t.context.owner)}));
                            if rows.len() > 100 {
                                break;
                            }
                        }
                        if last || rows.len() > 100 {
                            break;
                        }
                    }
                }
                Read::Knowledge { query, .. } => {
                    for k in w
                        .library(scope, query.as_ref().map_or("", |q| q.as_str()))
                        .map_err(refusal)?
                        .knowledge
                    {
                        rows.push(json!({"kind":"knowledge","id":k.page.id,"text":k.page.text,"links":k.details.links,"changed":k.details.corrected_ms,
                            "source":label(&k.page.source),"owner":owner(k.page.learned_by),
                            "applies":match k.page.applies{AppliesTo::Profile=>"profile",AppliesTo::Space(_)=>"space",AppliesTo::Workspace(_)=>"workspace"}}))
                    }
                }
                Read::Skills { .. } => {
                    for s in w.library(scope, "").map_err(refusal)?.skills {
                        rows.push(json!({"kind":"skill","title":s.name,"text":s.instructions}))
                    }
                }
                Read::Workflows { .. } => {
                    for flow in w.library(scope, "").map_err(refusal)?.workflows {
                        if g.grant.workflows.contains(&flow.id) {
                            rows.push(json!({"kind":"workflow","id":flow.id,"title":flow.command}))
                        }
                    }
                }
            },
            Action::WorkspaceChange(p) => {
                if p.revision != revision {
                    return Err(Refusal::Conflict);
                }
                let edit = match &p.request {
                    Edit::CreateWorkspace { name } => {
                        CanvasEdit::Intent(Intent::CreateWorkspace(name.as_str().into()))
                    }
                    Edit::OpenPage { url, title } => {
                        permit(Right::TabsWrite)?;
                        if !safe(url.as_str(), 4096) || !safe(title.as_str(), 1024) {
                            return Err(Refusal::Invalid);
                        }
                        CanvasEdit::Intent(Intent::Open {
                            origin: Origin::External,
                            content: Open::Page {
                                title: title.as_str().into(),
                                url: url.as_str().into(),
                            },
                        })
                    }
                    Edit::Note { text } => {
                        permit(Right::NotesWrite)?;
                        if !safe(text.as_str(), 65536) {
                            return Err(Refusal::Invalid);
                        }
                        CanvasEdit::Note {
                            note: None,
                            text: text.as_str().into(),
                        }
                    }
                    Edit::Connect { from, to } => CanvasEdit::Intent(Intent::Connect {
                        from: card(from)?,
                        to: card(to)?,
                        connected: true,
                    }),
                    Edit::Task {
                        title,
                        notes,
                        due,
                        plan,
                        cards,
                    } => {
                        if !c.scopes.allows(Right::TasksWrite, None) {
                            return Err(Refusal::Bound);
                        }
                        if !safe(title.as_str(), 1024)
                            || notes
                                .as_ref()
                                .is_some_and(|n| !n.as_str().is_empty() && !safe(n.as_str(), 65536))
                        {
                            return Err(Refusal::Invalid);
                        }
                        let cards = cards
                            .iter()
                            .flatten()
                            .map(card)
                            .collect::<Reply<Vec<_>>>()?;
                        let mut task = Task {
                            id: ResourceId::generate(),
                            title: title.as_str().into(),
                            notes: notes.as_ref().map_or("", |s| s.as_str()).into(),
                            due: due
                                .as_ref()
                                .map(|d| d.as_str().parse().map_err(|_| Refusal::Invalid))
                                .transpose()?,
                            due_time: None,
                            deadline: None,
                            repeat: None,
                            project: None,
                            plan: Default::default(),
                            state: TaskState::Ready,
                            run: false,
                            review: false,
                            context: TaskContext {
                                workspace: scope.workspace,
                                owner: Owner::Person,
                                cards,
                                source: None,
                                watch: None,
                            },
                        };
                        if let Some(fields) = plan {
                            set_task_fields(&mut task, fields)?;
                        }
                        CanvasEdit::Intent(Intent::SaveTask(Box::new(task)))
                    }
                    Edit::ProposeCheck {
                        task,
                        card: page,
                        selector,
                        quote,
                        condition,
                    } => {
                        if !g.grant.pages {
                            return Err(Refusal::Scope);
                        }
                        permit(Right::PagesRead)?;
                        permit(Right::TasksRead)?;
                        if !c.scopes.allows(Right::TasksWrite, Some(task.as_str())) {
                            return Err(Refusal::Bound);
                        }
                        let item = w.card(scope, card(page)?).map_err(refusal)?;
                        let CardKind::Page(page) = item.kind else {
                            return Err(Refusal::NotFound);
                        };
                        let View::Page { url, .. } =
                            w.read(scope, Query::Page(page)).map_err(refusal)?
                        else {
                            return Err(Refusal::NotFound);
                        };
                        let at = PagePlace {
                            url,
                            selector: selector.as_str().into(),
                            quote: quote.as_ref().map_or("", |q| q.as_str()).into(),
                        };
                        let condition = match condition {
                            Match::Appeared => Condition::Appeared,
                            Match::Below { value } => Condition::Below(*value),
                            Match::Equals { value } => Condition::TextEquals(value.as_str().into()),
                        };
                        let check = Check {
                            task: resource(task)?,
                            watch: Watch { at, condition },
                            source: ReadingSource::Page {
                                card: item.id,
                                changed: item.changed,
                            },
                        };
                        let id = w
                            .propose(scope, Proposal::Check(check), Some(c.client.clone()))
                            .map_err(refusal)?;
                        return reply(
                            revision,
                            vec![json!({"kind":"proposal","id":id,"state":"pending"})],
                            false,
                        );
                    }
                    Edit::Propose {
                        text,
                        source,
                        links,
                    } => {
                        let source = w.card(scope, card(source)?).map_err(refusal)?;
                        let agent = ResourceId::parse(c.session.as_ref().unwrap_or(&c.client))
                            .ok_or(Refusal::Invalid)?;
                        let learning = Learning {
                            text: text.as_str().into(),
                            source: format!("{}@{}", source.id, source.changed),
                            by: Owner::OutsideAgent(agent),
                            applies: AppliesTo::Workspace(scope.workspace.ok_or(Refusal::Invalid)?),
                            links: links
                                .iter()
                                .flatten()
                                .map(resource)
                                .collect::<Reply<Vec<_>>>()?,
                        };
                        let id = w
                            .propose(scope, Proposal::Learn(learning), Some(c.client.clone()))
                            .map_err(refusal)?;
                        return reply(
                            revision,
                            vec![json!({"kind":"proposal","id":id,"state":"pending"})],
                            false,
                        );
                    }
                    Edit::Run { workflow } => {
                        let id = resource(workflow)?;

                        let View::Workflow(detail) =
                            w.read(scope, Query::Workflow(id)).map_err(refusal)?
                        else {
                            return Err(Refusal::NotFound);
                        };
                        self.workflows
                            .try_send(WorkflowRequest {
                                scope,
                                product: self.product.clone(),
                                workflow: detail.workflow,
                                cancel: g.cancel.subscribe(),
                                access: auth,
                            })
                            .map_err(|_| Refusal::Busy)?;
                        return reply(
                            revision,
                            vec![json!({"kind":"workflow","id":id,"state":"queued"})],
                            false,
                        );
                    }
                };
                let op = w.edit(scope, snapshot.revision, edit).map_err(refusal)?;
                for change in op.changes {
                    match change {
                        Change::Card(_, id) => rows.push(json!({"kind":"card","id":id})),
                        Change::Task(id) => rows.push(json!({"kind":"task","id":id})),
                        Change::Workspace(id) if scope.workspace.is_none() => {
                            rows.push(json!({"kind":"workspace","id":id}))
                        }
                        _ => {}
                    }
                }
                return reply(op.revision, rows, false);
            }
            _ => return Err(Refusal::Scope),
        }
        let more = rows.len() > 100;
        rows.truncate(100);
        reply(revision, rows, more)
    }
}

fn task_fields(t: &Task) -> Value {
    let plan = &t.plan;
    let labels: Vec<_> = plan.labels.iter().filter_map(|s| label(s)).collect();
    let steps: Vec<_> = plan
        .steps
        .iter()
        .filter_map(|s| Some(json!({"title":label(&s.title)?,"done":s.completed})))
        .collect();
    json!({"time":t.due_time,"deadline":t.deadline,"priority":plan.priority,"duration":plan.duration,
        "someday":plan.someday,"labels":labels,"steps":steps,"repeat":t.repeat,
        "project":t.project,"heading":plan.heading.as_deref().and_then(label)})
}

fn set_task_fields(
    t: &mut Task,
    fields: &zephium_control::catalog::workspace::TaskFields,
) -> Reply<()> {
    use zephium_core::tasks::TaskStep;
    let plan = &mut t.plan;
    if fields.heading.as_ref().is_some_and(|s| !safe(s, 96))
        || fields
            .labels
            .as_ref()
            .is_some_and(|v| v.len() > 32 || v.iter().any(|s| !safe(s, 96)))
        || fields
            .steps
            .as_ref()
            .is_some_and(|v| v.iter().any(|s| !safe(&s.title, 1024)))
        || fields.time.as_ref().is_some_and(|s| !safe(s, 5))
    {
        return Err(Refusal::Invalid);
    }
    t.project = fields.project.as_ref().map(resource).transpose()?;
    t.due_time = fields.time.clone();
    t.deadline = fields
        .deadline
        .as_ref()
        .map(|d| d.as_str().parse().map_err(|_| Refusal::Invalid))
        .transpose()?;
    t.repeat = serde_json::from_value(json!(fields.repeat)).map_err(|_| Refusal::Invalid)?;
    plan.priority = serde_json::from_value(json!(fields
        .priority
        .unwrap_or(zephium_control::catalog::types::Priority::None)))
    .map_err(|_| Refusal::Invalid)?;
    plan.duration = fields.duration;
    plan.someday = fields.someday.unwrap_or(false);
    plan.heading = fields.heading.clone();
    plan.labels = fields.labels.clone().unwrap_or_default();
    plan.steps = fields
        .steps
        .iter()
        .flatten()
        .map(|s| TaskStep {
            id: ResourceId::generate().to_string(),
            title: s.title.clone(),
            completed: s.done,
        })
        .collect();
    Ok(())
}

fn owner(by: Owner) -> &'static str {
    match by {
        Owner::Person => "person",
        Owner::Agent => "zephium",
        Owner::OutsideAgent(_) => "outside_agent",
        Owner::Workflow(_) => "workflow",
    }
}

fn label(s: &str) -> Option<&str> {
    (safe(s, 1024) && !s.contains("://")).then_some(s)
}
fn reply(revision: i64, rows: Vec<Value>, more: bool) -> Reply<Value> {
    Ok(json!({"revision":revision,"rows":rows,"more":more,"untrusted":true}))
}
fn card(id: &Id) -> Reply<CardId> {
    CardId::parse(id.as_str()).ok_or(Refusal::Invalid)
}
fn resource(id: &Id) -> Reply<ResourceId> {
    ResourceId::parse(id.as_str()).ok_or(Refusal::Invalid)
}

#[async_trait::async_trait]
impl ActionHost for WorkspaceControl {
    fn workspace_catalog(&self) -> bool {
        true
    }
    async fn resolve(&self, within: Resolution<'_>, action: &Action) -> Reply<Target> {
        let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        self.resolve_grant(within.caller, action, &grants)
    }

    async fn confirm(&self, _: &Caller, _: &Action, _: &Target) -> Reply<()> {
        Err(Refusal::ConfirmDeclined)
    }

    async fn execute(&self, execution: Execution, action: Action, target: Target) -> Reply<Value> {
        let mut updates = self.product.subscribe();
        let mut grants = self.changes.subscribe();
        let until = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        let auth = execution.access();
        let mut content = None;
        loop {
            let this = self.clone();
            let a = action.clone();
            let t = target.clone();
            let ex = execution.clone();
            let auth = auth.clone();
            let poll = matches!(action, Action::WorkspaceWatch(_));
            let reader = match &action {
                Action::WorkspacePage(_) => self.reader.as_ref(),
                Action::WorkspaceInspect(zephium_control::catalog::workspace::Inspect {
                    request: Read::Answer { .. },
                }) => self.answers.as_ref(),
                _ => None,
            };
            let resolving = reader.is_some() && content.is_none();
            let mut result = self
                .product
                .on_worker(move |w| {
                    let f = |c: &Caller| this.dispatch(w, c, &a, &t, auth, !resolving);
                    Ok(if poll || resolving {
                        ex.prepare(&a, &t, f)
                    } else {
                        ex.commit(&a, &t, f)
                    })
                })
                .await
                .map_err(refusal)??;
            let row = &result["rows"][0];
            if matches!(row["kind"].as_str(), Some("answer" | "page"))
                && let Some(reader) = reader
            {
                let id = row["id"]
                    .as_str()
                    .and_then(CardId::parse)
                    .ok_or(Refusal::Invalid)?;
                let changed = row["changed"].as_i64().ok_or(Refusal::Invalid)?;
                if let Some((before, text)) = content.take() {
                    if before != (id, changed) {
                        return Err(Refusal::Conflict);
                    }
                    result["rows"][0]["text"] = Value::String(text);
                    return Ok(result);
                }
                let space = target
                    .space
                    .as_deref()
                    .and_then(SpaceId::parse)
                    .ok_or(Refusal::Invalid)?;
                let workspace = target
                    .resource
                    .as_deref()
                    .and_then(WorkspaceId::parse)
                    .ok_or(Refusal::Invalid)?;
                let scope = Scope {
                    profile: self.profile,
                    space,
                    workspace: Some(workspace),
                };
                let mut revoked = {
                    let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
                    let who = execution.access();
                    let who = who.borrow();
                    let caller = who.as_ref().ok_or(Refusal::Unauthorized)?;
                    let grant = grants
                        .get(&(caller.client.clone(), space))
                        .ok_or(Refusal::Scope)?;
                    if target.document.as_deref() != Some(&grant.generation.to_string()) {
                        return Err(Refusal::Conflict);
                    }
                    grant.cancel.subscribe()
                };
                let text = tokio::select! {
                    _=revoked.changed()=>return Err(Refusal::Conflict),
                    _=tokio::time::sleep_until(until)=>return Err(Refusal::Unavailable),
                    read=reader.read(scope,id,changed)=>read.map_err(refusal)?,
                };
                if !safe(&text, 65536) {
                    return Err(Refusal::Private);
                }
                content = Some(((id, changed), text));
                continue;
            }
            if !poll || result["rows"][0].is_object() || tokio::time::Instant::now() >= until {
                return Ok(result);
            }
            tokio::select! {
                _=tokio::time::sleep_until(until)=>{},
                _=grants.changed()=>{},
                update=updates.recv()=>if matches!(update,Err(broadcast::error::RecvError::Closed)){return Err(Refusal::ProfileClosed)}
            }
        }
    }

    async fn permission(&self, _: &str, _: Permission) -> Reply<PermissionAnswer> {
        Ok(PermissionAnswer::Deny)
    }
    fn events(&self, _: &Caller) -> broadcast::Receiver<ProfileEvent> {
        broadcast::channel(1).1
    }
}
