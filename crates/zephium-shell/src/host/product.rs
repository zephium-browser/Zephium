//! Ordered background adapter. Only the product worker writes SQLite.
use super::*;
use crate::pages::Child;
use indexmap::IndexMap;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::broadcast;
use zephium_core::resources::ResourceContent;
use zephium_host::cards::Profile;
use zephium_host::product::{self as p, CanvasEdit, ProductService, Query, View};

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub(crate) enum After {
    External,
    Sent(p::FieldPlace, String, Box<After>),
    Sync,
    Result(p::CardId, u64, bool),
    Visit(CardId),
    Page(Origin, Option<Child>),
    Note,
    Media,
    Undo,
    Switch,
    Workspace,
    Space,
}

#[derive(Clone)]
pub(crate) enum Job {
    External(zephium_host::launch::Target),
    Draft(p::FieldPlace, String),
    Position(p::ItemId, String, p::PagePosition),
    Edit(Intent),
    Media(String, Vec<u8>, (i32, i32)),
    Remove(Vec<CardId>),
    /// Numbered, so the window knows which of its moves are settled.
    Place(u64, Vec<(CardId, Bounds)>),
    Undo,
    Visit(CardId, Revision),
    Group(Vec<CardId>),
    Peek(Scope),
    Native(p::Intent),
}

#[derive(Clone)]
pub(crate) struct State {
    pub scope: Scope,
    pub native: p::Scope,
    pub snapshot: Snapshot,
    pub positions: BTreeMap<CardId, (p::ItemId, p::PagePosition)>,
    /// The last placement saved or refused.
    placed: u64,
    pub(crate) bindings: crate::pages::runs::Window,
    pub(crate) run_cards: IndexMap<CardId, p::Card>,
    content: BTreeMap<CardKind, Content>,
    pub(crate) tasks: IndexMap<ResourceId, (p::Task, Option<(WorkspaceId, String)>)>,
    pub(crate) facts: IndexMap<ResourceId, (p::Knowledge, Option<WorkspaceId>)>,
    pub(crate) workflows: IndexMap<ResourceId, p::Workflow>,
    pub(crate) boards: IndexMap<CardId, p::ResultBoard>,
    pub(crate) pieces: IndexMap<CardId, p::Piece>,
    searches: BTreeMap<CardId, Arc<zephium_search::Subject>>,
}

pub(crate) enum Update {
    Committed(Box<State>, After, Option<CardId>),
    Peek(Snapshot),
    PeekFailed,
    Saving,
    Failed(Error, After),
}

type Command = (Scope, Job, After);
#[path = "saves.rs"]
mod saves;
pub use saves::Saves;
pub struct Product {
    pub(crate) state: State,
    pub(crate) drafts: Vec<(p::FieldPlace, String)>,
    queue: Saves,
    /// Where the person put cards, shown until those places are settled.
    placing: IndexMap<(WorkspaceId, CardId), (u64, Bounds)>,
    last_place: u64,
    pub(crate) updates: async_channel::Receiver<Update>,
    /// Other workspaces looked into, as they last came back.
    peeks: HashMap<WorkspaceId, Snapshot>,
    /// The revision each was last asked for, so none is asked for twice.
    requested: std::cell::RefCell<HashMap<WorkspaceId, Revision>>,
}

pub struct Writer {
    updates: async_channel::Receiver<Update>,
    queue: Saves,
    task: tokio::task::JoinHandle<bool>,
}

impl Writer {
    pub async fn finish(self) -> bool {
        self.queue.close();
        self.updates.close();
        self.task.await.unwrap_or(false)
    }
}

impl Product {
    pub async fn connect(profile: &Profile) -> Result<(Self, Writer)> {
        let service = profile.product();
        let events = service.subscribe();
        let mut scope = p::Scope {
            profile: profile.id(),
            space: p::SpaceId::generate(),
            workspace: None,
        };
        let mut snap = service.snapshot(scope).await?;
        if snap.spaces.is_empty() {
            let op = service
                .submit(
                    scope,
                    snap.revision,
                    p::Intent::SaveSpace(p::Space {
                        id: scope.space,
                        name: "Personal".into(),
                        order: 0,
                        look: Default::default(),
                        context: String::new(),
                    }),
                )
                .await?;
            let mut rev = op.revision;
            for (order, (title, url)) in DEFAULT_APPS.iter().enumerate() {
                rev = service
                    .submit(
                        scope,
                        rev,
                        p::Intent::SaveApp(p::App {
                            id: p::ResourceId::generate(),
                            title: title.to_string(),
                            url: url.to_string(),
                            order: order as i32,
                        }),
                    )
                    .await?
                    .revision;
            }
            snap = service.snapshot(scope).await?;
        }
        let resume = service.resume().await?;
        scope.space = resume
            .map(|r| r.0)
            .unwrap_or(snap.spaces.first().ok_or(Error::Missing)?.id);
        let today = service
            .submit(scope, snap.revision, p::Intent::Today)
            .await?;
        let menu = service.snapshot(scope).await?;
        scope.workspace = resume
            .map(|r| r.1)
            .filter(|id| menu.active.iter().any(|w| w.id == *id))
            .or(today.workspace);
        let drafts = service.field_drafts(scope.profile).await?;
        let mut worker = Worker {
            service,
            media: Arc::new(profile.media()),
            sidebar: scope.space,
            spaces: snap.spaces,
            placed: 0,
        };
        let state = worker.enter(scope, menu.revision).await?;
        let queue = Saves::default();
        let (tx, updates) = async_channel::bounded(16);
        let task = tokio::spawn(worker.run(state.clone(), queue.clone(), tx, events));
        Ok((
            Self {
                state,
                drafts,
                queue: queue.clone(),
                placing: Default::default(),
                last_place: 0,
                updates: updates.clone(),
                peeks: Default::default(),
                requested: Default::default(),
            },
            Writer {
                queue,
                task,
                updates,
            },
        ))
    }

    pub(crate) fn send(&self, scope: Scope, job: Job, after: After) -> Result<()> {
        self.queue.push((scope, job, after))
    }

    /// Puts cards where the person left them, at once. The saved place takes
    /// over when the move is settled, also when it was refused.
    pub(crate) fn place(&mut self, moves: Vec<(CardId, Bounds)>) -> Result<()> {
        let scope = self.state.scope;
        let workspace = scope.workspace.ok_or(Error::Missing)?;
        let serial = self.last_place + 1;
        self.send(scope, Job::Place(serial, moves.clone()), After::Sync)?;
        self.last_place = serial;
        for (card, bounds) in moves {
            self.placing.insert((workspace, card), (serial, bounds));
        }
        self.show_placing();
        Ok(())
    }

    pub(crate) fn settle(&mut self, state: State) {
        self.placing.retain(|_, (serial, _)| *serial > state.placed);
        self.state = state;
        self.show_placing();
    }

    fn show_placing(&mut self) {
        let Some(canvas) = &mut self.state.snapshot.canvas else {
            return;
        };
        if self.placing.is_empty() {
            return;
        }
        for card in &mut canvas.cards {
            if let Some((_, bounds)) = self.placing.get(&(canvas.workspace.id, card.id)) {
                card.bounds = *bounds;
            }
        }
    }

    pub fn positions(&self) -> &BTreeMap<CardId, (p::ItemId, p::PagePosition)> {
        &self.state.positions
    }
    pub fn window_scope(&self) -> Scope {
        self.state.scope
    }

    pub fn saves(&self) -> Saves {
        self.queue.clone()
    }

    pub fn unsaved(&self, card: &Card) -> bool {
        let kind = card.kind;
        let card = card.id;

        let pending = self.queue.lock();
        pending
            .edits
            .iter()
            .chain(&pending.rejected)
            .any(|entry| match &entry.1 {
                Job::Edit(Intent::EditNote { note, .. }) => kind == CardKind::Note(*note),
                Job::Edit(Intent::PageChanged { card: id, .. } | Intent::SetOpen(id, _)) => {
                    *id == card
                }
                Job::Edit(Intent::Move { cards, .. }) | Job::Group(cards) | Job::Remove(cards) => {
                    cards.contains(&card)
                }
                Job::Place(_, moves) => moves.iter().any(|(id, _)| *id == card),
                Job::Position(page, ..) => self
                    .state
                    .positions
                    .get(&card)
                    .is_some_and(|v| v.0 == *page),
                Job::Draft(place, _) => place.page == Some(card),
                _ => false,
            })
    }

    pub(crate) fn peek(&mut self, snap: Snapshot) {
        let active = &self.state.snapshot.active;
        self.peeks
            .retain(|id, _| active.iter().any(|w| w.id == *id));
        if let Some(id) = snap.canvas.as_ref().map(|c| c.workspace.id) {
            self.peeks.insert(id, snap);
        }
    }
    pub fn scope(&self) -> (p::Scope, i64) {
        (self.state.native, self.state.snapshot.revision)
    }
    pub fn piece(&self, card: CardId) -> Option<&p::Piece> {
        self.state.pieces.get(&card)
    }
    pub fn subject(&self, id: CardId) -> Option<&zephium_search::Subject> {
        // Agent searches have a compact card inside the run. Opening a second
        // full search map here would cover the next live page.
        if self.state.run_cards.contains_key(&id) {
            return None;
        }
        self.search_results(id)
    }
    pub(crate) fn search_results(&self, id: CardId) -> Option<&zephium_search::Subject> {
        self.state.searches.get(&id).map(Arc::as_ref)
    }
    /// What is in a workspace. Another one than the open one is asked for, and
    /// until it has come back, what was last known of it is the answer.
    pub(crate) fn snapshot(&self, scope: Scope) -> Result<&Snapshot> {
        if self.state.scope == scope {
            return Ok(&self.state.snapshot);
        }
        if let Some(id) = scope
            .workspace
            .filter(|_| self.state.scope.space == scope.space)
        {
            let now = self.state.snapshot.revision;
            let peek = self.peeks.get(&id);
            let mut requested = self.requested.borrow_mut();
            if peek.is_none_or(|peek| peek.revision != now) && requested.get(&id) != Some(&now) {
                self.send(scope, Job::Peek(scope), After::Sync)?;
                requested.insert(id, now);
            }
            if let Some(peek) = peek {
                return Ok(peek);
            }
        }
        Err(Error::Missing)
    }
    pub fn content(&self, kind: CardKind) -> Option<Content> {
        if let CardKind::Note(id) = kind {
            let pending = self.queue.lock();
            if let Some(text) = pending
                .edits
                .iter()
                .rev()
                .chain(&pending.rejected)
                .find_map(|e| match &e.1 {
                    Job::Edit(Intent::EditNote { note, text }) if *note == id => Some(text.clone()),
                    _ => None,
                })
            {
                return Some(Content::Note { text });
            }
        }
        self.state.content.get(&kind).cloned()
    }
}

impl Worker {
    fn workspace(w: &p::Workspace) -> Workspace {
        Workspace {
            id: w.id,
            space: w.space,
            name: w.name.clone(),
            day: w.day.map(|v| v.to_string()),
            camera: w.camera,
            changed: w.changed,
        }
    }
    fn kind(c: &p::Card) -> Option<CardKind> {
        Some(match c.kind {
            p::CardKind::Page(item) => CardKind::Page(item),
            p::CardKind::Note(note) => CardKind::Note(note),
            p::CardKind::Piece(_) => CardKind::Piece(c.id),
            p::CardKind::Image(item) => CardKind::Image(item),
            p::CardKind::File(item) => CardKind::File(item),
            p::CardKind::Search(_) => CardKind::Search(c.id),
            p::CardKind::Answer(_)
            | p::CardKind::Table(_)
            | p::CardKind::AgentSession(_)
            | p::CardKind::WorkflowBoard(_)
            | p::CardKind::Objective(_)
            | p::CardKind::Artifact { .. } => return None,
        })
    }
    fn card(c: &p::Card) -> Option<Card> {
        let origin = match c.origin {
            p::Origin::App(id) => Origin::App(id),
            p::Origin::Field => Origin::Field,
            p::Origin::External => Origin::External,
            p::Origin::Card(id) | p::Origin::Search(id) | p::Origin::Agent(id) => Origin::Card(id),
        };
        Some(Card {
            id: c.id,
            kind: Self::kind(c)?,
            title: c.title.clone(),
            origin,
            group: c.group,
            bounds: c.bounds,
            placed_by: c.placed_by,
            open: c.open,
            changed: c.changed,
        })
    }
    fn project(snap: &p::Snapshot) -> Snapshot {
        Snapshot {
            revision: snap.revision,
            spaces: snap
                .spaces
                .iter()
                .map(|v| Space {
                    id: v.id,
                    name: v.name.clone(),
                    order: v.order,
                })
                .collect(),
            apps: snap.apps.clone(),
            removed_workspace: snap.removed_workspace,
            active: snap.active.iter().map(Self::workspace).collect(),
            canvas: snap.canvas.as_ref().map(|c| Canvas {
                workspace: Self::workspace(&c.workspace),
                cards: c.cards.iter().filter_map(Self::card).collect(),
                groups: c.groups.clone(),
                connections: c.connections.clone(),
            }),
        }
    }
}

struct Worker {
    service: ProductService,
    media: Arc<zephium_host::cards::MediaStore>,
    sidebar: p::SpaceId,
    spaces: Vec<p::Space>,
    placed: u64,
}
impl Worker {
    async fn enter(&mut self, mut scope: p::Scope, rev: i64) -> Result<State> {
        let Some(w) = scope.workspace else {
            return Err(Error::Missing);
        };
        let View::Workspace(ws) = self
            .service
            .read(
                p::Scope {
                    workspace: None,
                    ..scope
                },
                Query::Workspace(w),
            )
            .await?
        else {
            return Err(Error::Missing);
        };
        scope.space = ws.space;
        self.service
            .edit(
                scope,
                rev,
                CanvasEdit::Enter {
                    sidebar: self.sidebar,
                },
            )
            .await?;
        self.load(scope).await
    }
    fn date_piece(card: &mut Card, reading: &p::Piece) {
        let (y, m, d) = crate::civil(reading.captured_ms.div_euclid(86_400_000));
        let stale = if reading.stale {
            " · Last available"
        } else {
            ""
        };
        card.title = format!("{} · {y:04}-{m:02}-{d:02}{stale}", card.title);
    }

    async fn load(&mut self, scope: p::Scope) -> Result<State> {
        let mut snap = self.service.snapshot(scope).await?;
        if self.sidebar != scope.space {
            let menu = self
                .service
                .snapshot(p::Scope {
                    space: self.sidebar,
                    workspace: None,
                    ..scope
                })
                .await?;
            snap.active = menu.active;
            snap.removed_workspace = menu.removed_workspace;
        }
        self.spaces = snap.spaces.clone();
        let snapshot = Self::project(&snap);
        let mut state = State {
            scope: Scope {
                space: self.sidebar,
                workspace: scope.workspace,
            },
            native: scope,
            positions: Default::default(),
            placed: self.placed,
            bindings: crate::pages::runs::Window {
                scope: Some(scope),
                ..Default::default()
            },
            run_cards: Default::default(),
            snapshot,
            content: Default::default(),
            searches: Default::default(),
            tasks: Default::default(),
            facts: Default::default(),
            workflows: Default::default(),
            boards: Default::default(),
            pieces: Default::default(),
        };
        self.places(&mut state).await?;
        if let Some(canvas) = snap.canvas {
            for c in canvas.cards {
                self.content(&mut state, &c).await?;
            }
        }
        if let Some(canvas) = state.snapshot.canvas.as_mut() {
            for c in &mut canvas.cards {
                if let Some(reading) = state.pieces.get(&c.id) {
                    Self::date_piece(c, reading);
                }
            }
        }
        if scope.workspace.is_some() {
            self.anonymous(&mut state).await?
        }
        Ok(state)
    }
    async fn places(&mut self, state: &mut State) -> Result<()> {
        let scope = state.native;
        let mut after = None;
        state.tasks.clear();
        let mut workspaces = BTreeMap::new();
        loop {
            let View::Tasks(tasks) = self.service.read(scope, Query::Tasks { after }).await? else {
                return Err(Error::Unavailable);
            };
            let more = tasks.len() == 100;
            for t in tasks {
                after = Some(t.id);
                let workspace = if let Some(id) = t.context.workspace {
                    if !workspaces.contains_key(&id)
                        && let Ok(View::Workspace(w)) = self
                            .service
                            .read(
                                p::Scope {
                                    workspace: None,
                                    ..scope
                                },
                                Query::Workspace(id),
                            )
                            .await
                    {
                        workspaces.insert(id, (id, Self::workspace(&w).title().to_owned()));
                    }
                    workspaces.get(&id).cloned()
                } else {
                    None
                };
                state.tasks.insert(t.id, (t, workspace));
            }
            if !more || state.tasks.len() >= 1000 {
                break;
            }
        }
        let View::Knowledge(facts) = self.service.read(scope, Query::Knowledge).await? else {
            return Err(Error::Unavailable);
        };
        state.facts.clear();
        for f in facts {
            let workspace = match f.applies {
                p::AppliesTo::Space(s) if s != scope.space => continue,
                p::AppliesTo::Workspace(id) if Some(id) != scope.workspace => continue,
                p::AppliesTo::Workspace(id) => Some(id),
                _ => None,
            };
            state.facts.insert(f.id, (f, workspace));
        }
        let View::Workflows(flows) = self.service.read(scope, Query::Workflows).await? else {
            return Err(Error::Unavailable);
        };
        state.workflows = flows.into_iter().map(|w| (w.id, w)).collect();
        Ok(())
    }

    async fn anonymous(&mut self, state: &mut State) -> Result<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.service
            .edit(
                state.native,
                0,
                CanvasEdit::AnonymousPages(Box::new(move |ids| {
                    let _ = tx.send(ids);
                })),
            )
            .await?;
        state.bindings.anonymous = rx
            .await
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .collect();
        Ok(())
    }
    async fn content(&mut self, state: &mut State, c: &p::Card) -> Result<()> {
        use zephium_core::resources::MAX_MEDIA_IMAGE_BYTES;
        let scope = state.native;
        let card = c.id;
        state.bindings.cards.insert(card, c.changed);
        if matches!(c.kind, p::CardKind::Page(_)) {
            state.bindings.pages.insert(card);
        }
        if matches!(
            c.kind,
            p::CardKind::AgentSession(_) | p::CardKind::Answer(_) | p::CardKind::WorkflowBoard(_)
        ) || (matches!(c.kind, p::CardKind::Search(_))
            && matches!(c.origin, p::Origin::Agent(_)))
        {
            state.run_cards.insert(card, c.clone());
        }
        if let p::CardKind::WorkflowBoard(id) = c.kind
            && let View::Workflow(detail) = self.service.read(scope, Query::Workflow(id)).await?
            && let Some(board) = detail.last_good
        {
            state.boards.insert(card, board);
        }
        let Some(key) = Self::kind(c) else {
            return Ok(());
        };
        let kind = if let p::CardKind::Piece(piece) = c.kind {
            let reading = match self.service.read(scope, Query::Piece(piece)).await {
                Ok(View::Piece(reading)) => reading,
                Err(Error::Missing) => return Ok(()),
                _ => return Err(Error::Unavailable),
            };
            let picture = reading.picture;
            let previous = state.pieces.insert(card, reading);
            if previous.is_some_and(|p| p.picture == picture) && state.content.contains_key(&key) {
                return Ok(());
            }
            state.content.remove(&key);
            p::CardKind::Image(picture)
        } else {
            c.kind.clone()
        };
        let content = match kind {
            p::CardKind::Page(id) => {
                let View::Page {
                    url, scroll, zoom, ..
                } = self.service.read(scope, Query::Page(id)).await?
                else {
                    return Err(Error::Missing);
                };
                state.positions.insert(
                    card,
                    (
                        id,
                        p::PagePosition {
                            scroll: scroll.clamp(0, i32::MAX as i64) as i32,
                            zoom_percent: zephium_core::zoom::percent(zoom),
                        },
                    ),
                );
                Content::Page { url }
            }
            p::CardKind::Note(id) | p::CardKind::Image(id) | p::CardKind::File(id) => {
                let View::Resource(record) = self.service.read(scope, Query::Resource(id)).await?
                else {
                    return Err(Error::Missing);
                };
                match record.draft.content {
                    ResourceContent::Note { document } => Content::Note {
                        text: document.plain_text(),
                    },
                    ResourceContent::Media { asset } if matches!(kind, p::CardKind::Image(_)) => {
                        let media = self.media.clone();
                        let used: usize = state
                            .content
                            .values()
                            .filter_map(|v| {
                                if let Content::Media { bytes, .. } = v {
                                    Some(bytes.len())
                                } else {
                                    None
                                }
                            })
                            .sum();
                        if used + asset.bytes as usize > 96 << 20 {
                            return Ok(());
                        }
                        let bytes = tokio::task::spawn_blocking(move || {
                            media.read(scope.profile, &asset.digest, MAX_MEDIA_IMAGE_BYTES as usize)
                        })
                        .await
                        .map_err(|_| Error::Unavailable)?;
                        let Some(bytes) = bytes else { return Ok(()) };
                        Content::Media {
                            name: asset.name,
                            bytes: bytes.into(),
                        }
                    }
                    ResourceContent::Media { asset } => Content::File {
                        name: asset.name,
                        bytes: asset.bytes.into(),
                    },
                    _ => return Err(Error::Invalid),
                }
            }
            p::CardKind::Search(id) => {
                let View::Search { query, results } =
                    self.service.read(scope, Query::Search(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let subject = results
                    .and_then(|body| zephium_search::Subject::restore(&query, &body).ok())
                    .map(Arc::new);
                if let Some(subject) = subject {
                    state.searches.insert(c.id, subject);
                } else {
                    state.searches.remove(&c.id);
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        state.content.insert(key, content);
        Ok(())
    }

    async fn patch(&mut self, state: &mut State, op: p::Operation) -> Result<()> {
        let rev = state.snapshot.revision;
        if op.revision <= rev {
            return Ok(());
        }
        if op.revision != rev + 1
            || op.changes.iter().any(|c| {
                matches!(
                    c,
                    p::Change::Groups(_) | p::Change::Space(_) | p::Change::App(_)
                )
            })
        {
            *state = self.load(state.native).await?;
            return Ok(());
        }
        let mut menu = false;
        let mut changes = op.changes;
        if changes.iter().any(|c| {
            matches!(
                c,
                p::Change::Task(_)
                    | p::Change::Knowledge(_)
                    | p::Change::Learned(_)
                    | p::Change::Workflow(_)
            )
        }) {
            self.places(state).await?;
        }
        if (!state.pieces.is_empty() || !state.boards.is_empty())
            && let Some(w) = state.native.workspace
        {
            // A run can change a reading without moving its card. Reuse
            // the normal card patch and leave unrelated media alone.
            let mut refresh = Vec::new();
            for change in &changes {
                if let p::Change::Workflow(id) = change
                    && let Ok(View::Workflow(detail)) =
                        self.service.read(state.native, Query::Workflow(*id)).await
                {
                    for (board_id, card) in &state.run_cards {
                        if card.kind == p::CardKind::WorkflowBoard(*id)
                            && let Some(board) = &detail.last_good
                        {
                            state.boards.insert(*board_id, board.clone());
                        }
                    }
                    for (card, piece) in &state.pieces {
                        if detail.workflow.collects.iter().any(|c| c.id == piece.id) {
                            refresh.push(p::Change::Card(w, *card));
                        }
                    }
                }
            }
            changes.extend(refresh);
        }
        for change in changes {
            match change {
                p::Change::Card(w, id) if Some(w) == state.native.workspace => {
                    let View::Card(card) = self.service.read(state.native, Query::Card(id)).await?
                    else {
                        return Err(Error::Unavailable);
                    };

                    let mut value = card.as_ref().and_then(Self::card);
                    if let Some(c) = card {
                        if matches!(c.kind, p::CardKind::Page(_))
                            && (!state.bindings.cards.contains_key(&id)
                                || state.bindings.anonymous.contains(&id))
                        {
                            self.anonymous(state).await?
                        }
                        self.content(state, &c).await?;
                        if let (Some(c), Some(reading)) = (&mut value, state.pieces.get(&id)) {
                            Self::date_piece(c, reading);
                        }
                    } else {
                        state.bindings.cards.remove(&id);
                        state.bindings.pages.remove(&id);
                        state.positions.remove(&id);
                        state.bindings.anonymous.remove(&id);
                        state.run_cards.shift_remove(&id);
                        state.boards.shift_remove(&id);
                    }
                    let canvas = state.snapshot.canvas.as_mut().ok_or(Error::Missing)?;
                    match value {
                        Some(c) => {
                            if !canvas.groups.iter().any(|g| g.id == c.group) {
                                canvas.groups.push(Group {
                                    id: c.group,
                                    name: String::new(),
                                })
                            }
                            if let Some(old) = canvas.cards.iter_mut().find(|x| x.id == id) {
                                *old = c
                            } else {
                                canvas.cards.push(c)
                            }
                        }
                        None => {
                            if let Some(old) = canvas.card(id) {
                                state.content.remove(&old.kind);
                            }
                            state.searches.remove(&id);
                            state.pieces.shift_remove(&id);
                            canvas.cards.retain(|c| c.id != id);
                        }
                    }
                }
                p::Change::Workspace(id) if Some(id) == state.native.workspace => {
                    let View::Workspace(w) = self
                        .service
                        .read(state.native, Query::Workspace(id))
                        .await?
                    else {
                        return Err(Error::Missing);
                    };
                    let ws = Self::workspace(&w);
                    if let Some(old) = state.snapshot.active.iter_mut().find(|v| v.id == ws.id) {
                        *old = ws.clone()
                    }
                    if let Some(canvas) = &mut state.snapshot.canvas {
                        canvas.workspace = ws
                    }
                }
                p::Change::Workspace(_) => menu = true,
                _ => {}
            }
        }
        if menu {
            self.menu(state).await?
        }
        state.snapshot.revision = op.revision;
        Ok(())
    }

    async fn menu(&mut self, state: &mut State) -> Result<()> {
        let menu = self
            .service
            .snapshot(p::Scope {
                workspace: None,
                space: self.sidebar,
                ..state.native
            })
            .await?;
        state.snapshot.removed_workspace = menu.removed_workspace;
        state.snapshot.active = menu.active.iter().map(Self::workspace).collect();
        Ok(())
    }
    fn canvas_edit(&self, job: Job) -> Result<CanvasEdit> {
        let intent = match job {
            Job::Edit(intent) => intent,
            Job::Media(name, bytes, center) => {
                return Ok(CanvasEdit::Media {
                    name,
                    bytes,
                    center,
                })
            }
            Job::Remove(ids) => return Ok(CanvasEdit::Remove(ids)),
            Job::Visit(id, changed) => return Ok(CanvasEdit::Visit { card: id, changed }),
            Job::Group(ids) => {
                return Ok(CanvasEdit::Intent(p::Intent::Split {
                    cards: ids,
                    name: "Group".into(),
                }))
            }
            Job::Undo => return Ok(CanvasEdit::Undo),
            Job::Place(_, moves) => return Ok(CanvasEdit::Place(moves)),
            Job::External(_)
            | Job::Draft(..)
            | Job::Position(..)
            | Job::Peek(_)
            | Job::Native(_) => return Err(Error::Invalid),
        };
        Ok(CanvasEdit::Intent(match intent {
            Intent::Open {
                content: Open::Page { url, title },
                origin,
            } => p::Intent::Open {
                origin: match origin {
                    Origin::App(a) => p::Origin::App(a),
                    Origin::Card(c) => {
                        return Ok(CanvasEdit::BrowseChild {
                            parent: c,
                            url,
                            title,
                        })
                    }
                    Origin::Field => p::Origin::Field,
                    Origin::External => p::Origin::External,
                },
                content: p::Open::Page { url, title },
            },
            Intent::SetOpen(id, v) => p::Intent::SetOpen(id, v),
            Intent::PageChanged { card, url, title } => p::Intent::PageChanged { card, url, title },
            Intent::CreateObject(Draft::Note { text }) => {
                return Ok(CanvasEdit::Note { note: None, text })
            }
            Intent::EditNote { note, text } => {
                return Ok(CanvasEdit::Note {
                    note: Some(note),
                    text,
                })
            }
            Intent::Reorder { workspace, to } => return Ok(CanvasEdit::Reorder { workspace, to }),
            Intent::RenameWorkspace(s) => p::Intent::RenameWorkspace(s),
            Intent::RemoveWorkspace(_) => p::Intent::RemoveWorkspace,
            Intent::UndoRemoveWorkspace(_) => p::Intent::UndoRemoveWorkspace,
            Intent::Move { cards, to } => p::Intent::Move {
                cards,
                to: match to {
                    crate::model::MoveTo::Workspace(w) => p::Destination::Existing(w),
                    crate::model::MoveTo::New(name) => p::Destination::New {
                        space: self.sidebar,
                        name,
                    },
                },
            },
            Intent::Camera(camera) => p::Intent::Camera(camera),
            Intent::Today => p::Intent::Today,
            Intent::CreateWorkspace(name) => p::Intent::CreateWorkspace(name),
            _ => return Err(Error::Invalid),
        }))
    }

    async fn apply(
        &mut self,
        state: &mut State,
        target: Scope,
        job: Job,
        committed: &mut bool,
    ) -> Result<Option<CardId>> {
        let mut scope = state.native;
        let mut rev = state.snapshot.revision;
        if let Job::Edit(Intent::Enter) = job {
            scope.workspace = Some(target.workspace.ok_or(Error::Missing)?);
            *state = self.enter(scope, rev).await?;
            return Ok(None);
        }
        let job = if let Job::Edit(Intent::SaveSpace(s)) = job {
            let create = target.workspace.is_none();
            let space = s.id;
            let mut value = if create {
                p::Space {
                    id: space,
                    name: String::new(),
                    order: s.order,
                    look: Default::default(),
                    context: String::new(),
                }
            } else {
                self.spaces
                    .iter()
                    .find(|v| v.id == space)
                    .cloned()
                    .ok_or(Error::Missing)?
            };
            value.name = s.name;
            scope = p::Scope {
                space,
                workspace: None,
                ..scope
            };
            let op = self
                .service
                .submit(scope, rev, p::Intent::SaveSpace(value))
                .await?;
            *committed = true;
            if !create {
                self.patch(state, op).await?;
                return Ok(None);
            }
            rev = op.revision;
            Job::Edit(Intent::Today)
        } else {
            if matches!(job, Job::Edit(Intent::Today)) {
                scope.space = target.space;
            } else if matches!(
                job,
                Job::Edit(Intent::CreateWorkspace(_) | Intent::Reorder { .. })
            ) {
                scope.space = self.sidebar;
            } else if let Job::Edit(Intent::RemoveWorkspace(w) | Intent::UndoRemoveWorkspace(w)) =
                &job
            {
                // Any workspace in the sidebar's space, not only the open one.
                scope.space = self.sidebar;
                scope.workspace = Some(*w);
            } else if target != state.scope {
                // A last keystroke can arrive while a workspace switch is in
                // flight. Address the original workspace, never the new one.
                if !job.retryable() {
                    return Err(Error::Conflict);
                }
                let workspace = target.workspace.ok_or(Error::Missing)?;
                let View::Workspace(w) = self
                    .service
                    .read(
                        p::Scope {
                            workspace: None,
                            space: target.space,
                            ..scope
                        },
                        Query::Workspace(workspace),
                    )
                    .await?
                else {
                    return Err(Error::Missing);
                };
                scope.workspace = Some(workspace);
                scope.space = w.space;
            }
            job
        };
        let switch = matches!(job, Job::Edit(Intent::Today | Intent::CreateWorkspace(_)));
        let reorder = matches!(job, Job::Edit(Intent::Reorder { .. }));
        let menu = reorder
            || matches!(
                job,
                Job::Edit(
                    Intent::RemoveWorkspace(_)
                        | Intent::UndoRemoveWorkspace(_)
                        | Intent::Move { .. }
                )
            );
        if switch || reorder {
            scope.workspace = None
        }
        let op = if let Job::Native(intent) = job {
            self.service.submit(scope, rev, intent).await?
        } else {
            self.service
                .edit(scope, rev, self.canvas_edit(job)?)
                .await?
        };
        // Never replay an operation if only its projection failed.
        *committed = true;
        if switch {
            self.sidebar = scope.space;
            scope.workspace = op.workspace;
            *state = self.enter(scope, op.revision).await?;
            return Ok(None);
        }
        let card = op.changes.iter().find_map(|c| {
            if let p::Change::Card(_, id) = c {
                Some(*id)
            } else {
                None
            }
        });
        self.patch(state, op).await?;
        if menu {
            self.menu(state).await?
        }
        Ok(card)
    }

    async fn peek(&mut self, state: &State, target: Scope) -> Result<Snapshot> {
        let ws = state
            .snapshot
            .active
            .iter()
            .find(|v| Some(v.id) == target.workspace)
            .ok_or(Error::Missing)?;
        let snap = self
            .service
            .snapshot(p::Scope {
                space: ws.space,
                workspace: Some(ws.id),
                ..state.native
            })
            .await?;
        Ok(Self::project(&snap))
    }

    async fn execute(
        &mut self,
        state: &mut State,
        job: Job,
        scope: Scope,
        after: &After,
        committed: &mut bool,
    ) -> Result<Update> {
        let profile = state.native.profile;
        let (job, scope) = if let Job::External(target) = job {
            use zephium_host::launch::{read_file, Target};
            let job = match target {
                Target::Page(url) => Job::Edit(Intent::Open {
                    content: Open::Page {
                        title: url.host_str().unwrap_or_default().into(),
                        url: url.into(),
                    },
                    origin: Origin::External,
                }),
                Target::File(path) => {
                    let (name, bytes) = tokio::task::spawn_blocking(move || read_file(&path))
                        .await
                        .map_err(|_| Error::Unavailable)?
                        .map_err(|_| Error::Invalid)?;
                    Job::Media(name, bytes, (0, 0))
                }
            };
            // Resolve the day on the writer, after earlier space switches.
            self.apply(state, state.scope, Job::Edit(Intent::Today), committed)
                .await?;
            (job, state.scope)
        } else {
            (job, scope)
        };
        match job {
            Job::Peek(target) => Ok(match self.peek(state, target).await {
                Ok(snap) => Update::Peek(snap),
                Err(_) => Update::PeekFailed,
            }),
            Job::Draft(place, body) => {
                self.service.save_draft(profile, place, body).await?;
                Ok(Update::Saving)
            }
            Job::Position(page, url, position) => {
                if self
                    .service
                    .save_position(profile, page, url, position)
                    .await?
                {
                    for (id, saved) in state.positions.values_mut() {
                        if *id == page {
                            *saved = position;
                        }
                    }
                }
                Ok(Update::Saving)
            }
            job => {
                let place = job.place();
                let card = self.apply(state, scope, job, committed).await?;
                self.placed = place.unwrap_or(self.placed);
                state.placed = self.placed;
                Ok(Update::Committed(
                    Box::new(state.clone()),
                    after.clone(),
                    card,
                ))
            }
        }
    }

    async fn process(
        &mut self,
        state: &mut State,
        queue: &Saves,
        entry: Arc<Command>,
        tx: &async_channel::Sender<Update>,
    ) -> Update {
        let previous = self.sidebar;
        let mut committed = false;
        // Move large, one-shot payloads (notably imported images) straight
        // through. Only replayable edits need a copy until acknowledgement.
        let pending = entry.1.retryable().then(|| entry.clone());
        let place = entry.1.place();
        let (scope, job, after) = Arc::unwrap_or_clone(entry);
        match self
            .execute(state, job, scope, &after, &mut committed)
            .await
        {
            Ok(update) => {
                if let Some(entry) = pending {
                    queue.complete(&entry);
                }
                if let After::Sent(place, ..) = after {
                    // Clear ahead of any newer typing, even when the window
                    // has already gone away and no longer consumes updates.
                    queue.lock().edits.push_front(Arc::new((
                        scope,
                        Job::Draft(place, String::new()),
                        After::Sync,
                    )));
                }
                update
            }
            Err(error) => {
                self.sidebar = previous;
                if pending.is_none() && !committed {
                    queue.failed();
                }
                if let Some(entry) = pending {
                    if !committed
                        && matches!(error, Error::Capacity | Error::Unavailable)
                        && queue.retry(&entry)
                    {
                        let _ = tx.send(Update::Saving).await;
                        queue.pause().await;
                        return Update::Saving;
                    }
                    if !committed
                        && matches!(error, Error::Conflict)
                        && entry.1.replaceable()
                        && queue.again(&entry)
                        && let Ok(current) = self.load(state.native).await
                    {
                        *state = current;
                        return Update::Committed(Box::new(state.clone()), After::Sync, None);
                    }
                    self.placed = place.unwrap_or(self.placed);
                    state.placed = self.placed;
                    if !committed {
                        let quiet = entry.1.quiet();
                        queue.rejected(entry, matches!(error, Error::Missing));
                        if quiet || (place.is_none() && matches!(error, Error::Invalid)) {
                            return Update::Saving;
                        }
                    } else {
                        queue.complete(&entry)
                    }
                }
                if let Ok(recovered) = self.load(state.native).await {
                    *state = recovered;
                    let _ = tx
                        .send(Update::Committed(
                            Box::new(state.clone()),
                            After::Sync,
                            None,
                        ))
                        .await;
                }
                Update::Failed(error, after)
            }
        }
    }

    async fn run(
        mut self,
        mut state: State,
        queue: Saves,
        tx: async_channel::Sender<Update>,
        mut events: broadcast::Receiver<p::Operation>,
    ) -> bool {
        let mut midnight = tokio::time::interval(Duration::from_secs(60));
        midnight.tick().await;
        loop {
            let update = tokio::select! {
                next = queue.next() => {
                    let Some(entry) = next else { break };
                    self.process(&mut state, &queue, entry, &tx).await
                }
                event = events.recv() => {
                    let reload = match event {
                        Ok(op) if op.revision <= state.snapshot.revision => continue,
                        Ok(op) => self.patch(&mut state, op).await.is_err(),
                        Err(broadcast::error::RecvError::Closed) => return false,
                        Err(broadcast::error::RecvError::Lagged(_)) => true,
                    };
                    if reload {
                        // A busy projection read must not kill the only writer.
                        // At shutdown skip refreshing the window and drain edits.
                        loop {
                            match self.load(state.native).await {
                                Ok(recovered) => {
                                    state = recovered;
                                    queue.refreshed();
                                    break;
                                }
                                Err(Error::Unavailable | Error::Capacity) => {
                                    if !queue.retry_refresh() {
                                        break;
                                    }
                                    let _ = tx.send(Update::Saving).await;
                                    queue.pause().await;
                                }
                                Err(_) => return false,
                            }
                        }
                    }
                    Update::Committed(Box::new(state.clone()), After::Sync, None)
                }
                _ = midnight.tick() => {
                    let scope = p::Scope { space: self.sidebar, workspace: None, ..state.native };
                    let Ok(today) = self.service.submit(scope, state.snapshot.revision, p::Intent::Today).await else {continue};
                    if state.snapshot.active.first().map(|v|v.id) == today.workspace {continue}
                    if self.menu(&mut state).await.is_err() {continue}
                    Update::Committed(Box::new(state.clone()), After::Sync, None)
                }
            };

            let _ = tx.send(update).await;
        }
        let pending = queue.lock();
        !pending.refused && pending.rejected.is_empty() && pending.edits.is_empty()
    }
}

const DEFAULT_APPS: [(&str, &str); 4] = [
    ("YouTube", "https://www.youtube.com/"),
    ("GitHub", "https://github.com/"),
    ("Wikipedia", "https://www.wikipedia.org/"),
    ("Gmail", "https://mail.google.com/"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_host::ProfileDirectory;

    async fn edit(product: &mut Product, intent: Intent) -> Option<CardId> {
        product
            .send(product.state.scope, Job::Edit(intent), After::Sync)
            .unwrap();
        match product.updates.recv().await.unwrap() {
            Update::Committed(state, _, card) => {
                product.state = *state;
                card
            }
            Update::Failed(e, _) => panic!("write failed {e:?}"),
            Update::Saving | Update::Peek(_) | Update::PeekFailed => panic!(),
        }
    }

    #[tokio::test]
    async fn external_pages_and_files_leave_the_active_project_and_survive_quit() {
        use zephium_host::launch::Target;
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        let today = product.scope().0.workspace;
        edit(&mut product, Intent::CreateWorkspace("Project".into())).await;
        assert_ne!(today, product.scope().0.workspace);
        let file = temp.path().join("sample.txt");
        std::fs::write(&file, b"plain text").unwrap();
        for target in [
            Target::Page("https://cold.invalid/".parse().unwrap()),
            Target::File(file),
        ] {
            product
                .send(product.state.scope, Job::External(target), After::External)
                .unwrap();
        }
        assert!(writer.finish().await);
        drop(product);
        assert!(profile.close().await);
        let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (product, writer) = Product::connect(&profile).await.unwrap();
        assert_eq!(today, product.scope().0.workspace);
        let canvas = product.state.snapshot.canvas.as_ref().unwrap();
        assert_eq!(canvas.cards.len(), 2);
        assert!(canvas.cards.iter().all(|c| c.origin == Origin::External));
        assert!(canvas.cards.iter().any(|c|matches!(product.content(c.kind),Some(Content::Page{url}) if url=="https://cold.invalid/")));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn newest_text_survives_backpressure_and_a_rejected_store_transaction() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        let card = edit(
            &mut product,
            Intent::CreateObject(Draft::Note {
                text: "first".into(),
            }),
        )
        .await
        .unwrap();
        let card = product
            .state
            .snapshot
            .canvas
            .as_ref()
            .unwrap()
            .card(card)
            .unwrap();
        let CardKind::Note(note) = card.kind else {
            panic!()
        };
        let scope = product.state.scope;
        let change = |text| {
            product.send(
                scope,
                Job::Edit(Intent::EditNote { note, text }),
                After::Sync,
            )
        };
        // The real store refuses a document over its byte budget.
        change("x".repeat(65537)).unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), product.updates.recv())
                .await
                .unwrap(),
            Ok(Update::Saving)
        ));
        assert!(product.unsaved(card));
        assert!(product.saves().warning().is_some());
        change("valid".into()).unwrap();
        while !matches!(product.updates.recv().await.unwrap(), Update::Committed(..)) {}
        // No consumer can drain this burst before the next await.
        for _ in 0..256 {
            product.send(scope, Job::Peek(scope), After::Sync).unwrap();
        }
        assert_eq!(
            product.send(scope, Job::Peek(scope), After::Sync),
            Err(Error::Capacity)
        );
        for n in 0..1000 {
            change(format!("edited {n}")).unwrap();
        }
        assert!(product.unsaved(card));
        assert!(writer.finish().await);
        assert!(!product.unsaved(card));
        assert_eq!(change("too late".into()), Err(Error::Unavailable));
        assert!(product.saves().warning().is_some());
        drop(product);
        assert!(profile.close().await);
        let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (product, writer) = Product::connect(&profile).await.unwrap();
        assert!(product
            .state
            .content
            .values()
            .any(|c| matches!(c,Content::Note{text} if text=="edited 999")));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn a_person_typing_wins_over_an_agent_and_one_failure_is_not_forever() {
        let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        let draft = Draft::Note {
            text: "first".into(),
        };
        let card = edit(&mut product, Intent::CreateObject(draft))
            .await
            .unwrap();
        let canvas = product.state.snapshot.canvas.as_ref().unwrap();
        let CardKind::Note(note) = canvas.card(card).unwrap().kind else {
            panic!()
        };
        let scope = product.state.scope;
        let service = profile.product();
        let View::Card(Some(p::Card {
            kind: p::CardKind::Note(id),
            ..
        })) = service
            .read(product.state.native, Query::Card(card))
            .await
            .unwrap()
        else {
            panic!()
        };
        // The worker picks its next event at random, so a few rounds meet
        // both orders: the agent's change seen first, and seen too late.
        for n in 0..16 {
            let now = service.snapshot(product.state.native).await.unwrap();
            let theirs = CanvasEdit::Note {
                note: Some(id),
                text: format!("agent {n}"),
            };
            service
                .edit(product.state.native, now.revision, theirs)
                .await
                .unwrap();
            let mine = Intent::EditNote {
                note,
                text: format!("person {n}"),
            };
            product.send(scope, Job::Edit(mine), After::Sync).unwrap();
            while !product.queue.lock().edits.is_empty() {
                let update = product.updates.recv().await.unwrap();
                assert!(!matches!(update, Update::Failed(..)), "an edit was refused");
            }
            let View::Resource(record) = service
                .read(product.state.native, Query::Resource(id))
                .await
                .unwrap()
            else {
                panic!()
            };
            assert!(format!("{record:?}").contains(&format!("person {n}")));
        }
        // A picture that cannot be read and a page that is gone are over once
        // they are reported.
        let bad = Job::Media("image/png".into(), b"no".to_vec(), (0, 0));
        product.send(scope, bad, After::Sync).unwrap();
        let late = Intent::PageChanged {
            card: 999_999.into(),
            url: "https://example.org/".into(),
            title: "Late".into(),
        };
        product.send(scope, Job::Edit(late), After::Sync).unwrap();
        while !product.queue.lock().edits.is_empty() {
            product.updates.recv().await.unwrap();
        }
        assert_eq!(product.saves().warning(), None);
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn busy_store_retries_the_last_keystroke_on_quit() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        let card = edit(
            &mut product,
            Intent::CreateObject(Draft::Note {
                text: "first".into(),
            }),
        )
        .await
        .unwrap();
        let card = product
            .state
            .snapshot
            .canvas
            .as_ref()
            .unwrap()
            .card(card)
            .unwrap();
        let CardKind::Note(note) = card.kind else {
            panic!()
        };
        // Hold a competing write transaction through SQLite's busy timeout.
        let path = temp
            .path()
            .join("product")
            .join(format!("product-{}.sqlite", profile.id()));
        let mut connection = rusqlite::Connection::open(path).unwrap();
        let lock = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let type_text = |text: &str| {
            product
                .send(
                    product.state.scope,
                    Job::Edit(Intent::EditNote {
                        note,
                        text: text.into(),
                    }),
                    After::Sync,
                )
                .unwrap()
        };
        type_text("before");
        let update = tokio::time::timeout(Duration::from_secs(12), product.updates.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(update, Update::Saving));
        assert!(product.unsaved(card));
        type_text("after");
        drop(lock);
        drop(connection);
        assert!(writer.finish().await);
        drop(product);
        assert!(profile.close().await);
        let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (product, writer) = Product::connect(&profile).await.unwrap();
        assert!(product
            .state
            .content
            .values()
            .any(|c| matches!(c,Content::Note{text} if text=="after")));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn page_position_and_place_drafts_survive_metadata_and_relaunch() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        let url = "https://example.org/".to_owned();
        let card = edit(
            &mut product,
            Intent::Open {
                content: Open::Page {
                    url: url.clone(),
                    title: "Page".into(),
                },
                origin: Origin::Field,
            },
        )
        .await
        .unwrap();
        let scope = product.state.scope;
        let page = product.state.positions[&card].0;
        let position = p::PagePosition {
            scroll: 831,
            zoom_percent: 125,
        };
        product.saves().position(scope, page, url.clone(), position);
        product
            .send(
                scope,
                Job::Edit(Intent::PageChanged {
                    card,
                    url,
                    title: "Later".into(),
                }),
                After::Sync,
            )
            .unwrap();
        let canvas = p::FieldPlace {
            workspace: product.state.native.workspace.unwrap(),
            page: None,
        };
        let on_page = p::FieldPlace {
            page: Some(card),
            ..canvas
        };
        // The last read of a previous document races the metadata update.
        product.saves().position(
            scope,
            page,
            "https://example.org/older".into(),
            p::PagePosition {
                scroll: 0,
                zoom_percent: 100,
            },
        );
        for (place, text) in [(canvas, "sent"), (on_page, "keep me")] {
            product
                .send(scope, Job::Draft(place, text.into()), After::Sync)
                .unwrap();
        }
        product
            .send(
                scope,
                Job::Edit(Intent::CreateObject(Draft::Note {
                    text: "sent".into(),
                })),
                After::Sent(canvas, "sent".into(), Box::new(After::Note)),
            )
            .unwrap();
        assert!(writer.finish().await);
        drop(product);
        assert!(profile.close().await);
        let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (product, writer) = Product::connect(&profile).await.unwrap();
        assert_eq!(product.drafts, vec![(on_page, "keep me".into())]);
        assert!(product
            .state
            .positions
            .values()
            .any(|v| *v == (page, position)));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn queued_edits_are_durable_before_the_window_receiver_drains() {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut product, writer) = Product::connect(&profile).await.unwrap();
        edit(&mut product, Intent::CreateWorkspace("One".into())).await;
        let note = edit(
            &mut product,
            Intent::CreateObject(Draft::Note {
                text: String::new(),
            }),
        )
        .await
        .unwrap();
        let CardKind::Note(note) = product
            .state
            .snapshot
            .canvas
            .as_ref()
            .unwrap()
            .card(note)
            .unwrap()
            .kind
        else {
            panic!()
        };
        let page = edit(
            &mut product,
            Intent::Open {
                content: Open::Page {
                    url: "https://example.org/".into(),
                    title: "Page".into(),
                },
                origin: Origin::Field,
            },
        )
        .await
        .unwrap();
        let removed = edit(
            &mut product,
            Intent::CreateObject(Draft::Note {
                text: "remove this".into(),
            }),
        )
        .await
        .unwrap();
        // An independent writer must reach the window through the subscription.
        let (scope, revision) = product.scope();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let bytes = png.into_inner();
        profile
            .product()
            .edit(
                scope,
                revision,
                CanvasEdit::Media {
                    name: "sample.png".into(),
                    bytes: bytes.clone(),
                    center: (10, 20),
                },
            )
            .await
            .unwrap();
        let Update::Committed(state, _, _) =
            tokio::time::timeout(Duration::from_secs(5), product.updates.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!()
        };
        product.state = *state;
        let camera = Camera {
            x: 45,
            y: -12,
            zoom_milli: 850,
        };
        let bounds = Bounds {
            x: 398,
            y: -783,
            width: 720,
            height: 480,
        };
        for job in [
            Job::Place(1, vec![(page, Bounds { x: 100, ..bounds })]),
            Job::Place(2, vec![(page, bounds)]),
            Job::Remove(vec![removed]),
            Job::Edit(Intent::RenameWorkspace("Renamed".into())),
        ] {
            product.send(product.state.scope, job, After::Sync).unwrap();
        }
        for intent in [Intent::SetOpen(page, true), Intent::Camera(camera)]
            .into_iter()
            .chain((0..23).map(|i| Intent::EditNote {
                note,
                text: format!("edit {i}"),
            }))
        {
            product
                .send(product.state.scope, Job::Edit(intent), After::Sync)
                .unwrap();
        }
        assert!(writer.finish().await);
        drop(product);
        assert!(profile.close().await);
        let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
            .await
            .unwrap();
        let (product, writer) = Product::connect(&profile).await.unwrap();
        let canvas = product.state.snapshot.canvas.as_ref().unwrap();
        assert_eq!(canvas.workspace.name, "Renamed");
        assert_eq!(canvas.cards.len(), 3);
        assert!(canvas.cards.iter().any(|c|matches!(product.content(c.kind),Some(Content::Media{bytes:stored,..}) if *stored==bytes)));
        assert_eq!(canvas.workspace.camera, camera);
        assert!(canvas
            .cards
            .iter()
            .any(|c| c.open && c.bounds == bounds && matches!(c.kind, CardKind::Page(_))));
        assert!(canvas.cards.iter().any(
            |c| matches!(product.content(c.kind),Some(Content::Note{text}) if text=="edit 22")
        ));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
}
