//! A window has one issued scope. Neither edits nor reads accept a caller's profile.
use crate::cards::{runs, Profile};
use indexmap::IndexMap;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{broadcast, oneshot, watch};
use zephium_core::{product::*, resources::ResourceContent};
use zephium_product::{CanvasEdit, ProductService};

mod browser;
mod pages;
pub use browser::{Browser, BrowserAsk, BrowserView};
pub use pages::{Child, MainThread, PageEvent, PageHandle, PageState, PagesView};
pub use runs::{RunAsk, RunsView};
mod saves;
mod worker;
use saves::{Command, Queue};
pub use worker::civil;
pub(crate) use worker::DEFAULT_APPS;
pub use zephium_product::Pending as Suggestion;

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Error>;
pub type Feed<T> = watch::Receiver<Arc<T>>;
pub struct Feeds {
    pub runs: Feed<RunsView>,
    pub pages: Feed<PagesView>,
    pub places: Feed<Places>,
    pub canvas: Feed<CanvasView>,
    pub attention: Feed<Attention>,
    pub pending: Feed<PendingView>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Places {
    pub revision: Revision,
    pub space: SpaceId,
    pub spaces: Vec<Space>,
    pub active: Vec<WorkspaceRow>,
    pub removed_workspace: Option<WorkspaceId>,
    pub apps: Vec<App>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceRow {
    pub id: WorkspaceId,
    pub space: SpaceId,
    pub name: String,
    pub day: Option<Date>,
    pub changed: Revision,
}
impl From<&Workspace> for WorkspaceRow {
    fn from(w: &Workspace) -> Self {
        Self {
            id: w.id,
            space: w.space,
            name: w.name.clone(),
            day: w.day,
            changed: w.changed,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Attention {
    pub revision: Revision,
    pub tasks: IndexMap<ResourceId, (Task, Option<(WorkspaceId, String)>)>,
    pub facts: IndexMap<ResourceId, (Knowledge, Option<WorkspaceId>)>,
    pub workflows: IndexMap<ResourceId, Workflow>,
    /// What agents would like to remember or watch, waiting for the person.
    pub suggestions: IndexMap<ResourceId, Suggestion>,
}

#[derive(Clone)]
pub struct CanvasView {
    pub revision: Revision,
    pub scope: Scope,
    pub workspace: Workspace,
    pub cards: Arc<[Arc<Card>]>,
    pub groups: Arc<Vec<Group>>,
    pub connections: Arc<Vec<(CardId, CardId)>>,
    pub positions: Arc<BTreeMap<CardId, (ItemId, PagePosition)>>,
    pub addresses: Arc<BTreeMap<CardId, String>>,
    pub files: Arc<BTreeMap<CardId, u64>>,
    // The existing run and search owners still consume these in move 6.
    pub bindings: Arc<runs::Window>,
    pub run_cards: Arc<IndexMap<CardId, Card>>,
    pub boards: Arc<IndexMap<CardId, ResultBoard>>,
    pub pieces: Arc<IndexMap<CardId, Piece>>,
    pub searches: Arc<BTreeMap<CardId, Arc<zephium_search::Subject>>>,
}
impl CanvasView {
    pub fn card(&self, id: CardId) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id).map(AsRef::as_ref)
    }
}

#[derive(Clone)]
pub enum Ask {
    Run(RunAsk),
    Edit(Intent),
    Note {
        note: Option<ResourceId>,
        text: ropey::Rope,
    },
    AddTask {
        answer: CardId,
        title: String,
    },
    /// The person's answer to a suggestion. Nothing is kept without it.
    Decide {
        suggestion: ResourceId,
        keep: bool,
    },
    /// Something the person says about themselves.
    Remember(String),
    Draft(FieldPlace, String),
    Position(ItemId, String, PagePosition),
    Place(Vec<(CardId, Bounds)>),
    Remove(Vec<CardId>),
    Undo,
    Visit(CardId, Revision),
    Reorder {
        workspace: WorkspaceId,
        to: usize,
    },
    RemoveWorkspace(WorkspaceId),
    RestoreWorkspace(WorkspaceId),
    Enter(WorkspaceId),
    Today(SpaceId),
    NewSpace(String),
    Media(String, Vec<u8>, (i32, i32)),
    External(crate::launch::Target),
    Peek(WorkspaceId),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ticket(u64);
pub struct Asked {
    pub ticket: Ticket,
    pub settled: oneshot::Receiver<Outcome>,
}
#[derive(Debug)]
pub enum Outcome {
    Done(Done),
    Refused(Refusal),
    Failed(Error),
}
#[derive(Debug)]
pub struct Done {
    pub run: Option<runs::Key>,
    pub revision: Revision,
    pub card: Option<CardId>,
    pub workspace: Option<WorkspaceId>,
    pub preview: Option<Box<Canvas>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotSetUp,
    /// The person turned the agent off.
    Off,
    Run(runs::Error),
    Scope,
    Stale,
    Invalid,
    Busy,
    Superseded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Cards(Arc<[CardId]>),
    Note(ResourceId),
    Page(ItemId),
    Draft(FieldPlace),
    Workspace(WorkspaceId),
    Space(SpaceId),
    Camera(WorkspaceId),
    Profile,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingState {
    Queued,
    Writing,
    Failed(Error),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub ticket: Ticket,
    pub target: Target,
    pub state: PendingState,
}
#[derive(Default, PartialEq, Eq)]
pub struct PendingView {
    pub revision: Revision,
    pub entries: Vec<Pending>,
    pub warning: Option<&'static str>,
}

/// The four latest values, taken together at a frame boundary.
#[derive(Clone)]
pub struct Frame {
    pub runs: Arc<RunsView>,
    pub pages: Arc<PagesView>,
    pub revision: Revision,
    pub places: Arc<Places>,
    pub canvas: Arc<CanvasView>,
    pub attention: Arc<Attention>,
    pub pending: Arc<PendingView>,
}
pub struct Window {
    runs: Arc<runs::Book>,
    service: ProductService,
    media: Arc<crate::cards::MediaStore>,
    feeds: Feeds,
    queue: Queue,
    issued: Arc<Frame>,
    pub browser: Browser,
    pub drafts: Vec<(FieldPlace, String)>,
}
pub struct Writer {
    queue: Queue,
    task: tokio::task::JoinHandle<bool>,
}
impl Writer {
    pub async fn finish(self) -> bool {
        self.queue.close();
        self.task.await.unwrap_or(false)
    }
}

impl Window {
    pub fn feeds(&self) -> &Feeds {
        &self.feeds
    }
    pub fn current(&self) -> &Arc<Frame> {
        &self.issued
    }
    pub fn advance(&mut self) -> Arc<Frame> {
        self.issued = self.queue.frame(&self.feeds);
        self.issued.clone()
    }
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.queue.changed.subscribe()
    }
    pub fn ask(&self, ask: Ask) -> Asked {
        self.submit(ask, None)
    }
    pub fn from_field(&self, place: FieldPlace, ask: Ask) -> Asked {
        self.submit(ask, Some(place))
    }
    fn submit(&self, ask: Ask, clear: Option<FieldPlace>) -> Asked {
        let frame = &self.issued;
        let allowed = frame.allows(&ask)
            && clear.is_none_or(|place| {
                frame.field(place)
                    && matches!(
                        ask,
                        Ask::Note { note: None, .. }
                            | Ask::Edit(Intent::Open {
                                origin: Origin::Field,
                                ..
                            })
                    )
            });
        let mut scope = frame.canvas.scope;
        if matches!(
            ask,
            Ask::Reorder { .. }
                | Ask::RemoveWorkspace(_)
                | Ask::RestoreWorkspace(_)
                | Ask::Edit(Intent::CreateWorkspace(_))
        ) {
            scope.space = frame.places.space;
            scope.workspace = None;
        }
        let base = matches!(
            ask,
            Ask::Edit(
                Intent::RenameWorkspace(_)
                    | Intent::SaveSpace(_)
                    | Intent::Correct(..)
                    | Intent::Forget(_)
            )
        )
        .then_some(frame.revision);
        self.queue.push(scope, base, ask, clear, allowed)
    }
    /// Retain the grant for this exact page across the native scroll callback.
    pub fn positions(&self) -> Positions {
        Positions {
            scope: self.issued.canvas.scope,
            pages: self.issued.canvas.positions.clone(),
            queue: self.queue.clone(),
        }
    }
    fn unsaved_text(&self, note: ResourceId) -> Option<ropey::Rope> {
        self.queue.text(self.issued.canvas.scope, note)
    }
    pub fn read(&self, q: Query) -> impl Future<Output = Result<View>> + Send + 'static {
        let service = self.service.clone();
        let c = &self.issued.canvas;
        let scope = c.scope;
        let allowed = match q {
            Query::Card(id) => c.bindings.cards.contains_key(&id),
            Query::Page(id) => c.positions.values().any(|(page, _)| *page == id),
            Query::Resource(id) => {
                c.cards.iter().any(|v| {
                    matches!(v.kind,
                        CardKind::Note(n) | CardKind::Image(n) | CardKind::File(n) if n == id
                    )
                }) || c.pieces.values().any(|p| p.picture == id)
            }
            _ => false,
        };
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.read(scope, q).await
        }
    }
    pub fn content(&self, id: CardId) -> impl Future<Output = Result<Content>> + Send + 'static {
        let canvas = &self.issued.canvas;
        let resource = canvas.card(id).and_then(|c| match c.kind {
            CardKind::Note(id) | CardKind::Image(id) => Some(id),
            CardKind::Piece(_) => canvas.pieces.get(&id).map(|p| p.picture),
            _ => None,
        });
        let text = resource.and_then(|id| self.unsaved_text(id));
        let service = self.service.clone();
        let scope = canvas.scope;
        let media = self.media.clone();
        let profile = canvas.scope.profile;
        async move {
            if let Some(text) = text {
                return Ok(Content::Note(text.to_string().into()));
            }
            let View::Resource(record) = service
                .read(scope, Query::Resource(resource.ok_or(Error::Missing)?))
                .await?
            else {
                return Err(Error::Missing);
            };
            match record.draft.content {
                ResourceContent::Note { document } => {
                    Ok(Content::Note(document.plain_text().into()))
                }
                ResourceContent::Media { asset } => {
                    let bytes = media
                        .read(
                            profile,
                            &asset.digest,
                            zephium_core::resources::MAX_MEDIA_IMAGE_BYTES as usize,
                        )
                        .ok_or(Error::Missing)?;
                    Ok(Content::Media(bytes.into()))
                }
                _ => Err(Error::Invalid),
            }
        }
    }
}
pub enum Content {
    Note(Arc<str>),
    Media(Arc<[u8]>),
}
#[derive(Clone)]
pub struct Positions {
    scope: Scope,
    pages: Arc<BTreeMap<CardId, (ItemId, PagePosition)>>,
    queue: Queue,
}
impl Positions {
    pub fn save(&self, page: ItemId, url: String, at: PagePosition) -> Asked {
        let allowed = self.pages.values().any(|v| v.0 == page);
        self.queue.push(
            self.scope,
            None,
            Ask::Position(page, url, at),
            None,
            allowed,
        )
    }
}
impl Frame {
    fn field(&self, place: FieldPlace) -> bool {
        place.workspace == self.canvas.workspace.id
            && place
                .page
                .is_none_or(|id| self.canvas.bindings.pages.contains(&id))
    }
    fn task(&self, id: &ResourceId) -> Option<&Task> {
        self.attention.tasks.get(id).map(|(task, _)| task)
    }
    /// A person writes tasks of their own and changes the ones they see. Who
    /// does it, its pages and what it watches stay as they were, and a run is
    /// nobody's to rewrite.
    fn may_save(&self, task: &Task) -> bool {
        let of = &task.context;
        !task.run
            && !task.review
            && match self.task(&task.id) {
                Some(old) => !old.run && old.context == *of,
                None => {
                    matches!(of.owner, Owner::Person | Owner::Agent)
                        && of.workspace.is_none()
                        && of.cards.is_empty()
                        && of.source.is_none()
                        && of.watch.is_none()
                }
            }
    }
    fn allows(&self, ask: &Ask) -> bool {
        let c = &self.canvas;
        let has = |id: &CardId| c.bindings.cards.contains_key(id);
        let active = |id: &WorkspaceId| self.places.active.iter().any(|w| w.id == *id);
        let page = |o: &Open| matches!(o, Open::Page { .. } | Open::Picture { .. });
        match ask {
            Ask::Run(RunAsk::Workflow(crate::cards::schedules::WorkflowAsk::Start(w))) => {
                self.attention.workflows.get(&w.id) == Some(w.as_ref())
            }
            Ask::Run(RunAsk::Start(request)) => {
                request
                    .selected
                    .iter()
                    .all(|s| c.bindings.cards.get(&s.card) == Some(&s.changed))
                    && request
                        .workflows
                        .iter()
                        .all(|id| self.attention.workflows.contains_key(id))
            }
            Ask::Run(cmd) => cmd.key().is_none_or(|k| {
                k.scope() == c.scope
                    && c.run_cards
                        .values()
                        .any(|v| v.kind == CardKind::AgentSession(k.run))
                    && self.attention.tasks.get(&k.run).is_some_and(|(t, _)| {
                        t.run
                            && t.context.owner == Owner::Agent
                            && t.context.workspace == c.scope.workspace
                    })
            }),
            Ask::Edit(intent) => match intent {
                Intent::Open { origin, content } => match origin {
                    Origin::Search(id) => {
                        matches!(c.card(*id).map(|v| &v.kind), Some(CardKind::Search(_)))
                            && matches!(content,Open::Batch(items) if items.len()<=MAX_SELECTION && items.iter().all(|(item,_)|page(item)))
                    }
                    Origin::App(id) => {
                        self.places.apps.iter().any(|app| app.id == *id)
                            && matches!(content, Open::Page { .. })
                    }
                    Origin::Card(id) => has(id) && matches!(content, Open::Page { .. }),
                    Origin::External | Origin::Field => matches!(content, Open::Page { .. }),
                    Origin::Agent(_) => false,
                },
                Intent::Move { cards, to } => {
                    cards.iter().all(has)
                        && match to {
                            Destination::Existing(id) => active(id),
                            Destination::New { space, .. } => *space == self.places.space,
                        }
                }
                Intent::Split { cards, .. } => cards.iter().all(has),
                Intent::SetOpen(id, _) | Intent::PageChanged { card: id, .. } => {
                    c.bindings.pages.contains(id)
                        || matches!(intent, Intent::SetOpen(..)) && has(id)
                }
                Intent::SaveSpace(s) => s.id == self.places.space,
                Intent::Correct(id, _) | Intent::Forget(id) => {
                    self.attention.facts.contains_key(id)
                }
                Intent::SaveApp(app) => zephium_core::navigation::is_allowed_str(&app.url),
                Intent::RemoveApp(id) => self.places.apps.iter().any(|app| app.id == *id),
                Intent::SaveTask(task) => self.may_save(task),
                Intent::Complete(id) => self.task(id).is_some_and(|t| !t.run),
                Intent::Reviewed(id) => self.task(id).is_some_and(|t| t.run),
                Intent::RenameWorkspace(_) | Intent::Camera(_) | Intent::CreateWorkspace(_) => true,
                _ => false,
            },
            Ask::AddTask { answer, .. } => c
                .run_cards
                .get(answer)
                .is_some_and(|c| matches!(c.kind, CardKind::Answer(_))),
            Ask::Decide { suggestion, .. } => self.attention.suggestions.contains_key(suggestion),
            Ask::Draft(place, _) => self.field(*place),
            Ask::Note { note, .. } => {
                note.is_none_or(|id| c.cards.iter().any(|v| v.kind == CardKind::Note(id)))
            }
            Ask::Position(page, ..) => c.positions.values().any(|v| v.0 == *page),
            Ask::Place(moves) => {
                moves.len() <= MAX_SELECTION && moves.iter().all(|(id, _)| has(id))
            }
            Ask::Remove(cards) => cards.len() <= MAX_SELECTION && cards.iter().all(has),
            Ask::Visit(id, changed) => {
                c.bindings.anonymous.contains(id) && c.bindings.cards.get(id) == Some(changed)
            }
            Ask::Enter(w) => {
                active(w)
                    || self
                        .attention
                        .tasks
                        .values()
                        .any(|(_, ws)| ws.as_ref().is_some_and(|(id, _)| id == w))
            }
            Ask::Peek(w) | Ask::Reorder { workspace: w, .. } | Ask::RemoveWorkspace(w) => active(w),
            Ask::RestoreWorkspace(w) => self.places.removed_workspace == Some(*w),
            Ask::Today(s) => self.places.spaces.iter().any(|space| space.id == *s),
            Ask::Remember(_) | Ask::Undo | Ask::External(_) | Ask::NewSpace(_) | Ask::Media(..) => {
                true
            }
        }
    }
}
