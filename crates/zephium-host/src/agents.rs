use serde::Serialize;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use zephium_agents::{
    self as host, AgentHost, HostConfig, HostEvent, Launch, NativeId, SessionEvent,
};
use zephium_app::agent_sessions::{self as sessions, admission, AgentSessions, Scope};

use zephium_ipc::agent_session::AgentRefusalV1 as R;
use zephium_ipc::agent_session::*;
use zephium_ipc::onboarding::InstalledAgentV1;

type Reply<T> = Result<T, R>;
fn budget(v: &serde_json::Value, key: &str, depth: usize, left: &mut usize) -> bool {
    use serde_json::Value::*;
    if depth > 8 || *left == 0 {
        return false;
    }
    *left -= 1;
    match v {
        Object(m) => {
            m.len() <= 24
                && m.iter()
                    .all(|(k, v)| k.len() <= 64 && budget(v, k, depth + 1, left))
        }
        Array(v) => {
            v.len()
                <= match key {
                    "attachments" => 8,
                    "answers" => 4,
                    _ => 64,
                }
                && v.iter().all(|x| budget(x, key, depth + 1, left))
        }
        String(s) => {
            if matches!(
                key,
                "session"
                    | "task"
                    | "space"
                    | "folder"
                    | "folder_override"
                    | "grant"
                    | "pair"
                    | "desk"
                    | "link"
                    | "from"
                    | "to"
            ) {
                return sessions::session_id(s).is_ok();
            }
            let max = match key {
                "text" => 256 * 1024,
                "prompt" => 16384,
                "program" => 32768,
                "args" | "answers" => 4096,
                _ => 512,
            };
            if s.len() > max || s.contains('\0') || s.len() > *left {
                return false;
            }
            *left -= s.len();
            true
        }
        _ => true,
    }
}
struct Focus {
    owner: Scope,
    id: String,
    channel: Channel<AgentStreamV1>,
    generation: u64,
}
#[derive(Default)]
struct Stream {
    current: Option<Focus>,
    generation: u64,
}
impl Stream {
    fn replace(&mut self, owner: Scope, id: Option<String>, channel: Channel<AgentStreamV1>) {
        self.generation = self.generation.wrapping_add(1);
        self.current = id.map(|id| Focus {
            owner,
            id,
            channel,
            generation: self.generation,
        });
    }
}
pub(crate) struct Sessions {
    _attachments: tempfile::TempDir,
    engine: Arc<zephium_engine::WebviewEngine>,
    pub(crate) sessions: Arc<AgentSessions>,
    stream: Arc<Mutex<Stream>>,
    drained: tokio::sync::watch::Receiver<bool>,
}

use crate::{Client, Event, Events};
use async_channel::Sender as Channel;
type Changes = tokio::sync::broadcast::Sender<zephium_control::ports::ProfileEvent>;
struct Observer {
    changes: Changes,
    shell: zephium_app::Handle,
    events: Events,
}
pub(crate) fn install(
    events: &Events,
    _root: &Path,
    store: Arc<zephium_store::SqliteStore>,
    shell: &zephium_app::Handle,
    engine: Arc<zephium_engine::WebviewEngine>,
    issuer: Arc<dyn zephium_control::grants::GrantIssuer>,
    changes: Changes,
) -> std::io::Result<Sessions> {
    let attachments = tempfile::Builder::new()
        .prefix("zephium-agent-")
        .tempdir()?;
    let (tx, rx) = tokio::sync::mpsc::channel(512);
    let host = AgentHost::new(HostConfig::Native(native_config()), tx.clone());
    let sessions = AgentSessions::new(
        host,
        store,
        issuer,
        attachments.path().to_owned(),
        Arc::new(shell.clone()),
    )
    .with_durable_archive();
    #[cfg(target_os = "macos")]
    let sessions = {
        let root = _root.join("agents");
        host::install_process_groups(&root)?;
        sessions.with_group_records(root)
    };
    let sessions = Arc::new(sessions);
    let stream = Arc::<Mutex<Stream>>::default();
    let (done, drained) = tokio::sync::watch::channel(false);

    tokio::spawn(observe(
        Observer {
            changes,
            shell: shell.clone(),
            events: events.clone(),
        },
        sessions.clone(),
        stream.clone(),
        rx,
        done,
    ));
    Ok(Sessions {
        _attachments: attachments,
        engine,
        sessions,
        stream,
        drained,
    })
}
type Deltas = HashMap<(u64, String), String>;

#[derive(Default)]
struct TileBatch {
    owner: Option<Scope>,
    changed: HashMap<String, AgentTileV1>,
}
impl TileBatch {
    async fn publish(&mut self, app: &Observer) {
        if self.changed.is_empty() {
            return;
        }
        if self.owner == active(app).await.ok() {
            let tiles = self.changed.drain().map(|(_, tile)| tile).collect();
            app.events
                .send(Event::AgentTiles(AgentTilesChanged { tiles }));
        } else {
            self.changed.clear();
        }
    }
}
async fn publish_changes(
    app: &Observer,
    sessions: &AgentSessions,
    batch: &mut TileBatch,
) -> Reply<()> {
    let desks = sessions.take_link_changes();
    if !desks.is_empty() {
        let owner = active(app).await?;
        for (_, _, desk) in desks
            .into_iter()
            .filter(|(p, s, _)| *p == owner.profile && *s == owner.space.to_string())
        {
            if let Ok(links) = sessions.links(owner, &desk) {
                app.events
                    .send(Event::AgentLinks(AgentLinksChanged { desk, links }));
            }
        }
    }
    let changes = sessions.take_changes();
    if changes.is_empty() {
        return Ok(());
    }
    let watching = app.changes.receiver_count() > 0;
    for (profile, space, id) in &changes {
        let Some(space) = zephium_core::ids::SpaceId::parse(space) else {
            continue;
        };
        let scope = Scope {
            profile: *profile,
            space,
        };
        app.events.send(Event::System(
            *profile,
            vec![zephium_ipc::system::SystemTopicV1::Inbox],
        ));
        if watching && let Ok(row) = sessions.record(scope, id) {
            super::control::event(
                &app.changes,
                profile.to_string(),
                zephium_control::wire::Topic::Agents,
                "state",
                row.desk_area.clone(),
                Some(id.clone()),
                serde_json::json!(&row.state)["kind"]
                    .as_str()
                    .map(str::to_owned),
            );
            super::control::event(
                &app.changes,
                profile.to_string(),
                zephium_control::wire::Topic::Needs,
                "changed",
                row.desk_area,
                Some(id.clone()),
                None,
            );
        }
        if sessions.proposal_folder(scope, id).is_ok() {
            app.events.send(Event::ControlNeeds(*profile));
        }
    }
    let owner = active(app).await?;
    let space = owner.space.to_string();
    let ids: std::collections::HashSet<_> = changes
        .iter()
        .filter(|(p, s, _)| *p == owner.profile && s == &space)
        .map(|(_, _, id)| id)
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sessions.sessions(owner)?;
    if batch.owner != Some(owner) {
        batch.changed.clear();
        batch.owner = Some(owner);
    }
    for row in rows.iter().filter(|r| ids.contains(&r.tile.session)) {
        batch
            .changed
            .insert(row.tile.session.clone(), row.tile.clone());
    }
    app.events.send(Event::AgentSessions(AgentSessionsChanged {
        space: space.clone(),
        sessions: rows,
    }));
    app.events.send(Event::AgentNeeds(AgentNeedsChanged {
        space,
        items: sessions.needs(owner),
    }));
    Ok(())
}

async fn publish_deltas(app: &Observer, stream: &Mutex<Stream>, text: &mut Deltas) {
    let owner = active(app).await.ok();
    let guard = stream.lock().unwrap_or_else(|e| e.into_inner());
    for ((generation, item), append) in text.drain() {
        if let Some(f) = guard
            .current
            .as_ref()
            .filter(|f| f.generation == generation && Some(f.owner) == owner)
            && f.channel
                .try_send(AgentStreamV1::Delta { item, append })
                .is_err()
        {
            f.channel.close();
        }
    }
}

async fn publish_item(
    app: &Observer,
    stream: &Mutex<Stream>,
    text: &mut Deltas,
    id: &str,
    owner: Scope,
    event: AgentStreamV1,
) {
    let generation = stream
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .current
        .as_ref()
        .filter(|f| f.id == id && f.owner == owner)
        .map(|f| f.generation);
    let Some(generation) = generation else { return };
    if let AgentStreamV1::Item(i) = &event {
        text.remove(&(generation, i.id.clone()));
    }
    if active(app).await.ok() != Some(owner) {
        return;
    }
    let guard = stream.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = guard
        .current
        .as_ref()
        .filter(|f| f.generation == generation)
        && f.channel.try_send(event).is_err()
    {
        f.channel.close();
    }
}

async fn deadline(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

async fn observe(
    app: Observer,
    sessions: Arc<AgentSessions>,
    stream: Arc<Mutex<Stream>>,
    mut rx: tokio::sync::mpsc::Receiver<HostEvent>,
    done: tokio::sync::watch::Sender<bool>,
) {
    use tokio::time::Instant;
    let mut expires_at = None;
    let mut changes_at = None;
    let mut tiles_at = None;
    let mut tiles = TileBatch::default();
    let mut deltas_at = None;
    let mut text = Deltas::new();
    let mut archive_clean = true;
    let wake_links = sessions.wake_link_targets();
    tokio::pin!(wake_links);
    loop {
        tokio::select! {
            biased;
            () = &mut wake_links => break,
            () = deadline(deltas_at) => {
                deltas_at = None;
                publish_deltas(&app, &stream, &mut text).await;
            }
            () = deadline(expires_at) => {
                sessions.expire_confirms();
                expires_at = sessions.next_confirm_expiry();
            }
            () = deadline(changes_at) => {
                expires_at = sessions.next_confirm_expiry();
                changes_at = None;
                let _ = publish_changes(&app, &sessions, &mut tiles).await;
                if !tiles.changed.is_empty() {
                    tiles_at.get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
                }
            }
            () = deadline(tiles_at) => {
                tiles_at = None;
                let _ = sessions.flush_items();
                tiles.publish(&app).await;
            }
            () = sessions.changed.notified(), if changes_at.is_none() => {
                let now = Instant::now();
                changes_at = Some(now + Duration::from_millis(250));
                tiles_at.get_or_insert(now + Duration::from_millis(500));
            }
            event=rx.recv()=>{
                let Some(event)=event else {return};
                if event == HostEvent::Drained {break;}
                let HostEvent::Session{id,event}=event else {continue};
                let key=id.0.to_string();
                if let SessionEvent::Delta{item,append}=event {
                    let guard=stream.lock().unwrap_or_else(|e|e.into_inner());
                    if let Some(f)=guard.current.as_ref().filter(|f|f.id==key)
                        && (text.len()<64 || text.contains_key(&(f.generation,item.0.clone()))){
                            let buf=text.entry((f.generation,item.0)).or_default();
                            if buf.len()+append.len()<=256*1024 {buf.push_str(&append)}
                            deltas_at.get_or_insert_with(||Instant::now()+Duration::from_millis(33));
                        }
                    continue;
                }
                match sessions.apply(&key,event) {
                    Ok(Some((owner,event)))=>publish_item(&app,&stream,&mut text,&key,owner,event).await,
                    Err(_)=>{archive_clean = false; let host=sessions.host.clone();tokio::spawn(async move{host.stop(&id).await;});}
                    Ok(None)=>{}
                }
            }
        }
    }
    let _ = done.send(sessions.flush_items().is_ok() && archive_clean);
}
pub(crate) fn native_config() -> host::NativeConfig {
    host::NativeConfig::default()
}

async fn active(app: &Observer) -> Reply<Scope> {
    admission::scope(&app.shell).await
}
pub(crate) async fn context(caller: &Client, _command: &str) -> Reply<(Scope, Arc<AgentSessions>)> {
    if !caller.current() || caller.scope().private {
        return Err(R::Unavailable);
    }
    let owner = admission::scope(&caller.services.shell).await?;
    if !caller.current()
        || owner.profile.to_string() != caller.scope().profile_id
        || owner.space.to_string() != caller.scope().space_id
    {
        return Err(R::NotFound);
    }
    Ok((owner, caller.services.agents.sessions.clone()))
}
impl Sessions {
    pub(crate) async fn shutdown(&self) -> bool {
        #[cfg(target_os = "macos")]
        host::shutdown_helpers();
        let mut drained = self.drained.clone();
        tokio::time::timeout(Duration::from_secs(6), async {
            self.sessions.shutdown().await;
            drained.wait_for(|v| *v).await.is_ok()
        })
        .await
        .unwrap_or(false)
    }
}
fn checked<T: Serialize>(v: T, key: &str) -> Reply<T> {
    let value = serde_json::to_value(&v).map_err(|_| R::Invalid)?;
    let mut left = 300 * 1024;
    if !budget(&value, key, 0, &mut left) {
        return Err(R::Invalid);
    }
    Ok(v)
}
async fn change_home(
    caller: &Client,
    command: &'static str,
    session: String,
    desk: Option<String>,
) -> zephium_ipc::OperationAdmission {
    use zephium_ipc::{OperationDisposition, OperationOutcome, OperationReason};
    let Ok((owner, s)) = context(caller, command).await else {
        return super::rejected_operation();
    };
    let app = caller;
    let ledger = &app.services.ledger;
    let Ok(seq) = super::NEXT_OPERATION_ID.try_update(
        std::sync::atomic::Ordering::Relaxed,
        std::sync::atomic::Ordering::Relaxed,
        |n| n.checked_add(1),
    ) else {
        return super::rejected_operation();
    };
    let id = format!("{seq:016x}");
    if !ledger.reserve(&id) {
        return super::rejected_operation();
    }
    if s.set_home(owner, session, desk).await.is_err() {
        return super::finish_operation_admission(ledger, id, false);
    }
    let disposition = OperationDisposition {
        operation_id: id.clone(),
        outcome: OperationOutcome::Applied,
        reason: OperationReason::MutationApplied,
    };
    super::record_and_deliver_operation(ledger, disposition, |d| {
        app.services.events.send(Event::Projection(Box::new(
            crate::Projection::OperationProcessed(d.clone()),
        )))
    });
    super::finish_operation_admission(ledger, id, true)
}

pub async fn agent_session_place_on_desk(
    caller: &Client,
    session: String,
    desk: String,
) -> zephium_ipc::OperationAdmission {
    let (Ok(session), Ok(desk)) = (checked(session, "session"), checked(desk, "desk")) else {
        return super::rejected_operation();
    };
    change_home(caller, "agent_session_place_on_desk", session, Some(desk)).await
}

pub async fn agent_session_leave_desk(
    caller: &Client,
    session: String,
) -> zephium_ipc::OperationAdmission {
    let Ok(session) = checked(session, "session") else {
        return super::rejected_operation();
    };
    change_home(caller, "agent_session_leave_desk", session, None).await
}

pub async fn agent_link(
    caller: &Client,
    desk: String,
    from: String,
    to: String,
) -> Result<AgentLinkV1, AgentRefusalV1> {
    let (scope, s) = context(caller, "agent_link").await?;
    s.link(
        scope,
        checked(desk, "desk")?,
        checked(from, "from")?,
        checked(to, "to")?,
    )
}

pub async fn agent_link_back(
    caller: &Client,
    link: String,
    back: bool,
    limit: Option<u8>,
) -> Result<AgentLinkV1, AgentRefusalV1> {
    let (scope, s) = context(caller, "agent_link_back").await?;
    s.edit_link(
        scope,
        checked(link, "link")?,
        Some((back, checked(limit, "limit")?)),
    )
}

pub async fn agent_unlink(caller: &Client, link: String) -> Result<(), AgentRefusalV1> {
    let (scope, s) = context(caller, "agent_unlink").await?;
    s.edit_link(scope, checked(link, "link")?, None).map(drop)
}

pub async fn agent_links(caller: &Client, desk: String) -> Vec<AgentLinkV1> {
    let (Ok((scope, s)), Ok(desk)) = (context(caller, "agent_links").await, checked(desk, "desk"))
    else {
        return Vec::new();
    };
    s.links(scope, &desk).unwrap_or_default()
}

pub async fn agents_providers(
    caller: &Client,
    refresh: bool,
) -> Result<Vec<AgentProviderV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_providers").await?;
    s.providers(owner, checked(refresh, "refresh")?).await
}

pub async fn agents_copy(
    caller: &Client,
    session: String,
) -> Result<AgentSessionIdV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_copy").await?;
    Ok(AgentSessionIdV1 {
        session: s.copy_session(owner, &checked(session, "session")?).await?,
    })
}

pub async fn agents_restart_in_folder(
    caller: &Client,
    session: String,
    grant: String,
) -> Result<(), AgentRefusalV1> {
    let caller = caller.clone();
    admission::bounded(async move {
        let (owner, s) = context(&caller, "agents_restart_in_folder").await?;
        let folder = s.folder(owner, &checked(grant, "grant")?)?;
        s.restart_at(owner, &checked(session, "session")?, false, Some(folder))
            .await
    })
    .await
}

pub async fn agents_default_folder(
    caller: &Client,
    space: String,
    task: Option<String>,
) -> Result<Option<AgentFolderV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_default_folder").await?;
    admission::space_matches(owner, &checked(space, "space")?)?;
    s.default_folder(owner, checked(task, "task")?).await
}

pub async fn agents_attach(
    caller: &Client,
    kind: host::AttachmentKind,
    tab: Option<String>,
    path: Option<std::path::PathBuf>,
) -> Result<Option<AttachmentV1>, AgentRefusalV1> {
    use host::AttachmentKind as K;
    use sessions::AttachmentSource as Source;
    let (owner, s) = context(caller, "agents_attach").await?;
    let app = caller;
    let (label, source) = match kind {
        K::File | K::Image => {
            let Some(path) = path else {
                return Ok(None);
            };
            let label = path
                .file_name()
                .and_then(|v| v.to_str())
                .ok_or(R::Invalid)?
                .to_owned();
            let source = if kind == K::Image {
                Source::Image(Arc::new(Mutex::new(
                    std::fs::File::open(path).map_err(|_| R::Invalid)?,
                )))
            } else {
                Source::File(path)
            };
            (label, source)
        }
        K::Page | K::Selection => {
            let id = tab
                .as_deref()
                .and_then(zephium_core::ids::ItemId::parse)
                .ok_or(R::Invalid)?;
            let shell = app.services.shell.clone();
            let epoch = zephium_engine::page_reader::committed_epoch(id).ok_or(R::Unavailable)?;
            let meta = tokio::task::spawn_blocking(move || {
                shell
                    .window_tabs(owner.profile)
                    .recv_timeout(Duration::from_secs(2))
            })
            .await
            .map_err(|_| R::Unavailable)?
            .map_err(|_| R::Unavailable)?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or(R::NotFound)?;
            let url = meta
                .url
                .filter(|u| super::trusted_web_url(u))
                .ok_or(R::Invalid)?;
            let engine = app.services.agents.engine.clone();
            if !zephium_engine::page_reader::matches_document(id, epoch, &url) {
                return Err(R::NotFound);
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            if kind == K::Selection {
                engine.page_selection(id, epoch, move |v| {
                    let _ = tx.send(v);
                });
            } else {
                engine.page_read(id, epoch, move |r| {
                    let _ = tx.send(r.ok().map(|r| {
                        r.passages
                            .into_iter()
                            .filter(|p| {
                                !matches!(p.role, zephium_engine::page_reader::PageRole::Field(_))
                            })
                            .map(|p| p.text)
                            .collect::<Vec<_>>()
                            .join("\n")
                    }));
                });
            }
            let text = tokio::time::timeout(Duration::from_secs(5), rx)
                .await
                .map_err(|_| R::Unavailable)?
                .map_err(|_| R::Unavailable)?
                .ok_or(R::NotFound)?;
            if !zephium_engine::page_reader::matches_document(id, epoch, &url) {
                return Err(R::NotFound);
            }
            let parsed = url::Url::parse(&url).map_err(|_| R::Invalid)?;
            let host = parsed.host_str().ok_or(R::Invalid)?;
            let label = if meta.title.is_empty() {
                host.into()
            } else {
                meta.title.chars().take(100).collect::<String>()
            };
            if text.trim().is_empty() {
                return Err(R::NotFound);
            }
            let mut block = String::from("<page title=\"");
            append_page(&mut block, &label);
            block.push_str("\" host=\"");
            append_page(&mut block, host);
            block.push_str("\">\n");
            append_page(&mut block, &text);
            block.push_str("\n</page>");
            (label, Source::Text(block))
        }
    };
    if admission::scope(&app.services.shell).await? != owner {
        return Err(R::NotFound);
    }
    s.attach(owner, kind, label, source).map(Some)
}

fn append_page(block: &mut String, text: &str) {
    for ch in text.chars() {
        let mut bytes = [0; 4];
        let escaped = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            _ => ch.encode_utf8(&mut bytes),
        };
        if block.len() + escaped.len() + 8 > 32768 {
            break;
        }
        block.push_str(escaped);
    }
}

pub async fn agents_recover(
    caller: &Client,
    session: String,
    action: AgentRecoveryV1,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_recover").await?;
    let row = s.record(owner, &checked(session, "session")?)?;
    let provider = sessions::provider(
        match row.provider.as_str() {
            "codex" => AgentProviderKindV1::Codex,
            "claude" => AgentProviderKindV1::Claude,
            "acp" => AgentProviderKindV1::Acp,
            _ => return Err(R::Invalid),
        },
        row.acp_agent,
    )?;
    let shell = caller.services.shell.clone();
    match (row.state, action) {
        (host::State::Failed(host::Failure::SignedOut), AgentRecoveryV1::SignIn) => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let login = s.host.sign_in(provider, tx);
            let show = async {
                if let Ok(url) = rx.await {
                    if !super::trusted_web_url(&url) || !url.starts_with("https://") {
                        return Err(R::Invalid);
                    }
                    shell
                        .open_tab(owner.profile, owner.space, None, url, true)
                        .await
                        .ok_or(R::NotFound)?;
                }
                Ok(())
            };
            tokio::time::timeout(Duration::from_secs(600), async {
                tokio::try_join!(async { login.await.map_err(|_| R::Provider) }, show).map(|_| ())
            })
            .await
            .map_err(|_| R::Unavailable)?
        }
        (
            host::State::Failed(host::Failure::BelowFloor | host::Failure::NotInstalled),
            AgentRecoveryV1::Update,
        ) => {
            let url = match provider {
                host::ProviderSel::Codex => "https://developers.openai.com/codex/cli/",
                host::ProviderSel::Claude => "https://code.claude.com/docs/en/setup",
                host::ProviderSel::Acp { .. } => return Err(R::Provider),
            };
            shell
                .open_tab(owner.profile, owner.space, None, url.into(), true)
                .await
                .ok_or(R::NotFound)?;
            Ok(())
        }
        _ => Err(R::Invalid),
    }
}

pub async fn agents_trust_folder(caller: &Client, grant: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_trust_folder").await?;
    let grant = checked(grant, "grant")?;
    s.trust(owner, &grant)
}

pub async fn agents_sessions(
    caller: &Client,
    space: String,
) -> Result<Vec<AgentSessionV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_sessions").await?;
    let space = checked(space, "space")?;
    admission::space_matches(owner, &space)?;
    s.sessions(owner)
}

pub async fn agents_needs(
    caller: &Client,
    space: String,
) -> Result<Vec<AgentNeedV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_needs").await?;
    let space = checked(space, "space")?;
    admission::space_matches(owner, &space)?;
    Ok(s.needs(owner))
}

pub async fn agents_start(
    caller: &Client,
    input: AgentStartV1,
) -> Result<AgentSessionIdV1, AgentRefusalV1> {
    let app = caller.clone();
    let caller = caller.clone();
    let (owner, desk, started) = admission::bounded(async move {
        let (owner, s) = context(&caller, "agents_start").await?;
        let input = checked(input, "input")?;
        let desk = input
            .desk
            .as_deref()
            .and_then(zephium_core::work::WorkEnvironmentId::parse);
        Ok((
            owner,
            desk,
            s.start_intent(owner, input, std::env::home_dir).await,
        ))
    })
    .await?;
    // The card was placed with the start; the desk and its view read it again.
    if let (Ok(_), Some(environment)) = (&started, desk) {
        app.services.events.send(Event::Projection(Box::new(
            crate::Projection::HomeChanged {
                profile: owner.profile.to_string(),
                space: owner.space.to_string(),
            },
        )));
        app.services.events.send(Event::Projection(Box::new(
            crate::Projection::WorkEnvironmentChanged(
                zephium_ipc::work::WorkEnvironmentChangedV1 {
                    profile: owner.profile.to_string(),
                    environment,
                },
            ),
        )));
    }
    started
}

pub async fn agents_send(
    caller: &Client,
    input: AgentSendInputV1,
) -> Result<AgentSendV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_send").await?;
    let input = checked(input, "input")?;
    let msg = s.message(owner, input.text, input.attachments, input.handoff)?;
    Ok(AgentSendV1 {
        disposition: s
            .send(owner, &input.session, msg, input.confirm_full_access)
            .await?,
    })
}

pub async fn agents_discover(
    caller: &Client,
    input: AgentDiscoverV1,
) -> Result<AgentDiscoverPageV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_discover").await?;
    let input = checked(input, "input")?;
    let folder = input
        .folder
        .as_deref()
        .map(|g| s.folder(owner, g))
        .transpose()?;
    let provider = sessions::provider(input.provider, input.acp_agent)?;
    let p = s
        .provider_host(owner, &provider, false)
        .await?
        .discover(host::DiscoverQuery {
            provider,
            folder,
            cursor: input.cursor,
        })
        .await;
    Ok(AgentDiscoverPageV1 {
        cursor: p.cursor,
        rows: p
            .rows
            .into_iter()
            .map(|r| AgentFoundV1 {
                provider: sessions::label(&r.provider),
                native: r.native.0,
                title: r.title,
                folder_display: r.folder.to_string_lossy().into_owned(),
                branch: r.branch,
                updated_at: r.updated_at,
                running_elsewhere: r.running_elsewhere,
                folder_exists: r.folder_exists,
                protected: admission::protected_folder(&r.folder),
            })
            .collect(),
    })
}

pub async fn agents_preview(
    caller: &Client,
    provider: ProviderSel,
    native: String,
) -> Result<Vec<AgentItemV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_preview").await?;
    let provider = checked(provider, "provider")?;
    let native = checked(native, "native")?;
    Ok(s.provider_host(owner, &provider, false)
        .await?
        .preview(provider, &NativeId(native))
        .await
        .into_iter()
        .take(200)
        .map(sessions::item_view)
        .collect())
}

pub async fn agents_continue(
    caller: &Client,
    input: AgentContinueV1,
) -> Result<AgentSessionIdV1, AgentRefusalV1> {
    let caller = caller.clone();
    admission::bounded(async move { continue_session(&caller, input).await }).await
}

async fn continue_session(caller: &Client, input: AgentContinueV1) -> Reply<AgentSessionIdV1> {
    let (owner, s) = context(caller, "agents_continue").await?;
    let input = checked(input, "input")?;
    admission::space_matches(owner, &input.space)?;
    if matches!(input.how, AgentContinueHowV1::Continue)
        && let Some(session) = s.existing_native(owner, &input.provider, &input.native)?
    {
        return Ok(AgentSessionIdV1 { session });
    }
    let host = s.provider_host(owner, &input.provider, false).await?;
    let mut cursor = None;
    let mut found = None;
    for _ in 0..64 {
        let page = host
            .discover(host::DiscoverQuery {
                provider: input.provider.clone(),
                folder: None,
                cursor,
            })
            .await;
        found = page
            .rows
            .into_iter()
            .find(|r| r.provider == input.provider && r.native.0 == input.native);
        cursor = page.cursor;
        if found.is_some() || cursor.is_none() {
            break;
        }
    }
    let row = found.ok_or(R::NotFound)?;
    if row.running_elsewhere && matches!(input.how, AgentContinueHowV1::Continue) {
        return Err(R::Busy);
    }
    let folder = match input.folder_override {
        Some(g) => s.folder(owner, &g)?,
        None => admission::folder(&row.folder)?,
    };
    s.preflight(owner, &folder, &row.provider, "ask", false)
        .await?;
    let shell = caller.services.shell.clone();
    let area = admission::task(&shell, owner, None, input.task.as_deref(), &row.title).await?;
    let launch = match input.how {
        AgentContinueHowV1::Copy => Launch::Fork(row.native),
        AgentContinueHowV1::Continue => Launch::Continue(row.native),
    };
    if admission::scope(&shell).await? != owner {
        return Err(R::NotFound);
    }
    Ok(AgentSessionIdV1 {
        session: s
            .start(sessions::Start {
                owner,
                area,
                folder,
                provider: row.provider,
                launch,
                title: row.title,
                model: None,
                effort: None,
                mode: "ask".into(),
                confirm_full_access: false,
            })
            .await?,
    })
}

pub async fn agents_interrupt(caller: &Client, session: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_interrupt").await?;
    let session = checked(session, "session")?;
    s.interrupt(owner, &session)
}

pub async fn agents_stop(caller: &Client, session: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_stop").await?;
    let session = checked(session, "session")?;
    s.stop(owner, &session).await
}

pub async fn agents_restart(
    caller: &Client,
    session: String,
    confirm_full_access: Option<bool>,
) -> Result<(), AgentRefusalV1> {
    let caller = caller.clone();
    admission::bounded(async move {
        let (owner, s) = context(&caller, "agents_restart").await?;
        s.restart(
            owner,
            &checked(session, "session")?,
            confirm_full_access.unwrap_or(false),
        )
        .await
    })
    .await
}

pub async fn agents_answer(
    caller: &Client,
    session: String,
    request: String,
    answer: AgentAnswerV1,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_answer").await?;
    let session = checked(session, "session")?;
    let request = checked(request, "request")?;
    let answer = checked(answer, "answer")?;
    let answer = match answer {
        AgentAnswerV1::Option { native } => host::Answer::Option(native),
        AgentAnswerV1::Answers { answers } => host::Answer::Answers(answers),
        AgentAnswerV1::Cancel => host::Answer::Cancel,
    };
    s.answer(owner, &session, &request, answer).await
}

pub async fn agents_configure(
    caller: &Client,
    input: AgentConfigureV1,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_configure").await?;
    let input = checked(input, "input")?;
    s.configure(owner, input)
}

pub async fn agents_browser_access(
    caller: &Client,
    session: String,
    on: bool,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_browser_access").await?;
    let session = checked(session, "session")?;
    let on = checked(on, "on")?;
    s.browser_access(owner, &session, on)
}

pub async fn agents_rename(
    caller: &Client,
    session: String,
    title: String,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_rename").await?;
    let session = checked(session, "session")?;
    let title = checked(title, "title")?;
    s.rename(owner, &session, title)
}

fn page(items: Vec<host::Item>, limit: usize) -> AgentItemsPageV1 {
    let cursor = (items.len() == limit).then(|| items[0].seq.to_string());
    AgentItemsPageV1 {
        items: items.into_iter().map(sessions::item_view).collect(),
        cursor,
    }
}

pub async fn agents_items(
    caller: &Client,
    session: String,
    before: Option<String>,
    limit: u16,
) -> Result<AgentItemsPageV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_items").await?;
    let session = checked(session, "session")?;
    let before = checked(before, "before")?;
    let limit = checked(limit, "limit")?;
    let before = before
        .map(|s| s.parse().map_err(|_| R::Invalid))
        .transpose()?;
    Ok(page(
        s.items(owner, &session, before, usize::from(limit))?,
        usize::from(limit),
    ))
}

pub async fn agents_focus(
    caller: &Client,
    session: Option<String>,
    channel: Channel<AgentStreamV1>,
) -> Result<AgentItemsPageV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_focus").await?;
    let session = checked(session, "session")?;
    let d = &caller.services.agents;
    let mut st = d.stream.lock().unwrap_or_else(|e| e.into_inner());
    s.focus(owner, session.as_deref())?;
    st.replace(owner, session.clone(), channel);
    Ok(page(
        match session {
            Some(id) => s.items(owner, &id, None, 100)?,
            None => vec![],
        },
        100,
    ))
}

pub async fn agents_resolve_handoff(
    caller: &Client,
    payload_from: host::HandoffRef,
) -> Result<AgentHandoffChipV1, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_resolve_handoff").await?;
    let payload_from = checked(payload_from, "payload_from")?;
    s.handoff(owner, payload_from)
}

pub async fn agents_pairs(caller: &Client) -> Result<Vec<AgentPairV1>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_pairs").await?;
    s.pairs(owner)
}

pub async fn agents_pair_save(caller: &Client, input: AgentPairV1) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_pair_save").await?;
    let input = checked(input, "input")?;
    s.save_pair(owner, input)
}

pub async fn agents_pair_start(
    caller: &Client,
    pair: String,
    space: String,
    task: Option<String>,
    folder: String,
    text: String,
) -> Result<Vec<String>, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_pair_start").await?;
    let pair = checked(pair, "pair")?;
    let space = checked(space, "space")?;
    let task = checked(task, "task")?;
    let folder = checked(folder, "folder")?;
    let text = checked(text, "text")?;
    admission::space_matches(owner, &space)?;
    let folder = s.folder(owner, &folder)?;
    let template = s
        .pairs(owner)?
        .into_iter()
        .find(|p| p.id == pair)
        .ok_or(R::NotFound)?;
    s.preflight(owner, &folder, &template.builder.provider, "ask", false)
        .await?;
    s.preflight(
        owner,
        &folder,
        &template.reviewer.provider,
        if template.reviewer.provider == ProviderSel::Claude {
            "plan"
        } else {
            "read_only"
        },
        false,
    )
    .await?;
    let shell = caller.services.shell.clone();
    let area = admission::task(
        &shell,
        owner,
        None,
        task.as_deref(),
        &sessions::title(&text, &template.builder.provider),
    )
    .await?;
    if admission::scope(&shell).await? != owner {
        return Err(R::NotFound);
    }
    s.start_pair(owner, area, folder, &pair, text).await
}

pub async fn agents_pair_pause(caller: &Client, pair: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_pair_pause").await?;
    let pair = checked(pair, "pair")?;
    s.pause_pair(owner, &pair, true)
}

pub async fn agents_pair_resume(caller: &Client, pair: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_pair_resume").await?;
    let pair = checked(pair, "pair")?;
    s.pause_pair(owner, &pair, false)
}

pub async fn agents_acp_add(caller: &Client, input: AgentAcpV1) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_acp_add").await?;
    let input = checked(input, "input")?;
    s.add_acp(owner, input)
}

pub async fn agents_acp_remove(caller: &Client, id: String) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_acp_remove").await?;
    let id = checked(id, "id")?;
    s.remove_acp(owner, id)
}

pub async fn agents_pick_folder(
    caller: &Client,
    path: std::path::PathBuf,
) -> Result<AgentFolderV1, R> {
    let (owner, s) = context(caller, "agents_pick_folder").await?;
    let Some(zephium_ipc::WorkFolderAdmitV1::Admitted { path, .. }) =
        crate::work::folders::work_choose_folder(caller, path).await
    else {
        return Err(R::Folder);
    };
    if context(caller, "agents_pick_folder").await?.0 != owner {
        return Err(R::NotFound);
    }
    s.picked(owner, Path::new(&path))
}

pub async fn agents_launch_options(
    caller: &Client,
    provider: AgentProviderLabelV1,
) -> Result<host::Capabilities, AgentRefusalV1> {
    let (owner, s) = context(caller, "agents_launch_options").await?;
    let provider = checked(provider, "provider")?;
    if let Some(session) = s
        .sessions(owner)?
        .into_iter()
        .find(|s| s.tile.provider == provider && !s.capabilities.modes.is_empty())
    {
        return Ok(session.capabilities);
    }
    let ask = ("ask", "permission_ask", "Ask");
    let full = ("full_access", "agent_mode_full", "Full access");
    let modes: &[(&str, &str, &str)] = match provider.kind {
        AgentProviderKindV1::Codex => &[
            ask,
            ("read_only", "agent_mode_read_only", "Read only"),
            full,
        ],
        AgentProviderKindV1::Claude => &[
            ask,
            ("edits", "agent_mode_edits", "Edits"),
            ("plan", "agent_made_plan", "Plan"),
            ("auto", "agent_mode_auto", "Auto"),
            full,
        ],
        AgentProviderKindV1::Acp => &[ask],
    };
    Ok(host::Capabilities {
        modes: modes
            .iter()
            .map(|(id, key, english)| host::Mode {
                id: host::ModeId((*id).into()),
                label: crate::menu_text::message(key, english),
            })
            .collect(),
        ..Default::default()
    })
}
pub async fn agents_installed(caller: &Client) -> Vec<InstalledAgentV1> {
    if context(caller, "agents_installed").await.is_err() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(|| {
        host::installed(&native_config())
            .into_iter()
            .map(|provider| match provider {
                host::Provider::Claude => InstalledAgentV1::ClaudeCode,
                host::Provider::Codex => InstalledAgentV1::Codex,
                host::Provider::Acp { .. } => InstalledAgentV1::Gemini,
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}
