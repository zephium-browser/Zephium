//! A window has one issued scope. Neither edits nor reads accept a caller's profile.
use crate::cards::{runs, Profile};
use crate::door::Product;
use indexmap::IndexMap;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{broadcast, oneshot, watch};
use zephium_core::{product::*, resources::ResourceContent};
use zephium_product::CanvasEdit;

use crate::owner;
mod library;
mod services;
pub use crate::settings::SettingChange;
pub use library::PAGE_WIDE;
pub use zephium_product::{workspace::SkillInfo, SkillEdit};
#[derive(Default)]
pub struct Prompts {
    pub revision: u64,
    pub entries: Vec<crate::cards::Prompt>,
}
mod pages;
#[cfg(target_os = "macos")]
pub use zephium_webext_macos::SystemNotice;
#[cfg(windows)]
mod toast;
pub(crate) use pages::AppViews;
pub use pages::{
    AtLine, Child, MainThread, PageEvent, PageHandle, PagePointed, PagePointedKind, PageState,
    PagesView, PictureBytes, Pointed,
};
pub use runs::{RunAsk, RunsView};
#[cfg(windows)]
pub use toast::SystemNotice;
mod saves;
mod worker;
use saves::{Command, Queue};
pub use worker::civil;
pub(crate) use worker::DEFAULT_APPS;
pub use zephium_product::Pending as Suggestion;

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Error>;

/// Window reads may race profile attachment, queue admission or a lost reply.
/// Use only for reads and operations with durable replay receipts.
pub fn read_backoff(error: Error, attempt: u32) -> Option<Duration> {
    (attempt < 5 && matches!(error, Error::Capacity | Error::Unavailable | Error::Missing))
        .then(|| Duration::from_millis(80 << attempt))
}
pub type Feed<T> = watch::Receiver<Arc<T>>;
#[derive(Clone)]
pub struct Feeds {
    pub settings: Feed<owner::State<crate::settings::Settings>>,
    pub levels: Feed<owner::State<Vec<zephium_core::zoom::SavedLevel>>>,
    pub lists: Feed<Option<crate::sites::Lists>>,
    pub sites: Feed<owner::State<crate::sites::SiteState>>,
    pub looks: Feed<owner::State<crate::looks::LookState>>,
    pub extensions: Feed<owner::State<crate::extensions::Extensions>>,
    pub downloads: Feed<owner::State<crate::downloads::Downloads>>,
    pub credentials: Feed<crate::credentials::Credentials>,
    pub passwords: crate::owner::Feed<crate::passwords::Passwords>,
    pub updates: Feed<crate::updates::Status>,
    pub prompts: Feed<Prompts>,
    pub history: Feed<owner::State<crate::history::HistoryPage>>,
    pub bookmarks: Feed<owner::State<crate::bookmarks::BookmarkList>>,
    pub profiles: Feed<owner::State<crate::profiles::ProfilesView>>,
    pub bringing: Feed<crate::migration::MigrationState>,
    pub memory: Feed<owner::State<crate::memory::Mind>>,

    pub runs: Feed<RunsView>,
    pub searches: crate::cards::SearchFeed,
    pub pages: Feed<PagesView>,
    /// A live view holds the entry. Its value is the engine’s audio flag.
    pub app_sound: Feed<BTreeMap<ResourceId, bool>>,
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
    /// The days before today, the newest first.
    pub days: Arc<[zephium_core::product::PastDay]>,
    pub visits: Arc<BTreeMap<WorkspaceId, i64>>,
    pub removed_space: Option<(SpaceId, Revision, String)>,
    pub removed_workspace: Option<WorkspaceId>,
    pub apps: Vec<App>,
    pub sidebar_scroll: u32,
}

/// Only a workspace shown by this window can receive a cross-space drop.
pub struct SidebarPage {
    window: zephium_core::ids::WindowId,
    rows: Vec<WorkspaceRow>,
}

impl SidebarPage {
    pub fn rows(&self) -> &[WorkspaceRow] {
        &self.rows
    }

    pub fn drop_into(&self, cards: Vec<CardId>, id: WorkspaceId) -> Option<Ask> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        Some(Ask::DropInto(
            cards,
            ShownWorkspace {
                window: self.window,
                space: row.space,
                id,
            },
        ))
    }
}

#[derive(Clone)]
pub struct ShownWorkspace {
    pub(crate) window: zephium_core::ids::WindowId,
    pub(crate) space: SpaceId,
    pub(crate) id: WorkspaceId,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceRow {
    pub site: Option<String>,
    pub page: Option<String>,
    pub found: Option<CardId>,
    /// What its first pages are called.
    pub pages: Vec<Arc<str>>,
    pub opened_ms: Option<i64>,
    pub hint: Option<Arc<str>>,
    pub id: WorkspaceId,
    pub space: SpaceId,
    pub name: String,
    pub day: Option<Date>,
    pub changed: Revision,
}
impl From<&Workspace> for WorkspaceRow {
    fn from(w: &Workspace) -> Self {
        Self {
            site: w.site.clone(),
            page: w.page.clone(),
            found: w.found,
            pages: w.pages.clone(),
            opened_ms: w.opened_ms,
            id: w.id,
            space: w.space,
            name: w.name.clone(),
            hint: w.hint.clone(),
            day: w.day,
            changed: w.changed,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Attention {
    pub revision: Revision,
    pub tasks: IndexMap<ResourceId, (Task, Option<(WorkspaceId, String)>)>,
    pub spaces: IndexMap<ResourceId, (SpaceId, String)>,
    pub outcomes: IndexMap<ResourceId, RunOutcome>,
    /// The same of those that were looked at, as far back as is shown.
    pub past: IndexMap<ResourceId, RunOutcome>,
    /// What runs anywhere in this profile wait for the person to say.
    pub asked: IndexMap<ResourceId, (runs::Key, runs::Asks)>,
    /// What coding agents wait for, in a line. It is allowed where they work.
    pub wants: IndexMap<ResourceId, String>,
    /// Runs that stopped by themselves, and why.
    pub failed: IndexMap<ResourceId, String>,
    pub facts: IndexMap<ResourceId, (Knowledge, Option<WorkspaceId>)>,
    pub workflows: IndexMap<ResourceId, Workflow>,
    /// What agents would like to remember or watch, waiting for the person.
    pub suggestions: IndexMap<ResourceId, Suggestion>,
}

#[derive(Clone)]
pub struct CanvasView {
    pub documents: Arc<BTreeMap<CardId, Arc<zephium_core::product::LocalPdf>>>,
    /// Cards that went to another workspace while this one was open. Their
    /// pages live on there.
    pub(crate) moved: Arc<BTreeMap<CardId, Scope>>,
    pub closed: Arc<[zephium_core::product::ClosedPage]>,
    pub revision: Revision,
    pub scope: Scope,
    pub workspace: Workspace,
    pub cards: Arc<[Arc<Card>]>,
    /// In the person's order, includes runs and kept answers from run_cards.
    pub outline: Arc<[CardId]>,
    pub app_pages: Arc<[AppPage]>,
    pub front_app: Option<ResourceId>,
    // Compatibility for the full-page presenter, outside the canvas collection.
    app_views: Arc<BTreeMap<CardId, Card>>,
    visible: Option<Arc<std::collections::BTreeSet<CardId>>>,
    pub groups: Arc<Vec<Group>>,
    /// When somebody was last at a row, as it was when this opened.
    pub used: Arc<BTreeMap<zephium_core::product::GroupId, i64>>,
    pub connections: Arc<Vec<(CardId, CardId)>>,
    pub positions: Arc<BTreeMap<CardId, (ItemId, PagePosition)>>,
    pub addresses: Arc<BTreeMap<CardId, String>>,
    pub pins: Arc<BTreeMap<CardId, TaskPin>>,
    pub files: Arc<BTreeMap<CardId, u64>>,
    // The existing run and search owners still consume these in move 6.
    pub bindings: Arc<runs::Window>,
    pub run_cards: Arc<IndexMap<CardId, Card>>,
    /// The runs among them that were asked in the chat and are answered there.
    pub talks: Arc<BTreeSet<ResourceId>>,
    pub boards: Arc<IndexMap<CardId, ResultBoard>>,
    pub pieces: Arc<IndexMap<CardId, Piece>>,
    pub searches: Arc<BTreeMap<CardId, Arc<zephium_search::Subject>>>,
}
impl CanvasView {
    /// Whether this card went to another workspace from here.
    pub fn went(&self, card: CardId) -> bool {
        self.moved.contains_key(&card)
    }
    pub fn search(&self, card: CardId) -> Option<crate::cards::SearchView<'_>> {
        Some(crate::cards::SearchView {
            card,
            subject: self.searches.get(&card)?,
        })
    }
    pub fn kept(&self, search: CardId) -> impl Iterator<Item = (u64, CardId)> + '_ {
        self.cards.iter().filter_map(move |card| match card.origin {
            Origin::Result(parent, key) if parent == search => Some((key, card.id)),
            _ => None,
        })
    }
    pub fn app(&self, view: CardId) -> Option<&AppPage> {
        self.app_pages.iter().find(|p| p.view == view)
    }
    pub fn front(&self) -> Option<CardId> {
        self.app_pages
            .iter()
            .find(|p| p.open && Some(p.app) == self.front_app)
            .map(|p| p.view)
            .or_else(|| {
                self.cards
                    .iter()
                    .filter(|c| c.open)
                    .max_by_key(|c| c.changed)
                    .map(|c| c.id)
            })
    }
    pub fn row(&self, id: CardId) -> Option<&Card> {
        self.run_cards
            .get(&id)
            .or_else(|| self.cards.iter().find(|c| c.id == id).map(AsRef::as_ref))
    }
    pub fn card(&self, id: CardId) -> Option<&Card> {
        self.cards
            .iter()
            .find(|c| c.id == id)
            .map(AsRef::as_ref)
            .or_else(|| self.app_views.get(&id))
    }
}

#[derive(Clone)]
pub enum Ask {
    Watch(crate::watching::WatchAsk),
    Set(SettingChange),
    ResetSiteZoom(zephium_core::zoom::SavedLevel),
    Site(crate::sites::SiteAsk),
    /// How a site looks to them.
    Look(crate::looks::LookAsk),
    Extension(crate::extensions::ExtensionAsk),
    Download(crate::downloads::DownloadAsk),
    CheckUpdates,
    History(crate::history::HistoryAsk),
    Bookmarks(crate::bookmarks::BookmarkAsk),
    Profiles(crate::profiles::ProfileAsk),
    /// What another browser or the earlier version of this one has.
    Bring(crate::migration::MigrationAsk),
    Memory(crate::memory::MemoryAsk),
    Run(RunAsk),
    Edit(Intent),
    Planner(Revision, PlannerEdit),
    App(AppAction),
    SidebarScroll(u32),
    ReorderRows(Vec<CardId>, Option<CardId>),
    DropInto(Vec<CardId>, ShownWorkspace),
    RenameRow(CardId, String),
    ReorderRow {
        card: CardId,
        after: Option<CardId>,
    },
    KeepAnswer(CardId, bool),
    KeepNote(CardId, String),
    /// Two searches stand beside each other from now on, or no longer.
    Compare([CardId; 2], bool),
    /// Issued cards whose full content the window currently needs.
    Visible(Vec<CardId>),
    /// Words or an address let go there, and the page they were taken out of.
    DropText(String, Bounds, Option<CardId>),
    Note {
        note: Option<ResourceId>,
        text: ropey::Rope,
    },
    /// A new note as large as a page.
    Paper(String),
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
    /// A note takes the room its words need, and a coding agent the one it
    /// was given. Neither is a place somebody chose, or a step to undo.
    Grow(CardId, (u16, u16)),
    /// Pages of other workspaces move into the open one, which takes this
    /// name if it has none.
    TakeIn(Vec<(WorkspaceId, CardId)>, String),
    Background(String),
    Reopen(CardId, Revision),
    Remove(Vec<CardId>),
    Undo,
    /// Does again what was taken back last.
    Redo,
    /// The canvas becomes what it was at this time.
    GoBackTo(i64),
    /// How this canvas was then, or when they left it last. Nothing changes.
    AsItWas(Option<i64>),
    /// Somebody opened the row this card is in, so it stays open.
    Used(CardId),
    /// Takes back what this run did here.
    TakeBackRun(ResourceId),
    /// Takes back one closing of these cards, whatever happened since.
    BringBack(Vec<CardId>),
    Visit(CardId, Revision),
    Reorder {
        workspace: WorkspaceId,
        to: usize,
    },
    RemoveWorkspace(WorkspaceId),
    RestoreWorkspace(WorkspaceId),
    Enter(WorkspaceId),
    Today(SpaceId),
    OrderSpace(SpaceId, usize),
    RemoveSpace(SpaceId),
    RestoreSpace(SpaceId, Revision),
    NewSpace(String),
    Media(String, Vec<u8>, (i32, i32), Option<CardId>),
    Document(std::path::PathBuf, (i32, i32), Option<CardId>),
    External(crate::launch::Target),
    Peek(WorkspaceId),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ticket(u64);
pub struct Asked {
    on_close: Option<OnClose>,
    pub ticket: Ticket,
    pub settled: oneshot::Receiver<Outcome>,
}

#[derive(Clone, Copy)]
enum OnClose {
    Create,
    Visit(CardId),
    State(CardId, bool),
    Plan,
    Save,
}

impl Asked {
    pub fn open_change(&self) -> Option<(CardId, bool)> {
        match self.on_close {
            Some(OnClose::State(id, open)) => Some((id, open)),
            _ => None,
        }
    }

    /// The shell knows whether a link from another card takes the front.
    pub fn open_in_front(mut self, foreground: bool) -> Self {
        self.on_close = Some(if foreground {
            OnClose::Create
        } else {
            OnClose::Save
        });
        self
    }

    pub fn visiting(&self) -> Option<CardId> {
        match self.on_close {
            Some(OnClose::Visit(id)) => Some(id),
            _ => None,
        }
    }
}

/// Task edits waiting on an earlier revision or on the start of their run.
#[derive(Default)]
pub struct FinalTasks {
    pub waiting: Vec<(Revision, PlannerEdit)>,
    pub starting: Option<(Ticket, ResourceId)>,
}

#[derive(Debug)]
pub enum Outcome {
    Done(Done),
    Refused(Refusal),
    Failed(Error),
}
#[derive(Debug)]
pub struct Done {
    #[cfg(feature = "measure")]
    pub timing: Option<zephium_store::WriteTiming>,
    pub run: Option<runs::Key>,
    pub revision: Revision,
    pub card: Option<CardId>,
    pub workspace: Option<WorkspaceId>,
    pub preview: Option<Box<Canvas>>,
    pub earlier: Option<Box<zephium_core::product::Earlier>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotSetUp,
    SignIn,
    /// The person turned the agent off.
    Off,
    Run(runs::Error),
    Scope,
    Stale,
    Invalid,
    Busy,
    Superseded,
    /// An owner's own words for why it did not.
    Said(&'static str),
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

/// The latest values, taken together at a frame boundary.
#[derive(Clone)]
pub struct Frame {
    pub settings: Arc<owner::State<crate::settings::Settings>>,
    pub levels: Arc<owner::State<Vec<zephium_core::zoom::SavedLevel>>>,
    pub lists: Arc<Option<crate::sites::Lists>>,
    pub sites: Arc<owner::State<crate::sites::SiteState>>,
    pub looks: Arc<owner::State<crate::looks::LookState>>,
    pub extensions: Arc<owner::State<crate::extensions::Extensions>>,
    pub downloads: Arc<owner::State<crate::downloads::Downloads>>,
    pub credentials: Arc<crate::credentials::Credentials>,
    pub passwords: Arc<owner::State<crate::passwords::Passwords>>,
    pub updates: Arc<crate::updates::Status>,
    pub prompts: Arc<Prompts>,
    pub history: Arc<owner::State<crate::history::HistoryPage>>,
    pub bookmarks: Arc<owner::State<crate::bookmarks::BookmarkList>>,
    pub profiles: Arc<owner::State<crate::profiles::ProfilesView>>,
    pub bringing: Arc<crate::migration::MigrationState>,
    pub memory: Arc<owner::State<crate::memory::Mind>>,

    pub(crate) window: zephium_core::ids::WindowId,
    pub runs: Arc<RunsView>,
    pub pages: Arc<PagesView>,
    pub revision: Revision,
    pub places: Arc<Places>,
    pub canvas: Arc<CanvasView>,
    pub attention: Arc<Attention>,
    pub pending: Arc<PendingView>,
}
struct Slot(u8, Arc<std::sync::atomic::AtomicU32>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.1
            .fetch_and(!(1 << self.0), std::sync::atomic::Ordering::Release);
    }
}
pub struct Window {
    sealed: bool,
    export_store: std::sync::Weak<zephium_store::SqliteStore>,
    aside: library::Aside,
    downloaded: std::sync::Weak<crate::downloads::Library>,
    slot: u8,
    credentials: std::sync::Weak<crate::credentials::CredentialOwner>,
    passwords: owner::Line<crate::passwords::PasswordAsk>,
    looks: (
        owner::Line<crate::looks::LookAsk>,
        owner::Feed<crate::looks::LookState>,
    ),
    system: crate::passwords::System,
    runs: Arc<runs::Book>,
    searches: std::sync::Weak<crate::cards::Searches>,
    app_views: AppViews,
    service: Product,
    media: Arc<crate::cards::MediaStore>,
    feeds: Feeds,
    queue: Queue,
    issued: Arc<Frame>,
    pub drafts: Vec<(FieldPlace, String)>,
    /// Nothing of this window outlives it.
    pub private: bool,
    pub temporary: bool,
}
pub struct Writer {
    recovery: Option<Product>,
    _slot: Slot,
    queue: Queue,
    task: tokio::task::JoinHandle<bool>,
}
impl Drop for Writer {
    fn drop(&mut self) {
        // An open can be cancelled between workspace restore and native binding.
        if !self.task.is_finished() {
            self.queue.close();
        }
    }
}
pub struct CloseResult {
    pub clean: bool,
    pub unsaved: Vec<ropey::Rope>,
}
impl Writer {
    /// Settle workspace edits and settings before native teardown. Position
    /// replies still need this queue until the pages have closed.
    pub fn save_before_close(&self) -> impl Future<Output = CloseResult> + use<> {
        let queue = self.queue.clone();
        let recovery = self.recovery.clone();
        async move {
            let clean = queue.save().await;
            let mut unsaved = Vec::new();
            if !clean {
                // Keep both versions. The failed edit still prevents installation.
                for (scope, text) in queue.rejected_notes() {
                    let Some(service) = &recovery else {
                        unsaved.push(text);
                        continue;
                    };
                    let draft = text.clone();
                    let copy = zephium_product::Book::Draft(Box::new(move || {
                        zephium_core::notes::NoteCall::Create {
                            request_id: ResourceId::generate().to_string(),
                            markdown: draft.to_string(),
                        }
                    }));
                    if !matches!(
                        service.book(scope, copy).await,
                        Ok(zephium_core::notes::NoteResponse::Applied { .. })
                    ) {
                        unsaved.push(text);
                    }
                }
            }
            CloseResult { clean, unsaved }
        }
    }

    pub async fn finish(mut self) -> bool {
        self.queue.close();
        (&mut self.task).await.unwrap_or(false) && self.queue.clean()
    }
}

impl Window {
    /// Take ownership before yielding. The writer publishes each receipt and
    /// its projection under the same lock, so no further frame is needed.
    pub fn finish_open(
        &mut self,
        requests: Vec<Asked>,
        tasks: FinalTasks,
    ) -> impl Future<Output = Result<Option<(Scope, CardId)>>> + use<> {
        self.sealed = true;
        self.queue.begin_drain();
        let private_tasks = self.private && (!tasks.waiting.is_empty() || tasks.starting.is_some());
        let queue = self.queue.clone();
        let feeds = self.feeds.clone();
        let scope = self.issued.canvas.scope;
        async move {
            if private_tasks {
                queue.failed_save();
                return Err(Error::Unavailable);
            }
            let save = queue.finish_edits(&feeds, scope, requests, tasks);
            match tokio::time::timeout(crate::cards::SHUTDOWN_WORK / 2, save).await {
                Ok(Ok(selection)) => Ok(selection),
                _ => {
                    queue.failed_save();
                    Err(Error::Unavailable)
                }
            }
        }
    }

    pub fn sealed(&self) -> bool {
        self.sealed
    }

    pub fn slot(&self) -> u8 {
        self.slot
    }
    #[cfg(all(debug_assertions, feature = "watch-check"))]
    pub fn check_price(
        &self,
        title: String,
    ) -> impl Future<Output = Result<()>> + Send + 'static + use<> {
        let service = self.service.clone();
        let scope = self.issued.canvas.scope;
        let allowed = self.temporary && !self.private;
        async move {
            if !allowed {
                return Err(Error::Invalid);
            }
            service.check_price(scope, title).await
        }
    }
    pub fn watch_allowance(
        &self,
    ) -> impl Future<Output = Option<crate::watching::Allowance>> + Send + 'static {
        let store = (!self.temporary
            && !self.private
            && crate::door::window_scope(self.queue.id, self.issued.window, true))
        .then(|| self.export_store.upgrade())
        .flatten();
        async move {
            let store = store?;
            tokio::spawn(async move {
                tokio::time::timeout(
                    std::time::Duration::from_secs(12),
                    crate::watching::allowance(store),
                )
                .await
                .ok()
                .flatten()
            })
            .await
            .ok()
            .flatten()
        }
    }
    pub fn watch_status(
        &self,
    ) -> tokio::sync::watch::Receiver<Option<(crate::watching::Key, crate::watching::Waiting)>>
    {
        self.service.watching.subscribe()
    }
    pub fn watches(
        &self,
    ) -> impl Future<Output = Result<Vec<(crate::watching::Watching, crate::watching::Waiting)>>>
           + Send
           + 'static {
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, true);
        let scope = self.issued.canvas.scope;
        let service = self.service.clone();
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            crate::watching::list(&service, scope).await
        }
    }

    /// A run whose driver is the caller, for tests of what a window is told.
    #[cfg(debug_assertions)]
    pub fn made_up_run(&self) -> Option<(runs::Key, impl FnMut(runs::Update) + use<>)> {
        self.runs.made_up(self.issued.canvas.scope)
    }

    /// What an agent does in the browser, for the same tests.
    #[cfg(debug_assertions)]
    pub fn does_here(
        &self,
        run: runs::Key,
        steps: Vec<runs::own::Step>,
    ) -> Option<impl Future<Output = Option<Vec<runs::own::Receipt>>> + Send + use<>> {
        let hands = self.runs.hands.get()?.clone();
        Some(async move { hands.act(run, steps).await.ok() })
    }

    pub fn follow_search(&self, id: ResourceId) -> Option<crate::cards::SearchTicket> {
        let ticket = self.searches.upgrade()?.ticket(id)?;
        let here = ticket.borrow().scope == self.issued.canvas.scope;
        here.then_some(ticket)
    }
    pub fn stop_search(&self, id: ResourceId) -> bool {
        let issued = self
            .feeds
            .searches
            .borrow()
            .iter()
            .any(|r| r.id == id && r.scope.profile == self.issued.canvas.scope.profile);
        issued && self.searches.upgrade().is_some_and(|owner| owner.stop(id))
    }
    pub fn feeds(&self) -> &Feeds {
        &self.feeds
    }
    pub fn current(&self) -> &Arc<Frame> {
        &self.issued
    }
    pub fn advance(&mut self) -> Arc<Frame> {
        self.advance_with(|| {})
    }
    /// Poll the window's reply receivers under the same lock as publication.
    /// Only drain ready replies here. Run their callbacks after this returns.
    pub fn advance_with(&mut self, poll: impl FnOnce()) -> Arc<Frame> {
        self.issued = self.queue.frame_with(&self.feeds, poll);
        let (window, scope) = (self.issued.window, self.issued.canvas.scope);
        if let Some(hands) = self.runs.hands.get() {
            hands.desk.at(window, scope, false);
        }
        self.issued.clone()
    }
    /// What an agent of theirs is told to do in the browser itself. A private
    /// window takes nothing.
    pub fn orders(&self) -> Option<tokio::sync::mpsc::UnboundedReceiver<runs::desk::Order>> {
        let (window, scope) = (self.issued.window, self.issued.canvas.scope);
        let hands = self.runs.hands.get().filter(|_| !self.private)?;
        Some(hands.desk.sits(window, scope))
    }
    /// They are in this window now.
    pub fn in_front(&self) {
        let (window, scope) = (self.issued.window, self.issued.canvas.scope);
        if let Some(hands) = self.runs.hands.get() {
            hands.desk.at(window, scope, true);
        }
    }
    /// The latest values, which this window has not been given yet.
    pub fn latest(&self) -> Arc<Frame> {
        self.queue.frame(&self.feeds)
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
        // A retained callback has no capability to submit after hand-off.
        // Surface a programming error as an unsuccessful close, even if it
        // raced the save barrier. Never enqueue it behind the final state.
        if self.sealed {
            return self.queue.refuse_after_seal();
        }
        let frame = &self.issued;
        let allowed = (!self.private
            || matches!(
                ask,
                Ask::Edit(
                    Intent::Open {
                        content: Open::Page { .. },
                        ..
                    } | Intent::Camera(_)
                        | Intent::SetOpen(..)
                        | Intent::PageChanged { .. }
                        | Intent::CreateWorkspace(_)
                        | Intent::RenameWorkspace(_)
                ) | Ask::Background(_)
                    | Ask::Visible(_)
                    | Ask::SidebarScroll(_)
                    | Ask::Position(..)
                    | Ask::Draft(..)
                    | Ask::Download(_)
                    | Ask::Look(_)
                    | Ask::Note { .. }
                    | Ask::Paper(_)
                    | Ask::DropText(..)
                    | Ask::ReorderRows(..)
                    | Ask::RenameRow(..)
                    | Ask::ReorderRow { .. }
                    | Ask::Place(_)
                    | Ask::Grow(..)
                    | Ask::Remove(_)
                    | Ask::Undo
                    | Ask::Redo
                    | Ask::BringBack(_)
                    | Ask::Enter(_)
                    | Ask::Today(_)
                    | Ask::Peek(_)
            ))
            && !matches!(&ask,Ask::RemoveSpace(id) if self.queue.windows.borrow().iter().any(|(_,s)|s.space==*id))
            && crate::door::window(self.queue.id, frame, &ask, clear);
        let mut scope = frame.canvas.scope;
        if matches!(
            ask,
            Ask::RemoveWorkspace(_)
                | Ask::RestoreWorkspace(_)
                | Ask::Edit(Intent::CreateWorkspace(_))
        ) {
            scope.space = frame.places.space;
            scope.workspace = None;
        }
        let base = matches!(
            ask,
            Ask::Note { note: Some(_), .. }
                | Ask::App(AppAction::Make(_) | AppAction::Keep(..) | AppAction::Reorder(..))
                | Ask::ReorderRows(..)
                | Ask::RenameRow(..)
                | Ask::ReorderRow { .. }
                | Ask::KeepAnswer(..)
                | Ask::Run(RunAsk::Start(_))
                | Ask::Edit(
                    Intent::RenameWorkspace(_)
                        | Intent::SaveSpace(_)
                        | Intent::Correct(..)
                        | Intent::Forget(_)
                )
        )
        .then_some(frame.revision);
        let base = match &ask {
            Ask::Planner(rev, _) => Some(*rev),
            _ => base,
        };
        self.queue.push(scope, base, ask, clear, allowed)
    }
    /// Retain the grant for this exact page across the native scroll callback.
    pub fn positions(&self) -> Positions {
        Positions {
            issued: self.issued.window,
            scope: self.issued.canvas.scope,
            pages: self.issued.canvas.positions.clone(),
            queue: self.queue.clone(),
        }
    }
    fn unsaved_text(&self, note: ResourceId) -> Option<ropey::Rope> {
        self.queue.text(self.issued.canvas.scope, note)
    }
    pub fn read_clock(&self) -> crate::moments::Reading {
        crate::moments::Reading::new(self.service.subscribe())
    }
    pub fn take_reminders(
        &self,
        day: Date,
        minute: u16,
        heard: Option<ResourceId>,
    ) -> impl Future<Output = Result<Reminders>> + Send + 'static + use<> {
        let service = self.service.clone();
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.take_reminders(day, minute, heard).await
        }
    }

    pub fn attend(&self, active: bool, card: Option<CardId>) -> Result<()> {
        use zephium_core::time::{normalize_site, Place};
        let f = &self.issued;
        if !crate::door::window_scope(self.queue.id, f.window, !self.private) {
            return Err(Error::Missing);
        }
        use zephium_core::preferences::{Preference as P, PreferenceValue as V};
        let days = match f.settings.value.value(P::Retention) {
            V::Number(n) => n,
            _ => 90,
        };
        let place = if !active || f.settings.value.value(P::Track) != V::Switch(true) {
            None
        } else if let Some(id) = card {
            f.pages
                .cards
                .get(&id)
                .filter(|p| !p.failed && !f.canvas.bindings.anonymous.contains(&id))
                .and_then(|p| normalize_site(&p.url))
                .map(Place::Site)
        } else {
            Some(Place::Work)
        };
        self.service
            .attend(f.window, f.canvas.workspace.id, place, days)
    }
    pub fn clock(
        &self,
        call: zephium_product::Clock,
    ) -> impl Future<Output = Result<zephium_core::time::Overview>> + Send + 'static + use<> {
        let service = self.service.clone();
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        let scope = self.issued.canvas.scope;
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.clock(scope, call).await
        }
    }

    pub fn book(
        &self,
        call: zephium_product::Book,
    ) -> impl Future<Output = Result<zephium_core::notes::NoteResponse>> + Send + 'static + use<>
    {
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        let reply = allowed.then(|| self.service.book(self.issued.canvas.scope, call));
        async move { reply.ok_or(Error::Missing)?.await }
    }

    /// Finish typing that overtook the previous write. Only that write's
    /// receipt can authorize replacing its file. Keep conflicts as copies.
    pub fn finish_note<F, B>(
        &self,
        previous: F,
        dirty: bool,
        body: B,
    ) -> impl Future<Output = bool> + use<F, B>
    where
        B: Fn() -> String + Send + Clone + 'static,
        F: Future<Output = Option<zephium_core::notes::NoteSummary>>,
    {
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        let scope = self.issued.canvas.scope;
        let service = self.service.clone();
        async move {
            if !allowed {
                return false;
            }
            let book = |call| service.book(scope, call);
            crate::over::finish_note(book, previous, dirty, body)
                .await
                .is_some()
        }
    }

    /// Only the list for a neighbouring space. No canvas is entered or created.
    pub fn sidebar_rows(
        &self,
        space: SpaceId,
    ) -> impl Future<Output = Result<SidebarPage>> + Send + 'static + use<> {
        let service = self.service.clone();
        let window = self.issued.window;
        let scope = Scope {
            space,
            workspace: None,
            ..self.issued.canvas.scope
        };
        let allowed = crate::door::window_scope(
            self.queue.id,
            self.issued.window,
            !self.private && self.issued.places.spaces.iter().any(|s| s.id == space),
        );
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            let snap = service.snapshot(scope).await?;
            let rows = worker::rows(&snap.active, snap.home.workspace);
            Ok(SidebarPage { window, rows })
        }
    }

    pub fn work(
        &self,
        read: WorkRead,
    ) -> impl Future<Output = Result<WorkView>> + Send + 'static + use<> {
        let service = self.service.clone();
        let scope = self.issued.canvas.scope;
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.work(scope, read).await
        }
    }
    pub fn read(&self, q: Query) -> impl Future<Output = Result<View>> + Send + 'static + use<> {
        let service = self.service.clone();
        let c = &self.issued.canvas;
        let scope = c.scope;
        let allowed =
            crate::door::window_scope(
                self.queue.id,
                self.issued.window,
                match q {
                    Query::SuggestTask(_)
                    | Query::TaskList(..)
                    | Query::Calendar(_)
                    | Query::TaskProjects
                    | Query::TaskCounts
                    | Query::TaskDetail(_) => !self.private,
                    Query::Card(id) => c.bindings.cards.contains_key(&id),
                    Query::Page(id) => c.positions.values().any(|(page, _)| *page == id),
                    Query::Resource(id) => c.cards.iter().any(|v| {
                        matches!(v.kind,
                            CardKind::Note(n) | CardKind::Image(n) | CardKind::File(n) if n == id
                        )
                    }) || c.pieces.values().any(|p| p.picture == id),
                    _ => false,
                },
            );
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.read(scope, q).await
        }
    }
    pub fn skills(&self) -> impl Future<Output = Result<Vec<SkillInfo>>> + Send + 'static + use<> {
        self.edit_skills(None)
    }
    pub fn edit_skills(
        &self,
        edit: Option<SkillEdit>,
    ) -> impl Future<Output = Result<Vec<SkillInfo>>> + Send + 'static + use<> {
        let service = self.service.clone();
        let scope = self.issued.canvas.scope;
        let allowed = crate::door::window_scope(self.queue.id, self.issued.window, !self.private);
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            service.skills(scope, edit).await
        }
    }

    /// Only the image referenced by this issued result, in its own space.
    pub fn outcome_picture(
        &self,
        run: ResourceId,
    ) -> impl Future<Output = Result<Vec<u8>>> + Send + 'static + use<> {
        let attention = &self.issued.attention;
        let came = attention.outcomes.get(&run).or(attention.past.get(&run));
        let picture = came.and_then(|row| row.picture);
        let space = attention.spaces.get(&run).map(|row| row.0);
        let allowed =
            crate::door::window_scope(self.queue.id, self.issued.window, picture.is_some());
        let profile = self.issued.canvas.scope.profile;
        let service = self.service.clone();
        let media = self.media.clone();
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            let scope = Scope {
                profile,
                space: space.ok_or(Error::Missing)?,
                workspace: None,
            };
            let View::Resource(record) = service
                .read(scope, Query::Resource(picture.ok_or(Error::Missing)?))
                .await?
            else {
                return Err(Error::Missing);
            };
            let ResourceContent::Media { asset } = record.draft.content else {
                return Err(Error::Invalid);
            };
            if asset.kind != zephium_core::resources::MediaKind::Image {
                return Err(Error::Invalid);
            }
            media
                .read(
                    profile,
                    &asset.digest,
                    zephium_core::resources::MAX_MEDIA_IMAGE_BYTES as usize,
                )
                .ok_or(Error::Missing)
        }
    }

    pub fn content(
        &self,
        id: CardId,
    ) -> impl Future<Output = Result<Content>> + Send + 'static + use<> {
        let canvas = &self.issued.canvas;
        let card = canvas.card(id).or_else(|| canvas.run_cards.get(&id));
        let run = card.and_then(|c| match c.kind {
            CardKind::AgentSession(run) | CardKind::Answer(run) => Some(run),
            _ => None,
        });
        let resource = canvas.card(id).and_then(|c| match c.kind {
            CardKind::Note(id) | CardKind::Image(id) => Some(id),
            CardKind::Piece(_) => canvas.pieces.get(&id).map(|p| p.picture),
            _ => None,
        });
        let allowed = crate::door::window_scope(
            self.queue.id,
            self.issued.window,
            resource.or(run).is_some(),
        );
        let text = resource.and_then(|id| self.unsaved_text(id));
        let file = !self.private
            && canvas
                .card(id)
                .is_some_and(|c| matches!(c.kind, CardKind::Note(_)));
        let service = self.service.clone();
        let scope = canvas.scope;
        let media = self.media.clone();
        let profile = canvas.scope.profile;
        async move {
            if !allowed {
                return Err(Error::Missing);
            }
            if let Some(run) = run {
                let read = service.read(scope, Query::RunSays(run)).await?;
                let View::RunSays(says) = read else {
                    return Err(Error::Missing);
                };
                return Ok(Content::Run(says));
            }
            if let Some(text) = text {
                return Ok(Content::Note(text.to_string().into()));
            }
            if file {
                use zephium_core::notes::{NoteCall, NoteResponse};
                let id = resource.ok_or(Error::Missing)?.to_string();
                return match service
                    .book(scope, zephium_product::Book::Call(NoteCall::Get { id }))
                    .await?
                {
                    NoteResponse::Record { record } => Ok(Content::Note(record.markdown.into())),
                    _ => Err(Error::Missing),
                };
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
    /// What a run came to, or what it waits to hear.
    Run(zephium_core::product::RunSays),
    Media(Arc<[u8]>),
}
#[derive(Clone)]
pub struct Positions {
    issued: zephium_core::ids::WindowId,
    scope: Scope,
    pages: Arc<BTreeMap<CardId, (ItemId, PagePosition)>>,
    queue: Queue,
}
impl Positions {
    pub fn save(&self, page: ItemId, url: String, at: PagePosition) -> Asked {
        let allowed = crate::door::window_scope(
            self.queue.id,
            self.issued,
            self.pages.values().any(|v| v.0 == page),
        );
        self.queue.push(
            self.scope,
            None,
            Ask::Position(page, url, at),
            None,
            allowed,
        )
    }
}

impl Window {
    /// Resolve credentials off the UI thread, against this window's store.
    /// Temporary windows never consult a signed-in profile.
    pub fn live_voice(
        &self,
        control: Arc<crate::voice::Control>,
    ) -> (
        crate::voice::live::Session,
        tokio::sync::mpsc::Receiver<crate::voice::live::Event>,
    ) {
        use crate::voice::live::{Failure, Service, Session};
        use zephium_agentic::lead::keys;
        crate::diagnostics::hear_voice();
        let (private, temporary, store) = (self.private, self.temporary, self.export_store.clone());
        Session::start(
            async move {
                if private {
                    return Err(Failure::Service);
                }
                let local = runs::local_service().is_some();
                if temporary && !local {
                    return Err(Failure::Service);
                }
                if local {
                    return Service::local(8787, &ResourceId::generate().to_string());
                }
                keys::read_before(
                    tokio::time::Instant::now() + keys::KEY_READ_TIMEOUT,
                    move || {
                        let profile = store.upgrade().ok_or(Failure::Stopped)?;
                        let hosted =
                            crate::account::card_session(&profile).ok_or(Failure::Account)?;
                        let token = hosted.session().bearer().map_err(|_| Failure::Account)?;
                        Ok(Service::hosted(
                            &hosted.base(),
                            token.expose(),
                            &ResourceId::generate().to_string(),
                        )?
                        .through(|host, port| Box::pin(zephium_public_fetch::connect(host, port))))
                    },
                )
                .await
                .map_err(|_| Failure::Account)?
            },
            control,
        )
    }
}
