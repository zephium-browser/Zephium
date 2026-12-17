use super::Shell;
use crate::{
    control::{self as app, ControlCommand, Operation, ResultValue, Services},
    ImportDestination,
};
use serde_json::{json, Value};
use std::sync::Arc;
use zephium_control::{
    catalog::{browser::TabRequest, types as ct, Action},
    ports::{Caller, ClientKind, Resolution, Target},
    wire::Error,
};
use zephium_core::{
    ids::{ItemId, SpaceId},
    work::environment::*,
};
use zephium_ipc::control::ControlClientKindV1;
mod desk;
mod notes;
mod tasks;

type Result<T> = std::result::Result<T, Error>;
struct Context<'a> {
    shell: &'a mut Shell,
    services: &'a Services,
    caller: &'a Caller,
    scope: ImportDestination,
}

impl Shell {
    pub(super) fn control_action(&mut self, req: &Arc<ControlCommand>) {
        if let Operation::Execute(exec, target) = &req.operation {
            if self.control_needs_browser_return(&req.action, target) {
                let admission = exec.prepare(&req.action, target, |caller| {
                    let ctx = Context::new(self, &req.services, caller, &req.action)?;
                    if ctx.resolve(&req.action)? != *target {
                        return Err(Error::Conflict);
                    }
                    req.services.confirmation.recheck(
                        &ctx.system(),
                        caller,
                        &req.action,
                        target,
                    )?;
                    if ctx.shell.browser_after_return.is_some() {
                        return Err(Error::Busy);
                    }
                    Ok(())
                });
                if let Err(e) = admission {
                    req.finish(Err(e));
                    return;
                }
                self.browser_after_return = Some(Box::new(crate::Command::Control(req.clone())));
                let result = self.request_browser_return();
                if result.outcome != zephium_ipc::OperationOutcome::Deferred {
                    self.browser_after_return = None;
                    req.finish(Err(Error::Unavailable));
                }
                return;
            }
        }
        let reply = self.execute_control_command(req);
        req.finish(reply);
    }

    fn control_needs_browser_return(&self, action: &Action, target: &Target) -> bool {
        if self.browser_return_ready {
            return false;
        }
        let page = self.active_browser_page().is_some();
        if matches!(action, Action::AreasSwitch(_) | Action::SpacesSwitch(_)) {
            return page;
        }
        let Some(id) = target.resource.as_deref().and_then(ItemId::parse) else {
            return false;
        };
        let Some(tab) = self.items.tab(id) else {
            return false;
        };
        let active = self.windows.focused().is_some_and(|w| w.active == Some(id));
        use zephium_core::item::TabContent;
        match action {
            Action::TabsNavigate(_) => page && !self.work_pane_shows(id),
            Action::TabsClose(_) => {
                active
                    && tab.content != TabContent::Web
                    && !self.is_lone_new_tab(id)
                    && !self.home_stays(id)
            }
            Action::TabsFocus(_) => {
                page && !(active && tab.content != TabContent::Web
                    || matches!(tab.content, TabContent::BrowserOwned(_)))
            }
            _ => false,
        }
    }

    fn execute_control_command(&mut self, req: &ControlCommand) -> Result<ResultValue> {
        let (exec, target) = match &req.operation {
            Operation::Resolve(caller) => {
                return Context::new(self, &req.services, caller, &req.action)?
                    .resolve(&req.action)
                    .map(ResultValue::Target)
            }
            Operation::Execute(exec, target)
            | Operation::Start(exec, target, _)
            | Operation::Mutation(exec, target, _) => (exec, target),
        };
        let caller = exec.caller()?;
        let mut ctx = Context::new(self, &req.services, &caller, &req.action)?;
        if ctx.resolve(&req.action)? != *target {
            return Err(Error::Conflict);
        }
        if let Operation::Start(_, _, slot) = &req.operation {
            if !matches!(req.action, Action::AgentsStart(_)) {
                return Err(Error::Invalid);
            }
            let admit = slot
                .lock()
                .expect("control start")
                .take()
                .ok_or(Error::Unavailable)?;
            let area = if let Some(id) = &target.task {
                ctx.optional_desk()?.and_then(|d| {
                    d.areas
                        .iter()
                        .find(|a| a.task.is_some_and(|t| t.to_string() == *id))
                        .map(|a| a.id)
                })
            } else {
                Some(exec.prepare(&req.action, target, |_| {
                    let task = ctx.apply(&req.action, target)?;
                    task["id"]
                        .as_str()
                        .and_then(zephium_core::work::WorkAreaId::parse)
                        .ok_or(Error::Unavailable)
                })?)
            };
            return ctx
                .finish_start(exec, &req.action, target, area, admit)
                .map(ResultValue::Started);
        }
        exec.commit(&req.action, target, |live| {
            req.services
                .confirmation
                .recheck(&ctx.system(), live, &req.action, target)?;
            if live.scopes != caller.scopes {
                return Err(Error::Scope);
            }
            if let Operation::Mutation(_, _, slot) = &req.operation {
                let mutation = slot
                    .lock()
                    .expect("control mutation")
                    .take()
                    .ok_or(Error::Unavailable)?;
                return mutation();
            }
            ctx.apply(&req.action, target)
        })
        .map(ResultValue::Result)
    }
}

impl<'a> Context<'a> {
    fn finish_start(
        &self,
        exec: &zephium_control::ports::Execution,
        action: &Action,
        target: &Target,
        area: Option<zephium_core::work::WorkAreaId>,
        admit: impl FnOnce(
            Option<zephium_core::work::WorkAreaId>,
            app::StartPermit<'_>,
        ) -> Result<zephium_agents::StartReceipt>,
    ) -> Result<zephium_agents::StartReceipt> {
        let result = exec.prepare(action, target, |_| Ok(())).and_then(|()| {
            admit(
                area,
                app::StartPermit {
                    confirmation: self.services.confirmation,
                    system: self.system(),
                    home: match &target.task {
                        Some(id) => {
                            zephium_core::ids::ResourceId::parse(id).ok_or(Error::Invalid)?
                        }
                        None => self
                            .desk()?
                            .areas
                            .iter()
                            .find(|a| Some(a.id) == area)
                            .and_then(|a| a.task)
                            .ok_or(Error::NotFound)?,
                    },
                    execution: exec,
                    action,
                    target,
                },
            )
        });
        if result.is_err() && target.task.is_none() {
            self.discard_start_task(area.ok_or(Error::Invalid)?)?;
        }
        result
    }
    fn new(
        shell: &'a mut Shell,
        services: &'a Services,
        caller: &'a Caller,
        action: &Action,
    ) -> Result<Self> {
        let window = shell.windows.focused().ok_or(Error::ProfileClosed)?;
        let profile = window.profile;
        if shell.incognito_profile(profile) {
            return Err(Error::Private);
        }
        if profile.to_string() != caller.profile.id || shell.profile_deletion_quarantines(profile) {
            return Err(Error::ProfileClosed);
        }
        let selected = match action {
            Action::BrowserSession(p) => match &p.request {
                zephium_control::catalog::browser::SessionRequest::Start { space, .. } => {
                    space.as_ref().map(|id| id.as_str())
                }
                _ => None,
            },
            Action::DeskRead(p) | Action::TabsList(p) => p.space.as_ref().map(|v| v.as_str()),
            Action::TasksCreate(p) => p.area.as_ref().map(|v| v.as_str()),
            Action::TasksList(p) => p.area.as_ref().map(|v| v.as_str()),
            Action::ProjectsList(p) => p.area.as_ref().map(|v| v.as_str()),
            Action::ProjectsCreate(p) => p.area.as_ref().map(|v| v.as_str()),
            Action::SearchWeb(p) => p.space.as_ref().map(|v| v.as_str()),
            Action::AreasSwitch(p) => Some(p.area.as_str()),
            Action::SpacesSwitch(p) => Some(p.space.as_str()),
            _ => None,
        };
        let space = if let Some(name) = selected {
            let id = tasks::resolve_name(
                name,
                shell
                    .spaces
                    .iter()
                    .filter(|s| {
                        s.profile == profile
                            && caller
                                .space
                                .as_ref()
                                .is_none_or(|id| id == &s.id.to_string())
                    })
                    .map(|s| (s.id.to_string(), s.name.as_str())),
            )?;
            SpaceId::parse(&id).ok_or(Error::Invalid)?
        } else if let Some(s) = &caller.space {
            SpaceId::parse(s).ok_or(Error::Bound)?
        } else {
            window.space
        };
        if shell.spaces.get(space).is_none_or(|s| s.profile != profile)
            || caller
                .space
                .as_ref()
                .is_some_and(|s| *s != space.to_string())
        {
            return Err(Error::Bound);
        }
        Ok(Self {
            shell,
            caller,
            services,
            scope: ImportDestination { profile, space },
        })
    }
    fn agent_caller(&self) -> app::Caller {
        let c = self.caller;
        app::Caller {
            client: c.client.clone(),
            kind: match c.kind {
                ClientKind::Cli => ControlClientKindV1::Cli,
                ClientKind::Mcp => ControlClientKindV1::Mcp,
                ClientKind::Session => ControlClientKindV1::Session,
            },
            label: c.label.clone(),
            profile: c.profile.id.clone(),
            space: Some(self.scope.space.to_string()),
            task: c.task.clone(),
            session: c.session.clone(),
            scopes: c.scopes.clone(),
        }
    }
    fn sessions(&self, task: Option<&str>) -> Result<Vec<app::SessionSummary>> {
        self.services
            .agents
            .list(&self.agent_caller(), task)
            .map_err(error)
    }
    fn resolve(&self, a: &Action) -> Result<Target> {
        let within = Resolution::for_action(self.caller, a.name());
        let mut target = Target {
            space: Some(self.scope.space.to_string()),
            ..Default::default()
        };
        let session = match a {
            Action::AgentsRead(p) => Some(&p.session),
            Action::AgentsStop(p) => Some(&p.session),
            Action::AgentsSend(p) => Some(&p.session),
            Action::AgentsHandoff(p) => match &p.to {
                ct::HandoffTarget::Session(s) => Some(&s.session),
                _ => None,
            },
            _ => None,
        };
        if let Some(prefix) = session {
            let rows = self.sessions(within.task)?;
            let id = within.resolve(
                prefix,
                rows.iter().map(|r| (r.id.as_str(), Some(r.task.as_str()))),
            )?;
            let row = rows.iter().find(|r| r.id == id).ok_or(Error::NotFound)?;
            if matches!(a, Action::AgentsStop(_)) {
                target.label = Some(row.title.clone());
            }
            target.session = Some(id.into());
            target.task = Some(row.task.clone());
            return Ok(target);
        }
        let task = match a {
            Action::TasksRead(p) | Action::TasksDelete(p) | Action::DeskFocus(p) => Some(&p.task),
            Action::TasksUpdate(p) => Some(&p.task),
            Action::TasksComment(p) => Some(&p.task),
            Action::TasksLink(p) => Some(&p.task),
            Action::AgentsList(p) => p.task.as_ref(),
            Action::AgentsStart(p) => p.task.as_ref(),
            Action::NotesCreate(p) => p.task.as_ref(),
            Action::NotesList(p) => p.task.as_ref(),
            Action::DeskAdd(p) => p.task.as_ref(),
            Action::TabsOpen(p) => p.task.as_ref(),
            _ => None,
        };
        if let Some(prefix) = task {
            let record = self.resolve_task(prefix, within)?;
            if matches!(a, Action::TasksDelete(_)) {
                target.label = Some(record.draft.title);
            }
            target.task = Some(record.id);
        } else {
            target.task = within.task.map(str::to_owned);
        }
        match a {
            Action::BrowserSession(_) => {
                target.label = self
                    .shell
                    .spaces
                    .get(self.scope.space)
                    .map(|row| row.name.clone());
            }
            Action::TabsClose(p) | Action::TabsFocus(p) => {
                target.resource = Some(self.tab_id(&p.tab)?)
            }
            Action::TabsNavigate(p) => target.resource = Some(self.tab_id(&p.tab)?),
            Action::PagesRead(p) => target.resource = Some(self.tab_id(&p.tab)?),
            Action::BrowserTab(p) => {
                if let TabRequest::Grant { tab } = &p.request {
                    let id = self.tab_id(tab)?;
                    let item = self
                        .shell
                        .items
                        .tab(ItemId::parse(&id).ok_or(Error::Invalid)?)
                        .filter(|item| item.content == zephium_core::item::TabContent::Web)
                        .ok_or(Error::NotFound)?;
                    target.document = item.url.as_ref().map(ToString::to_string);
                    target.label = Some(item.title.clone());
                    target.resource = Some(id);
                }
            }
            Action::NotesRead(p) | Action::NotesDelete(p) => {
                self.note_target(&p.note, within, &mut target)?
            }
            Action::NotesAppend(p) => self.note_target(&p.note, within, &mut target)?,
            _ => {}
        }
        if matches!(
            a,
            Action::TabsNavigate(_) | Action::TabsClose(_) | Action::TabsFocus(_)
        ) && target
            .resource
            .as_deref()
            .and_then(ItemId::parse)
            .is_some_and(|id| {
                matches!(
                    self.shell.residency.discard_probes.get(&id),
                    Some(super::view_lifecycle::PendingDiscardProbe::Closing { .. })
                )
            })
        {
            return Err(Error::Busy);
        }
        if matches!(
            a,
            Action::PagesRead(_) | Action::TabsClose(_) | Action::TabsNavigate(_)
        ) {
            let id = target
                .resource
                .as_deref()
                .and_then(ItemId::parse)
                .ok_or(Error::Invalid)?;
            let tab = self.shell.items.tab(id).ok_or(Error::NotFound)?;
            target.document = tab.url.as_ref().map(ToString::to_string);
            let host = tab
                .url
                .as_ref()
                .and_then(|u| u.host_str())
                .unwrap_or_default();
            target.label = Some(format!("“{}” {}", tab.title, host));
        } else if matches!(a, Action::NotesDelete(_)) {
            target.label = Some(
                self.note_read(target.resource.as_deref().ok_or(Error::NotFound)?)?
                    .summary
                    .title,
            );
        } else if matches!(
            a,
            Action::AgentsStart(_) | Action::TasksCreate(_) | Action::DeskAdd(_)
        ) && target.desk.is_none()
        {
            target.desk = self.optional_desk()?.map(|d| d.id.to_string());
        }
        Ok(target)
    }
    fn tab_id(&self, prefix: &ct::Id) -> Result<String> {
        let ids = self
            .shell
            .space_tab_order(self.scope.space)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        Ok(prefix.resolve(ids.iter().map(String::as_str))?.into())
    }
    fn tab(&self, id: ItemId) -> Result<Value> {
        let t = self.shell.items.tab(id).ok_or(Error::NotFound)?;
        Ok(
            json!({"id":id,"title":t.title,"url":t.url.as_ref().map_or("",|u|u.as_str()),"host":t.url.as_ref().and_then(|u|u.host_str()).unwrap_or_default(),"space":self.scope.space,"active":self.shell.windows.focused().and_then(|w|w.active)==Some(id)}),
        )
    }
    fn tab_on_desk(&self, id: ItemId, desk: Option<&WorkEnvironmentSnapshot>) -> Result<Value> {
        let mut value = self.tab(id)?;
        if let Some(desk) = desk {
            let binding = self
                .shell
                .items
                .tab(id)
                .and_then(|tab| tab.desk.as_deref())
                .filter(|b| {
                    b.profile == self.scope.profile
                        && b.space == self.scope.space
                        && b.desk == desk.id
                });
            let area = desk
                .elements
                .iter()
                .find_map(|element| match element.reference {
                    WorkEnvironmentReference::Browser { tab } if tab == id => element.area,
                    WorkEnvironmentReference::DeskPage { page }
                        if binding.is_some_and(|b| b.page == page) =>
                    {
                        element.area
                    }
                    _ => None,
                });
            if let Some(area) = area {
                value["task"] = json!(desk
                    .areas
                    .iter()
                    .find(|a| a.id == area)
                    .and_then(|a| a.task));
            }
        }
        Ok(value)
    }

    fn apply(&mut self, a: &Action, t: &Target) -> Result<Value> {
        use Action::*;
        let s = self.scope;
        let id = || {
            t.resource
                .as_deref()
                .and_then(ItemId::parse)
                .ok_or(Error::NotFound)
        };
        let caller = self.agent_caller();
        let session = || t.session.as_deref().ok_or(Error::NotFound);
        match a {
            Whoami(_) => Ok(json!({
                "catalog_version":2,"client":self.caller.client,"kind":self.caller.kind,"label":self.caller.label,
                "profile":self.caller.profile,"scopes":self.caller.scopes,
                "space":self.caller.space,"task":self.caller.task
            })),
            SpacesList(_) | AreasList(_) => self.areas_list(),
            SpacesSwitch(_) | AreasSwitch(_) => applied(
                self.shell
                    .operation_space(crate::SpaceCommand::Switch(s.space)),
            ),
            TabsList(_) => {
                let desk = self.optional_desk()?;
                let rows = self
                    .shell
                    .space_tab_order(s.space)
                    .into_iter()
                    .map(|id| self.tab_on_desk(id, desk.as_deref()))
                    .collect::<Result<Vec<_>>>()?;
                Ok(Value::Array(rows))
            }
            TabsOpen(p) => {
                let desk = t
                    .task
                    .as_deref()
                    .map(|id| self.desk_for_task(id))
                    .transpose()?;
                let url = url::Url::parse(p.url.as_str()).map_err(|_| Error::Invalid)?;
                let id = self
                    .shell
                    .open_admitted_tab(s.profile, s.space, None, &url, !p.background)
                    .ok_or(Error::Invalid)?;
                if let Some(desk) = desk {
                    if let Err(e) =
                        self.place(&desk, t, WorkEnvironmentReference::Browser { tab: id })
                    {
                        self.shell.close_in_any_space(id);
                        return Err(e);
                    }
                }
                let mut tab = self.tab(id)?;
                if let Some(area) = &t.task {
                    tab["task"] = json!(area);
                }
                Ok(tab)
            }
            TabsFocus(_) => applied(self.shell.operation_activate(id()?)),
            TabsClose(_) => applied(self.shell.operation_close(id()?)),
            TabsNavigate(p) => {
                let id = id()?;
                applied(self.shell.operation_navigate(id, p.url.as_str().into()))?;
                self.tab(id)
            }
            AgentsList(p) => {
                let rows = self
                    .sessions(t.task.as_deref())?
                    .iter()
                    .map(agent_value)
                    .filter(|s| p.state.as_ref().is_none_or(|f| s["state"] == f.as_str()))
                    .collect();
                Ok(Value::Array(rows))
            }
            AgentsRead(p) => {
                let read = self
                    .services
                    .agents
                    .read(&caller, session()?, p.last.0 as usize)
                    .map_err(error)?;
                let mut value = agent_value(&read.session);
                value["items"] = Value::Array(
                    read.items
                        .iter()
                        .map(|i| json!({"kind":i.kind,"status":i.status,"text":i.text}))
                        .collect(),
                );
                Ok(value)
            }
            AgentsHandoff(p) => {
                let to = match &p.to {
                    ct::HandoffTarget::Session(_) => app::HandoffTarget::Session(session()?.into()),
                    ct::HandoffTarget::Provider(p) => {
                        app::HandoffTarget::Provider(provider(p.provider.as_str())?)
                    }
                };
                let proposal = self
                    .services
                    .agents
                    .propose_handoff(&caller, to, p.text.as_str(), p.include_diff)
                    .map_err(error)?;
                Ok(json!({"proposal":proposal.0,"status":"waiting_for_person"}))
            }
            NotesCreate(_) | NotesRead(_) | NotesAppend(_) | NotesDelete(_) | NotesList(_) => {
                self.note_action(a, t)
            }
            DeskRead(_) | DeskFocus(_) | DeskAdd(_) | TimeRead(_) | SearchLocal(_) => {
                self.desk_action(a, t)
            }
            TasksCreate(_) | TasksList(_) | TasksRead(_) | TasksUpdate(_) | TasksDelete(_)
            | TasksComment(_) | TasksLink(_) | TasksCapture(_) | ProjectsList(_)
            | ProjectsUpdate(_) | ProjectsCreate(_) | InboxList(_) | NeedsList(_) | Today(_)
            | Status(_) => self.task_action(a, t),
            AgentsStart(p) if t.task.is_none() => {
                self.ensure_desk()?;
                let name = p
                    .text
                    .as_str()
                    .lines()
                    .next()
                    .unwrap_or(p.provider.as_str())
                    .chars()
                    .take(80)
                    .collect::<String>();
                let input: ct::CreateTask = serde_json::from_value(
                    json!({"title":if name.trim().is_empty(){p.provider.as_str()}else{&name}}),
                )
                .map_err(|_| Error::Invalid)?;
                self.create_task(self.desk()?.as_ref(), &input)
            }
            PagesRead(_) => {
                let tab = self.tab(id()?)?;
                let url = url::Url::parse(tab["url"].as_str().ok_or(Error::NotFound)?)
                    .map_err(|_| Error::Invalid)?;
                if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
                    return Err(Error::Invalid);
                }
                Ok(tab)
            }
            SearchWeb(p) => {
                let engine = self.shell.search.engine;
                let query = p.query.as_str();
                engine.search(query).ok_or(Error::Invalid)?;
                let (search, map) = self.shell.control_search(s, query)?;
                Ok(json!({"search":search.to_string(),"map":map.to_string(),"engine":engine}))
            }
            AgentsStart(_) | AgentsSend(_) | AgentsStop(_) | ClientsList(_) | ClientsRevoke(_)
            | BrowserSession(_) | BrowserTab(_) | BrowserNavigate(_) | BrowserSnapshot(_)
            | BrowserRead(_) | BrowserAct(_) | BrowserWait(_) | BrowserScreenshot(_)
            | BrowserDownload(_) | WorkspaceInspect(_) | WorkspacePage(_) | WorkspaceWatch(_)
            | WorkspaceChange(_) => Err(Error::Unavailable),
        }
    }
}
fn agent_value(s: &app::SessionSummary) -> Value {
    let state = json!(&s.state);
    json!({"id":s.id,"task":s.task,"provider":s.provider,"title":s.title,"state":state["kind"],"folder_name":s.folder_name,"model":s.model,"line":s.line,"updated_at":s.updated_at})
}
fn applied(d: zephium_ipc::OperationDisposition) -> Result<Value> {
    match d.outcome {
        zephium_ipc::OperationOutcome::Applied | zephium_ipc::OperationOutcome::NoOp => {
            Ok(json!({"ok":true}))
        }
        zephium_ipc::OperationOutcome::Deferred
            if d.reason == zephium_ipc::OperationReason::NativeWorkPending =>
        {
            Ok(json!({"ok":true}))
        }
        _ => Err(Error::Unavailable),
    }
}
fn provider(raw: &str) -> Result<zephium_agents::ProviderSel> {
    match raw {
        "codex" => Ok(zephium_agents::ProviderSel::Codex),
        "claude" => Ok(zephium_agents::ProviderSel::Claude),
        _ => raw
            .strip_prefix("acp:")
            .map(|id| zephium_agents::ProviderSel::Acp {
                preset_or_custom: id.into(),
            })
            .ok_or(Error::Invalid),
    }
}
pub(crate) fn error(e: app::Refusal) -> Error {
    match e {
        app::Refusal::Unauthorized => Error::Unauthorized,
        app::Refusal::Scope => Error::Scope,
        app::Refusal::Bound => Error::Bound,
        app::Refusal::ConfirmDeclined => Error::ConfirmDeclined,
        app::Refusal::ConfirmTimeout => Error::ConfirmTimeout,
        app::Refusal::NotFound => Error::NotFound,
        app::Refusal::Invalid => Error::Invalid,
        app::Refusal::Conflict => Error::Conflict,
        app::Refusal::TooLarge => Error::TooLarge,
        app::Refusal::Busy => Error::Busy,
        app::Refusal::Unavailable => Error::Unavailable,
        app::Refusal::Private => Error::Private,
        app::Refusal::ProfileClosed => Error::ProfileClosed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use zephium_control::catalog::Name;
    fn fixture(shell: &Shell) -> (Caller, Services) {
        let profile = shell.windows.focused().unwrap().profile;
        (
            Caller {
                client: "fixture".into(),
                kind: ClientKind::Cli,
                label: "Fixture".into(),
                profile: ct::Profile {
                    id: profile.to_string(),
                    name: "Personal".into(),
                },
                scopes: zephium_control::ScopeSet::command_line(true),
                session: None,
                task: None,
                space: None,
                permission_tool: false,
            },
            Services {
                confirmation: app::Confirmation::Standard,
                agents: Arc::new(app::Unavailable),
                visits: Default::default(),
                resource_changed: Arc::new(|_, _| {}),
                needs: Arc::new(app::ControlNeeds::new(|_| {})),
                version: "1".into(),
            },
        )
    }

    #[test]
    fn withdrawn_taskless_start_rolls_back_before_provider_admission() {
        let mut shell = super::super::tests::control_shell();
        let (caller, services) = fixture(&shell);
        let (_access, rx) = tokio::sync::watch::channel(Some(caller.clone()));
        let execution = zephium_control::testing::pending_execution(rx);
        let folder = tempfile::tempdir().unwrap();
        let action = Name::AgentsStart
            .parse(json!({"provider":"codex","folder":folder.path(),"text":"Build it"}))
            .unwrap();
        let mut ctx = Context::new(&mut shell, &services, &caller, &action).unwrap();
        let target = ctx.resolve(&action).unwrap();
        let task = execution
            .prepare(&action, &target, |_| ctx.apply(&action, &target))
            .unwrap();
        let area = zephium_core::work::WorkAreaId::parse(task["id"].as_str().unwrap()).unwrap();
        assert!(ctx.desk().unwrap().areas.iter().any(|a| a.id == area));
        assert!(matches!(
            ctx.finish_start(&execution, &action, &target, Some(area), |_, permit| {
                zephium_control::testing::disconnect(&execution);
                permit.admit(|| panic!("withdrawn launch"))
            }),
            Err(Error::Unavailable)
        ));
        assert!(!ctx.desk().unwrap().areas.iter().any(|a| a.id == area));
    }

    #[test]
    fn deferred_navigation_rechecks_execution_and_resolved_document() {
        for scenario in ["approved", "disconnected", "revoked", "changed"] {
            let (mut shell, id, engine) = super::super::tests::deferred_control_shell();
            let (caller, services) = fixture(&shell);
            let (access, rx) = tokio::sync::watch::channel(Some(caller.clone()));
            let execution = zephium_control::testing::pending_execution(rx);
            let action = Name::TabsNavigate
                .parse(json!({"tab":id,"url":"https://destination.example/"}))
                .unwrap();
            let target = Context::new(&mut shell, &services, &caller, &action)
                .unwrap()
                .resolve(&action)
                .unwrap();
            let (request, mut reply) = ControlCommand::pending(
                &services,
                Operation::Execute(execution.clone(), target),
                action,
            );
            shell.handle(crate::Command::Control(request));
            assert!(matches!(
                reply.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ));
            match scenario {
                "disconnected" => zephium_control::testing::disconnect(&execution),
                "revoked" => {
                    access.send_replace(None);
                }
                "changed" => {
                    shell.items.set_title(id, "Changed".into());
                }
                _ => {}
            }
            shell.browser_chrome_restored(shell.browser_return_revision, true);
            assert_eq!(
                matches!(reply.try_recv(), Ok(Ok(_))),
                scenario == "approved"
            );
            assert_eq!(
                engine
                    .calls()
                    .iter()
                    .filter(|call| call.as_str()
                        == format!("navigate {id} https://destination.example/"))
                    .count(),
                usize::from(scenario == "approved"),
            );
        }
    }

    #[test]
    fn status_counts_only_the_bound_task() {
        let mut shell = super::super::tests::control_shell();
        let (mut caller, services) = fixture(&shell);
        let create = Name::TasksCreate
            .parse(json!({"title":"Due today","due":"today"}))
            .unwrap();
        let mut ctx = Context::new(&mut shell, &services, &caller, &create).unwrap();
        let target = ctx.resolve(&create).unwrap();
        let first = ctx.apply(&create, &target).unwrap();
        ctx.apply(&create, &target).unwrap();
        let status = Name::Status.parse(json!({})).unwrap();
        assert_eq!(
            ctx.apply(&status, &Default::default()).unwrap()["due_today"],
            2
        );
        caller.task = Some(first["id"].as_str().unwrap().to_owned());
        let mut ctx = Context::new(&mut shell, &services, &caller, &status).unwrap();
        let counts = ctx.apply(&status, &Default::default()).unwrap();
        assert_eq!(counts["due_today"], 1);
        assert_eq!(counts["needs_you"], 0);
    }

    #[test]
    fn catalog_links_durable_tasks_and_rejects_stale_and_cross_profile_targets() {
        let mut shell = super::super::tests::control_shell();
        let profile = shell.windows.focused().unwrap().profile;
        let services = Services {
            confirmation: app::Confirmation::Standard,
            agents: Arc::new(app::Unavailable),
            visits: Default::default(),
            resource_changed: Arc::new(|_, _| {}),
            needs: Arc::new(app::ControlNeeds::new(|_| {})),
            version: "1".into(),
        };
        let mut caller = Caller {
            client: "command".into(),
            kind: ClientKind::Cli,
            label: "Command line".into(),
            profile: ct::Profile {
                id: profile.to_string(),
                name: "Default".into(),
            },
            space: None,
            task: None,
            session: None,
            permission_tool: false,
            scopes: serde_json::from_value(json!([
                "tasks.read",
                "tasks.write",
                "desk.read",
                "tabs.write",
                "tabs.read"
            ]))
            .unwrap(),
        };
        let mut run = |name: Name, params| {
            let action = name.parse(params)?;
            let mut ctx = Context::new(&mut shell, &services, &caller, &action)?;
            let target = ctx.resolve(&action)?;
            let data = ctx.apply(&action, &target)?;
            name.validate_result(&data)?;
            Ok::<_, Error>(data)
        };
        let task = run(Name::TasksCreate, json!({"title":"Prepare release"})).unwrap();
        let listed = run(Name::TasksList, json!({})).unwrap();
        assert_eq!(listed["tasks"][0]["id"], task["id"]);
        let updated = run(
            Name::TasksUpdate,
            json!({"task":task["id"],"title":"Ship release","expect_revision":task["revision"]}),
        )
        .unwrap();
        assert_eq!(updated["title"], "Ship release");
        assert!(matches!(
            run(
                Name::TasksUpdate,
                json!({"task":task["id"],"title":"Stale","expect_revision":task["revision"]})
            ),
            Err(Error::Conflict)
        ));
        let tab = run(
            Name::TabsOpen,
            json!({"url":"https://example.test/path","background":true,"task":task["id"]}),
        )
        .unwrap();
        assert_eq!(tab["task"], task["id"]);
        let tabs = run(Name::TabsList, json!({})).unwrap();
        assert!(tabs
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == tab["id"] && t["task"] == task["id"]));
        assert!(run(Name::TabsClose, json!({"tab":"malformed!"})).is_err());
        let opened = ItemId::parse(tab["id"].as_str().unwrap()).unwrap();
        assert_eq!(
            shell
                .items
                .pending_navigation_url(opened)
                .and_then(|u| u.host_str()),
            Some("example.test")
        );
        caller.profile.id = zephium_core::ids::ProfileId::generate().to_string();
        let list = Name::TabsList.parse(json!({})).unwrap();
        assert!(matches!(
            Context::new(&mut shell, &services, &caller, &list),
            Err(Error::ProfileClosed)
        ));
    }
}
