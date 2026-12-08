pub mod admission;
mod attachments;
pub use attachments::AttachmentSource;
mod control_port;
mod links;
mod pairs;
mod projection;
pub(crate) use projection::failure as task_failure;
mod task_changes;

pub use crate::ImportDestination as Scope;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use zephium_agents::*;
use zephium_control::grants::*;
use zephium_core::{
    ids::ProfileId,
    work::{WorkAreaId, WorkEnvironmentId},
};
use zephium_ipc::agent_session::{AgentRefusalV1 as R, *};
use zephium_store::{
    agent_sessions::{FinishedItem, Record},
    SqliteStore,
};
pub type Result<T> = std::result::Result<T, R>;

pub fn new_id() -> String {
    WorkAreaId::generate().to_string()
}
pub fn session_id(s: &str) -> Result<SessionId> {
    WorkAreaId::parse(s)
        .map(|id| SessionId(u128::from_be_bytes(id.bytes()).into()))
        .ok_or(R::Invalid)
}
fn now() -> String {
    jiff::Timestamp::now().to_string()
}
fn clipped(text: &str, bytes: usize) -> &str {
    &text[..text.floor_char_boundary(text.len().min(bytes))]
}
fn short(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}
pub fn label(provider: &ProviderSel) -> AgentProviderLabelV1 {
    let (kind, name, acp) = match provider {
        ProviderSel::Codex => (AgentProviderKindV1::Codex, "Codex", None),
        ProviderSel::Claude => (AgentProviderKindV1::Claude, "Claude Code", None),
        ProviderSel::Acp { preset_or_custom } if preset_or_custom == "gemini" => (
            AgentProviderKindV1::Acp,
            "Gemini",
            Some(preset_or_custom.clone()),
        ),
        ProviderSel::Acp {
            preset_or_custom: a,
        } => (AgentProviderKindV1::Acp, a.as_str(), Some(a.clone())),
    };
    AgentProviderLabelV1 {
        kind,
        label: name.into(),
        acp_agent: acp,
    }
}
pub fn provider(kind: AgentProviderKindV1, acp: Option<String>) -> Result<ProviderSel> {
    match (kind, acp) {
        (AgentProviderKindV1::Codex, None) => Ok(ProviderSel::Codex),
        (AgentProviderKindV1::Claude, None) => Ok(ProviderSel::Claude),
        (AgentProviderKindV1::Acp, Some(id)) if !id.is_empty() && id.len() <= 128 => {
            Ok(ProviderSel::Acp {
                preset_or_custom: id,
            })
        }
        _ => Err(R::Invalid),
    }
}
fn from_row(row: &Record) -> ProviderSel {
    match row.provider.as_str() {
        "codex" => ProviderSel::Codex,
        "claude" => ProviderSel::Claude,
        _ => ProviderSel::Acp {
            preset_or_custom: row.acp_agent.clone().unwrap_or_default(),
        },
    }
}
fn refusal(e: SessionRefusal) -> R {
    match e {
        SessionRefusal::Unavailable => R::Unavailable,
        SessionRefusal::NotFound => R::NotFound,
        SessionRefusal::Full => R::Full,
        SessionRefusal::Invalid => R::Invalid,
        SessionRefusal::Busy => R::Busy,
    }
}
fn start_refusal(e: StartRefusal) -> R {
    match e {
        StartRefusal::Unavailable | StartRefusal::SessionEnded => R::Unavailable,
        StartRefusal::Full => R::Full,
        StartRefusal::AlreadyStarted | StartRefusal::Busy => R::Busy,
        StartRefusal::Invalid => R::Invalid,
    }
}
pub fn item_view(i: Item) -> AgentItemV1 {
    AgentItemV1 {
        id: i.id.0,
        turn: i.turn.0,
        seq: i.seq.to_string(),
        rev: i.rev,
        status: i.status,
        body: i.body,
    }
}
fn saved<T, E>(result: std::result::Result<T, E>) -> Result<T> {
    result.map_err(|_| R::Unavailable)
}

struct Live {
    owner: Scope,
    row: Record,
    grant: Option<GrantId>,
    completed_turn: Option<TurnId>,
    settled_turn: Option<TurnId>,
    result_summary: String,
    result_list: bool,
    result_prs: Vec<zephium_core::github::GithubItem>,
    coordinated: bool,
    caps: Capabilities,
    base: u64,
    needs: Vec<(ResourceId, AgentNeedV1)>,
    line: String,
    plan: Option<AgentPlanProgressV1>,
    files: u32,
    diff: Option<(TurnId, String)>,
    final_message: Option<(TurnId, String)>,
    link_turn: Option<links::Turn>,
    linked_input: Option<String>,
    pending: Vec<FinishedItem>,
}
impl Live {
    fn new(owner: Scope, row: Record, base: u64, grant: Option<GrantId>) -> Self {
        Self {
            owner,
            row,
            base,
            grant,
            completed_turn: None,
            settled_turn: None,
            result_summary: String::new(),
            result_prs: Vec::new(),
            result_list: false,
            coordinated: false,
            caps: Default::default(),
            needs: vec![],
            line: String::new(),
            plan: None,
            files: 0,
            diff: None,
            final_message: None,
            link_turn: None,
            linked_input: None,
            pending: Vec::new(),
        }
    }
}
#[derive(Default)]
struct Book {
    task_changes: HashMap<(ProfileId, ResourceId), Option<State>>,
    attachments: VecDeque<(Scope, AttachmentRef, AttachmentSource)>,
    live: HashMap<String, Live>,
    folders: VecDeque<(ProfileId, String, PathBuf)>,
    pairs: HashMap<String, pairs::Pair>,
    held_links: HashMap<String, links::Delivery>,
    link_changes: HashSet<(ProfileId, String, String)>,
    confirms: HashMap<String, control_port::Pending>,
    closed: bool,
    dirty: HashSet<(ProfileId, String, String)>,
}
impl Book {
    fn awake(&self) -> usize {
        self.live
            .values()
            .filter(|l| !matches!(l.row.state, State::Ready { awake: false }))
            .count()
    }
}

fn unnamed(row: &Record) -> bool {
    row.origin == "new" && row.request.is_empty() && row.title == label(&from_row(row)).label
}

pub fn title(text: &str, p: &ProviderSel) -> String {
    text.lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect())
        .unwrap_or_else(|| label(p).label)
}

use zephium_core::ids::ResourceId;

enum StartSite {
    Desk(WorkAreaId, Option<WorkEnvironmentId>),
    /// A card on a desk: homed and placed there, its Task kept off the desk.
    Card {
        task: ResourceId,
        area: Option<WorkAreaId>,
        desk: WorkEnvironmentId,
        at: Option<zephium_core::work::desk::DeskPoint>,
    },
    Task(ResourceId),
    Existing {
        area: Option<WorkAreaId>,
        task: ResourceId,
        desk: Option<WorkEnvironmentId>,
    },
    Pickup {
        task: ResourceId,
        revision: String,
        rules_revision: u64,
        claim: Option<ResourceId>,
    },
    Control,
}
impl From<WorkAreaId> for StartSite {
    fn from(area: WorkAreaId) -> Self {
        Self::Desk(area, None)
    }
}

pub struct Start<A = WorkAreaId> {
    pub owner: Scope,
    pub area: A,
    pub folder: PathBuf,
    pub provider: ProviderSel,
    pub launch: Launch,
    pub title: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: String,
    pub confirm_full_access: bool,
}

enum LaunchFailure {
    Agent(R),
    Control(zephium_control::wire::Error),
}
impl From<R> for LaunchFailure {
    fn from(value: R) -> Self {
        Self::Agent(value)
    }
}
impl LaunchFailure {
    fn agent(self) -> R {
        match self {
            Self::Agent(r) => r,
            Self::Control(_) => R::Unavailable,
        }
    }
    fn control(self) -> zephium_control::wire::Error {
        match self {
            Self::Control(error) => error,
            Self::Agent(r) => crate::shell::control_actions::error(control_port::map(r)),
        }
    }
}

struct PreparedStart {
    pickup: Option<(String, u64, Option<ResourceId>)>,
    place: Option<Option<zephium_core::work::desk::DeskPoint>>,
    owner: Scope,
    row: Record,
    spec: StartSpec,
    draft: Option<Launch>,
    leases: Vec<StagedAttachment>,
    host: AgentHost,
    restarting: bool,
    /// Why the session runs without Zephium's tools, when it does.
    without_tools: Option<GrantRefusal>,
}

/// A session started without words that has not had a turn since.
fn untouched(row: &Record) -> bool {
    row.origin == "new" && row.request.is_empty() && row.last_turn_at.is_none()
}

/// Why a session runs without Zephium's tools, in words with the next step.
pub(crate) fn without_tools(refusal: GrantRefusal) -> &'static str {
    match refusal {
        GrantRefusal::CliMissing => {
            "This copy of Zephium is missing its browser tools, so the agent works without them. Reinstall Zephium to bring them back."
        }
        GrantRefusal::Capacity => {
            "Too many agents are using Zephium's browser tools, so this one works without them. Stop another session, then restart this one."
        }
        GrantRefusal::Disabled | GrantRefusal::Store => {
            "Zephium's browser tools couldn't start for this agent, so it works without them. Restart the session to try again."
        }
    }
}

pub type DeskReply<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub trait DeskAdmission: Send + Sync {
    fn home(
        &self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        area: WorkAreaId,
    ) -> DeskReply<'_, ResourceId>;
    fn active(&self) -> DeskReply<'_, Scope>;
    fn existing_task<'a>(
        &'a self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        wanted: &'a str,
    ) -> DeskReply<'a, (WorkAreaId, String)>;
    fn area<'a>(
        &'a self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        wanted: Option<&'a str>,
        title: &'a str,
    ) -> DeskReply<'a, WorkAreaId>;
    fn new_task<'a>(&'a self, owner: Scope, title: &'a str) -> DeskReply<'a, ResourceId>;
    fn drop_task(&self, owner: Scope, task: ResourceId) -> DeskReply<'_, ()>;
}
impl DeskAdmission for crate::Handle {
    fn home(
        &self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        area: WorkAreaId,
    ) -> DeskReply<'_, ResourceId> {
        Box::pin(admission::home(self, owner, desk, area))
    }
    fn active(&self) -> DeskReply<'_, Scope> {
        Box::pin(admission::scope(self))
    }
    fn existing_task<'a>(
        &'a self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        wanted: &'a str,
    ) -> DeskReply<'a, (WorkAreaId, String)> {
        Box::pin(admission::existing_task(self, owner, desk, wanted))
    }
    fn area<'a>(
        &'a self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        wanted: Option<&'a str>,
        title: &'a str,
    ) -> DeskReply<'a, WorkAreaId> {
        Box::pin(async move {
            if self.active().await? != owner {
                return Err(R::NotFound);
            }
            let area = admission::task(self, owner, desk, wanted, title).await?;
            if self.active().await? != owner {
                return Err(R::NotFound);
            }
            Ok(area)
        })
    }
    fn new_task<'a>(&'a self, owner: Scope, title: &'a str) -> DeskReply<'a, ResourceId> {
        Box::pin(async move {
            if self.active().await? != owner {
                return Err(R::NotFound);
            }
            let record = admission::new_task(self, owner, title).await?;
            ResourceId::parse(&record.id).ok_or(R::Unavailable)
        })
    }
    fn drop_task(&self, owner: Scope, task: ResourceId) -> DeskReply<'_, ()> {
        Box::pin(async move { admission::trash_task(self, owner, &task.to_string()).await })
    }
}
pub struct AgentSessions {
    #[cfg(target_os = "macos")]
    group_root: Option<PathBuf>,
    attachment_budget: Arc<tokio::sync::Semaphore>,
    pub host: AgentHost,

    store: Arc<SqliteStore>,
    issuer: Arc<dyn GrantIssuer>,
    root: PathBuf,
    desk: Arc<dyn DeskAdmission>,
    runtime: tokio::runtime::Handle,
    book: Arc<Mutex<Book>>,
    grant_changes: Mutex<()>,
    archived_host: bool,
    pub changed: tokio::sync::Notify,
    wake_links: tokio::sync::Notify,
    lifecycle: tokio::sync::Mutex<()>,
}

struct SessionArchive {
    store: Arc<SqliteStore>,
    book: Arc<Mutex<Book>>,
}
impl ItemArchive for SessionArchive {
    fn page(&self, session: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item> {
        let id = session.0.to_string();
        let Some(profile) = self
            .book
            .lock()
            .expect("agent sessions")
            .live
            .get(&id)
            .map(|live| live.owner.profile)
        else {
            return vec![];
        };
        self.store
            .agent_sessions(profile, move |db| db.items(&id, before, limit.min(100)))
            .unwrap_or_default()
    }
}

impl AgentSessions {
    pub fn new(
        host: AgentHost,
        store: Arc<SqliteStore>,
        issuer: Arc<dyn GrantIssuer>,
        root: PathBuf,

        desk: Arc<dyn DeskAdmission>,
    ) -> Self {
        Self {
            host,
            #[cfg(target_os = "macos")]
            group_root: None,
            attachment_budget: Arc::new(tokio::sync::Semaphore::new(STAGED_ATTACHMENT_BYTES)),

            desk,
            runtime: tokio::runtime::Handle::current(),
            store,
            issuer,
            root,
            book: Default::default(),
            archived_host: false,
            grant_changes: Default::default(),
            changed: Default::default(),
            wake_links: Default::default(),
            lifecycle: Default::default(),
        }
    }
    #[cfg(target_os = "macos")]
    pub fn with_group_records(mut self, root: PathBuf) -> Self {
        self.group_root = Some(root);
        self
    }
    pub fn with_durable_archive(mut self) -> Self {
        self.host = self.host.with_archive(Arc::new(SessionArchive {
            store: self.store.clone(),
            book: self.book.clone(),
        }));
        self.archived_host = true;
        self
    }
    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().expect("agent sessions")
    }
    pub fn take_changes(&self) -> Vec<(ProfileId, String, String)> {
        self.book().dirty.drain().collect()
    }
    fn dirty(&self, book: &mut Book, owner: Scope, id: &str) {
        book.dirty
            .insert((owner.profile, owner.space.to_string(), id.into()));
        self.changed.notify_one();
    }
    pub fn picked(&self, owner: Scope, path: &Path) -> Result<AgentFolderV1> {
        let path = admission::folder(path)?;
        let trusted = self.trusted(owner, &path)?;
        let settings_files = [
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".mcp.json",
            ".codex/config.toml",
            "AGENTS.md",
            "CLAUDE.md",
        ]
        .into_iter()
        .filter(|f| path.join(f).is_file())
        .map(str::to_owned)
        .collect();
        let protected = admission::protected_folder(&path);
        let grant = new_id();
        let display = path.to_str().ok_or(R::Folder)?.to_owned();
        let mut book = self.book();
        if book.folders.len() >= 64 {
            book.folders.pop_front();
        }
        book.folders.push_back((owner.profile, grant.clone(), path));
        Ok(AgentFolderV1 {
            grant,
            display,
            trusted,
            settings_files,
            protected,
        })
    }
    pub async fn default_folder(
        self: &Arc<Self>,
        owner: Scope,
        task: Option<String>,
    ) -> Result<Option<AgentFolderV1>> {
        if self.desk.active().await? != owner {
            return Err(R::NotFound);
        }
        if let Some(task) = task.as_deref() {
            self.desk.existing_task(owner, None, task).await?;
        }
        let sessions = self.clone();
        let chosen = tokio::task::spawn_blocking(move || {
            let space = owner.space.to_string();
            let paths = saved(sessions.store.agent_sessions(owner.profile, move |db| {
                db.recent_folders(&space, task.as_deref())
            }))?;
            for path in paths {
                if admission::protected_folder(Path::new(&path))
                    || !Path::new(&path)
                        .canonicalize()
                        .is_ok_and(|canonical| canonical == Path::new(&path))
                {
                    continue;
                }
                match sessions.picked(owner, Path::new(&path)) {
                    Err(R::Folder) => continue,
                    result => return result.map(Some),
                }
            }
            Ok(None)
        })
        .await
        .map_err(|_| R::Unavailable)??;
        if self.desk.active().await? != owner {
            return Err(R::NotFound);
        }
        Ok(chosen)
    }
    pub fn folder(&self, owner: Scope, grant: &str) -> Result<PathBuf> {
        let path = self
            .book()
            .folders
            .iter()
            .find(|(p, g, _)| *p == owner.profile && g == grant)
            .map(|(_, _, p)| p.clone())
            .ok_or(R::Folder)?;
        let current = admission::folder(&path)?;
        if current != path {
            return Err(R::Folder);
        }
        Ok(path)
    }
    pub fn trust(&self, owner: Scope, grant: &str) -> Result<()> {
        self.trust_path(owner, &self.folder(owner, grant)?)
    }
    fn trust_path(&self, owner: Scope, path: &Path) -> Result<()> {
        let p = path.to_str().ok_or(R::Folder)?.to_owned();
        saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.trust(&p)),
        )
    }
    fn trusted(&self, owner: Scope, path: &Path) -> Result<bool> {
        let p = path.to_str().ok_or(R::Folder)?.to_owned();
        saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.trusted(&p)),
        )
    }
    fn rows(&self, owner: Scope) -> Result<Vec<Record>> {
        let space = owner.space.to_string();
        saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.list(&space)),
        )
    }
    fn stored_home(&self, owner: Scope, id: &str) -> Result<Option<String>> {
        let session = id.to_owned();
        saved(self.store.agent_sessions(owner.profile, move |d| {
            d.session_home(&owner.space.to_string(), &session)
        }))
    }

    pub fn record(&self, owner: Scope, id: &str) -> Result<Record> {
        session_id(id)?;
        if let Some(l) = self.book().live.get(id) {
            return if l.owner == owner {
                let mut row = l.row.clone();
                if row.home_desk.is_some() {
                    row.home_desk = self.stored_home(owner, id)?;
                }
                Ok(row)
            } else {
                Err(R::NotFound)
            };
        }
        self.rows(owner)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or(R::NotFound)
    }
    pub fn existing_native(
        &self,
        owner: Scope,
        provider: &ProviderSel,
        native: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .rows(owner)?
            .into_iter()
            .find(|row| from_row(row) == *provider && row.native.as_deref() == Some(native))
            .map(|row| row.id))
    }
    fn save(&self, owner: Scope, row: &Record) -> Result<()> {
        let r = row.clone();
        saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.update(&r)),
        )
    }
    pub async fn provider_host(
        &self,
        owner: Scope,
        p: &ProviderSel,
        refresh: bool,
    ) -> Result<AgentHost> {
        if let ProviderSel::Acp { preset_or_custom } = p {
            if WorkAreaId::parse(preset_or_custom).is_some() {
                let registration = self.registered_acp(owner, preset_or_custom)?;
                return self
                    .host
                    .for_acp(registration, refresh)
                    .await
                    .ok_or(R::Provider);
            }
        }
        Ok(self.host.clone())
    }
    fn registered_acp(&self, owner: Scope, id: &str) -> Result<AcpProgram> {
        session_id(id)?;
        let id = id.to_owned();
        let row = saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.acp(&id)),
        )?
        .ok_or(R::Provider)?;
        validate_acp(&row)?;
        Ok(AcpProgram {
            name: row.id,
            program: row.program.into(),
            args: row.args,
        })
    }
    pub async fn preflight(
        &self,
        owner: Scope,
        path: &Path,
        p: &ProviderSel,
        mode: &str,
        confirm: bool,
    ) -> Result<ProviderStatus> {
        if self.desk.active().await? != owner {
            return Err(R::NotFound);
        }
        self.launch_provider(owner, path, p, mode, confirm)
            .await
            .map(|v| v.0)
    }
    async fn launch_provider(
        &self,
        owner: Scope,
        path: &Path,
        p: &ProviderSel,
        mode: &str,
        confirm: bool,
    ) -> Result<(ProviderStatus, AgentHost)> {
        if admission::folder(path)? != path {
            return Err(R::Folder);
        }
        if !self.trusted(owner, path)? {
            return Err(R::NeedsTrust);
        }
        self.available_provider(owner, p, mode, confirm).await
    }
    async fn available_provider(
        &self,
        owner: Scope,
        p: &ProviderSel,
        mode: &str,
        confirm: bool,
    ) -> Result<(ProviderStatus, AgentHost)> {
        admission::mode(p, mode, confirm)?;
        {
            let book = self.book();
            if book.closed {
                return Err(R::Unavailable);
            }
            if book.awake() >= 5 {
                return Err(R::Full);
            }
        }
        let host = self.provider_host(owner, p, false).await?;
        let status = host
            .provider_status(p)
            .await
            .filter(|s| s.path.as_ref().is_some_and(|p| p.is_absolute()) && !s.below_floor)
            .ok_or(R::Provider)?;
        Ok((status, host))
    }
    pub async fn start_intent(
        &self,
        owner: Scope,
        input: AgentStartV1,
        home: impl FnOnce() -> Option<PathBuf> + Send,
    ) -> Result<AgentSessionIdV1> {
        let _gate = self.lifecycle.lock().await;
        admission::space_matches(owner, &input.space)?;
        let desk = input
            .desk
            .as_deref()
            .map(|id| self.require_desk(owner, id))
            .transpose()?;
        let provider = provider(input.provider, input.acp_agent)?;
        let title = title(&input.text, &provider);
        let original_request = short(&input.text, 2000);
        let msg = self.message(owner, input.text, input.attachments, input.handoff)?;
        let (folder, existing_area) = match input.folder {
            AgentStartFolderV1::Grant { grant } => {
                let folder = self.folder(owner, &grant)?;
                self.preflight(
                    owner,
                    &folder,
                    &provider,
                    &input.mode,
                    input.confirm_full_access,
                )
                .await?;
                (folder, None)
            }
            AgentStartFolderV1::Session { session } => {
                let folder = admission::folder(Path::new(&self.record(owner, &session)?.folder))?;
                self.preflight(
                    owner,
                    &folder,
                    &provider,
                    &input.mode,
                    input.confirm_full_access,
                )
                .await?;
                (folder, None)
            }
            AgentStartFolderV1::NewFolder => {
                if self.desk.active().await? != owner {
                    return Err(R::NotFound);
                }
                self.available_provider(owner, &provider, &input.mode, input.confirm_full_access)
                    .await?;
                let existing = match input.task.as_deref() {
                    Some(task) => Some(self.desk.existing_task(owner, desk, task).await?),
                    None => None,
                };
                if self.desk.active().await? != owner {
                    return Err(R::NotFound);
                }
                let home = home().ok_or(R::CreateFolder)?;
                let folder_title = existing
                    .as_ref()
                    .map_or_else(|| title.clone(), |(_, name)| name.clone());
                let created = admission::new_folder(home, folder_title).await?;
                if self.desk.active().await? != owner {
                    return Err(R::NotFound);
                }
                self.trust_path(owner, created.path())?;
                (created.keep(), existing.map(|(area, _)| area))
            }
        };
        let mut created = None;
        let site = match desk {
            Some(desk) => {
                let area = match (existing_area, input.task.as_deref()) {
                    (Some(area), _) => Some(area),
                    (None, Some(task)) => {
                        Some(self.desk.existing_task(owner, Some(desk), task).await?.0)
                    }
                    (None, None) => None,
                };
                let task = match area {
                    Some(area) => self.desk.home(owner, Some(desk), area).await?,
                    None => *created.insert(self.desk.new_task(owner, &title).await?),
                };
                StartSite::Card {
                    task,
                    area,
                    desk,
                    at: input.at,
                }
            }
            None => StartSite::Desk(
                match existing_area {
                    Some(area) => area,
                    None => {
                        self.desk
                            .area(owner, None, input.task.as_deref(), &title)
                            .await?
                    }
                },
                None,
            ),
        };
        let prompt = (!msg.text.is_empty() || !msg.attachments.is_empty()).then_some(msg);
        let launched = self
            .launch_checked(
                Start {
                    owner,
                    area: site,
                    folder,
                    provider,
                    launch: Launch::New { prompt },
                    title,
                    model: input.model,
                    effort: input.effort,
                    mode: input.mode,
                    confirm_full_access: input.confirm_full_access,
                },
                None,
                None,
                None,
                Some(original_request),
            )
            .await
            .map_err(LaunchFailure::agent);
        if let (Err(_), Some(task)) = (&launched, created) {
            let key = task.to_string();
            let kept = self.rows(owner).map_or(true, |rows| {
                rows.iter().any(|r| r.home_task.as_deref() == Some(&key))
            });
            if !kept {
                let _ = self.desk.drop_task(owner, task).await;
            }
        }
        Ok(AgentSessionIdV1 { session: launched? })
    }
    pub async fn start(&self, s: Start) -> Result<String> {
        let _gate = self.lifecycle.lock().await;
        self.launch(s, None, None).await
    }
    async fn launch<A: Into<StartSite>>(
        &self,
        s: Start<A>,
        restart: Option<Record>,
        pair: Option<(String, &str)>,
    ) -> Result<String> {
        self.launch_checked(s, restart, pair, None, None)
            .await
            .map_err(LaunchFailure::agent)
    }

    async fn launch_checked<A: Into<StartSite>>(
        &self,
        mut s: Start<A>,
        restart: Option<Record>,
        pair: Option<(String, &str)>,
        gate: Option<(crate::control::Gate, Arc<Self>)>,
        request: Option<String>,
    ) -> std::result::Result<String, LaunchFailure> {
        let site = s.area.into();
        if !matches!(site, StartSite::Pickup { .. }) && self.desk.active().await? != s.owner {
            return Err(R::NotFound.into());
        }
        let (status, host) = self
            .launch_provider(
                s.owner,
                &s.folder,
                &s.provider,
                &s.mode,
                s.confirm_full_access,
            )
            .await?;
        let pickup = match &site {
            StartSite::Pickup {
                revision,
                rules_revision,
                claim,
                ..
            } => Some((revision.clone(), *rules_revision, *claim)),
            _ => None,
        };
        let home_desk = match &site {
            StartSite::Desk(_, desk) | StartSite::Existing { desk, .. } => {
                desk.map(|id| id.to_string())
            }
            StartSite::Card { desk, .. } => Some(desk.to_string()),
            _ => None,
        };
        let place = match &site {
            StartSite::Card { at, .. } if restart.is_none() => Some(*at),
            _ => None,
        };
        let (area, home) = match site {
            StartSite::Desk(area, desk) => {
                (Some(area), Some(self.desk.home(s.owner, desk, area).await?))
            }
            StartSite::Existing { area, task, .. } | StartSite::Card { area, task, .. } => {
                (area, Some(task))
            }
            StartSite::Task(task) => {
                self.task_record(s.owner, task)?;
                (None, Some(task))
            }
            StartSite::Pickup {
                task,
                revision,
                rules_revision,
                ..
            } => {
                use zephium_core::ports::store::Store;
                let store: crate::SharedStore = self.store.clone();
                let sys = crate::system::ProfileSystem {
                    store: &store,
                    profile: s.owner.profile,
                };
                if self.task_record(s.owner, task)?.revision != revision
                    || sys.area(s.owner.space).map_err(|_| R::NotFound)?.revision != rules_revision
                    || !zephium_core::preferences::ai_enabled(|k| self.store.app_setting(k))
                    || self.store.app_setting("tasks.enabled").as_deref() == Some("false")
                {
                    return Err(R::Busy.into());
                }
                if !self.trusted(s.owner, &s.folder)? {
                    return Err(R::NeedsTrust.into());
                }
                (None, Some(task))
            }
            StartSite::Control => (None, None),
        };
        if self.book().closed {
            return Err(R::Unavailable.into());
        }
        if restart.is_none() {
            if let Launch::Continue(native) = &s.launch {
                if let Some(row) = self
                    .rows(s.owner)?
                    .into_iter()
                    .find(|r| from_row(r) == s.provider && r.native.as_deref() == Some(&native.0))
                {
                    return Ok(row.id);
                }
            }
        }
        let (origin, origin_native) = match &s.launch {
            Launch::New { .. } => ("new", None),
            Launch::Continue(n) => ("continued", Some(n.0.clone())),
            Launch::Fork(n) => ("forked", Some(n.0.clone())),
        };
        let restarting = restart.is_some();
        let mut row = restart.unwrap_or_else(|| Record {
            id: new_id(),
            space: s.owner.space.to_string(),
            desk_area: None,
            home_desk,
            parent_native: None,
            home_task: home.map(|id| id.to_string()),
            provider: match &s.provider {
                ProviderSel::Codex => "codex",
                ProviderSel::Claude => "claude",
                ProviderSel::Acp { .. } => "acp",
            }
            .into(),
            acp_agent: label(&s.provider).acp_agent,
            program: String::new(),
            version: None,
            native: if origin == "continued" {
                origin_native.clone()
            } else {
                None
            },
            origin: origin.into(),
            origin_native,
            folder: s.folder.to_string_lossy().into_owned(),
            created_at: now(),
            request: request.unwrap_or_else(|| match &s.launch {
                Launch::New {
                    prompt: Some(input),
                } => short(&input.text, 2000),
                _ => String::new(),
            }),
            tail: vec![],
            title: s.title,
            model: s.model.clone(),
            effort: s.effort.clone(),
            mode: s.mode.clone(),
            state: State::Starting(Phase::Launching),
            browser_access: false,
            pair: pair.as_ref().map(|p| p.0.clone()),
            pair_role: pair.map(|p| p.1.into()),
            updated_at: now(),
            last_turn_at: None,
            last_text: String::new(),
            attention: None,
        });
        row.state = State::Starting(Phase::Launching);
        row.program = status
            .path
            .ok_or(R::Provider)?
            .to_string_lossy()
            .into_owned();
        row.version = status.version;
        row.browser_access = false;
        row.updated_at = now();
        let id = row.id.clone();
        let sid = session_id(&id)?;
        let draft = (row.native.is_none() && !restarting).then(|| s.launch.clone());
        let leases = if let Launch::New {
            prompt: Some(input),
        } = &mut s.launch
        {
            self.prepare_attachments(s.owner, &s.provider, &sid, input)
                .await?
        } else {
            Vec::new()
        };
        let prepared = PreparedStart {
            pickup,
            place,
            owner: s.owner,
            row,
            draft,
            leases,
            host,
            restarting,
            without_tools: None,
            spec: StartSpec {
                #[cfg(target_os = "macos")]
                group_record: self
                    .group_root
                    .as_ref()
                    .map(|root| root.join(s.owner.profile.to_string()).join(&id)),
                id: sid,
                provider: s.provider,
                folder: s.folder,
                launch: s.launch,
                model: s.model,
                effort: s.effort,
                mode: ModeId(s.mode),
                mcp: None,
                attachments_dir: self.root.join(s.owner.profile.to_string()),
            },
        };
        match gate {
            Some((gate, sessions)) => gate
                .start(Box::new(move |area, permit| {
                    sessions
                        .admit_start(prepared, area, Some(permit))
                        .map_err(LaunchFailure::control)
                }))
                .await
                .map_err(LaunchFailure::Control)?,
            None => self.admit_start(prepared, area, None)?,
        };
        Ok(id)
    }
    fn admit_start(
        &self,
        mut ready: PreparedStart,
        area: Option<WorkAreaId>,
        permit: Option<crate::control::StartPermit<'_>>,
    ) -> std::result::Result<StartReceipt, LaunchFailure> {
        let id = ready.row.id.clone();
        ready.row.desk_area = area.map(|id| id.to_string());
        if let Some(p) = &permit {
            ready.row.home_task = Some(p.home.to_string());
        }
        let home = ready.row.home_task.as_deref().ok_or(R::NotFound)?;
        admission::still_admitting()?;
        match self.issuer.issue(SessionGrantRequest {
            profile: ready.owner.profile.to_string(),
            space: ready.row.space.clone(),
            task: Some(home.into()),
            session: id.clone(),
            label: ready.row.title.clone(),
            scopes: ScopeSet::agent_session(Some(home)),
            permission_tool: ready.spec.provider == ProviderSel::Claude,
        }) {
            Ok(endpoint) => ready.spec.mcp = Some(endpoint),
            Err(refusal) => {
                ready.spec.mcp = None;
                ready.without_tools = Some(refusal);
            }
        }
        let grant = ready.spec.mcp.as_ref().map(|e| e.grant.clone());
        let persist_and_start = || self.persist_and_start(ready);
        let result = match permit {
            Some(permit) => permit
                .admit(persist_and_start)
                .map_err(LaunchFailure::Control)
                .and_then(|result| result.map_err(LaunchFailure::Agent)),
            None => persist_and_start().map_err(LaunchFailure::Agent),
        };
        if result.is_err() {
            if self.book().live.contains_key(&id) {
                let _ = self.apply(&id, SessionEvent::State(State::Failed(Failure::Spawn)));
            } else if let Some(grant) = grant {
                self.issuer.revoke(&grant);
            }
        }
        result
    }

    fn persist_and_start(&self, ready: PreparedStart) -> Result<StartReceipt> {
        let PreparedStart {
            pickup,
            place,
            owner,
            mut row,
            draft,
            spec,
            leases,
            host,
            restarting,
            without_tools: refused,
        } = ready;
        let id = row.id.clone();
        admission::still_admitting()?;
        let mut base = if restarting {
            self.page_db(owner, &id, None, 1)?
                .last()
                .map_or(0, |i| i.seq)
        } else {
            0
        };
        let new = row.clone();
        let inserted = saved(self.store.agent_sessions(owner.profile, move |db| {
            if let Some((revision, rules, claim)) = pickup {
                if !db.admits_pickup(&new, &revision, rules, claim)? {
                    return Ok(Err(R::Busy));
                }
            }
            if let Some(desk) = &new.home_desk {
                if !db.active_desk(&new.space, desk)? {
                    return Ok(Err(R::NotFound));
                }
            }
            if restarting {
                db.update(&new)?;
                Ok(Ok(()))
            } else {
                Ok(db
                    .insert_placed(&new, draft.as_ref(), place)?
                    .then_some(())
                    .ok_or(R::Full))
            }
        }))?;
        inserted?;
        if let (None, Some(refusal)) = (&spec.mcp, refused) {
            base += 1;
            let item = Item {
                id: ItemId(new_id()),
                turn: TurnId(id.clone()),
                seq: base,
                rev: 1,
                status: ItemStatus::Done,
                body: ItemBody::Notice {
                    level: Level::Warning,
                    text: without_tools(refusal).into(),
                },
            };
            let key = id.clone();
            saved(
                self.store
                    .agent_sessions(owner.profile, move |db| db.write_items(&key, vec![item])),
            )?;
        }
        {
            let mut book = self.book();
            if book.closed {
                drop(book);
                row.state = State::Stopped(StopReason::AppClosed);
                self.save(owner, &row)?;
                return Err(R::Unavailable);
            }
            if let Some(task) = row.home_task.as_deref().and_then(ResourceId::parse) {
                book.task_changes.insert((owner.profile, task), None);
                crate::system::coordinator::wake();
            }
            book.live.insert(
                id.clone(),
                Live::new(
                    owner,
                    row,
                    if self.archived_host { 0 } else { base },
                    spec.mcp.as_ref().map(|e| e.grant.clone()),
                ),
            );
            self.dirty(&mut book, owner, &id);
        }
        admission::still_admitting()?;
        let _runtime = self.runtime.enter();
        host.admit_start_after(spec, leases, base, admission::deadline())
            .map_err(start_refusal)
    }
    fn task_record(
        &self,
        owner: Scope,
        id: ResourceId,
    ) -> Result<zephium_core::resources::ResourceRecord> {
        let store: crate::SharedStore = self.store.clone();
        let row = crate::system::ProfileSystem {
            store: &store,
            profile: owner.profile,
        }
        .record(&id.to_string())
        .map_err(|_| R::NotFound)?;
        if row.trashed
            || !matches!(&row.draft.content,zephium_core::resources::ResourceContent::Task{area:Some(a),..} if *a==owner.space)
        {
            return Err(R::NotFound);
        }
        Ok(row)
    }

    pub async fn start_for_task(
        &self,
        owner: Scope,
        task: ResourceId,
        area_name: &str,
        home: Option<PathBuf>,
    ) -> Result<String> {
        self.start_claimed(owner, task, area_name, home, None).await
    }
    pub(crate) async fn start_claimed(
        &self,
        owner: Scope,
        task: ResourceId,
        area_name: &str,
        home: Option<PathBuf>,
        claim: Option<ResourceId>,
    ) -> Result<String> {
        use zephium_core::ports::store::Store;
        use zephium_core::{
            areas::AgentModeRule,
            resources::ResourceContent,
            tasks::{AgentProviderKind, TaskOwner, TaskState},
        };
        let _gate = self.lifecycle.lock().await;
        if ["tasks.enabled", "ai.enabled"]
            .iter()
            .any(|key| self.store.app_setting(key).as_deref() == Some("false"))
        {
            return Err(R::Unavailable);
        }
        {
            let book = self.book();
            let mut running = book.live.values().filter(|l| {
                l.coordinated
                    && l.owner.profile == owner.profile
                    && !matches!(l.row.state, State::Ready { .. })
            });
            if running
                .clone()
                .any(|l| l.row.home_task.as_deref().and_then(ResourceId::parse) == Some(task))
            {
                return Err(R::Busy);
            }
            if running.by_ref().take(3).count() == 3 {
                return Err(R::Full);
            }
        }
        let row = self.task_record(owner, task)?;
        let ResourceContent::Task {
            agent,
            owner: TaskOwner::Agent | TaskOwner::Both,
            status: TaskState::Ready,
            ..
        } = &row.draft.content
        else {
            return Err(R::Invalid);
        };
        let store: crate::SharedStore = self.store.clone();
        let sys = crate::system::ProfileSystem {
            store: &store,
            profile: owner.profile,
        };
        let settings = sys.area(owner.space).map_err(|_| R::NotFound)?;
        let agent = agent
            .as_ref()
            .or(settings.default_agent.as_ref())
            .ok_or(R::Provider)?;
        let provider = match agent.provider {
            AgentProviderKind::Codex => ProviderSel::Codex,
            AgentProviderKind::Claude => ProviderSel::Claude,
            AgentProviderKind::Acp => ProviderSel::Acp {
                preset_or_custom: agent.acp_agent.clone().ok_or(R::Invalid)?,
            },
        };
        let mode = match (settings.rules.agent_mode, &provider) {
            (AgentModeRule::Ask, _) | (AgentModeRule::Edits, ProviderSel::Codex) => "ask",
            (AgentModeRule::ReadOnly, ProviderSel::Claude) => "plan",
            (AgentModeRule::ReadOnly, _) => "read_only",
            (AgentModeRule::Edits, _) => "edits",
        };
        let folder = match agent.folder {
            Some(id) => Some(
                settings
                    .connections
                    .folders
                    .iter()
                    .find(|f| f.id == id)
                    .ok_or(R::Folder)?,
            ),
            None => settings.connections.folders.first(),
        };
        let created = if folder.is_none() {
            self.available_provider(owner, &provider, mode, false)
                .await?;
            Some(
                admission::new_folder(home.ok_or(R::CreateFolder)?, row.draft.title.clone())
                    .await?,
            )
        } else {
            None
        };
        let path = match (folder, &created) {
            (Some(f), _) => admission::folder(Path::new(&f.path))?,
            (_, Some(f)) => {
                self.trust_path(owner, f.path())?;
                f.path().to_owned()
            }
            _ => return Err(R::Folder),
        };
        let detail = sys.detail(&task.to_string()).map_err(|_| R::NotFound)?;
        if detail.row.revision != row.revision {
            return Err(R::Busy);
        }
        let text = crate::system::preamble::build(&detail, area_name, &settings.rules.text);
        let id = self
            .launch_checked(
                Start {
                    owner,
                    area: StartSite::Pickup {
                        task,
                        revision: row.revision,
                        rules_revision: settings.revision,
                        claim,
                    },
                    folder: path,
                    provider,
                    launch: Launch::New {
                        prompt: Some(TurnInput {
                            text,
                            ..Default::default()
                        }),
                    },
                    title: row.draft.title,
                    model: agent.model.clone(),
                    effort: None,
                    mode: mode.into(),
                    confirm_full_access: false,
                },
                None,
                None,
                None,
                None,
            )
            .await
            .map_err(LaunchFailure::agent)?;
        if let Some(live) = self.book().live.get_mut(&id) {
            live.coordinated = true;
        }
        if let Some(f) = created {
            f.keep();
        }
        Ok(id)
    }

    async fn validate_home(&self, owner: Scope, row: &Record) -> Result<()> {
        let home = row
            .home_task
            .as_deref()
            .map(|key| ResourceId::parse(key).ok_or(R::Invalid))
            .transpose()?;
        if let Some(id) = home {
            self.task_record(owner, id)?;
        }
        if let Some(area) = row.desk_area.as_deref().and_then(WorkAreaId::parse) {
            let task = home.ok_or(R::NotFound)?;
            let desk = row.home_desk.as_deref().and_then(WorkEnvironmentId::parse);
            match self.desk.home(owner, desk, area).await {
                Ok(found) if found == task => {}
                Err(R::NotFound) => {
                    // The session may have moved while its original task area stayed on another desk.
                    if self.desk.active().await? != owner {
                        return Err(R::NotFound);
                    }
                    if !saved(self.store.agent_sessions(owner.profile, move |db| {
                        db.has_task_area(
                            &owner.space.to_string(),
                            &area.to_string(),
                            &task.to_string(),
                        )
                    }))? {
                        return Err(R::NotFound);
                    }
                }
                Ok(_) => return Err(R::NotFound),
                Err(why) => return Err(why),
            }
        } else if home.is_none() {
            return Err(R::NotFound);
        }
        Ok(())
    }
    async fn site(&self, owner: Scope, row: &Record) -> Result<StartSite> {
        self.validate_home(owner, row).await?;
        let task = row
            .home_task
            .as_deref()
            .and_then(ResourceId::parse)
            .ok_or(R::NotFound)?;
        Ok(StartSite::Existing {
            area: row.desk_area.as_deref().and_then(WorkAreaId::parse),
            task,
            desk: row.home_desk.as_deref().and_then(WorkEnvironmentId::parse),
        })
    }

    pub async fn copy_session(&self, owner: Scope, id: &str) -> Result<String> {
        let row = self.record(owner, id)?;
        let _gate = self.lifecycle.lock().await;
        self.launch_checked(
            Start {
                owner,
                area: self.site(owner, &row).await?,
                provider: from_row(&row),
                folder: row.folder.into(),
                launch: Launch::Fork(NativeId(row.native.ok_or(R::NotFound)?)),
                title: row.title,
                model: row.model,
                effort: row.effort,
                mode: "ask".into(),
                confirm_full_access: false,
            },
            None,
            None,
            None,
            None,
        )
        .await
        .map_err(LaunchFailure::agent)
    }
    pub async fn restart(&self, owner: Scope, id: &str, confirm_full_access: bool) -> Result<()> {
        self.restart_at(owner, id, confirm_full_access, None).await
    }
    pub async fn restart_at(
        &self,
        owner: Scope,
        id: &str,
        confirm_full_access: bool,
        folder: Option<PathBuf>,
    ) -> Result<()> {
        self.restart_checked(owner, id, confirm_full_access, folder, None)
            .await
    }
    pub(crate) async fn resume_for_task(
        &self,
        owner: Scope,
        task: ResourceId,
        session: &str,
        claim: ResourceId,
    ) -> Result<()> {
        self.restart_checked(owner, session, false, None, Some((task, claim)))
            .await
    }
    async fn restart_checked(
        &self,
        owner: Scope,
        id: &str,
        confirm_full_access: bool,
        folder: Option<PathBuf>,
        pickup: Option<(ResourceId, ResourceId)>,
    ) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        let mut row = self.record(owner, id)?;
        if let Some(folder) = folder {
            row.folder = folder.to_str().ok_or(R::Folder)?.into();
        }
        if !matches!(row.state, State::Stopped(_) | State::Failed(_)) {
            return Err(R::Busy);
        }
        let area = if let Some((task, claim)) = pickup {
            if row.home_task.as_deref().and_then(ResourceId::parse) != Some(task) {
                return Err(R::NotFound);
            }
            if self.coordinated_count(owner.profile) >= 3 {
                return Err(R::Full);
            }
            let record = self.task_record(owner, task)?;
            let store: crate::SharedStore = self.store.clone();
            let sys = crate::system::ProfileSystem {
                store: &store,
                profile: owner.profile,
            };
            StartSite::Pickup {
                task,
                claim: Some(claim),
                revision: record.revision,
                rules_revision: sys.area(owner.space).map_err(|_| R::NotFound)?.revision,
            }
        } else {
            self.site(owner, &row).await?
        };
        let s = Start {
            owner,
            area,
            folder: row.folder.clone().into(),
            provider: from_row(&row),
            launch: match &row.native {
                // Nothing was ever asked: there is no conversation to resume, so it starts fresh,
                // in whatever folder it now has.
                Some(_) if untouched(&row) => Launch::New { prompt: None },
                Some(native) => Launch::Continue(NativeId(native.clone())),
                None => {
                    let session = id.to_owned();
                    let space = owner.space.to_string();
                    saved(self.store.agent_sessions(owner.profile, move |db| {
                        db.startup_draft(&space, &session)
                    }))?
                    .ok_or(R::NotFound)?
                }
            },
            title: row.title.clone(),
            model: row.model.clone(),
            effort: row.effort.clone(),
            mode: row.mode.clone(),
            confirm_full_access,
        };
        self.launch_checked(s, Some(row), None, None, None)
            .await
            .map_err(LaunchFailure::agent)?;
        if pickup.is_some() {
            if let Some(l) = self.book().live.get_mut(id) {
                l.coordinated = true;
            }
        }
        Ok(())
    }
    fn send_now(&self, owner: Scope, id: &str, input: TurnInput) -> Result<SendDisposition> {
        self.record(owner, id)?;
        if input.text.len() > 256 * 1024 || input.attachments.len() > 8 {
            return Err(R::Invalid);
        }
        self.host.send(&session_id(id)?, input).map_err(refusal)
    }
    pub async fn send(
        &self,
        owner: Scope,
        id: &str,
        mut input: TurnInput,
        confirm_full_access: bool,
    ) -> Result<SendDisposition> {
        let row = self.record(owner, id)?;
        let sid = session_id(id)?;
        let leases = self
            .prepare_attachments(owner, &from_row(&row), &sid, &mut input)
            .await?;
        let first = unnamed(&row).then(|| input.text.clone());
        let sent = if matches!(row.state, State::Ready { awake: false }) {
            let _gate = self.lifecycle.lock().await;
            self.preflight(
                owner,
                Path::new(&row.folder),
                &from_row(&row),
                &row.mode,
                confirm_full_access,
            )
            .await?;
            self.validate_home(owner, &row).await?;
            self.host
                .send_with_attachments(&sid, input, leases)
                .map_err(refusal)?
        } else {
            self.host
                .send_with_attachments(&sid, input, leases)
                .map_err(refusal)?
        };
        if let Some(text) = first {
            self.name_from(owner, id, &text);
        }
        Ok(sent)
    }
    /// A session opened without words takes its name and request from the first message sent.
    fn name_from(&self, owner: Scope, id: &str, text: &str) {
        let mut b = self.book();
        let Some(l) = b
            .live
            .get_mut(id)
            .filter(|l| l.owner == owner && unnamed(&l.row))
        else {
            return;
        };
        let named = title(text, &from_row(&l.row));
        if named == l.row.title {
            return;
        }
        l.row.title = named;
        l.row.request = short(text, 2000);
        l.row.updated_at = now();
        let row = l.row.clone();
        if self.save(owner, &row).is_ok() {
            self.dirty(&mut b, owner, id);
        }
    }

    pub fn interrupt(&self, owner: Scope, id: &str) -> Result<()> {
        self.record(owner, id)?;
        self.host.interrupt(&session_id(id)?).map_err(refusal)
    }
    pub async fn stop(&self, owner: Scope, id: &str) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        self.record(owner, id)?;
        let sid = session_id(id)?;
        let durable = self.mark_stopping(owner, id);
        self.revoke_grant(owner, id);
        self.host.stop(&sid).await;
        durable
    }

    fn mark_stopping(&self, owner: Scope, id: &str) -> Result<()> {
        let mut b = self.book();
        let key = id.to_owned();
        let home = saved(self.store.agent_sessions(owner.profile, move |db| {
            db.session_home(&owner.space.to_string(), &key)
        }))?;
        if let Some(desk) = home {
            self.link_settled(&mut b, owner, id, &desk, None)?;
        }
        if let Some(l) = b.live.get_mut(id) {
            l.row.state = State::Stopping;
            l.row.browser_access = false;
            let row = l.row.clone();
            if let Some(key) = &row.pair {
                self.pair_signal(&mut b, key, id, pairs::Signal::Pause)?;
            }
            b.confirms.retain(|_, p| p.need.session != id);
            self.dirty(&mut b, owner, id);
            self.save(owner, &row)
        } else {
            Ok(())
        }
    }
    pub fn rename(&self, owner: Scope, id: &str, title: String) -> Result<()> {
        if title.trim().is_empty() || title.len() > 512 {
            return Err(R::Invalid);
        }
        let mut row = self.record(owner, id)?;
        let mut b = self.book();
        if let Some(l) = b.live.get_mut(id) {
            row = l.row.clone();
        }
        row.title = title;
        row.updated_at = now();
        self.save(owner, &row)?;
        if let Some(l) = b.live.get_mut(id) {
            l.row = row;
        }
        self.dirty(&mut b, owner, id);
        Ok(())
    }
    pub fn configure(&self, owner: Scope, c: AgentConfigureV1) -> Result<()> {
        let id = session_id(&c.session)?;
        let mut b = self.book();
        let l = b
            .live
            .get_mut(&c.session)
            .filter(|l| l.owner == owner)
            .ok_or(R::NotFound)?;
        if let Some(m) = &c.mode {
            admission::mode(&from_row(&l.row), m, c.confirm_full_access)?;
            if l.row.pair.is_some() {
                return Err(R::Busy);
            }
        }
        for change in [
            c.model.map(ConfigChange::Model),
            c.effort.map(ConfigChange::Effort),
            c.mode.map(|s| ConfigChange::Mode(ModeId(s))),
        ]
        .into_iter()
        .flatten()
        {
            match change {
                ConfigChange::Model(m) => {
                    self.host
                        .configure(&id, ConfigChange::Model(m.clone()))
                        .map_err(refusal)?;
                    l.row.model = Some(m);
                }
                ConfigChange::Effort(e) => {
                    self.host
                        .configure(&id, ConfigChange::Effort(e.clone()))
                        .map_err(refusal)?;
                    l.row.effort = Some(e);
                }
                ConfigChange::Mode(m) => {
                    self.host
                        .configure(&id, ConfigChange::Mode(m.clone()))
                        .map_err(refusal)?;
                    l.row.mode = m.0;
                }
            }
            self.save(owner, &l.row)?;
        }
        self.dirty(&mut b, owner, &c.session);
        Ok(())
    }
    fn revoke_grant(&self, owner: Scope, id: &str) {
        let grant = self
            .book()
            .live
            .get_mut(id)
            .filter(|l| l.owner == owner)
            .and_then(|l| l.grant.take());
        if let Some(grant) = grant {
            self.issuer.revoke(&grant);
        }
    }
    pub fn browser_access(&self, owner: Scope, id: &str, on: bool) -> Result<()> {
        let _change = self.grant_changes.lock().expect("agent grant change");
        let (grant, scopes) = {
            let book = self.book();
            let l = book
                .live
                .get(id)
                .filter(|l| l.owner == owner)
                .ok_or(R::NotFound)?;
            (
                l.grant.clone().ok_or(R::Unavailable)?,
                ScopeSet::agent_session(Some(l.row.home_task.as_deref().ok_or(R::NotFound)?))
                    .with_browser_access(on),
            )
        };
        self.issuer
            .update(&grant, scopes)
            .map_err(|_| R::Unavailable)?;
        let mut b = self.book();
        let l = b
            .live
            .get_mut(id)
            .filter(|l| l.grant.as_ref() == Some(&grant))
            .ok_or(R::Unavailable)?;
        l.row.browser_access = on;
        if let Err(error) = self.save(owner, &l.row) {
            l.row.browser_access = false;
            l.grant = None;
            drop(b);
            self.issuer.revoke(&grant);
            return Err(error);
        }
        self.dirty(&mut b, owner, id);
        Ok(())
    }
    fn page_db(
        &self,
        owner: Scope,
        id: &str,
        before: Option<u64>,
        limit: usize,
    ) -> Result<Vec<Item>> {
        let key = id.to_owned();
        saved(
            self.store
                .agent_sessions(owner.profile, move |db| db.items(&key, before, limit)),
        )
    }
    pub fn items(
        &self,
        owner: Scope,
        id: &str,
        before: Option<u64>,
        limit: usize,
    ) -> Result<Vec<Item>> {
        if !(1..=100).contains(&limit) {
            return Err(R::Invalid);
        }
        self.record(owner, id)?;
        let base = self.book().live.get(id).map(|l| l.base);
        let mut items = if let Some(base) = base {
            self.host
                .items(
                    &session_id(id)?,
                    before.map(|v| v.saturating_sub(base)),
                    limit,
                )
                .into_iter()
                .map(|mut i| {
                    i.seq += base;
                    i
                })
                .collect()
        } else {
            Vec::new()
        };
        if items.len() < limit {
            let mut older = self.page_db(
                owner,
                id,
                items.first().map(|i| i.seq).or(before),
                limit - items.len(),
            )?;
            older.append(&mut items);
            items = older;
        }
        Ok(items)
    }
    pub fn focus(&self, owner: Scope, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            let mut row = self.record(owner, id)?;
            let mut b = self.book();
            if let Some(l) = b.live.get_mut(id) {
                l.row.attention = None;
                row = l.row.clone();
            }
            row.attention = None;
            self.save(owner, &row)?;
            self.dirty(&mut b, owner, id);
        }
        self.host.focus(id.map(session_id).transpose()?.as_ref());
        Ok(())
    }
    pub async fn shutdown(&self) {
        let grants = {
            let mut b = self.book();
            b.closed = true;
            b.attachments.clear();
            b.pairs.clear();
            b.held_links.clear();
            b.confirms.clear();
            b.live
                .values_mut()
                .filter_map(|l| l.grant.take())
                .collect::<Vec<_>>()
        };
        for grant in grants {
            self.issuer.revoke(&grant)
        }
        self.host.shutdown(Duration::from_secs(6)).await;
    }
    pub async fn retire(&self, profile: ProfileId) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        let ids = {
            let mut b = self.book();
            b.task_changes.retain(|(p, _), _| *p != profile);
            b.held_links.retain(|_, h| h.owner.profile != profile);
            b.folders.retain(|(p, _, _)| *p != profile);
            b.attachments.retain(|(s, _, _)| s.profile != profile);
            b.confirms.retain(|_, p| p.owner.profile != profile);
            b.live
                .iter()
                .filter(|(_, l)| l.owner.profile == profile)
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        };
        let mut stops = tokio::task::JoinSet::new();
        for id in ids {
            let grant = self.book().live.get_mut(&id).and_then(|l| l.grant.take());
            if let Some(g) = grant {
                self.issuer.revoke(&g);
            }
            let mut b = self.book();
            if let Some(mut l) = b.live.remove(&id) {
                l.row.state = State::Stopped(StopReason::ProfileDeleted);
                l.row.browser_access = false;
                let _ = self.save(l.owner, &l.row);
                if let Some(p) = l.row.pair {
                    b.pairs.remove(&p);
                }
                self.dirty(&mut b, l.owner, &id);
            }
            let host = self.host.clone();
            let sid = session_id(&id)?;
            stops.spawn(async move {
                host.stop(&sid).await;
            });
        }
        while let Some(stopped) = stops.join_next().await {
            stopped.map_err(|_| R::Unavailable)?;
        }
        let attachments = self.root.join(profile.to_string());
        tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(attachments) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(R::Unavailable),
        })
        .await
        .map_err(|_| R::Unavailable)?
    }
}
impl AgentSessions {
    pub async fn providers(&self, owner: Scope, refresh: bool) -> Result<Vec<AgentProviderV1>> {
        let custom = saved(
            self.store
                .agent_sessions(owner.profile, |db| db.acp_labels()),
        )?;
        let mut providers: Vec<_> = self.host.providers(refresh).await.into_iter().filter(|p| {
            !matches!(&p.provider, ProviderSel::Acp { preset_or_custom } if
                WorkAreaId::parse(preset_or_custom).is_some() && !custom.iter().any(|(id, _)| id == preset_or_custom))
        }).map(|p| AgentProviderV1 {
            provider: label(&p.provider),
            path: p.path.and_then(|p| p.into_os_string().into_string().ok()),
            version: p.version,
            signed_in: p.signed_in,
            below_floor: p.below_floor,
        }).collect();
        for (id, name) in custom {
            if let Some(p) = providers
                .iter_mut()
                .find(|p| p.provider.acp_agent.as_ref() == Some(&id))
            {
                p.provider.label = name;
            } else {
                let status = self
                    .provider_host(
                        owner,
                        &ProviderSel::Acp {
                            preset_or_custom: id.clone(),
                        },
                        refresh,
                    )
                    .await
                    .ok()
                    .and_then(|h| h.custom_status());
                providers.push(AgentProviderV1 {
                    provider: AgentProviderLabelV1 {
                        kind: AgentProviderKindV1::Acp,
                        label: name,
                        acp_agent: Some(id),
                    },
                    path: status
                        .as_ref()
                        .and_then(|s| s.path.as_ref()?.to_str().map(str::to_owned)),
                    version: status.and_then(|s| s.version),
                    signed_in: SignedIn::Unknown,
                    below_floor: false,
                });
            }
        }
        Ok(providers)
    }
    pub fn add_acp(&self, owner: Scope, a: AgentAcpV1) -> Result<()> {
        validate_acp(&a)?;
        saved(
            self.store
                .agent_sessions(owner.profile, move |d| d.save_acp(&a)),
        )
    }
    pub fn remove_acp(&self, owner: Scope, id: String) -> Result<()> {
        session_id(&id)?;
        if saved(
            self.store
                .agent_sessions(owner.profile, move |d| d.remove_acp(&id)),
        )? {
            Ok(())
        } else {
            Err(R::NotFound)
        }
    }
}

fn validate_acp(a: &AgentAcpV1) -> Result<()> {
    session_id(&a.id)?;
    let p = Path::new(&a.program);
    if !p.is_absolute()
        || !p.is_file()
        || a.args.len() > 32
        || a.args.iter().any(|s| s.len() > 4096 || s.contains('\0'))
        || a.name.trim().is_empty()
        || a.name.len() > 256
    {
        return Err(R::Invalid);
    }
    #[cfg(windows)]
    if !p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(R::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
