use super::*;

pub(super) struct Delivery {
    pub saved: bool,
    pub input: TurnInput,
    pub leases: Vec<agent::StagedAttachment>,
}

/// Only obtainable for a socket that belongs to a running agent.
pub struct PreviewPage {
    verified: std::time::Instant,
    owner: agent::Listeners,
    address: std::net::SocketAddr,
}
impl PreviewPage {
    pub async fn verify(
        owner: agent::Listeners,
        address: std::net::SocketAddr,
    ) -> Result<Self, Error> {
        if !address.ip().is_loopback()
            || !owner
                .addresses()
                .await
                .map_err(|_| Error::Unavailable)?
                .contains(&address)
        {
            return Err(Error::Conflict);
        }
        Ok(Self {
            verified: std::time::Instant::now(),
            owner,
            address,
        })
    }
}
use agent::changes::repository::{Refusal, Repository, Undo};
enum Snapshot {
    Selected(agent::changes::Checkpoint),
    Folder(Repository),
}
pub struct Review {
    pub(super) folder: PathBuf,
    pub(super) key: Option<Session>,
    checkpoint: Snapshot,
    pub(super) reported: agent::changes::repository::Reports,
    result: oneshot::Sender<Result<TurnChanges, Error>>,
}
pub struct TurnChanges {
    pub turn: agent::TurnId,
    pub files: Vec<agent::changes::Change>,
    pub repository: Option<Result<Undo, Refusal>>,
}

impl Review {
    /// Capture selected files before sending the next message. Keep the receiver
    /// with the turn inspector. Dropping it releases the snapshots at turn end.
    pub async fn prepare(
        key: Session,
        folder: PathBuf,
        files: Vec<PathBuf>,
    ) -> Result<(Self, oneshot::Receiver<Result<TurnChanges, Error>>), Error> {
        let (folder, checkpoint) = tokio::task::spawn_blocking(move || {
            let folder = admission::folder(&folder).map_err(|_| Error::Invalid)?;
            let checkpoint =
                agent::changes::Checkpoint::capture(&folder, files).map_err(|_| Error::Invalid)?;
            Ok::<_, Error>((folder, checkpoint))
        })
        .await
        .map_err(|_| Error::Unavailable)??;
        let (result, rx) = oneshot::channel();
        Ok((
            Self {
                key: Some(key),
                folder,
                checkpoint: Snapshot::Selected(checkpoint),
                reported: Default::default(),
                result,
            },
            rx,
        ))
    }
    /// Use None for the first message of a new conversation.
    pub async fn repository(
        key: Option<Session>,
        folder: PathBuf,
    ) -> Result<(Self, oneshot::Receiver<Result<TurnChanges, Error>>), Refusal> {
        let (folder, snapshot) = tokio::task::spawn_blocking(move || {
            let folder = admission::folder(&folder).map_err(|_| Refusal::Unsupported)?;
            let capture = Repository::capture(&folder)?;
            Ok::<_, Refusal>((folder, capture))
        })
        .await
        .map_err(|_| Refusal::Unsupported)??;
        let (result, rx) = oneshot::channel();
        Ok((
            Self {
                key,
                folder,
                checkpoint: Snapshot::Folder(snapshot),
                reported: Default::default(),
                result,
            },
            rx,
        ))
    }
    pub(super) async fn finish(self, turn: agent::TurnId) {
        if self.result.is_closed() {
            return;
        }
        let result = tokio::task::spawn_blocking(move || {
            let (files, repository) = match self.checkpoint {
                Snapshot::Selected(snapshot) => {
                    (snapshot.finish().map_err(|_| Error::Conflict)?, None)
                }
                Snapshot::Folder(snapshot) => (vec![], Some(snapshot.finish(&self.reported))),
            };
            Ok(TurnChanges {
                turn,
                files,
                repository,
            })
        })
        .await
        .unwrap_or(Err(Error::Unavailable));
        let _ = self.result.send(result);
    }
}

/// From a trusted file picker or a verified workspace picture. The backing
/// file remains open while it is copied into the session's private directory.
pub enum Attachment {
    Picture {
        label: String,
        source: std::fs::File,
    },
    File(PathBuf),
}

pub(super) struct Picture {
    pub label: String,
    pub read: Box<dyn FnOnce() -> Option<Vec<u8>> + Send>,
}
pub(super) struct Prompt {
    pub input: TurnInput,
    pub pictures: Vec<Picture>,
}
pub(super) async fn attach(
    input: &mut TurnInput,
    pictures: Vec<Picture>,
    files: Vec<Attachment>,
    root: PathBuf,
    id: SessionId,
    budget: Arc<tokio::sync::Semaphore>,
) -> Result<Vec<agent::StagedAttachment>, Error> {
    if files.is_empty() && pictures.is_empty() {
        return Ok(vec![]);
    }
    if files.len() + pictures.len() > agent::bounds::ATTACHMENTS {
        return Err(Error::Capacity);
    }
    let (refs, leases) = tokio::task::spawn_blocking(move || {
        let mut refs = vec![];
        let mut leases = vec![];
        for picture in pictures {
            let bytes = (picture.read)().ok_or(Error::Missing)?;
            let (reference, lease) = agent::stage_image(
                &root,
                &id,
                &picture.label,
                &mut std::io::Cursor::new(bytes),
                budget.clone(),
            )
            .map_err(|_| Error::Invalid)?;
            refs.push(reference);
            leases.push(lease);
        }
        for file in files {
            let reference = match file {
                Attachment::Picture { label, mut source } => {
                    if !safe(&label, 4096)
                        || label.chars().any(char::is_control)
                        || !source.metadata().is_ok_and(|m| m.is_file())
                    {
                        return Err(Error::Invalid);
                    }
                    let (reference, lease) =
                        agent::stage_image(&root, &id, &label, &mut source, budget.clone())
                            .map_err(|_| Error::Invalid)?;
                    leases.push(lease);
                    reference
                }
                Attachment::File(path) => {
                    let name = path
                        .file_name()
                        .and_then(|v| v.to_str())
                        .ok_or(Error::Invalid)?;
                    let value = path.to_str().ok_or(Error::Invalid)?;
                    if !path.is_absolute()
                        || !safe(value, 4096)
                        || value.chars().any(char::is_control)
                        || !path.is_file()
                    {
                        return Err(Error::Invalid);
                    }
                    agent::AttachmentRef {
                        kind: agent::AttachmentKind::File,
                        id: value.into(),
                        label: name.into(),
                    }
                }
            };
            refs.push(reference)
        }
        Ok((refs, leases))
    })
    .await
    .map_err(|_| Error::Unavailable)??;
    input.attachments = refs;
    Ok(leases)
}

#[derive(Default)]
pub struct Message {
    pub review: Option<Review>,
    pub words: String,
    pub selected: Vec<Selected>,
    pub attachments: Vec<Attachment>,
    pub queue: bool,
    /// What the steps before it came to. Data, as the cards are.
    pub before: Vec<String>,
    /// Where no copy of the folder can be made, it works in the folder itself
    /// and asks before it changes something there.
    pub or_there: bool,
    /// The person said for this one how much it may do. It is so from the
    /// first word on, and nothing else takes its place.
    pub chosen: bool,
    /// Its folder was made for this start, and nothing was put there.
    pub made: bool,
    /// The files whose last change the person took back since. No agent finds
    /// that out by itself: it goes on with what it wrote.
    pub undone: Vec<String>,
}

pub(super) fn took_back(files: &[String]) -> Option<String> {
    let files: Vec<_> = files.iter().filter(|f| safe(f, 4096)).take(64).collect();
    let named = serde_json::to_string(&files).ok()?;
    (!files.is_empty()).then(|| {
        format!(
            "The person took back your last change of the files named here. They are as they were \
             before it. Read them again before you rely on them: {named}\n"
        )
    })
}

/// Subscribe before reading the current tail. On lag replace the tail from
/// a fresh subscription. Permission replies travel only through the host.
pub struct Feed {
    _visible: Option<Arc<()>>,
    pub state: agent::State,
    pub start: Option<SessionEvent>,
    pub usage: Option<SessionEvent>,
    pub diff: Option<SessionEvent>,
    /// What the program said of itself, as `SessionEvent::Known`.
    pub known: Vec<SessionEvent>,
    pub queued: usize,
    pub items: Vec<agent::Item>,
    pub events: broadcast::Receiver<Arc<SessionEvent>>,
}

impl Live {
    pub(super) fn publish_event(&self, event: &SessionEvent) {
        if self.stream.receiver_count() > 0 {
            let _ = self.stream.send(Arc::new(event.clone()));
        }
    }
}

/// The work of a program that came in by itself.
#[derive(Clone, Debug)]
pub struct Visited {
    pub key: Session,
    pub who: String,
    pub title: String,
    /// Its own words, the last of them last. None where it only came to
    /// look, and never said what for.
    pub told: Vec<String>,
    pub archived: bool,
}

impl ProductService {
    /// The folder a session works in: its own copy, or the one it was given.
    pub async fn workplace(&self, key: Session) -> Result<PathBuf, Error> {
        self.on_worker(move |w| {
            let c = &w.session(key)?.conversation;
            let copy = c.copy.as_ref().map(|c| c.folder.clone());
            match c.place {
                agent::Place::OwnCopy => copy,
                agent::Place::Folder => c.folder.clone(),
            }
            .ok_or(Error::Missing)
        })
        .await
    }

    pub async fn conversations(
        &self,
        scope: Scope,
    ) -> Result<Vec<(Session, agent::Provider, Conversation)>, Error> {
        self.on_worker(move |w| {
            w.snapshot(scope)?;
            Ok(w.records
                .sessions
                .values()
                .filter(|s| {
                    s.session.scope == scope && s.client.is_none() && w.session(s.session).is_ok()
                })
                .map(|s| (s.session, s.provider.clone(), s.conversation.clone()))
                .collect())
        })
        .await
    }

    /// What a coding agent waits for, in one line, wherever it works.
    pub async fn wants(
        &self,
        profile: ProfileId,
        run: ResourceId,
    ) -> Result<Option<String>, Error> {
        self.on_worker(move |w| {
            let record = w.records.sessions.get(&run);
            let own = record.filter(|r| r.session.scope.profile == profile);
            Ok(own.and_then(|r| r.steps.last().cloned()))
        })
        .await
    }

    /// The programs that came in by themselves and what each said it did.
    pub async fn visits(&self, scope: Scope) -> Result<Vec<Visited>, Error> {
        self.on_worker(move |w| {
            w.snapshot(scope)?;
            let here = w.records.sessions.values().filter(|s| {
                s.session.scope == scope && s.client.is_some() && w.session(s.session).is_ok()
            });
            Ok(here
                .filter_map(|s| {
                    Some(Visited {
                        key: s.session,
                        who: s.guest()?.to_owned(),
                        title: s.conversation.title.clone(),
                        told: s.conversation.told.clone(),
                        archived: s.conversation.archived,
                    })
                })
                .collect())
        })
        .await
    }

    pub async fn name_session(&self, key: Session, title: String) -> Result<(), Error> {
        if !safe(&title, 128) || title.contains("://") || title.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        self.on_worker(move |w| {
            w.session(key)?;
            w.records
                .sessions
                .get_mut(&key.run)
                .ok_or(Error::Missing)?
                .conversation
                .title = title;
            Ok(())
        })
        .await
    }
    pub async fn archive_session(&self, key: Session, archived: bool) -> Result<(), Error> {
        self.on_worker(move |w| {
            w.session(key)?;
            w.records
                .sessions
                .get_mut(&key.run)
                .ok_or(Error::Missing)?
                .conversation
                .archived = archived;
            Ok(())
        })
        .await
    }
}

#[derive(Clone)]
pub struct AgentLibrary(AgentHost);
impl AgentLibrary {
    pub async fn discover(&self, query: agent::DiscoverQuery) -> agent::DiscoverPage {
        self.0.discover(query).await
    }
    /// The newest sessions of a folder that were begun outside, of the two
    /// programs whose sessions can be found.
    pub async fn newest(&self, folder: PathBuf) -> Vec<agent::FoundSession> {
        let mut all = vec![];
        for provider in [agent::Provider::Claude, agent::Provider::Codex] {
            let query = agent::DiscoverQuery {
                provider,
                folder: Some(folder.clone()),
                cursor: None,
            };
            all.extend(self.0.discover(query).await.rows);
        }
        all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        all.truncate(agent::bounds::PAGE);
        all
    }
    pub async fn preview(
        &self,
        provider: agent::Provider,
        native: &agent::NativeId,
    ) -> agent::Preview {
        self.0.preview(provider, native).await
    }
    pub async fn register(&self, registration: agent::AcpProgram) -> Result<Registration, Error> {
        if registration.name.is_empty()
            || registration.name.eq_ignore_ascii_case("gemini")
            || registration.name.chars().any(char::is_control)
            || registration.name.len() > 128
            || !registration.program.is_absolute()
            || registration.args.len() > 64
            || registration
                .args
                .iter()
                .any(|a| a.len() > 4096 || a.contains('\0'))
        {
            return Err(Error::Invalid);
        }
        let host = self
            .0
            .for_acp(registration, true)
            .await
            .ok_or(Error::Unavailable)?;
        Ok(Registration { host })
    }
    /// Has a program sign its person in, once they said so. It opens a page
    /// for that itself, or names the one that is to be opened.
    pub async fn sign_in(
        &self,
        provider: agent::Provider,
        page: tokio::sync::oneshot::Sender<String>,
    ) -> Result<(), agent::Failure> {
        self.0.sign_in(provider, page).await
    }
    pub async fn providers(&self, refresh: bool) -> Vec<agent::ProviderStatus> {
        self.0.providers(refresh).await
    }
}
pub struct Registration {
    host: AgentHost,
}
impl Registration {
    pub fn status(&self) -> Option<agent::ProviderStatus> {
        self.host.custom_status()
    }
    pub async fn discover(&self, query: agent::DiscoverQuery) -> agent::DiscoverPage {
        self.host.discover(query).await
    }
}
pub struct TerminalStart {
    folder: PathBuf,
    owner: tokio::sync::watch::Receiver<()>,
}
impl TerminalStart {
    pub async fn open(
        self,
        size: agent::terminal::Size,
    ) -> Result<agent::terminal::Terminal, Error> {
        if self.owner.has_changed().is_err() {
            return Err(Error::Missing);
        }
        agent::terminal::Terminal::open(self.folder, size, self.owner)
            .await
            .map_err(|e| match e {
                agent::Failure::Overloaded => Error::Capacity,
                _ => Error::Unavailable,
            })
    }
}
impl Sessions {
    pub fn terminal(&self, key: Session, keep_after_session: bool) -> Result<TerminalStart, Error> {
        let row = self.live.get(&self.id(key)?).ok_or(Error::Missing)?;
        let owner = if keep_after_session {
            &self.terminals
        } else {
            &row.terminals
        };
        Ok(TerminalStart {
            folder: row.folder.clone(),
            owner: owner.subscribe(),
        })
    }

    pub fn register(&mut self, registration: Registration) -> Result<(), Error> {
        if !self.host.same_runtime(&registration.host) {
            return Err(Error::Invalid);
        }
        let agent::Provider::Acp {
            preset_or_custom: provider,
        } = registration.status().ok_or(Error::Invalid)?.provider
        else {
            return Err(Error::Invalid);
        };
        if self.registered.len() >= 32 && !self.registered.contains_key(&provider) {
            return Err(Error::Capacity);
        }
        self.registered.insert(provider, registration.host);
        Ok(())
    }

    pub fn library(&self) -> AgentLibrary {
        AgentLibrary(self.host.clone())
    }
    pub fn listeners(&self, key: Session) -> Result<agent::Listeners, Error> {
        self.host
            .listeners(&self.id(key)?)
            .ok_or(Error::Unavailable)
    }
    /// A page it made, shown from the folder it works in. Each has a card of
    /// its own, which goes where that folder is now.
    pub async fn open_made(
        &self,
        key: Session,
        url: String,
        title: String,
    ) -> Result<CardId, Error> {
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let base = w.store.current_revision()?;
                let canvas = w.snapshot(key.scope)?.canvas.ok_or(Error::Missing)?;
                let own = canvas
                    .cards
                    .iter()
                    .filter(|c| c.origin == Origin::Agent(key.card));
                for card in own {
                    let CardKind::Page(id) = card.kind else {
                        continue;
                    };
                    let View::Page {
                        url: now, title, ..
                    } = w.read(key.scope, Query::Page(id))?
                    else {
                        continue;
                    };
                    if made_file(&now).is_none_or(|file| Some(file) != made_file(&url)) {
                        continue;
                    }
                    if now != url {
                        let card = card.id;
                        w.apply(key.scope, base, Intent::PageChanged { card, url, title })?;
                    }
                    return Ok(card.id);
                }
                let content = Open::Page { url, title };
                let origin = Origin::Agent(key.card);
                opened(w.apply(key.scope, base, Intent::Open { origin, content })?)
            })
            .await
    }

    pub async fn open_preview(&self, key: Session, page: PreviewPage) -> Result<CardId, Error> {
        if page.verified.elapsed() > Duration::from_secs(2)
            || !self.listeners(key)?.same_process(&page.owner)
        {
            return Err(Error::Conflict);
        }
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let url = format!("http://{}/", page.address);
                let origin = Origin::Agent(key.card);
                let canvas = w.snapshot(key.scope)?.canvas.ok_or(Error::Missing)?;
                // One that went on serves its page where it did before.
                let mut before = None;
                for card in canvas.cards.iter().filter(|c| c.origin == origin) {
                    if let CardKind::Page(id) = card.kind
                        && let View::Page { url: now, .. } = w.read(key.scope, Query::Page(id))?
                        && now == url
                    {
                        before = Some(card.id);
                    }
                }
                let title = format!("Local preview · {}", page.address.port());
                let content = Open::Page { url, title };
                let card = match before {
                    Some(card) => card,
                    None => {
                        let base = w.store.current_revision()?;
                        opened(w.apply(key.scope, base, Intent::Open { origin, content })?)?
                    }
                };
                let changed = w.card(key.scope, card)?.changed;
                w.records
                    .sessions
                    .get_mut(&key.run)
                    .ok_or(Error::Missing)?
                    .page_used(card, changed)?;
                Ok(card)
            })
            .await
    }
    pub fn feed(&self, key: Session) -> Result<Feed, Error> {
        let id = self.id(key)?;
        let live = self.live.get(&id).ok_or(Error::Missing)?;
        let events = live.stream.subscribe();
        Ok(Feed {
            _visible: self.host.observe(&id),
            events,
            state: live.state.clone(),
            start: live.start.clone(),
            usage: live.usage.clone(),
            diff: live.diff.clone(),
            known: live.known.clone(),
            queued: live.queue.len(),
            items: self.host.items(&id, None, agent::bounds::PAGE),
        })
    }
    /// Where nobody edits freely it goes on asking.
    pub(crate) fn allows(&self, key: Session, change: &agent::ConfigChange) -> bool {
        let live = self.id(key).ok().and_then(|id| self.live.get(&id));
        live.is_some_and(|l| {
            !l.guarded
                && (l.place == Place::Folder
                    || matches!(change,agent::ConfigChange::Mode(m) if m.0=="edits"))
        }) || !matches!(change, agent::ConfigChange::Mode(m) if !careful(m))
    }

    /// How a new session begins from the talk of this one: from all of it, or
    /// as it was before the message that began `before`. The files are not
    /// touched by it. One that goes on so in a copy of its own takes the copy
    /// over, once this one has ended.
    pub async fn branch(
        &self,
        key: Session,
        before: Option<agent::TurnId>,
    ) -> Result<agent::Launch, Error> {
        let live = self.id(key).ok().and_then(|id| self.live.get(&id));
        let can = match live.and_then(|live| live.start.as_ref()) {
            Some(SessionEvent::Started { capabilities, .. }) => Some(match before {
                Some(_) => capabilities.rewind,
                None => capabilities.fork,
            }),
            _ => None,
        };
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let record = w.records.sessions.get(&key.run).ok_or(Error::Missing)?;
                // One that no longer runs was one of those that always can.
                let known = !matches!(record.provider, agent::Provider::Acp { .. });
                if !can.unwrap_or(known) {
                    return Err(Error::Invalid);
                }
                let talk = &record.conversation;
                // Two would work over each other in one copy.
                if talk.place == agent::Place::OwnCopy && before.is_none() {
                    return Err(Error::Invalid);
                }
                let native = talk.native.clone().ok_or(Error::Missing)?;
                let Some(before) = before else {
                    return Ok(agent::Launch::Fork(native));
                };
                branch_at(native, &talk.points, &before)
            })
            .await
    }

    /// Asks the program to sum up the talk.
    pub fn compact(&mut self, key: Session) -> Result<(), Error> {
        let id = self.id(key)?;
        let sent = self.host.compact(&id).map_err(|_| Error::Unavailable)?;
        if sent.is_some()
            && let Some(live) = self.live.get_mut(&id)
        {
            live.turns_due += 1;
        }
        Ok(())
    }

    pub async fn configure(
        &mut self,
        key: Session,
        change: agent::ConfigChange,
    ) -> Result<(), Error> {
        let id = self.id(key)?;
        if !self.live.get(&id).is_some_and(|s| s.pending.is_empty()) {
            return Err(Error::Conflict);
        }
        if !self.allows(key, &change) {
            return Err(Error::Invalid);
        }
        let mode = match &change {
            agent::ConfigChange::Mode(mode) => Some(mode.clone()),
            _ => None,
        };
        // Kept before it holds: what it may do is never more after a start
        // than what was said last.
        let less = mode.as_ref().is_some_and(super::careful);
        if let Some(mode) = mode.clone().filter(|_| less) {
            self.keep_way(key, mode).await?;
        }
        self.host
            .configure(&id, change)
            .map_err(|_| Error::Invalid)?;
        if let Some(mode) = mode {
            if !less {
                self.keep_way(key, mode.clone()).await?;
            }
            if let Some(live) = self.live.get_mut(&id) {
                live.mode = mode;
            }
        }
        Ok(())
    }

    async fn keep_way(&self, key: Session, mode: agent::ModeId) -> Result<(), Error> {
        let keep = move |w: &mut crate::Worker| {
            w.session(key)?;
            let record = w.records.sessions.get_mut(&key.run).ok_or(Error::Missing)?;
            record.conversation.way = Some(super::Way::Said(mode));
            Ok(())
        };
        self.product.on_worker(keep).await
    }
    pub async fn message(
        &mut self,
        key: Session,
        message: Message,
    ) -> Result<agent::SendDisposition, Error> {
        let id = self.id(key)?;
        let Message {
            words,
            selected,
            attachments,
            queue,
            review,
            undone,
            before,
            or_there: _,
            chosen: _,
            made: _,
        } = message;
        let draft = (!words.contains("://")).then(|| words.clone());
        let Prompt {
            mut input,
            pictures,
        } = self
            .product
            .on_worker(move |w| {
                w.session(key)?;
                w.input(key.scope, words, (&selected, &before), None)
            })
            .await?;
        if let Some(told) = took_back(&undone) {
            input.about.insert_str(0, &told);
            self.product
                .on_worker(move |w| {
                    let session = w.records.sessions.get_mut(&key.run);
                    let back = &mut session.ok_or(Error::Missing)?.conversation.back;
                    for back in back {
                        back.untold.retain(|f| !undone.contains(f));
                    }
                    Ok(())
                })
                .await?;
        }
        let root = self.live.get(&id).ok_or(Error::Missing)?.staging.clone();
        let leases = attach(
            &mut input,
            pictures,
            attachments,
            root,
            id.clone(),
            self.budget.clone(),
        )
        .await?;
        let live = self.live.get_mut(&id).ok_or(Error::Missing)?;
        if !live.pending.is_empty() {
            return Err(Error::Conflict);
        }
        if review.as_ref().is_some_and(|r| {
            r.key != Some(key)
                || r.folder != live.folder
                || live.turns_due > 0
                || live.turn.is_some()
                || !live.queue.is_empty()
                || !matches!(live.state, agent::State::Ready { .. })
        }) {
            return Err(Error::Conflict);
        }
        if queue && (live.turns_due > 0 || live.turn.is_some()) {
            if live.queue.len() >= 16 {
                return Err(Error::Capacity);
            }
            let saved = draft.is_some();
            if let Some(words) = draft {
                self.product
                    .on_worker(move |w| {
                        w.session(key)?;
                        let saved = &mut w
                            .records
                            .sessions
                            .get_mut(&key.run)
                            .ok_or(Error::Missing)?
                            .conversation
                            .unsent;
                        if saved.len() >= 16 {
                            return Err(Error::Capacity);
                        }
                        saved.push(words);
                        Ok(())
                    })
                    .await?;
            }
            live.queue.push_back(Delivery {
                input,
                leases,
                saved,
            });
            return Ok(agent::SendDisposition::Queued);
        }
        let sent = self
            .host
            .send_with_attachments(&id, input, leases)
            .map_err(|_| Error::Unavailable)?;
        if sent == agent::SendDisposition::Started && review.is_some() {
            live.review = review
        }
        if sent != agent::SendDisposition::Steered {
            live.turns_due += 1;
        }
        live.paused = false;
        Ok(sent)
    }

    /// Remembers that the files of a turn are as they were before it.
    pub async fn took_back(
        &self,
        key: Session,
        turn: agent::TurnId,
        mut files: Vec<String>,
    ) -> Result<(), Error> {
        files.retain(|f| safe(f, 4096));
        files.truncate(64);
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let session = w.records.sessions.get_mut(&key.run);
                let back = &mut session.ok_or(Error::Missing)?.conversation.back;
                back.retain(|b| b.turn != turn);
                back.push(TakenBack {
                    turn,
                    untold: files,
                });
                let old = back.len().saturating_sub(256);
                back.drain(..old);
                Ok(())
            })
            .await
    }

    /// Takes back the last message that still waits. False once all were sent.
    pub async fn take_back(&mut self, key: Session) -> Result<bool, Error> {
        let id = self.id(key)?;
        let live = self.live.get_mut(&id).ok_or(Error::Missing)?;
        let Some(last) = live.queue.pop_back() else {
            return Ok(false);
        };
        if last.saved {
            self.product
                .on_worker(move |w| {
                    w.session(key)?;
                    let session = w.records.sessions.get_mut(&key.run);
                    session.ok_or(Error::Missing)?.conversation.unsent.pop();
                    Ok(())
                })
                .await?;
        }
        Ok(true)
    }

    pub async fn finish(&mut self, key: Session) -> Result<(), Error> {
        let id = self.id(key)?;
        let live = self.live.get(&id).ok_or(Error::Missing)?;
        if !live.interactive
            || live.turns_due > 0
            || !live.queue.is_empty()
            || live.paused
            || !live.pending.is_empty()
            || !matches!(live.state, agent::State::Ready { .. })
        {
            return Err(Error::Conflict);
        }
        self.product
            .status(key, TaskState::Done, "Finished work")
            .await?;
        self.release(&id, Some(agent::State::Stopped(agent::StopReason::Person)))
            .await;
        Ok(())
    }
}

/// The talk as far as the turn that ended before `before` began.
pub(super) fn branch_at(
    native: agent::NativeId,
    points: &[(agent::TurnId, String)],
    before: &agent::TurnId,
) -> Result<agent::Launch, Error> {
    let at = points.iter().position(|(turn, _)| turn == before);
    match at.ok_or(Error::Missing)? {
        0 => Ok(agent::Launch::New { prompt: None }),
        at => Ok(agent::Launch::ForkAt {
            native,
            point: points[at - 1].1.clone(),
        }),
    }
}
