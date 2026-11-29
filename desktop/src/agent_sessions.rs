use tauri_specta::Builder;
use zephium_ipc::agent_session::*;

pub(super) fn register_types(builder: Builder<tauri::Wry>) -> Builder<tauri::Wry> {
    builder
        .typ::<AgentProviderV1>()
        .typ::<AgentFolderV1>()
        .typ::<AgentStartV1>()
        .typ::<AgentSessionIdV1>()
        .typ::<AgentDiscoverV1>()
        .typ::<AgentDiscoverPageV1>()
        .typ::<AgentContinueV1>()
        .typ::<AgentSendInputV1>()
        .typ::<AgentSendV1>()
        .typ::<AgentAnswerV1>()
        .typ::<AgentConfigureV1>()
        .typ::<AgentItemsPageV1>()
        .typ::<AgentHandoffChipV1>()
        .typ::<AgentPairV1>()
        .typ::<AgentAcpV1>()
        .typ::<AgentSessionsChanged>()
        .typ::<AgentTilesChanged>()
        .typ::<AgentNeedsChanged>()
        .typ::<AgentStreamV1>()
        .typ::<AgentRefusalV1>()
}

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{ipc::Channel, AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;
use zephium_agents::{
    self as host, AgentHost, HostConfig, HostEvent, Launch, NativeId, SessionEvent,
};
use zephium_app::agent_sessions::{self as sessions, admission, AgentSessions, Scope};
use zephium_control::grants::NoGrants;
use zephium_ipc::agent_session::AgentRefusalV1 as R;
type Reply<T> = Result<T, R>;

#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
#[tauri_specta(event_name = "zephium:agent-sessions-changed")]
pub(super) struct SessionListChanged(AgentSessionsChanged);
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
#[tauri_specta(event_name = "zephium:agent-tiles-changed")]
pub(super) struct SessionTilesChanged(AgentTilesChanged);
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
#[tauri_specta(event_name = "zephium:agent-needs-changed")]
pub(super) struct SessionNeedsChanged(AgentNeedsChanged);

pub(super) struct Bounded<T>(Reply<T>);
impl<T: specta::function::FunctionArg> specta::function::FunctionArg for Bounded<T> {
    fn to_datatype(types: &mut specta::Types) -> Option<specta::datatype::DataType> {
        T::to_datatype(types)
    }
}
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
                "session" | "task" | "space" | "folder" | "folder_override" | "grant" | "pair"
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
fn known(input: &serde_json::Value, decoded: &serde_json::Value) -> bool {
    match input {
        serde_json::Value::Object(o) => o
            .iter()
            .all(|(k, v)| decoded.get(k).is_some_and(|d| known(v, d))),
        serde_json::Value::Array(a) => a
            .iter()
            .enumerate()
            .all(|(i, v)| decoded.get(i).is_some_and(|d| known(v, d))),
        _ => true,
    }
}
fn decode<T: DeserializeOwned + Serialize>(v: Option<&serde_json::Value>, key: &str) -> Reply<T> {
    let v = v.ok_or(R::Invalid)?;
    let mut left = 300 * 1024;
    if !budget(v, key, 0, &mut left) {
        return Err(R::Invalid);
    }
    let result = T::deserialize(v).map_err(|_| R::Invalid)?;
    if (v.is_object() || v.is_array())
        && !known(v, &serde_json::to_value(&result).map_err(|_| R::Invalid)?)
    {
        return Err(R::Invalid);
    }
    Ok(result)
}
impl<'de, T: DeserializeOwned + Serialize, Rt: tauri::Runtime> tauri::ipc::CommandArg<'de, Rt>
    for Bounded<T>
{
    fn from_command(c: tauri::ipc::CommandItem<'de, Rt>) -> Result<Self, tauri::ipc::InvokeError> {
        Ok(Self(match c.message.payload() {
            tauri::ipc::InvokeBody::Json(v) => decode(v.get(c.key), c.key),
            _ => Err(R::Invalid),
        }))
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
struct Desktop {
    sessions: Arc<AgentSessions>,
    stream: Arc<Mutex<Stream>>,
    drained: tokio::sync::watch::Receiver<bool>,
    events: Mutex<Option<tokio::sync::mpsc::Sender<HostEvent>>>,
}
fn claude_key() -> Reply<Option<String>> {
    use zephium_credentials as vault;
    const SERVICE: &str = "app.zephium.agent-provider.anthropic";
    const ACCOUNT: &str = "development";
    let _turn = vault::turn().map_err(|_| R::Busy)?;
    let identity = vault::running_identity();
    if !vault::password_present(identity, SERVICE, ACCOUNT).map_err(|_| R::Unavailable)? {
        return Ok(None);
    }
    let bytes = vault::read_password(identity, SERVICE, ACCOUNT).map_err(|_| R::Unavailable)?;
    if bytes.is_empty() || bytes.len() > 8192 || !bytes.iter().all(|b| matches!(b, 0x21..=0x7e)) {
        return Err(R::Invalid);
    }
    Ok(Some(
        std::str::from_utf8(&bytes)
            .map_err(|_| R::Invalid)?
            .to_owned(),
    ))
}

pub(super) fn install(
    app: &AppHandle,
    store: Arc<zephium_store::SqliteStore>,
    root: &Path,
    shell: &zephium_app::Handle,
) {
    let (tx, rx) = tokio::sync::mpsc::channel(512);
    let rt = tauri::async_runtime::handle();
    let _enter = rt.inner().enter();
    let host = AgentHost::new(HostConfig::default(), tx.clone());
    let sessions = Arc::new(AgentSessions::new(
        host,
        store,
        Arc::new(NoGrants),
        root.join("agent-attachments"),
        claude_key,
        Arc::new(shell.clone()),
    ));
    let stream = Arc::<Mutex<Stream>>::default();
    let (done, drained) = tokio::sync::watch::channel(false);
    app.manage(Desktop {
        sessions: sessions.clone(),
        stream: stream.clone(),
        drained,
        events: Mutex::new(Some(tx)),
    });
    app.manage(sessions.clone() as Arc<dyn zephium_app::control::AgentActions>);
    tauri::async_runtime::spawn(observe(app.clone(), sessions, stream, rx, done));
}

type Deltas = HashMap<(u64, String), String>;

#[derive(Default)]
struct TileBatch {
    owner: Option<Scope>,
    changed: HashMap<String, AgentTileV1>,
}
impl TileBatch {
    async fn publish(&mut self, app: &AppHandle) {
        if self.changed.is_empty() {
            return;
        }
        if self.owner == active(app).await.ok() {
            let tiles = self.changed.drain().map(|(_, tile)| tile).collect();
            super::emit_to_privileged(
                app,
                super::MAIN_LABEL,
                SessionTilesChanged::NAME,
                &AgentTilesChanged { tiles },
            );
        } else {
            self.changed.clear();
        }
    }
}
async fn publish_changes(
    app: &AppHandle,
    sessions: &AgentSessions,
    batch: &mut TileBatch,
) -> Reply<()> {
    let changes = sessions.take_changes();
    if changes.is_empty() {
        return Ok(());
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
    super::emit_to_privileged(
        app,
        super::MAIN_LABEL,
        SessionListChanged::NAME,
        &AgentSessionsChanged {
            space: space.clone(),
            sessions: rows,
        },
    );
    super::emit_to_privileged(
        app,
        super::MAIN_LABEL,
        SessionNeedsChanged::NAME,
        &AgentNeedsChanged {
            space,
            items: sessions.needs(owner),
        },
    );
    Ok(())
}

async fn publish_deltas(app: &AppHandle, stream: &Mutex<Stream>, text: &mut Deltas) {
    let owner = active(app).await.ok();
    let guard = stream.lock().expect("session focus");
    for ((generation, item), append) in text.drain() {
        if let Some(f) = guard
            .current
            .as_ref()
            .filter(|f| f.generation == generation && Some(f.owner) == owner)
        {
            let _ = f.channel.send(AgentStreamV1::Delta { item, append });
        }
    }
}

async fn publish_item(
    app: &AppHandle,
    stream: &Mutex<Stream>,
    text: &mut Deltas,
    id: &str,
    owner: Scope,
    event: AgentStreamV1,
) {
    let generation = stream
        .lock()
        .expect("session focus")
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
    let guard = stream.lock().expect("session focus");
    if let Some(f) = guard
        .current
        .as_ref()
        .filter(|f| f.generation == generation)
    {
        let _ = f.channel.send(event);
    }
}

async fn deadline(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

async fn observe(
    app: AppHandle,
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
    loop {
        tokio::select! {
            biased;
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
                let Some(event)=event else {break};
                let HostEvent::Session{id,event}=event else {continue};
                let key=id.0.to_string();
                if let SessionEvent::Delta{item,append}=event {
                    let guard=stream.lock().expect("session focus");
                    if let Some(f)=guard.current.as_ref().filter(|f|f.id==key){
                        if text.len()<64 || text.contains_key(&(f.generation,item.0.clone())){
                            let buf=text.entry((f.generation,item.0)).or_default();
                            if buf.len()+append.len()<=256*1024 {buf.push_str(&append)}
                            deltas_at.get_or_insert_with(||Instant::now()+Duration::from_millis(33));
                        }
                    }
                    continue;
                }
                match sessions.apply(&key,event) {
                    Ok(Some((owner,event)))=>publish_item(&app,&stream,&mut text,&key,owner,event).await,
                    Err(_)=>{let host=sessions.host.clone();tokio::spawn(async move{host.stop(&id).await;});}
                    Ok(None)=>{}
                }
            }
        }
    }
    let _ = done.send(sessions.flush_items().is_ok());
}
async fn active(app: &AppHandle) -> Reply<Scope> {
    let shell = app
        .try_state::<zephium_app::Handle>()
        .ok_or(R::Unavailable)?;
    admission::scope(&shell).await
}
async fn context(caller: &WebviewWindow, cmd: &'static str) -> Reply<(Scope, Arc<AgentSessions>)> {
    let app = caller.app_handle();
    if !super::authorize(caller, super::CallerPolicy::Main, cmd) || super::shutdown_started(app) {
        return Err(R::Unavailable);
    }
    let s = app
        .try_state::<Desktop>()
        .ok_or(R::Unavailable)?
        .sessions
        .clone();
    Ok((active(app).await?, s))
}
pub(super) async fn shutdown(app: &AppHandle) -> bool {
    let Some(d) = app.try_state::<Desktop>() else {
        return true;
    };
    let mut drained = d.drained.clone();
    tokio::time::timeout(Duration::from_secs(6), async {
        d.sessions.shutdown().await;
        d.events.lock().expect("agent event sender").take();
        drained.wait_for(|v| *v).await.is_ok()
    })
    .await
    .unwrap_or(false)
}
pub(super) fn retire(app: &AppHandle, profile: zephium_core::ids::ProfileId) -> bool {
    if let Some(d) = app.try_state::<Desktop>() {
        return tauri::async_runtime::block_on(d.sessions.retire(profile)).is_ok();
    }
    true
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_providers(
    caller: WebviewWindow,
    refresh: Bounded<bool>,
) -> Result<Vec<AgentProviderV1>, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_providers").await?;
    s.providers(owner, refresh.0?).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pick_folder(
    caller: WebviewWindow,
) -> Result<AgentFolderV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pick_folder").await?;

    let folder = super::work_folders::work_choose_folder(
        caller.clone(),
        caller.app_handle().clone(),
        owner.profile.to_string(),
        None,
    )
    .await
    .map_err(|_| R::Folder)?;
    if active(caller.app_handle()).await? != owner {
        return Err(R::NotFound);
    }
    let Some(zephium_ipc::WorkFolderAdmitV1::Admitted { path, .. }) = folder else {
        return Err(R::Folder);
    };
    s.picked(owner, Path::new(&path))
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_trust_folder(
    caller: WebviewWindow,
    grant: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_trust_folder").await?;
    let grant = grant.0?;
    s.trust(owner, &grant)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_sessions(
    caller: WebviewWindow,
    space: Bounded<String>,
) -> Result<Vec<AgentSessionV1>, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_sessions").await?;
    let space = space.0?;
    admission::space_matches(owner, &space)?;
    s.sessions(owner)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_needs(
    caller: WebviewWindow,
    space: Bounded<String>,
) -> Result<Vec<AgentNeedV1>, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_needs").await?;
    let space = space.0?;
    admission::space_matches(owner, &space)?;
    Ok(s.needs(owner))
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_start(
    caller: WebviewWindow,
    input: Bounded<AgentStartV1>,
) -> Result<AgentSessionIdV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_start").await?;
    let input = input.0?;
    s.start_intent(owner, input).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_send(
    caller: WebviewWindow,
    input: Bounded<AgentSendInputV1>,
) -> Result<AgentSendV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_send").await?;
    let input = input.0?;
    let msg = s.message(owner, input.text, input.attachments, input.handoff)?;
    Ok(AgentSendV1 {
        disposition: s
            .send(owner, &input.session, msg, input.confirm_full_access)
            .await?,
    })
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_discover(
    caller: WebviewWindow,
    input: Bounded<AgentDiscoverV1>,
) -> Result<AgentDiscoverPageV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_discover").await?;
    let input = input.0?;
    let folder = input
        .folder
        .as_deref()
        .map(|g| s.folder(owner, g))
        .transpose()?;
    let p = s
        .host
        .discover(host::DiscoverQuery {
            provider: sessions::provider(input.provider, input.acp_agent)?,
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
            })
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_preview(
    caller: WebviewWindow,
    provider: Bounded<ProviderSel>,
    native: Bounded<String>,
) -> Result<Vec<AgentItemV1>, AgentRefusalV1> {
    let (_owner, s) = context(&caller, "agents_preview").await?;
    let provider = provider.0?;
    let native = native.0?;
    Ok(s.host
        .preview(provider, &NativeId(native))
        .await
        .into_iter()
        .take(200)
        .map(sessions::item_view)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_continue(
    caller: WebviewWindow,
    input: Bounded<AgentContinueV1>,
) -> Result<AgentSessionIdV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_continue").await?;
    let input = input.0?;
    admission::space_matches(owner, &input.space)?;
    if matches!(input.how, AgentContinueHowV1::Continue) {
        if let Some(session) = s.existing_native(owner, &input.provider, &input.native)? {
            return Ok(AgentSessionIdV1 { session });
        }
    }
    let mut cursor = None;
    let mut found = None;
    for _ in 0..64 {
        let page = s
            .host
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
    let shell = caller.state::<zephium_app::Handle>();
    let area = admission::task(&shell, owner, input.task.as_deref(), &row.title).await?;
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

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_interrupt(
    caller: WebviewWindow,
    session: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_interrupt").await?;
    let session = session.0?;
    s.interrupt(owner, &session)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_stop(
    caller: WebviewWindow,
    session: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_stop").await?;
    let session = session.0?;
    s.stop(owner, &session).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_restart(
    caller: WebviewWindow,
    session: Bounded<String>,
    confirm_full_access: Option<bool>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_restart").await?;
    s.restart(owner, &session.0?, confirm_full_access.unwrap_or(false))
        .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_answer(
    caller: WebviewWindow,
    session: Bounded<String>,
    request: Bounded<String>,
    answer: Bounded<AgentAnswerV1>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_answer").await?;
    let session = session.0?;
    let request = request.0?;
    let answer = answer.0?;
    let answer = match answer {
        AgentAnswerV1::Option { native } => host::Answer::Option(native),
        AgentAnswerV1::Answers { answers } => host::Answer::Answers(answers),
        AgentAnswerV1::Cancel => host::Answer::Cancel,
    };
    s.answer(owner, &session, &request, answer).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_configure(
    caller: WebviewWindow,
    input: Bounded<AgentConfigureV1>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_configure").await?;
    let input = input.0?;
    s.configure(owner, input)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_browser_access(
    caller: WebviewWindow,
    session: Bounded<String>,
    on: Bounded<bool>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_browser_access").await?;
    let session = session.0?;
    let on = on.0?;
    s.browser_access(owner, &session, on)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_rename(
    caller: WebviewWindow,
    session: Bounded<String>,
    title: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_rename").await?;
    let session = session.0?;
    let title = title.0?;
    s.rename(owner, &session, title)
}

fn page(items: Vec<host::Item>, limit: usize) -> AgentItemsPageV1 {
    let cursor = (items.len() == limit).then(|| items[0].seq.to_string());
    AgentItemsPageV1 {
        items: items.into_iter().map(sessions::item_view).collect(),
        cursor,
    }
}
#[tauri::command]
#[specta::specta]
pub(super) async fn agents_items(
    caller: WebviewWindow,
    session: Bounded<String>,
    before: Bounded<Option<String>>,
    limit: Bounded<u16>,
) -> Result<AgentItemsPageV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_items").await?;
    let session = session.0?;
    let before = before.0?;
    let limit = limit.0?;
    let before = before
        .map(|s| s.parse().map_err(|_| R::Invalid))
        .transpose()?;
    Ok(page(
        s.items(owner, &session, before, usize::from(limit))?,
        usize::from(limit),
    ))
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_focus(
    caller: WebviewWindow,
    session: Bounded<Option<String>>,
    channel: Channel<AgentStreamV1>,
) -> Result<AgentItemsPageV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_focus").await?;
    let session = session.0?;
    let d = caller.state::<Desktop>();
    let mut st = d.stream.lock().expect("session focus");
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
#[tauri::command]
#[specta::specta]
pub(super) async fn agents_resolve_handoff(
    caller: WebviewWindow,
    payload_from: Bounded<host::HandoffRef>,
) -> Result<AgentHandoffChipV1, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_resolve_handoff").await?;
    let payload_from = payload_from.0?;
    s.handoff(owner, payload_from)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pairs(
    caller: WebviewWindow,
) -> Result<Vec<AgentPairV1>, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pairs").await?;
    s.pairs(owner)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pair_save(
    caller: WebviewWindow,
    input: Bounded<AgentPairV1>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pair_save").await?;
    let input = input.0?;
    s.save_pair(owner, input)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pair_start(
    caller: WebviewWindow,
    pair: Bounded<String>,
    space: Bounded<String>,
    task: Bounded<Option<String>>,
    folder: Bounded<String>,
    text: Bounded<String>,
) -> Result<Vec<String>, AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pair_start").await?;
    let pair = pair.0?;
    let space = space.0?;
    let task = task.0?;
    let folder = folder.0?;
    let text = text.0?;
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
    let shell = caller.state::<zephium_app::Handle>();
    let area = admission::task(
        &shell,
        owner,
        task.as_deref(),
        &sessions::title(&text, &template.builder.provider),
    )
    .await?;
    if admission::scope(&shell).await? != owner {
        return Err(R::NotFound);
    }
    s.start_pair(owner, area, folder, &pair, text).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pair_pause(
    caller: WebviewWindow,
    pair: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pair_pause").await?;
    let pair = pair.0?;
    s.pause_pair(owner, &pair, true)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_pair_resume(
    caller: WebviewWindow,
    pair: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_pair_resume").await?;
    let pair = pair.0?;
    s.pause_pair(owner, &pair, false)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_acp_add(
    caller: WebviewWindow,
    input: Bounded<AgentAcpV1>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_acp_add").await?;
    let input = input.0?;
    s.add_acp(owner, input)
}

#[tauri::command]
#[specta::specta]
pub(super) async fn agents_acp_remove(
    caller: WebviewWindow,
    id: Bounded<String>,
) -> Result<(), AgentRefusalV1> {
    let (owner, s) = context(&caller, "agents_acp_remove").await?;
    let id = id.0?;
    s.remove_acp(owner, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn bounded_arguments_reject_bad_ids_oversize_and_nested_unknown_fields() {
        let id = sessions::new_id();
        let mut input = json!({"session":id,"text":"send","attachments":[],"handoff":null});
        assert!(decode::<AgentSendInputV1>(Some(&input), "input").is_ok());
        input["session"] = json!("unbound");
        assert!(decode::<AgentSendInputV1>(Some(&input), "input").is_err());
        input["session"] = json!(id);
        input["text"] = json!("a".repeat(256 * 1024 + 1));
        assert!(decode::<AgentSendInputV1>(Some(&input), "input").is_err());
        input["text"] = json!("send");
        let attachment = json!({"id":"selected","kind":"file","label":"file"});
        input["attachments"] = json!(vec![attachment.clone(); 9]);
        assert!(decode::<AgentSendInputV1>(Some(&input), "input").is_err());
        input["attachments"] = json!([attachment]);
        input["attachments"][0]["path"] = json!("other");
        assert!(decode::<AgentSendInputV1>(Some(&input), "input").is_err());
    }
    #[test]
    fn replacing_and_releasing_focus_invalidates_queued_deltas() {
        let mut stream = Stream::default();
        let owner = Scope {
            profile: zephium_core::ids::ProfileId::generate(),
            space: zephium_core::ids::SpaceId::generate(),
        };
        let channel = || Channel::new(|_| Ok(()));
        stream.replace(owner, Some("a".into()), channel());
        let gen = stream.generation;
        stream.replace(owner, Some("b".into()), channel());
        let current = stream.current.as_ref().unwrap();
        assert_eq!(current.id, "b");
        assert_ne!(current.generation, gen);
        stream.replace(owner, None, channel());
        assert!(stream.current.is_none());
    }
}
