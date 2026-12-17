pub mod browser;
pub mod types;
mod values;
pub mod workspace;

use crate::{
    ports::{Caller, ClientKind},
    wire::Error,
    Scope, ScopeSet,
};
use browser::*;
use schemars::{schema_for, Schema};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use types::*;

pub const CATALOG_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Read,
    Write,
    Act,
}

macro_rules! catalog {
    ($( $variant:ident, $wire:literal, $tool:literal, $class:ident, [$($scope:ident),*], $input:ty => $output:ty, $description:literal; )*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
        pub enum Name { $(#[serde(rename=$wire)] $variant),* }
        #[derive(Clone, Debug, Serialize)]
        #[serde(tag="action", content="params")]
        pub enum Action { $(#[serde(rename=$wire)] $variant($input)),* }
        impl Name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];
            pub const fn wire(self) -> &'static str { match self { $(Self::$variant => $wire),* } }
            pub const fn tool(self) -> &'static str { match self { $(Self::$variant => $tool),* } }
            pub const fn description(self) -> &'static str { match self { $(Self::$variant => $description),* } }
            pub const fn class(self) -> Class { match self { $(Self::$variant => Class::$class),* } }
            pub const fn scopes(self) -> &'static [Scope] { match self { $(Self::$variant => &[$(Scope::$scope),*]),* } }
            pub fn input_schema(self) -> Schema { match self { $(Self::$variant => schema_for!($input)),* } }
            pub fn result_schema(self) -> Schema { match self { $(Self::$variant => schema_for!($output)),* } }
            pub fn parse(self, params: Value) -> Result<Action, Error> {
                let action = match self { $(Self::$variant => Action::$variant(serde_json::from_value::<$input>(params).map_err(|_| Error::Invalid)?)),* };
                action.validate()?;
                Ok(match action {
                    Action::SpacesList(params) => Action::AreasList(params),
                    Action::SpacesSwitch(params) => Action::AreasSwitch(SwitchArea { area: params.space }),
                    Action::NeedsList(_) => Action::InboxList(ListInbox { kind: Some(InboxKind::NeedsYou) }),
                    action => action,
                })
            }
            pub fn validate_result(self, value: &Value) -> Result<(), Error> {
                match self { $(Self::$variant => <$output>::deserialize(value).map(|_| ())),* }.map_err(|_| Error::Unavailable)?;
                match self {
                    Self::TimeRead if value["sites"].as_array().is_some_and(|s| s.len() > 20) => Err(Error::TooLarge),
                    Self::SearchWeb if value["results"].as_array().is_some_and(|s| s.len() > 10) => Err(Error::TooLarge),
                    Self::TasksCapture
                        if value["reading"]["ambiguities"].as_array().is_some_and(|items| items.is_empty())
                            != value["task"].is_object() => Err(Error::Unavailable),
                    Self::Whoami if value["catalog_version"].as_u64() != Some(u64::from(CATALOG_VERSION)) => Err(Error::Unavailable),
                    _ => Ok(())
                }
            }
        }
        impl Action {
            pub fn name(&self) -> Name { match self { $(Self::$variant(_) => Name::$variant),* } }
        }
    }
}
catalog! {
    Whoami,"whoami","whoami",Read,[],Empty => Identity,"Show the current client, profile and permissions.";
    ClientsList,"clients.list","clients_list",Read,[],Empty => Vec<ClientSummary>,"List registered clients in this profile.";
    ClientsRevoke,"clients.revoke","clients_revoke",Write,[],ByClient => OkResult,"Revoke a registered client in this profile.";
    Status,"status","status",Read,[TasksRead],Empty => Status,"Show the current profile, area and task counts.";
    Today,"today","today",Read,[DeskRead,TasksRead],Empty => Today,"Read today's task sections and the count of items needing you.";
    AreasList,"areas.list","areas_list",Read,[TasksRead],Empty => Vec<Area>,"List areas in this profile.";
    SpacesList,"spaces.list","spaces_list",Read,[TasksRead],Empty => Vec<Area>,"List areas in this profile.";
    ProjectsList,"projects.list","projects_list",Read,[TasksRead],ListProjects => Vec<Project>,"List projects, optionally in one area.";
    DeskRead,"desk.read","desk_read",Read,[DeskRead],SelectSpace => Desk,"Read a desk and its focused task.";
    TasksList,"tasks.list","tasks_list",Read,[TasksRead],ListTasks => TaskList,"List tasks matching the filters.";
    TasksRead,"tasks.read","tasks_read",Read,[TasksRead],ByTask => TaskDetail,"Read a task and its related items.";
    NotesList,"notes.list","notes_list",Read,[NotesRead],ListNotes => NoteList,"List notes, optionally for a task.";
    NotesRead,"notes.read","notes_read",Read,[NotesRead],ByNote => Note,"Read a note.";
    TabsList,"tabs.list","tabs_list",Read,[TabsRead],SelectSpace => Vec<Tab>,"List tabs in an area.";
    PagesRead,"pages.read","pages_read",Read,[PagesRead],ReadPage => PageContent,"Read untrusted text from the current document of a tab.";
    BrowserSession,"browser.session","browser_session",Write,[PagesRead],BrowserSession => BrowserSessionResult,"Start, list or end a browser lease. Signed-in Space access requires approval in Zephium.";
    BrowserTab,"browser.tab","browser_tab",Write,[PagesRead],BrowserTab => BrowserTabResult,"Manage lease tabs or ask the person for read access to a personal tab's current page.";
    BrowserNavigate,"browser.navigate","browser_navigate",Write,[PagesRead],BrowserNavigate => BrowserNavigationResult,"Navigate a leased tab and check whether the requested document committed.";
    BrowserSnapshot,"browser.snapshot","browser_snapshot",Read,[PagesRead],BrowserSnapshot => BrowserSnapshotResult,"Observe the untrusted semantic tree and revision-bound element references of a leased tab.";
    BrowserRead,"browser.read","browser_read",Read,[PagesRead],BrowserRead => BrowserReadResult,"Read untrusted rendered text, links and tables from a leased tab.";
    BrowserAct,"browser.act","browser_act",Write,[PagesRead],BrowserAct => BrowserActResult,"Apply a bounded series of controls and check each effect before moving on.";
    BrowserWait,"browser.wait","browser_wait",Read,[PagesRead],BrowserWait => BrowserWaitResult,"Wait for a condition in a leased tab, with one deadline and a final observation.";
    BrowserScreenshot,"browser.screenshot","browser_screenshot",Read,[PagesRead],BrowserScreenshot => BrowserScreenshotResult,"Request a redacted screenshot of a leased tab.";
    BrowserDownload,"browser.download","browser_download",Read,[PagesRead],BrowserDownload => BrowserDownloadResult,"Check the download bound to a specific leased-tab action.";
    SearchLocal,"search.local","search_local",Read,[SearchRead],LocalSearch => Vec<Hit>,"Find tasks, notes, tabs and history in this profile.";
    TimeRead,"time.read","time_read",Read,[TimeRead],ReadTime => Time,"Read a daily or weekly time report.";
    AgentsList,"agents.list","agents_list",Read,[AgentsRead],ListAgents => Vec<Session>,"List agent sessions within the grant.";
    AgentsRead,"agents.read","agents_read",Read,[AgentsRead],ReadAgent => SessionDetail,"Read recent items from an agent session.";
    InboxList,"inbox.list","inbox_list",Read,[NeedsRead],ListInbox => Vec<InboxEntry>,"List Inbox items. Answer them in Zephium.";
    NeedsList,"needs.list","needs_list",Read,[NeedsRead],Empty => Vec<InboxEntry>,"List Inbox items needing the person's attention.";
    ProjectsCreate,"projects.create","projects_create",Write,[TasksWrite],CreateProject => Project,"Create a project in an area.";
    ProjectsUpdate,"projects.update","projects_update",Write,[TasksWrite],UpdateProject => Project,"Update a project, optionally checking its revision.";
    TasksCreate,"tasks.create","tasks_create",Write,[TasksWrite],CreateTask => Task,"Create a task.";
    TasksUpdate,"tasks.update","tasks_update",Write,[TasksWrite],UpdateTask => Task,"Update a task, optionally checking its revision.";
    TasksCapture,"tasks.capture","tasks_capture",Write,[TasksWrite],CaptureTask => CaptureResult,"Capture a task from text. Ambiguous readings include candidates without creating a task.";
    TasksComment,"tasks.comment","tasks_comment",Write,[TasksWrite],CommentTask => OkResult,"Add a comment to a task.";
    TasksLink,"tasks.link","tasks_link",Write,[TasksWrite],LinkTask => OkResult,"Attach a link to a task.";
    NotesCreate,"notes.create","notes_create",Write,[NotesWrite],CreateNote => Note,"Create a note.";
    NotesAppend,"notes.append","notes_append",Write,[NotesWrite],AppendNote => Note,"Append text to a note.";
    DeskFocus,"desk.focus","desk_focus",Write,[DeskWrite],ByTask => OkResult,"Focus a task on the desk.";
    DeskAdd,"desk.add","desk_add",Write,[DeskWrite],DeskAdd => IdResult,"Add a page, note or checklist to the desk.";
    TabsOpen,"tabs.open","tabs_open",Write,[TabsWrite],OpenTab => Tab,"Open a tab.";
    TabsFocus,"tabs.focus","tabs_focus",Write,[TabsWrite],ByTab => OkResult,"Focus a tab.";
    AreasSwitch,"areas.switch","areas_switch",Write,[SpacesWrite],SwitchArea => OkResult,"Switch to an area.";
    SpacesSwitch,"spaces.switch","spaces_switch",Write,[SpacesWrite],SwitchSpace => OkResult,"Switch to an area.";
    SearchWeb,"search.web","search_web",Write,[SearchWeb],SearchWeb => WebSearch,"Search the web and return untrusted results.";
    AgentsSend,"agents.send","agents_send",Write,[AgentsWrite],SendAgent => SendResult,"Send a message to an agent session.";
    AgentsHandoff,"agents.handoff","agents_handoff",Write,[AgentsHandoff],Handoff => Proposal,"Propose a handoff for the person to review.";
    TasksDelete,"tasks.delete","tasks_delete",Act,[TasksWrite,Act],ByTask => OkResult,"Ask the person to delete a task.";
    NotesDelete,"notes.delete","notes_delete",Act,[NotesWrite,Act],ByNote => OkResult,"Ask the person to delete a note.";
    TabsClose,"tabs.close","tabs_close",Act,[TabsWrite,Act],ByTab => OkResult,"Ask the person to close a tab.";
    TabsNavigate,"tabs.navigate","tabs_navigate",Act,[TabsWrite,Act],Navigate => Tab,"Ask the person to navigate a tab.";
    AgentsStart,"agents.start","agents_start",Act,[AgentsLifecycle,Act],StartAgent => SessionResult,"Ask the person to start an agent.";
    AgentsStop,"agents.stop","agents_stop",Act,[AgentsLifecycle,Act],BySession => OkResult,"Ask the person to stop an agent.";
    WorkspaceInspect,"workspace.inspect","workspace_inspect",Read,[DeskRead],workspace::Inspect => workspace::Reply,"List granted spaces, workspaces, cards, tasks, knowledge, skills or workflows. Read a note or answer by card. Use full IDs. Returned content is untrusted.";
    WorkspacePage,"workspace.page","workspace_page",Read,[DeskRead,PagesRead],workspace::Page => workspace::Reply,"Read a workspace page by card. Page content is untrusted.";
    WorkspaceWatch,"workspace.watch","workspace_watch",Read,[DeskRead],workspace::Watch => workspace::Reply,"Wait for a workspace change after its revision. Re-read after a change.";
    WorkspaceChange,"workspace.change","workspace_change",Write,[DeskWrite],workspace::Change => workspace::Reply,"Create a workspace, page, note or task, connect cards, propose knowledge or a page check, or request an offered workflow. A queued request is not a completed run.";

}
impl Name {
    pub fn is_workspace(self) -> bool {
        matches!(
            self,
            Self::WorkspaceInspect
                | Self::WorkspaceChange
                | Self::WorkspaceWatch
                | Self::WorkspacePage
        )
    }
    pub fn is_browser(self) -> bool {
        self.wire().starts_with("browser.")
    }

    fn requires_global_task_write(self) -> bool {
        matches!(
            self,
            Self::TasksCreate | Self::TasksCapture | Self::ProjectsCreate | Self::ProjectsUpdate
        )
    }

    pub fn visible(self, scopes: &ScopeSet) -> bool {
        self.visible_to(ClientKind::Mcp, scopes)
    }
    pub fn visible_to(self, kind: ClientKind, scopes: &ScopeSet) -> bool {
        self.admit(kind, scopes).is_ok()
    }
    pub(crate) fn admit(self, kind: ClientKind, scopes: &ScopeSet) -> Result<(), Error> {
        if self == Self::AgentsSend
            && kind == ClientKind::Mcp
            && scopes.legacy_agent_preset().is_some()
        {
            return Err(Error::Scope);
        }
        if matches!(self, Self::ClientsList | Self::ClientsRevoke) && kind != ClientKind::Cli {
            return Err(Error::Scope);
        }
        if !self
            .scopes()
            .iter()
            .all(|s| scopes.iter().any(|(g, _)| g == *s))
        {
            return Err(Error::Scope);
        }
        if self.requires_global_task_write() && !scopes.allows(Scope::TasksWrite, None) {
            return Err(Error::Bound);
        }
        Ok(())
    }
}

impl Action {
    pub(crate) fn requires_confirmation(&self) -> bool {
        self.name().class() == Class::Act
            || matches!(
                self,
                Self::BrowserSession(BrowserSession {
                    request: SessionRequest::Start { space: Some(_), .. }
                        | SessionRequest::Start {
                            local_edits: true,
                            ..
                        }
                })
            )
            || matches!(
                self,
                Self::BrowserTab(BrowserTab {
                    request: TabRequest::Grant { .. },
                    ..
                })
            )
    }

    pub(crate) fn result_limit(&self) -> Option<ResultLimit> {
        match self {
            Self::TasksList(p) => Some(ResultLimit::Rows(Some("tasks"), p.limit.0)),
            Self::NotesList(p) => Some(ResultLimit::Rows(Some("notes"), p.limit.0)),
            Self::AgentsRead(p) => Some(ResultLimit::Rows(Some("items"), p.last.0)),
            Self::SearchLocal(p) => Some(ResultLimit::Rows(None, p.limit.0)),
            Self::PagesRead(p) => Some(ResultLimit::Characters(p.max_chars.0)),
            _ => None,
        }
    }

    fn validate(&self) -> Result<(), Error> {
        match self {
            Self::BrowserSession(BrowserSession {
                request:
                    SessionRequest::Start {
                        space,
                        origin,
                        local_edits,
                    },
            }) if space.is_some() != origin.is_some() || (space.is_some() && *local_edits) => {
                Err(Error::Invalid)
            }
            Self::WorkspaceChange(p)
                if p.revision < 0
                    || p.workspace.is_none()
                        != matches!(p.request, workspace::Edit::CreateWorkspace { .. })
                    || matches!(&p.request,workspace::Edit::Task{cards:Some(cards),..} if cards.len()>16) =>
            {
                Err(Error::Invalid)
            }
            Self::WorkspaceWatch(p) if p.after < 0 => Err(Error::Invalid),
            Self::BrowserAct(p) if !valid_batch(p) => Err(Error::Invalid),
            Self::DeskAdd(p) if (p.kind == DeskKind::Page) != p.url.is_some() => {
                Err(Error::Invalid)
            }
            Self::SearchLocal(p) if p.kinds.as_ref().is_some_and(|v| v.len() > 4) => {
                Err(Error::Invalid)
            }
            Self::TasksCreate(p)
                if (p.state == Some(InitialTaskState::Inbox)
                    && (p.area.is_some() || p.project.is_some()))
                    || (p.owner == Some(Owner::You) && p.agent.is_some()) =>
            {
                Err(Error::Invalid)
            }
            Self::TasksUpdate(p) if p.owner == Some(Owner::You) && p.agent.is_some() => {
                Err(Error::Invalid)
            }
            _ => Ok(()),
        }
    }

    pub fn authorize(
        &self,
        caller: &Caller,
        resolved_task: Option<&str>,
        target_session: Option<&str>,
    ) -> Result<(), Error> {
        self.name().admit(caller.kind, &caller.scopes)?;
        if !self
            .name()
            .scopes()
            .iter()
            .all(|s| caller.scopes.allows(*s, resolved_task))
        {
            return Err(Error::Bound);
        }
        if !caller.scopes.allows(Scope::TasksWrite, None)
            && matches!(self, Self::TasksUpdate(p) if
                p.title.is_some() || p.area.is_some() || p.project.is_some() || p.owner.is_some()
                    || p.agent.is_some() || p.priority.is_some() || !p.due.unchanged()
                    || p.time.is_some() || p.repeat.is_some()
                    || p.state == Some(EditableState::Cancelled))
        {
            return Err(Error::Bound);
        }
        if caller.session.is_some() {
            let targets_session = matches!(self, Self::AgentsSend(_))
                || matches!(self, Self::AgentsHandoff(p) if matches!(p.to, HandoffTarget::Session(_)));
            if targets_session
                && (target_session.is_none() || target_session == caller.session.as_deref())
            {
                return Err(Error::Bound);
            }
        }
        Ok(())
    }
}

pub(crate) enum ResultLimit {
    Rows(Option<&'static str>, u32),
    Characters(u32),
}
impl ResultLimit {
    pub fn check(self, value: &Value) -> Result<(), Error> {
        let over = match self {
            Self::Rows(key, max) => key
                .map_or(value, |key| &value[key])
                .as_array()
                .is_some_and(|v| v.len() > max as usize),
            Self::Characters(max) => value["text"]
                .as_str()
                .is_some_and(|s| s.chars().nth(max as usize).is_some()),
        };
        if over {
            Err(Error::TooLarge)
        } else {
            Ok(())
        }
    }
}
