pub mod admission;
mod control_port;
mod pairs;
mod projection;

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
use zephium_core::{ids::ProfileId, work::WorkAreaId};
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
        SessionRefusal::Invalid => R::Invalid,
        SessionRefusal::Busy => R::Busy,
    }
}
fn start_refusal(e: StartRefusal) -> R {
    match e {
        StartRefusal::Unavailable => R::Unavailable,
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
    caps: Capabilities,
    base: u64,
    needs: Vec<AgentNeedV1>,
    line: String,
    plan: Option<AgentPlanProgressV1>,
    files: u32,
    diff: Option<(TurnId, String)>,
    final_message: Option<(TurnId, String)>,
    pending: Vec<FinishedItem>,
}
impl Live {
    fn new(owner: Scope, row: Record, base: u64, grant: Option<GrantId>) -> Self {
        Self {
            owner,
            row,
            base,
            grant,
            caps: Default::default(),
            needs: vec![],
            line: String::new(),
            plan: None,
            files: 0,
            diff: None,
            final_message: None,
            pending: Vec::new(),
        }
    }
}
#[derive(Default)]
struct Book {
    live: HashMap<String, Live>,
    folders: VecDeque<(ProfileId, String, PathBuf)>,
    pairs: HashMap<String, pairs::Pair>,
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

pub fn title(text: &str, p: &ProviderSel) -> String {
    text.lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect())
        .unwrap_or_else(|| label(p).label)
}

pub struct Start {
    pub owner: Scope,
    pub area: WorkAreaId,
    pub folder: PathBuf,
    pub provider: ProviderSel,
    pub launch: Launch,
    pub title: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: String,
    pub confirm_full_access: bool,
}

pub type DeskReply<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub trait DeskAdmission: Send + Sync {
    fn active(&self) -> DeskReply<'_, Scope>;
    fn area<'a>(
        &'a self,
        owner: Scope,
        wanted: Option<&'a str>,
        title: &'a str,
    ) -> DeskReply<'a, WorkAreaId>;
}
impl DeskAdmission for crate::Handle {
    fn active(&self) -> DeskReply<'_, Scope> {
        Box::pin(admission::scope(self))
    }
    fn area<'a>(
        &'a self,
        owner: Scope,
        wanted: Option<&'a str>,
        title: &'a str,
    ) -> DeskReply<'a, WorkAreaId> {
        Box::pin(async move {
            if self.active().await? != owner {
                return Err(R::NotFound);
            }
            let area = admission::task(self, owner, wanted, title).await?;
            if self.active().await? != owner {
                return Err(R::NotFound);
            }
            Ok(area)
        })
    }
}
pub struct AgentSessions {
    pub host: AgentHost,
    claude_key: fn() -> Result<Option<String>>,
    store: Arc<SqliteStore>,
    issuer: Arc<dyn GrantIssuer>,
    root: PathBuf,
    desk: Arc<dyn DeskAdmission>,
    runtime: tokio::runtime::Handle,
    book: Mutex<Book>,
    pub changed: tokio::sync::Notify,
    lifecycle: tokio::sync::Mutex<()>,
}

impl AgentSessions {
    pub fn new(
        host: AgentHost,
        store: Arc<SqliteStore>,
        issuer: Arc<dyn GrantIssuer>,
        root: PathBuf,
        claude_key: fn() -> Result<Option<String>>,
        desk: Arc<dyn DeskAdmission>,
    ) -> Self {
        Self {
            host,
            claude_key,
            desk,
            runtime: tokio::runtime::Handle::current(),
            store,
            issuer,
            root,
            book: Default::default(),
            changed: Default::default(),
            lifecycle: Default::default(),
        }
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
        })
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
        let p = self
            .folder(owner, grant)?
            .to_str()
            .ok_or(R::Folder)?
            .to_owned();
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
    pub fn record(&self, owner: Scope, id: &str) -> Result<Record> {
        session_id(id)?;
        if let Some(l) = self.book().live.get(id) {
            return if l.owner == owner {
                Ok(l.row.clone())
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
        if admission::folder(path)? != path {
            return Err(R::Folder);
        }
        if !self.trusted(owner, path)? {
            return Err(R::NeedsTrust);
        }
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
        let status = self
            .host
            .providers(false)
            .await
            .into_iter()
            .find(|s| {
                s.provider == *p
                    && s.path.as_ref().is_some_and(|path| path.is_absolute())
                    && !s.below_floor
            })
            .ok_or(R::Provider)?;
        if let ProviderSel::Acp { preset_or_custom } = p {
            if WorkAreaId::parse(preset_or_custom).is_some() {
                let id = preset_or_custom.clone();
                let configured = saved(
                    self.store
                        .agent_sessions(owner.profile, move |db| db.acp(&id)),
                )?
                .ok_or(R::Provider)?;
                let expected = Path::new(&configured.program)
                    .canonicalize()
                    .map_err(|_| R::Provider)?;
                let located = status
                    .path
                    .as_ref()
                    .ok_or(R::Provider)?
                    .canonicalize()
                    .map_err(|_| R::Provider)?;
                if located != expected {
                    return Err(R::Provider);
                }
            }
        }
        Ok(status)
    }
    pub async fn start_intent(
        &self,
        owner: Scope,
        input: AgentStartV1,
    ) -> Result<AgentSessionIdV1> {
        let _gate = self.lifecycle.lock().await;
        admission::space_matches(owner, &input.space)?;
        let folder = self.folder(owner, &input.folder)?;
        let provider = provider(input.provider, input.acp_agent)?;
        self.preflight(
            owner,
            &folder,
            &provider,
            &input.mode,
            input.confirm_full_access,
        )
        .await?;
        let title = title(&input.text, &provider);
        let msg = self.message(owner, input.text, input.attachments, input.handoff)?;
        let area = self.desk.area(owner, input.task.as_deref(), &title).await?;
        let prompt = (!msg.text.is_empty() || !msg.attachments.is_empty()).then_some(msg);
        let session = self
            .launch(
                Start {
                    owner,
                    area,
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
            )
            .await?;
        Ok(AgentSessionIdV1 { session })
    }
    pub async fn start(&self, s: Start) -> Result<String> {
        let _gate = self.lifecycle.lock().await;
        self.launch(s, None, None).await
    }
    async fn launch(
        &self,
        s: Start,
        restart: Option<Record>,
        pair: Option<(String, &str)>,
    ) -> Result<String> {
        let status = self
            .preflight(
                s.owner,
                &s.folder,
                &s.provider,
                &s.mode,
                s.confirm_full_access,
            )
            .await?;
        let mut env_extra = Vec::new();
        if s.provider == ProviderSel::Claude {
            let key = tokio::time::timeout(
                Duration::from_secs(15),
                tokio::task::spawn_blocking(self.claude_key),
            )
            .await
            .map_err(|_| R::Busy)?
            .map_err(|_| R::Unavailable)??;
            if let Some(key) = key {
                env_extra.push(("ANTHROPIC_API_KEY".into(), key));
            }
        }
        self.desk
            .area(s.owner, Some(&s.area.to_string()), "")
            .await?;
        if self.book().closed {
            return Err(R::Unavailable);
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
            task: s.area.to_string(),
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
        let mut base = if restarting {
            self.page_db(s.owner, &id, None, 1)?
                .last()
                .map_or(0, |i| i.seq)
        } else {
            0
        };
        if restarting {
            self.save(s.owner, &row)?
        } else {
            let new = row.clone();
            if !saved(
                self.store
                    .agent_sessions(s.owner.profile, move |db| db.insert(&new)),
            )? {
                return Err(R::Full);
            }
        }
        let endpoint = self
            .issuer
            .issue(SessionGrantRequest {
                profile: s.owner.profile.to_string(),
                space: row.space.clone(),
                task: Some(row.task.clone()),
                session: id.clone(),
                label: row.title.clone(),
                scopes: ScopeSet::agent_session(Some(&row.task)),
                permission_tool: s.provider == ProviderSel::Claude,
            })
            .ok();
        if endpoint.is_none() {
            base += 1;
            let item = Item {
                id: ItemId(new_id()),
                turn: TurnId(id.clone()),
                seq: base,
                rev: 1,
                status: ItemStatus::Done,
                body: ItemBody::Notice {
                    level: Level::Info,
                    text: "Zephium tools unavailable".into(),
                },
            };
            let key = id.clone();
            saved(
                self.store
                    .agent_sessions(s.owner.profile, move |db| db.write_items(&key, vec![item])),
            )?;
        }
        {
            let mut book = self.book();
            if book.closed {
                if let Some(e) = endpoint {
                    self.issuer.revoke(&e.grant);
                }
                row.state = State::Stopped(StopReason::AppClosed);
                self.save(s.owner, &row)?;
                return Err(R::Unavailable);
            }
            book.live.insert(
                id.clone(),
                Live::new(
                    s.owner,
                    row,
                    base,
                    endpoint.as_ref().map(|e| e.grant.clone()),
                ),
            );
            self.dirty(&mut book, s.owner, &id);
        }
        let spec = StartSpec {
            id: sid,
            provider: s.provider,
            folder: s.folder,
            launch: s.launch,
            model: s.model,
            effort: s.effort,
            mode: ModeId(s.mode),
            mcp: endpoint,
            attachments_dir: self.root.join(s.owner.profile.to_string()).join(&id),
            env_extra,
        };
        if let Err(e) = self.host.start(spec).await {
            self.apply(&id, SessionEvent::State(State::Failed(Failure::Spawn)))?;
            return Err(start_refusal(e));
        }
        Ok(id)
    }
    pub async fn restart(&self, owner: Scope, id: &str, confirm_full_access: bool) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        let row = self.record(owner, id)?;
        if !matches!(row.state, State::Stopped(_) | State::Failed(_)) {
            return Err(R::Busy);
        }
        let s = Start {
            owner,
            area: WorkAreaId::parse(&row.task).ok_or(R::Invalid)?,
            folder: row.folder.clone().into(),
            provider: from_row(&row),
            launch: Launch::Continue(NativeId(row.native.clone().ok_or(R::NotFound)?)),
            title: row.title.clone(),
            model: row.model.clone(),
            effort: row.effort.clone(),
            mode: row.mode.clone(),
            confirm_full_access,
        };
        self.launch(s, Some(row), None).await.map(|_| ())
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
        input: TurnInput,
        confirm_full_access: bool,
    ) -> Result<SendDisposition> {
        let row = self.record(owner, id)?;
        if matches!(row.state, State::Ready { awake: false }) {
            let _gate = self.lifecycle.lock().await;
            self.preflight(
                owner,
                Path::new(&row.folder),
                &from_row(&row),
                &row.mode,
                confirm_full_access,
            )
            .await?;
            self.desk.area(owner, Some(&row.task), "").await?;
            return self.send_now(owner, id, input);
        }
        self.send_now(owner, id, input)
    }

    pub fn interrupt(&self, owner: Scope, id: &str) -> Result<()> {
        self.record(owner, id)?;
        self.host.interrupt(&session_id(id)?).map_err(refusal)
    }
    pub async fn stop(&self, owner: Scope, id: &str) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        self.record(owner, id)?;
        let sid = session_id(id)?;
        let durable = {
            let mut b = self.book();
            if let Some(l) = b.live.get_mut(id) {
                l.row.state = State::Stopping;
                l.row.browser_access = false;
                if let Some(g) = l.grant.take() {
                    self.issuer.revoke(&g)
                }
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
        };
        self.host.stop(&sid).await;
        durable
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
    pub fn browser_access(&self, owner: Scope, id: &str, on: bool) -> Result<()> {
        let mut b = self.book();
        let l = b
            .live
            .get_mut(id)
            .filter(|l| l.owner == owner)
            .ok_or(R::NotFound)?;
        let grant = l.grant.as_ref().ok_or(R::Unavailable)?;
        self.issuer
            .update(
                grant,
                ScopeSet::agent_session(Some(&l.row.task)).with_browser_access(on),
            )
            .map_err(|_| R::Unavailable)?;
        l.row.browser_access = on;
        self.save(owner, &l.row)?;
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
        let mut items = if let Some(base) = self.book().live.get(id).map(|l| l.base) {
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
        {
            let mut b = self.book();
            b.closed = true;
            b.pairs.clear();
            b.confirms.clear();
            for l in b.live.values_mut() {
                if let Some(g) = l.grant.take() {
                    self.issuer.revoke(&g)
                }
            }
        }
        self.host.shutdown(Duration::from_secs(6)).await;
    }
    pub async fn retire(&self, profile: ProfileId) -> Result<()> {
        let _gate = self.lifecycle.lock().await;
        let ids = {
            let mut b = self.book();
            b.folders.retain(|(p, _, _)| *p != profile);
            b.confirms.retain(|_, p| p.owner.profile != profile);
            b.live
                .iter()
                .filter(|(_, l)| l.owner.profile == profile)
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        };
        let mut stops = tokio::task::JoinSet::new();
        for id in ids {
            let mut b = self.book();
            if let Some(mut l) = b.live.remove(&id) {
                l.row.state = State::Stopped(StopReason::ProfileDeleted);
                l.row.browser_access = false;
                let _ = self.save(l.owner, &l.row);
                if let Some(g) = l.grant {
                    self.issuer.revoke(&g)
                }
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
                providers.push(AgentProviderV1 {
                    provider: AgentProviderLabelV1 {
                        kind: AgentProviderKindV1::Acp,
                        label: name,
                        acp_agent: Some(id),
                    },
                    path: None,
                    version: None,
                    signed_in: SignedIn::Unknown,
                    below_floor: false,
                });
            }
        }
        Ok(providers)
    }
    pub fn add_acp(&self, owner: Scope, a: AgentAcpV1) -> Result<()> {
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

#[cfg(test)]
mod tests;
