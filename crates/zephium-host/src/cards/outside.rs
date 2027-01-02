//! One event owner per profile that is not private. No command, launch path or grant
//! comes from a page. A dropped or expired sheet always means cancel.
use super::{emit, runs, workflows, Event, Profile};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
};
use zephium_agents::{self as agent, SessionEvent};
use zephium_engine::WebviewEngine;
use zephium_product::{
    connected::WorkspaceControl,
    outside::{Connection, PreviewPage, Sessions, TerminalStart},
    CardId, Error, ResourceId, Scope, Step,
};

pub use zephium_agents as protocol;
pub use zephium_product::outside::{
    asks, careful, handed, made_here, named, place_in, words::Reading, Attachment, Begins,
    Conversation, Entry, Feed, Message, Registration, ResultItem, Review, Selected, Session,
    Settlement, TurnChanges, Visited, Way,
};
pub use zephium_product::{AnswerError, PersonalAnswer, TaskQuestion};

pub struct Access {
    pub change: bool,
    pub pages: bool,
    pub workflows: Vec<ResourceId>,
}

pub struct Launch {
    pub scope: Scope,
    pub spec: agent::StartSpec,
    pub words: String,
    pub selected: Vec<Selected>,
    pub share_library: bool,
    pub access: Option<Access>,
    /// Where no copy of the folder can be made, it works in the folder itself.
    pub or_there: bool,
    /// The person said for this one how much it may do.
    pub chosen: bool,
}

/// A coding agent that is on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coder {
    /// As people know it.
    pub name: String,
    /// As a task names it.
    pub agent: String,
}
impl Coder {
    /// The one a task was given to, whether or not it is still here.
    pub fn named(agent: &str) -> Option<Self> {
        let provider = serde_json::from_str(agent).ok()?;
        let name = match &provider {
            agent::Provider::Claude => "Claude Code".into(),
            agent::Provider::Codex => "Codex".into(),
            agent::Provider::Acp { preset_or_custom } => {
                let mut name = preset_or_custom.clone();
                if let Some(first) = name.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                name
            }
        };
        Some(Self {
            name,
            agent: agent.into(),
        })
    }
    /// The name its own set-up is turned on by.
    pub fn kind(&self) -> Option<&'static str> {
        agent::kind(&serde_json::from_str(&self.agent).ok()?)
    }
    /// Looks for them on disk and starts none of them. It blocks.
    pub fn installed() -> Vec<Self> {
        agent::installed(&Default::default())
            .iter()
            .filter_map(|p| Self::named(&serde_json::to_string(p).ok()?))
            .collect()
    }
}

#[derive(Clone)]
pub struct Granted {
    pub id: ResourceId,
    pub space: zephium_product::SpaceId,
    pub label: Option<String>,
    pub pages: bool,
    pub change: bool,
    pub workflows: Vec<ResourceId>,
    /// Sites it may read as the person.
    pub sites: Vec<String>,
    client: String,
}
/// Refresh after command output or a page load failure. No timers run in
/// the background. Drop the handle if the person navigates away.
pub struct PreviewFollow {
    owner: agent::Listeners,
    current: std::net::SocketAddr,
    other: Vec<std::net::SocketAddr>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PreviewState {
    Serving(std::net::SocketAddr),
    Waiting,
    Choose(Vec<std::net::SocketAddr>),
}

impl PreviewFollow {
    pub async fn refresh(&mut self) -> Result<PreviewState, Error> {
        let rows = self
            .owner
            .addresses()
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok(track_port(&mut self.current, &mut self.other, rows))
    }
}
fn track_port(
    current: &mut std::net::SocketAddr,
    other: &mut Vec<std::net::SocketAddr>,
    mut rows: Vec<std::net::SocketAddr>,
) -> PreviewState {
    if rows.contains(current) {
        rows.retain(|a| a != current);
        *other = rows;
        return PreviewState::Serving(*current);
    }
    rows.retain(|a| !other.contains(a) && a.ip() == current.ip());
    match rows.as_slice() {
        [] => PreviewState::Waiting,
        [next] => {
            *current = *next;
            PreviewState::Serving(*current)
        }
        _ => PreviewState::Choose(rows),
    }
}

mod copies;
pub mod kept;
pub use copies::*;
enum Command {
    Copy(Box<copies::Request>),
    OpenMade(
        Session,
        String,
        String,
        oneshot::Sender<Result<CardId, Error>>,
    ),
    Busy(
        std::path::PathBuf,
        oneshot::Sender<Result<Vec<Busy>, Error>>,
    ),
    Wait(
        Box<(Session, Scope, agent::Provider, Place, String)>,
        oneshot::Sender<Result<Session, Error>>,
    ),
    CancelWait(Session, oneshot::Sender<Result<(), Error>>),
    Terminal(Session, bool, oneshot::Sender<Result<TerminalStart, Error>>),
    Register(Registration, oneshot::Sender<Result<(), Error>>),
    Assigned(
        Box<(zephium_product::Dispatch, zephium_product::outside::Message)>,
        oneshot::Sender<Result<Session, Error>>,
    ),
    Reclaim(ResourceId, oneshot::Sender<Result<(), Error>>),
    Grants(oneshot::Sender<Vec<Granted>>),
    Cut(
        String,
        zephium_product::SpaceId,
        oneshot::Sender<Result<(), Error>>,
    ),
    OpenPreview(Session, PreviewPage, oneshot::Sender<Result<CardId, Error>>),
    Listeners(Session, oneshot::Sender<Result<agent::Listeners, Error>>),
    Feed(Session, oneshot::Sender<Result<Feed, Error>>),
    Message(
        Session,
        Box<Message>,
        oneshot::Sender<Result<agent::SendDisposition, Error>>,
    ),
    Act(Session, Action, oneshot::Sender<Result<(), Error>>),
    TakeBack(Session, oneshot::Sender<Result<bool, Error>>),
    Branch(
        Session,
        Option<agent::TurnId>,
        oneshot::Sender<Result<agent::Launch, Error>>,
    ),
    Compact(Session, oneshot::Sender<Result<(), Error>>),
    TookBack(
        Session,
        agent::TurnId,
        Vec<String>,
        oneshot::Sender<Result<(), Error>>,
    ),
    Publish(
        Session,
        String,
        Vec<u8>,
        bool,
        oneshot::Sender<Result<ResultItem, Error>>,
    ),
    Launch(
        Option<Box<Message>>,
        Box<Launch>,
        oneshot::Sender<Result<Session, Error>>,
    ),
    Stop(Session, oneshot::Sender<Result<(), Error>>),
}

pub enum Action {
    Pause,
    Configure(agent::ConfigChange),
    Finish,
}

#[derive(Clone)]
pub struct Outside {
    copies: CopyEvents,
    product: crate::door::Product,
    pub discovery: zephium_product::outside::AgentLibrary,

    control: WorkspaceControl,
    listener: Arc<listener::Local>,
    commands: mpsc::Sender<Command>,
    guests: Arc<runs::Guests>,
    /// Where a folder is made for what begins without one.
    homes: Arc<std::path::Path>,
    /// Those that were made so, until something began there.
    fresh: Arc<std::sync::Mutex<HashSet<PathBuf>>>,
    /// The folders whose pages are shown, each while its session is known.
    made: Arc<tokio::sync::Mutex<HashMap<ResourceId, made::Made>>>,
}

mod listener;
mod made;
pub use made::made_file;
impl Outside {
    /// Task or run in the current space, including work shown in Today.
    pub async fn question(
        &self,
        scope: Scope,
        task: ResourceId,
    ) -> Result<Option<TaskQuestion>, Error> {
        self.product.question(scope, task).await
    }

    /// Only for a person's explicit reply to the generation they saw.
    pub async fn answer(
        &self,
        scope: Scope,
        task: ResourceId,
        question: ResourceId,
        answer: PersonalAnswer,
    ) -> Result<(), AnswerError> {
        self.product.answer(scope, task, question, answer).await
    }

    pub async fn terminal(
        &self,
        key: Session,
        size: agent::terminal::Size,
        keep_after_session: bool,
    ) -> Result<agent::terminal::Terminal, Error> {
        self.call(|tx| Command::Terminal(key, keep_after_session, tx))
            .await?
            .open(size)
            .await
    }

    pub async fn conversations(
        &self,
        scope: Scope,
    ) -> Result<Vec<(Session, agent::Provider, Conversation)>, Error> {
        self.product.conversations(scope).await
    }
    pub async fn visits(&self, scope: Scope) -> Result<Vec<Visited>, Error> {
        self.product.visits(scope).await
    }
    pub async fn entry(&self, key: Session, seq: u64) -> Result<Entry, Error> {
        self.product.entry(key, seq).await
    }
    pub async fn transcript(
        &self,
        key: Session,
        before: Option<u64>,
    ) -> Result<Vec<agent::Item>, Error> {
        self.product.transcript(key, before).await
    }
    pub async fn results(&self, key: Session) -> Result<(Vec<ResultItem>, Vec<String>), Error> {
        self.product.session_results(key).await
    }
    pub async fn rename(&self, key: Session, title: String) -> Result<(), Error> {
        self.product.name_session(key, title).await
    }
    pub async fn archive(&self, key: Session, archived: bool) -> Result<(), Error> {
        self.product.archive_session(key, archived).await
    }
    async fn call<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<Result<T, Error>>) -> Command,
    ) -> Result<T, Error> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(build(tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    /// Refresh when a process reports a new port. Never navigate without a person.
    pub async fn previews(&self, key: Session) -> Result<Vec<std::net::SocketAddr>, Error> {
        self.call(|tx| Command::Listeners(key, tx))
            .await?
            .addresses()
            .await
            .map_err(|_| Error::Unavailable)
    }
    /// The person opted into following this server. Only a sole new
    /// listener in the same process group can replace its port.
    pub async fn follow_preview(
        &self,
        key: Session,
        current: std::net::SocketAddr,
    ) -> Result<PreviewFollow, Error> {
        let owner = self.call(|tx| Command::Listeners(key, tx)).await?;
        let mut other = owner.addresses().await.map_err(|_| Error::Unavailable)?;
        if !other.contains(&current) {
            return Err(Error::Conflict);
        }
        other.retain(|a| a != &current);
        Ok(PreviewFollow {
            owner,
            current,
            other,
        })
    }
    pub async fn open_preview(
        &self,
        key: Session,
        address: std::net::SocketAddr,
    ) -> Result<CardId, Error> {
        let owner = self.call(|tx| Command::Listeners(key, tx)).await?;
        let verified = PreviewPage::verify(owner, address).await?;
        self.call(|tx| Command::OpenPreview(key, verified, tx))
            .await
    }
    /// An empty folder for something new, called by the first words about it.
    pub async fn new_folder(&self, words: &str) -> Result<PathBuf, Error> {
        let name = made::called(words);
        let homes = self.homes.clone();
        let folder = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&homes)?;
            for n in 1..1000 {
                let folder = match n {
                    1 => homes.join(&name),
                    n => homes.join(format!("{name}-{n}")),
                };
                match std::fs::create_dir(&folder) {
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    done => return done.map(|()| folder),
                }
            }
            Err::<PathBuf, std::io::Error>(std::io::ErrorKind::AlreadyExists.into())
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)?;
        if let Ok(mut fresh) = self.fresh.lock() {
            fresh.insert(folder.clone());
        }
        Ok(folder)
    }
    /// Whether this folder was made for the next one that starts in it.
    fn is_fresh(&self, folder: &std::path::Path) -> bool {
        self.fresh.lock().is_ok_and(|all| all.contains(folder))
    }
    /// How one would begin there: in a copy, in the folder itself, or as it
    /// does by itself where nobody chose.
    pub async fn begins(
        &self,
        provider: agent::Provider,
        folder: PathBuf,
        place: Option<Place>,
    ) -> Begins {
        let place = match place {
            Some(place) => place,
            None => place_in(folder.clone()).await,
        };
        let made = self.is_fresh(&folder);
        let copies = place == Place::OwnCopy && self.product.makes_copies();
        zephium_product::outside::begins(provider, folder, made, copies).await
    }
    /// Shows the page it made in `file` from the folder it works in. None if
    /// that is no page to look at as it lies there.
    pub async fn open_made(&self, key: Session, file: PathBuf) -> Result<Option<CardId>, Error> {
        let folder = self.product.workplace(key).await?;
        let looked = tokio::task::spawn_blocking(move || {
            let root = folder.canonicalize().ok()?;
            let file = if file.is_absolute() {
                file
            } else {
                root.join(file)
            };
            Some((made::whole(&root, &file)?, root))
        });
        let Some((file, root)) = looked.await.map_err(|_| Error::Unavailable)? else {
            return Ok(None);
        };
        let mut shown = self.made.lock().await;
        let url = match shown.get(&key.run).filter(|m| m.root() == root) {
            Some(made) => made.address(&file),
            None => {
                let made = made::Made::start(root).await;
                let made = made.map_err(|_| Error::Unavailable)?;
                let url = made.address(&file);
                shown.insert(key.run, made);
                url
            }
        };
        drop(shown);
        let url = url.ok_or(Error::Invalid)?;
        let title = file.file_name().unwrap_or_default().to_string_lossy();
        let title = title.into_owned();
        self.call(|tx| Command::OpenMade(key, url, title, tx))
            .await
            .map(Some)
    }
    /// What these pages say to anyone, without the person's session. A page
    /// that is not here goes along with its name alone.
    pub async fn page_words(&self, scope: Scope, cards: Vec<CardId>) -> HashMap<CardId, Arc<str>> {
        use zephium_product::{CardKind, Query, View};
        let mut reads = JoinSet::new();
        for card in cards.into_iter().take(16) {
            let (product, guests) = (self.product.clone(), self.guests.clone());
            reads.spawn(async move {
                let Ok(View::Card(Some(found))) = product.read(scope, Query::Card(card)).await
                else {
                    return None;
                };
                let CardKind::Page(page) = found.kind else {
                    return None;
                };
                let Ok(View::Page { url, title, .. }) =
                    product.read(scope, Query::Page(page)).await
                else {
                    return None;
                };
                Some((card, guests.plain(scope, &url, &title).await?.into()))
            });
        }
        let mut words = HashMap::new();
        while let Some(read) = reads.join_next().await {
            words.extend(read.ok().flatten());
        }
        words
    }
    /// What a page on their screen says, for the one press that lets an agent
    /// read it. None once it is on another site than the press named.
    pub async fn shown_words(&self, scope: Scope, card: CardId, site: &str) -> Option<Arc<str>> {
        Some(self.guests.on_screen(scope, card, site).await?.into())
    }
    pub async fn feed(&self, key: Session) -> Result<Feed, Error> {
        self.call(|tx| Command::Feed(key, tx)).await
    }
    pub async fn message(
        &self,
        key: Session,
        message: Message,
    ) -> Result<agent::SendDisposition, Error> {
        self.call(|tx| Command::Message(key, Box::new(message), tx))
            .await
    }
    /// Takes back the last message that still waits. False once all were sent.
    pub async fn take_back(&self, key: Session) -> Result<bool, Error> {
        self.call(|tx| Command::TakeBack(key, tx)).await
    }
    /// The launch of a new session that goes on from the talk of this one:
    /// all of it, or as it was before the message that began `before`.
    pub async fn branch(
        &self,
        key: Session,
        before: Option<agent::TurnId>,
    ) -> Result<agent::Launch, Error> {
        self.call(|tx| Command::Branch(key, before, tx)).await
    }
    /// Has the program sum up the talk to make room.
    pub async fn compact(&self, key: Session) -> Result<(), Error> {
        self.call(|tx| Command::Compact(key, tx)).await
    }
    /// The newest sessions of a folder that were started in a terminal.
    pub async fn in_terminal(&self, folder: std::path::PathBuf) -> Vec<agent::FoundSession> {
        self.discovery.newest(folder).await
    }
    /// Goes on here with one of them, saying nothing yet.
    pub async fn take_up(
        &self,
        scope: Scope,
        found: agent::FoundSession,
    ) -> Result<Session, Error> {
        // Two writing one talk would ruin it.
        if found.running_elsewhere {
            return Err(Error::Conflict);
        }
        if !found.folder_exists {
            return Err(Error::Missing);
        }
        let spec = agent::StartSpec {
            id: agent::SessionId(u128::from_be_bytes(ResourceId::generate().bytes()).into()),
            provider: found.provider,
            folder: found.folder,
            launch: agent::Launch::Continue(found.native),
            model: None,
            effort: None,
            mode: agent::ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            place: agent::Place::Folder,
            copy_of: None,
            attachments_dir: Default::default(),
            #[cfg(target_os = "macos")]
            group_record: None,
        };
        let key = self
            .converse(Launch {
                scope,
                spec,
                words: String::new(),
                selected: vec![],
                share_library: false,
                access: None,
                or_there: false,
                chosen: false,
            })
            .await?;
        let title = zephium_core::work::context::truncate(&found.title, 128).0;
        // It is taken up either way; the name can be given again.
        let _ = self.rename(key, title).await;
        Ok(key)
    }
    /// The files of a turn are as they were before it. Kept with the talk.
    pub async fn took_back(
        &self,
        key: Session,
        turn: agent::TurnId,
        files: Vec<String>,
    ) -> Result<(), Error> {
        self.call(|tx| Command::TookBack(key, turn, files, tx))
            .await
    }
    pub async fn act(&self, key: Session, action: Action) -> Result<(), Error> {
        self.call(|tx| Command::Act(key, action, tx)).await
    }
    /// The person chose this file via the host. Never resolve a path from tool output.
    pub async fn publish(
        &self,
        key: Session,
        name: String,
        bytes: Vec<u8>,
        preview: bool,
    ) -> Result<ResultItem, Error> {
        if bytes.len() > 16 << 20 {
            return Err(Error::Capacity);
        }
        self.call(|tx| Command::Publish(key, name, bytes, preview, tx))
            .await
    }
    /// Only program choices made by the person enter this profile's registry.
    pub async fn register(&self, program: agent::AcpProgram) -> Result<(), Error> {
        let registration = self.discovery.register(program).await?;
        self.call(|tx| Command::Register(registration, tx)).await
    }
    pub async fn converse(&self, launch: Launch) -> Result<Session, Error> {
        self.converse_with(launch, vec![]).await
    }
    pub async fn converse_with(
        &self,
        launch: Launch,
        attachments: Vec<Attachment>,
    ) -> Result<Session, Error> {
        self.converse_reviewed(launch, attachments, None).await
    }
    pub async fn converse_reviewed(
        &self,
        launch: Launch,
        attachments: Vec<Attachment>,
        review: Option<Review>,
    ) -> Result<Session, Error> {
        let initial = Message {
            attachments,
            review,
            or_there: launch.or_there,
            chosen: launch.chosen,
            made: self.is_fresh(&launch.spec.folder),
            ..Default::default()
        };
        let folder = launch.spec.folder.clone();
        let begun = self
            .call(|tx| Command::Launch(Some(Box::new(initial)), Box::new(launch), tx))
            .await?;
        // The next one there finds something of this one.
        if let Ok(mut fresh) = self.fresh.lock() {
            fresh.remove(&folder);
        }
        Ok(begun)
    }
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.control.grant_changes()
    }
    pub fn enabled(&self) -> bool {
        self.listener.enabled()
    }
    pub fn failed(&self) -> bool {
        self.listener.failed()
    }
    /// Whether another program can reach it now.
    pub fn listening(&self) -> bool {
        self.listener.listening()
    }
    pub async fn enable(&self, on: bool) -> Result<(), Error> {
        self.listener.enable(on).await
    }
    pub async fn grants(&self) -> Result<Vec<Granted>, Error> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(Command::Grants(tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)
    }
    /// Lets a connected program work, or only look, from now on.
    pub async fn let_work(&self, grant: &Granted, work: bool) -> Result<(), Error> {
        self.listener.let_work(grant, work).await
    }
    pub async fn cut(&self, grant: &Granted) -> Result<(), Error> {
        // Invalidate calls immediately, even when the session driver is busy.
        self.listener.cut(grant).await?;
        if grant.label.is_some() {
            return Ok(());
        }
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(Command::Cut(grant.client.clone(), grant.space, tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    pub(super) async fn assigned(
        &self,
        job: zephium_product::Dispatch,
        given: zephium_product::outside::Message,
    ) -> Result<Session, Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Assigned(Box::new((job, given)), send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    pub(super) async fn reclaim(&self, run: ResourceId) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Reclaim(run, send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    /// The person picks the folder. Speech can name an installed built-in
    /// agent but cannot specify an executable, switch modes or grant access.
    async fn named(name: String) -> Result<agent::Provider, Error> {
        tokio::task::spawn_blocking(move || {
            let name = name.to_ascii_lowercase();
            let kind = name.strip_suffix(" code").unwrap_or(&name);
            agent::installed(&Default::default()).into_iter().find(|p| {
                !matches!(p, agent::Provider::Acp { .. })
                    && serde_json::to_value(p)
                        .ok()
                        .and_then(|v| v.get("kind").map(|k| k == kind))
                        == Some(true)
            })
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unavailable)
    }
    pub async fn coding_doer(
        name: String,
        folder: std::path::PathBuf,
    ) -> Result<zephium_core::product::Doer, Error> {
        zephium_product::outside::coding(&Self::named(name).await?, folder)
    }
    pub async fn start_named(
        &self,
        scope: Scope,
        name: String,
        words: String,
        folder: std::path::PathBuf,
    ) -> Result<ResourceId, Error> {
        let provider = Self::named(name).await?;
        let place = place_in(folder.clone()).await;
        let spec = agent::StartSpec {
            id: agent::SessionId(u128::from_be_bytes(ResourceId::generate().bytes()).into()),
            provider,
            folder,
            launch: agent::Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: agent::ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            place,
            copy_of: None,
            attachments_dir: Default::default(),
            #[cfg(target_os = "macos")]
            group_record: None,
        };
        self.converse(Launch {
            scope,
            spec,
            words,
            selected: vec![],
            share_library: false,
            access: None,
            or_there: true,
            chosen: false,
        })
        .await
        .map(|s| s.run)
    }
    pub async fn launch(&self, launch: Launch) -> Result<Session, Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Launch(None, Box::new(launch), send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn stop(&self, session: Session) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Stop(session, send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
}

struct Choice {
    native: Option<agent::Answer>,
    allow: bool,
    change: bool,
    receipt: oneshot::Sender<bool>,
}
pub struct Permission {
    request: Option<agent::Request>,
    /// The name a connecting program gave itself.
    pub who: Option<String>,
    pub scope: Scope,
    pub run: ResourceId,
    pub detail: String,
    pub can_allow: bool,
    reply: Option<oneshot::Sender<Choice>>,
}
impl Permission {
    pub fn request(&self) -> Option<&agent::Request> {
        self.request.as_ref()
    }
    /// Called only by the person's sheet. A receipt means submitted. Wait for
    /// RequestSettled before presenting an approval as delivered.
    pub fn respond(&mut self, answer: agent::Answer) -> Option<oneshot::Receiver<bool>> {
        let request = self.request.as_ref()?;
        if !request.accepts(&answer) {
            return None;
        }
        let (receipt, rx) = oneshot::channel();
        self.reply
            .take()?
            .send(Choice {
                native: Some(answer),
                allow: false,
                change: false,
                receipt,
            })
            .ok()?;
        Some(rx)
    }
    pub fn pending(&self) -> bool {
        self.reply.as_ref().is_some_and(|tx| !tx.is_closed())
    }
    pub fn answer(&mut self, allow: bool) -> Option<oneshot::Receiver<bool>> {
        self.choose(allow, false)
    }
    pub fn choose(&mut self, allow: bool, change: bool) -> Option<oneshot::Receiver<bool>> {
        let (receipt, rx) = oneshot::channel();
        let _ = self.reply.take()?.send(Choice {
            native: None,
            allow: allow && self.can_allow,
            change: change && self.who.is_some(),
            receipt,
        });
        Some(rx)
    }
}

/// How long a coding agent waits for the person, who may be asleep or out.
/// Whether it may still be answered is looked at again when they do.
const ASKED: Duration = Duration::from_secs(24 * 60 * 60);

fn reviewable(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= 1024
        && !text.chars().any(|c| {
            (c.is_control() && c != '\n')
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        && !text.contains("zph1_")
        && !agent::contains_recognized_secret(text)
}

fn review(request: &agent::Request) -> Option<agent::Request> {
    let mut request = request.clone();
    let text = serde_json::to_string(&request).ok()?;
    if text.len() > agent::bounds::TEXT
        || text.contains("…(trimmed)")
        || text.contains("zph1_")
        || agent::contains_recognized_secret(&text)
        || text
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    match &request.kind {
        agent::RequestKind::Command { command, .. } if command.trim().is_empty() => return None,
        agent::RequestKind::Edit { files, diff, .. }
            if files.is_empty() || diff.as_ref().is_none_or(String::is_empty) =>
        {
            return None
        }
        agent::RequestKind::Tool { name, .. } if name.is_empty() => return None,
        // A URL or a form requires its own presentation and validation.
        agent::RequestKind::Elicitation { .. } => return None,
        _ => {}
    }
    request
        .options
        .retain(|o| o.kind != agent::OptionKind::AllowAlways);
    Some(request)
}

fn describe(request: &agent::Request) -> (String, Option<String>) {
    use agent::RequestKind::*;
    let unsupported = || ("This request cannot be reviewed safely here.".into(), None);
    let detail = match &request.kind {
        Command {
            command,
            cwd,
            reason,
            ..
        } if !command.is_empty() => format!(
            "Run in {cwd}\n{command}\n{}",
            reason.as_deref().unwrap_or_default()
        ),
        Tool { name, title, input } if !name.is_empty() => format!("Use {name}\n{title}\n{input}"),
        Edit {
            files,
            diff: Some(diff),
            reason,
        } if !files.is_empty() && !diff.is_empty() => format!(
            "Edit {}\n{diff}\n{}",
            files.join(", "),
            reason.as_deref().unwrap_or_default()
        ),
        Permission { summary } => summary.clone(),
        Plan { markdown } => markdown.clone(),
        Question { questions } => questions
            .iter()
            .map(|q| q.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return unsupported(),
    };
    if !reviewable(&detail) {
        return unsupported();
    }
    let mut candidates = request
        .options
        .iter()
        .filter(|o| o.kind == agent::OptionKind::AllowOnce);
    let once = candidates
        .next()
        .filter(|_| candidates.next().is_none())
        .filter(|o| {
            !o.native.is_empty()
                && request
                    .options
                    .iter()
                    .filter(|v| v.native == o.native)
                    .count()
                    == 1
        })
        .map(|o| o.native.clone());
    (detail, once)
}

pub(super) struct Owner {
    pub outside: Outside,
    server: JoinHandle<()>,
    sessions: JoinHandle<bool>,
    workflows: JoinHandle<()>,
}
impl Owner {
    pub fn start(
        profile: &Profile,
        engine: Arc<WebviewEngine>,
        visible: runs::Presentation,
        events: async_channel::Sender<Event>,
    ) -> Self {
        let partition = profile.partition;
        let product = profile.product();
        let jobs = profile.jobs.clone();
        let guests = runs::Guests::new(profile.runs.clone(), visible.clone(), jobs.clone());
        let (control, mut requests) = product.control();
        let control = control.with_web(guests.clone());
        let (listener, server) =
            listener::Local::mount(profile, control.clone(), visible.clone(), events.clone());
        let _ = guests.on_site.set(Box::new({
            let listener = Arc::downgrade(&listener);
            move |client, site| {
                if let Some(listener) = listener.upgrade() {
                    listener.site_allowed(client, site)
                }
            }
        }));
        let homes = std::env::home_dir().filter(|_| !profile.dir.temporary);
        let homes = match homes {
            Some(home) => home.join("Zephium"),
            None => profile.dir.path.join("New folders"),
        };
        let homes = homes.into();
        let (commands, rx) = mpsc::channel(16);
        let driver = product.sessions();
        let discovery = driver.library();
        let copies = driver.copy_events();
        let sessions = tokio::spawn(pump(
            driver,
            control.clone(),
            listener.clone(),
            visible.clone(),
            rx,
            events.clone(),
            jobs.stopping.subscribe(),
        ));
        let owner_product = product.clone();
        let mut stop = jobs.stopping.subscribe();
        let workflows = tokio::spawn(async move {
            loop {
                let request = tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    Some(request) = requests.recv() => request,
                };
                let expected = request.workflow().clone();
                let (product, jobs, engine) = (product.clone(), jobs.clone(), engine.clone());
                let (events, visible) = (&events, &visible);
                let result = request
                    .drive(|scope, _, cancel| async move {
                        let flows = workflows::Workflows::new(
                            partition, product, jobs, engine, scope, None,
                        )?;
                        drive(
                            scope,
                            flows.run_reviewed(expected)?,
                            cancel,
                            events,
                            visible,
                        )
                        .await;
                        Ok::<_, workflows::Error>(())
                    })
                    .await;
                if matches!(result, Ok(Err(_))) {
                    eprintln!("Workspace workflow could not start");
                }
            }
        });
        Self {
            outside: Outside {
                copies,
                product: owner_product,
                discovery,
                control,
                commands,
                listener,
                guests,
                homes,
                fresh: Default::default(),
                made: Default::default(),
            },
            server,
            sessions,
            workflows,
        }
    }
    pub async fn join(self) -> bool {
        self.outside.control.close().await;
        let (sessions, flows, server) = tokio::join!(self.sessions, self.workflows, self.server);
        matches!(sessions, Ok(true)) && flows.is_ok() && server.is_ok()
    }
}

async fn drive(
    scope: Scope,
    mut run: workflows::Run,
    mut cancel: watch::Receiver<bool>,
    events: &async_channel::Sender<Event>,
    visible: &runs::Presentation,
) {
    use workflows::{Decision, Progress};
    loop {
        let progress = tokio::select! {
            biased;
            _ = cancel.changed() => break,
            progress = run.events.recv() => progress,
        };
        let Some(progress) = progress else { return };
        let Progress::Waiting(pause) = progress else {
            continue;
        };
        let Step::Action { at, description } = &pause.step else {
            let _ = pause.reply.send(Decision::Cancel);
            continue;
        };
        let detail = format!(
            "Workflow action on {}\n{}\n{}",
            at.url, at.quote, description
        );
        if !reviewable(&detail) || !visible.active_scope(scope) {
            let _ = pause.reply.send(Decision::Cancel);
            continue;
        }
        let (reply, recv) = oneshot::channel();
        emit(
            events,
            Event::Outside(Permission {
                request: None,
                scope,
                run: pause.run,
                detail,
                who: None,
                can_allow: true,
                reply: Some(reply),
            }),
        );
        let mut answer = pause.reply;
        let choice = tokio::select! {
            biased;
            _ = cancel.changed() => break,
            _ = answer.closed() => None,
            v = tokio::time::timeout(Duration::from_secs(90),recv) => v.ok().and_then(Result::ok),
        };
        let allow = choice.as_ref().is_some_and(|c| c.allow) && visible.active_scope(scope);
        let sent = answer
            .send(if allow {
                Decision::AllowOnce
            } else {
                Decision::Cancel
            })
            .is_ok();
        if let Some(c) = choice {
            let _ = c.receipt.send(sent && allow == c.allow);
        }
    }
    run.stop();
    while run.events.recv().await.is_some() {}
}

enum Input {
    Stopped(Session),
    Command(Command),
    Reply(tokio::task::Id, (Option<Choice>, Option<String>)),
    Close,
}

async fn pump(
    mut sessions: Sessions,
    control: WorkspaceControl,
    listener: Arc<listener::Local>,
    visible: runs::Presentation,
    mut commands: mpsc::Receiver<Command>,
    events: async_channel::Sender<Event>,
    mut stop: watch::Receiver<bool>,
) -> bool {
    let mut replies = JoinSet::new();
    let mut pending = Vec::<(Session, agent::RequestId, tokio::task::AbortHandle)>::new();
    let mut clean = true;
    let mut stops = control.stops();
    loop {
        let input = async {
            tokio::select! {
                _ = stop.changed() => Input::Close,
                Ok(session) = stops.recv() => Input::Stopped(session),
                cmd = commands.recv() => cmd.map_or(Input::Close,Input::Command),
                Some(Ok((id,answer))) = replies.join_next_with_id(), if !replies.is_empty() => Input::Reply(id,answer),
            }
        };
        match sessions.next_or(input).await {
            Err(_) => {
                clean = false;
                break;
            }
            Ok(Err(Input::Close)) => break,
            Ok(Err(Input::Stopped(key))) => {
                let _ = sessions.stop(key).await;
                pending.retain(|(s, _, task)| {
                    if *s == key {
                        task.abort();
                    }
                    *s != key
                });
            }
            Ok(Err(Input::Command(Command::Copy(request)))) => {
                request.handle(&sessions, &visible).await
            }
            Ok(Err(Input::Command(Command::Busy(folder, tx)))) => {
                let _ = tx.send(sessions.busy(folder).await);
            }
            Ok(Err(Input::Command(Command::Wait(args, tx)))) => {
                let (after, scope, provider, place, words) = *args;
                if visible.active_scope(scope) && !tx.is_closed() {
                    let _ = tx.send(
                        sessions
                            .start_after(after, scope, provider, place, words)
                            .await,
                    );
                } else {
                    let _ = tx.send(Err(Error::Invalid));
                }
            }
            Ok(Err(Input::Command(Command::CancelWait(key, tx)))) => {
                let _ = tx.send(sessions.cancel_waiting(key).await);
            }
            Ok(Err(Input::Command(Command::Grants(tx)))) => {
                if let Ok(grants) = control.grants() {
                    let list = sessions
                        .connected()
                        .into_iter()
                        .filter_map(|(session, client, pages)| {
                            let grant = grants
                                .iter()
                                .find(|g| g.client == client && g.space == session.scope.space)?;
                            Some(Granted {
                                id: session.run,
                                space: session.scope.space,
                                label: None,
                                client,
                                pages,
                                change: grant.change,
                                workflows: grant.workflows.clone(),
                                sites: grant.sites.clone(),
                            })
                        })
                        .chain(listener.grants())
                        .collect();
                    let _ = tx.send(list);
                }
            }
            Ok(Err(Input::Command(Command::Cut(client, space, reply)))) => {
                let _ = reply.send(sessions.cut(&client, space));
            }
            Ok(Err(Input::Command(Command::Assigned(job, tx)))) => {
                let (job, given) = *job;
                sessions.own_setups(listener.own_setups());
                if let Err(Ok(key)) = tx.send(sessions.assigned(job, given).await) {
                    let _ = sessions.stop(key).await;
                }
            }
            Ok(Err(Input::Command(Command::Reclaim(run, tx)))) => {
                let _ = tx.send(sessions.stop_run(run).await);
                pending.retain(|(s, _, task)| {
                    if s.run == run {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
            }
            Ok(Err(Input::Command(Command::Terminal(key, keep, tx)))) => {
                let _ = tx.send(if visible.active_scope(key.scope) {
                    sessions.terminal(key, keep)
                } else {
                    Err(Error::Invalid)
                });
            }
            Ok(Err(Input::Command(Command::OpenPreview(key, page, tx)))) => {
                let result = if visible.active_scope(key.scope) {
                    sessions.open_preview(key, page).await
                } else {
                    Err(Error::Invalid)
                };
                let _ = tx.send(result);
            }
            Ok(Err(Input::Command(Command::OpenMade(key, url, title, tx)))) => {
                let _ = tx.send(sessions.open_made(key, url, title).await);
            }
            Ok(Err(Input::Command(Command::Listeners(key, tx)))) => {
                let _ = tx.send(sessions.listeners(key));
            }
            Ok(Err(Input::Command(Command::Register(program, tx)))) => {
                let _ = tx.send(sessions.register(program));
            }
            Ok(Err(Input::Command(Command::Feed(key, tx)))) => {
                let _ = tx.send(sessions.feed(key));
            }
            Ok(Err(Input::Command(Command::Message(key, message, tx)))) => {
                let result = if visible.active_scope(key.scope) {
                    sessions.message(key, *message).await
                } else {
                    Err(Error::Invalid)
                };
                let _ = tx.send(result);
            }
            Ok(Err(Input::Command(Command::Act(key, action, tx)))) => {
                let result = match action {
                    Action::Pause => sessions.pause(key),
                    _ if !visible.active_scope(key.scope) => Err(Error::Invalid),
                    Action::Configure(change) => sessions.configure(key, change).await,
                    Action::Finish => sessions.finish(key).await,
                };
                let _ = tx.send(result);
            }
            Ok(Err(Input::Command(Command::TakeBack(key, tx)))) => {
                let _ = tx.send(sessions.take_back(key).await);
            }
            Ok(Err(Input::Command(Command::Branch(key, before, tx)))) => {
                let _ = tx.send(sessions.branch(key, before).await);
            }
            Ok(Err(Input::Command(Command::Compact(key, tx)))) => {
                let _ = tx.send(sessions.compact(key));
            }
            Ok(Err(Input::Command(Command::TookBack(key, turn, files, tx)))) => {
                let _ = tx.send(sessions.took_back(key, turn, files).await);
            }
            Ok(Err(Input::Command(Command::Publish(key, name, bytes, preview, tx)))) => {
                let result = if visible.active_scope(key.scope) {
                    sessions.publish(key, name, bytes, preview).await
                } else {
                    Err(Error::Invalid)
                };
                let _ = tx.send(result);
            }
            Ok(Err(Input::Command(Command::Launch(initial, launch, tx)))) => {
                let Launch {
                    scope,
                    spec,
                    words,
                    selected,
                    share_library,
                    access,
                    or_there: _,
                    chosen: _,
                } = *launch;
                sessions.own_setups(listener.own_setups());
                // What goes on is spoken to as before, also with what was pointed at.
                let begins = !matches!(spec.launch, agent::Launch::Continue(_));
                let quotes = begins && selected.iter().any(|s| s.quote.is_some());
                if !visible.active_scope(scope) || quotes {
                    let _ = tx.send(Err(Error::Invalid));
                    continue;
                }
                // One the person started here is given its workspace, to do
                // there what any program they connected may.
                let own = access.is_none() && initial.is_some() && listener.session_tools();
                let mode = spec.mode.0.as_str();
                let own = own.then(|| Access {
                    change: !matches!(mode, "read_only" | "plan"),
                    pages: false,
                    workflows: vec![],
                });
                let needed = own.is_none();
                let access = access.or(own);
                let access = if let Some(a) = access {
                    match listener.issuer() {
                        Some(issuer) => Some(Connection {
                            control: control.clone(),
                            issuer,
                            change: a.change,
                            pages: a.pages,
                            workflows: a.workflows,
                            needed,
                        }),
                        None if needed => {
                            let _ = tx.send(Err(Error::Unavailable));
                            continue;
                        }
                        None => None,
                    }
                } else {
                    None
                };
                let result = if let Some(initial) = initial {
                    sessions
                        .converse(
                            scope,
                            spec,
                            Message {
                                words,
                                selected,
                                ..*initial
                            },
                            share_library,
                            access,
                        )
                        .await
                } else {
                    sessions
                        .launch(scope, spec, words, selected, share_library, access)
                        .await
                };
                if let Err(Ok(key)) = tx.send(result) {
                    let _ = sessions.stop(key).await;
                }
            }
            Ok(Err(Input::Command(Command::Stop(key, tx)))) => {
                let _ = tx.send(sessions.stop(key).await);
                pending.retain(|(s, _, task)| {
                    if *s == key {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
            }
            Ok(Err(Input::Reply(id, (choice, once)))) => {
                if let Some(index) = pending.iter().position(|(_, _, task)| task.id() == id) {
                    let (key, request, _) = pending.swap_remove(index);
                    let proposed = choice.as_ref().and_then(|c| {
                        c.native.clone().or_else(|| {
                            if c.allow {
                                once.map(agent::Answer::Option)
                            } else {
                                Some(agent::Answer::Cancel)
                            }
                        })
                    });
                    let valid = !*stop.borrow()
                        && proposed.is_some()
                        && sessions.can_approve(key).await
                        && visible.active_scope(key.scope);
                    let answer = if valid {
                        proposed.unwrap_or(agent::Answer::Cancel)
                    } else {
                        agent::Answer::Cancel
                    };
                    let sent = sessions.answer(key, &request, answer).is_ok();
                    if let Some(c) = choice {
                        let _ = c.receipt.send(sent && valid);
                    }
                    if !sent {
                        let _ = sessions.stop(key).await;
                    }
                }
            }
            Ok(Ok((key, event))) => {
                pending.retain(|(s, r, task)| {
                    if !sessions.pending(*s, r) {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
                if let SessionEvent::RequestOpened(request) = event {
                    if pending.len() >= 16 || !visible.active_scope(key.scope) {
                        let _ = sessions.answer(key, &request.id, agent::Answer::Cancel);
                        continue;
                    }
                    let reviewed = review(&request);
                    let (detail, once) = reviewed.as_ref().map(describe).unwrap_or_else(|| {
                        ("This request cannot be reviewed safely here.".into(), None)
                    });
                    let (reply, recv) = oneshot::channel();
                    emit(
                        &events,
                        Event::Outside(Permission {
                            request: reviewed,
                            scope: key.scope,
                            run: key.run,
                            detail,
                            who: None,
                            can_allow: once.is_some(),
                            reply: Some(reply),
                        }),
                    );
                    let task = replies.spawn(async move {
                        (
                            tokio::time::timeout(ASKED, recv)
                                .await
                                .ok()
                                .and_then(Result::ok),
                            once,
                        )
                    });
                    pending.push((key, request.id, task));
                }
            }
        }
    }
    replies.shutdown().await;
    sessions.shutdown().await.is_ok() && clean
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_will_not_switch_to_an_existing_sibling_or_guess_between_ports() {
        let addr = |p| std::net::SocketAddr::from(([127, 0, 0, 1], p));
        let mut current = addr(3000);
        let mut others = vec![addr(5000)];
        let mut update = |ports: &[u16]| {
            track_port(
                &mut current,
                &mut others,
                ports.iter().copied().map(addr).collect(),
            )
        };
        assert_eq!(update(&[5000]), PreviewState::Waiting);
        assert!(matches!(
            update(&[5000, 3001, 3002]),
            PreviewState::Choose(_)
        ));
        assert_eq!(update(&[5000, 3002]), PreviewState::Serving(addr(3002)));
    }

    #[test]
    fn only_the_offered_session_rule_can_be_selected() {
        let request = agent::Request {
            id: agent::RequestId("1".into()),
            item: None,
            kind: agent::RequestKind::Permission {
                summary: "Read the selected file".into(),
            },
            options: vec![
                agent::RequestOption {
                    native: "session".into(),
                    label: "Until this session ends".into(),
                    kind: agent::OptionKind::AllowSession,
                },
                agent::RequestOption {
                    native: "always".into(),
                    label: "Always".into(),
                    kind: agent::OptionKind::AllowAlways,
                },
            ],
        };
        let shown = review(&request).unwrap();
        assert!(shown.accepts(&agent::Answer::Option("session".into())));
        assert!(!shown.accepts(&agent::Answer::Option("always".into())));
        assert!(describe(&shown).1.is_none());
    }
    #[test]
    fn permission_requires_a_unique_once_option_and_reviewable_input() {
        let mut request = agent::Request {
            id: agent::RequestId("1".into()),
            item: None,
            kind: agent::RequestKind::Permission {
                summary: "Read the selected file".into(),
            },
            options: vec![agent::RequestOption {
                native: "yes".into(),
                label: "Allow".into(),
                kind: agent::OptionKind::AllowAlways,
            }],
        };
        assert_eq!(describe(&request).1, None);
        request.options[0].kind = agent::OptionKind::AllowOnce;
        assert_eq!(describe(&request).1.as_deref(), Some("yes"));
        request.options.push(request.options[0].clone());
        assert_eq!(describe(&request).1, None);
        request.options[1].native = "another".into();
        assert_eq!(describe(&request).1, None);
        request.options.pop();
        request.kind = agent::RequestKind::Permission {
            summary: "Allow\u{202e}hidden".into(),
        };
        assert_eq!(describe(&request).1, None);
    }
}
