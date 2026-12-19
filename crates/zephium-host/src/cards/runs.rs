//! Window-scoped runs. Only the product worker writes checkpoints.
mod browser;
pub(super) use browser::Reader;
mod model;
#[cfg(debug_assertions)]
pub mod replay;

pub fn page_url(url: &str) -> String {
    #[cfg(debug_assertions)]
    if let Some(port) = page_reader::CAMERA_REPLAY.get()
        && let Some(path) = url.strip_prefix("https://cameras.example.org/")
        && matches!(path, "a7c-ii" | "a7-iii")
    {
        return format!("http://127.0.0.1:{port}/{path}");
    }
    // Match the native serialized URL even when the request omitted the root slash.
    url::Url::parse(url).map_or_else(|_| url.to_owned(), String::from)
}
use super::{workflows, Search};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
use zephium_core::{ids::ItemId, ports::engine::Partition};
use zephium_engine::{page_reader, WebviewEngine};
pub use zephium_product::workspace::{
    Activity, Block, Cell, Control, Document, Effect, Error, Event, Fetch, Input, Key, Op, Output,
    Part, Permission, Request, Result, Selection, Source,
};
use zephium_product::{
    self as p,
    workspace::{self as w, LeadModel},
    CardId, ProductService, Query, ResourceId, Scope, View,
};
use zephium_store::SqliteStore;

#[derive(Clone, Default)]
pub struct Window {
    pub scope: Option<Scope>,
    pub cards: BTreeMap<CardId, p::Revision>,
    pub anonymous: HashSet<CardId>,
    pub pages: HashSet<CardId>,
}

#[derive(Default)]
struct State {
    window: Arc<Window>,
    active: bool,
    serial: u64,
    shown: HashMap<CardId, Page>,
    running: HashSet<ResourceId>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    item: ItemId,
    epoch: u64,
    serial: u64,
    anonymous: bool,
}
#[derive(Clone, Default)]
pub(super) struct Visible(Arc<Mutex<State>>);
impl Visible {
    pub fn bind(&self, window: Arc<Window>) {
        if let Ok(mut s) = self.0.lock() {
            if s.window.scope != window.scope {
                s.shown.clear()
            }
            s.shown.retain(|card, p| {
                window.cards.contains_key(card) && window.anonymous.contains(card) == p.anonymous
            });
            s.window = window;
        }
    }
    pub(super) fn source(&self, scope: Scope, card: CardId) -> Option<CardId> {
        let s = self.0.lock().ok()?;
        if !s.active || s.window.scope != Some(scope) || s.window.anonymous.contains(&card) {
            return None;
        }
        s.window.cards.contains_key(&card).then_some(card)
    }
    pub(super) fn history_scope(&self, card: CardId) -> Option<Scope> {
        let s = self.0.lock().ok()?;
        (s.window.cards.contains_key(&card)
            && s.window.pages.contains(&card)
            && !s.window.anonymous.contains(&card))
        .then_some(s.window.scope)?
    }
    pub fn anonymous(&self, card: CardId) -> bool {
        self.0.lock().map_or(true, |s| {
            !s.window.cards.contains_key(&card) || s.window.anonymous.contains(&card)
        })
    }
    pub fn active(&self, active: bool) {
        if let Ok(mut s) = self.0.lock() {
            if !active {
                s.serial += 1;
                let serial = s.serial;
                for p in s.shown.values_mut() {
                    p.serial = serial
                }
            }
            s.active = active;
        }
    }
    pub fn close(&self) {
        self.bind(Arc::default());
        self.active(false)
    }
    pub fn revoke(&self, item: ItemId) {
        if let Ok(mut s) = self.0.lock() {
            s.shown.retain(|_, p| p.item != item)
        }
    }
    pub fn touched(&self, item: ItemId) {
        if let Ok(mut s) = self.0.lock() {
            s.serial += 1;
            let serial = s.serial;
            for p in s.shown.values_mut().filter(|p| p.item == item) {
                p.serial = serial
            }
        }
    }
    pub fn present(&self, card: CardId, item: ItemId, epoch: u64, anonymous: bool) {
        if let Ok(mut s) = self.0.lock()
            && s.window.pages.contains(&card)
            && s.window.anonymous.contains(&card) == anonymous
        {
            s.serial += 1;
            let page = Page {
                item,
                epoch,
                serial: s.serial,
                anonymous,
            };
            s.shown.insert(card, page);
        }
    }
    pub(super) fn active_scope(&self, scope: Scope) -> bool {
        self.0
            .lock()
            .is_ok_and(|s| s.active && s.window.scope == Some(scope))
    }
    /// `changed: None` takes the card at any revision: a page the agent
    /// opened retitles itself while it loads.
    fn page(&self, scope: Scope, card: CardId, changed: Option<p::Revision>) -> Option<Page> {
        let s = self.0.lock().ok()?;
        if !s.active || s.window.scope != Some(scope) {
            return None;
        }
        let revision = s.window.cards.get(&card)?;
        if changed.is_some_and(|c| c != *revision) {
            return None;
        }
        s.shown.get(&card).copied()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    NotSetUp,
    Run(Error),
}
impl From<Error> for StartError {
    fn from(e: Error) -> Self {
        Self::Run(e)
    }
}

pub enum Update {
    Found(CardId, usize),
    /// The agent is waiting to read this page: it reads only what is on screen.
    Show(CardId),
    Responding,
    Agent(Event),
    Workflow(workflows::Progress),
    End(Result<p::TaskState>),
}

#[derive(Clone)]
pub struct Adjustments(mpsc::Sender<(u16, i64, oneshot::Sender<Result<()>>)>);
pub struct Session {
    pub key: Key,
    pub control: Control,
    pub events: mpsc::Receiver<Update>,
    adjustments: mpsc::Sender<(u16, i64, oneshot::Sender<Result<()>>)>,
}
impl Session {
    pub fn adjustments(&self) -> Adjustments {
        Adjustments(self.adjustments.clone())
    }
    pub async fn adjust(&self, id: u16, value: i64) -> Result<()> {
        self.adjustments().adjust(id, value).await
    }
}
impl Adjustments {
    /// Commit between turns. Use Document::recalculate for immediate previews.
    pub async fn adjust(&self, id: u16, value: i64) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.0.try_send((id, value, tx)).map_err(|e| {
            if matches!(e, mpsc::error::TrySendError::Closed(_)) {
                Error::Stale
            } else {
                Error::Capacity
            }
        })?;
        rx.await.map_err(|_| Error::Stale)?
    }
}

#[derive(Clone)]
pub struct Runs {
    scope: Scope,
    visible: Visible,
    product: ProductService,
    engine: Arc<WebviewEngine>,
    jobs: Arc<workflows::Jobs>,
    partition: Partition,
    search: Search,
    store: Arc<SqliteStore>,
}
struct Host {
    runs: Runs,
    offers: Mutex<Vec<browser::Offer>>,
    readers: Mutex<HashMap<CardId, zephium_search::ResultReader>>,
    selected: HashMap<CardId, Page>,
    events: mpsc::Sender<Update>,
}
struct Owner {
    visible: Visible,
    run: ResourceId,
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Ok(mut s) = self.visible.0.lock() {
            s.running.remove(&self.run);
        }
    }
}
impl Runs {
    pub(super) fn new(
        visible: Visible,
        product: ProductService,
        engine: Arc<WebviewEngine>,
        jobs: Arc<workflows::Jobs>,
        partition: Partition,
        search: Search,
        store: Arc<SqliteStore>,
    ) -> Option<Self> {
        let scope = visible.0.lock().ok()?.window.scope?;
        if scope.profile != partition.profile() || scope.workspace.is_none() {
            return None;
        }
        Some(Self {
            scope,
            visible,
            product,
            engine,
            jobs,
            partition,
            search,
            store,
        })
    }
    fn current(&self) -> Result<()> {
        let s = self.visible.0.lock().map_err(|_| Error::Unavailable)?;
        // A run keeps working while the person is in another app; only a
        // closed or changed canvas ends it.
        if s.window.scope != Some(self.scope)
            || *self.jobs.stopping.borrow()
            || !self.jobs.enabled(true)
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
    fn claim(&self, run: ResourceId) -> Result<Owner> {
        let mut s = self.visible.0.lock().map_err(|_| Error::Unavailable)?;
        if !s.running.insert(run) {
            return Err(Error::Stale);
        }
        Ok(Owner {
            visible: self.visible.clone(),
            run,
        })
    }
    /// Recover the run key for an AgentSession card in this canvas.
    pub fn key(&self, run: ResourceId) -> Result<Key> {
        self.current()?;
        Ok(Key {
            profile: self.scope.profile,
            space: self.scope.space,
            workspace: self.scope.workspace.ok_or(Error::Missing)?,
            run,
        })
    }
    pub fn selection(&self, id: CardId, quote: Option<String>) -> Result<Selection> {
        self.current()?;
        let changed = self
            .visible
            .0
            .lock()
            .map_err(|_| Error::Unavailable)?
            .window
            .cards
            .get(&id)
            .copied()
            .ok_or(Error::Missing)?;
        Ok(Selection {
            card: id,
            changed,
            quote,
        })
    }
    fn service(
        &self,
        events: mpsc::Sender<Update>,
        selected: HashMap<CardId, Page>,
    ) -> w::RunService<Host> {
        w::RunService::new(
            self.product.clone(),
            Arc::new(Host {
                runs: self.clone(),
                events,
                selected,
                offers: Mutex::default(),
                readers: Mutex::default(),
            }),
        )
    }
    pub async fn start(
        &self,
        words: String,
        selected: &[CardId],
    ) -> std::result::Result<Session, StartError> {
        if selected.len() > zephium_core::work::context::MAX_CONTEXT_ITEMS {
            return Err(Error::Capacity.into());
        }
        let selected = selected
            .iter()
            .map(|id| self.selection(*id, None))
            .collect::<Result<_>>()?;
        self.start_request(Request {
            words,
            selected,
            workspace: false,
            workflows: vec![],
        })
        .await
    }
    pub async fn start_request(
        &self,
        request: Request,
    ) -> std::result::Result<Session, StartError> {
        self.current()?;
        let selected = self.pin(&request)?;
        let model = self.model().await?;
        if self.pin(&request)? != selected {
            return Err(Error::Stale.into());
        }
        Ok(self.launch(Ok(request), model, selected).await?)
    }
    fn pin(&self, request: &Request) -> Result<HashMap<CardId, Page>> {
        if request.selected.len() > zephium_core::work::context::MAX_CONTEXT_ITEMS {
            return Err(Error::Capacity);
        }
        let s = self.visible.0.lock().map_err(|_| Error::Unavailable)?;
        let mut selected = HashMap::new();
        for selection in &request.selected {
            let id = &selection.card;
            if s.window.cards.get(id) != Some(&selection.changed) {
                return Err(Error::Stale);
            }
            if s.window.pages.contains(id) {
                selected.insert(selection.card, *s.shown.get(id).ok_or(Error::Stale)?);
            }
        }
        Ok(selected)
    }
    pub async fn continue_run(&self, key: Key) -> std::result::Result<Session, StartError> {
        self.check(key)?;
        let model = self.model().await?;
        Ok(self.launch(Err(key), model, HashMap::new()).await?)
    }
    fn check(&self, key: Key) -> Result<()> {
        self.current()?;
        if key.scope() != self.scope {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub async fn document(&self, card: CardId) -> Result<Document> {
        self.current()?;
        self.service(mpsc::channel(1).0, HashMap::new())
            .document(self.scope, card)
            .await
    }
    pub async fn progress(&self, key: Key) -> Result<(Vec<String>, Vec<Activity>)> {
        self.check(key)?;
        self.service(mpsc::channel(1).0, HashMap::new())
            .progress(key)
            .await
    }
    pub async fn history(&self, key: Key) -> Result<Vec<Activity>> {
        self.check(key)?;
        self.service(mpsc::channel(1).0, HashMap::new())
            .history(key)
            .await
    }
    /// Reopen a closed answer without resolving or calling a model.
    pub async fn adjust(&self, key: Key, id: u16, value: i64) -> Result<Vec<Event>> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        let View::Task(task) = self.product.read(self.scope, Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        if !task.state.closed() {
            return Err(Error::Stale);
        }
        self.service(mpsc::channel(1).0, HashMap::new())
            .resume(key)
            .await?
            .adjust(id, value)
            .await
    }
    pub async fn rewrite(&self, key: Key) -> Result<()> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        let View::Task(task) = self.product.read(self.scope, Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        if task.state != p::TaskState::Done {
            return Err(Error::Stale);
        }
        self.service(mpsc::channel(1).0, HashMap::new())
            .resume(key)
            .await?
            .rewrite()
            .await
    }
    async fn launch(
        &self,
        input: std::result::Result<Request, Key>,
        model: LeadModel,
        selected: HashMap<CardId, Page>,
    ) -> Result<Session> {
        self.current()?;
        let (tx, events) = mpsc::channel(512);
        let terminal = tx
            .clone()
            .try_reserve_owned()
            .map_err(|_| Error::Capacity)?;
        let service = self.service(tx.clone(), selected);
        // Reserve a worker before creating durable state. The capacity
        // refusal must never strand a running task without its session.
        let (start, ready) = oneshot::channel();
        let runs = self.clone();
        let shutdown = self.jobs.until_disabled(true);
        let task = async move {
            let begin = async {
                runs.current()?;
                match input {
                    Ok(request) => {
                        let run = service.start(runs.scope, request).await?;
                        let owner = runs.claim(run.key().run)?;
                        Ok((run, owner))
                    }
                    Err(key) => {
                        let owner = runs.claim(key.run)?;
                        Ok((service.resume(key).await?, owner))
                    }
                }
            };
            let (mut run, owner) = match begin.await {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = start.send(Err(error));
                    return;
                }
            };
            let (adjustments, mut changes) = mpsc::channel(8);
            let session = Session {
                key: run.key(),
                control: run.control(),
                events,
                adjustments,
            };
            let control = run.control();
            if start.send(Ok(session)).is_err()
                || *runs.jobs.stopping.borrow()
                || !runs.jobs.enabled(true)
            {
                let _ = control.pause();
            }
            let drive = async {
                let emit = |event| {
                    tx.try_send(Update::Agent(event))
                        .map_err(|_| Error::Capacity)
                };
                while !run.status_now().closed() && run.status_now() != p::TaskState::Waiting {
                    if let Ok((id, n, reply)) = changes.try_recv() {
                        let result = run.adjust(id, n).await;
                        let _ = reply.send(result.as_ref().map(|_| ()).map_err(|e| *e));
                        for event in result? {
                            emit(event)?;
                        }
                    }
                    for event in run.advance(&model).await? {
                        emit(event)?;
                    }
                }
                Ok(run.status_now())
            };
            tokio::pin!(drive);
            let cancel = async {
                tokio::select! {
                    _ = shutdown => {},
                    _ = tx.closed() => {},
                }
            };
            let result = tokio::select! {
                result = &mut drive => result,
                _ = cancel => {
                    let _ = control.pause();
                    tokio::time::timeout(Duration::from_secs(16),drive).await.unwrap_or(Err(Error::Unknown))
                }
            };
            drop(owner);
            terminal.send(Update::End(result));
        };
        self.jobs.spawn(task).map_err(|_| Error::Capacity)?;
        ready.await.map_err(|_| Error::Unavailable)?
    }
}

impl w::Checkpoints for Host {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        if key.scope() != self.runs.scope {
            return Err(Error::Invalid);
        }
        self.runs.product.load(key).await
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        if key.scope() != self.runs.scope {
            return Err(Error::Invalid);
        }
        self.runs.product.replace(key, previous, bytes).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_presented_matching_partition_can_hold_an_action() {
        let visible = Visible::default();
        let card = CardId::from((1 << 127) | 42);
        let other = CardId::from(42);
        let scope = Scope {
            profile: 1.into(),
            space: 2.into(),
            workspace: Some(3.into()),
        };
        visible.bind(Arc::new(Window {
            scope: Some(scope),
            cards: [(card, 5), (other, 5)].into(),
            pages: [card, other].into(),
            anonymous: [card, other].into(),
        }));
        visible.active(true);
        let item = ItemId::generate();
        assert!(visible.history_scope(card).is_none());
        assert!(visible.history_scope(CardId::from(1)).is_none());
        let page = || visible.page(scope, card, Some(5));
        visible.present(card, item, 6, false);
        assert!(page().is_none());
        visible.present(card, item, 6, true);
        let presented = page().unwrap();
        assert!(visible.page(scope, other, Some(5)).is_none());
        assert!(visible.page(scope, card, Some(7)).is_none());
        visible.touched(item);
        assert!(page().is_some_and(|p| p != presented));
        let touched = page();
        visible.active(false);
        assert!(page().is_none());
        visible.active(true);
        assert!(page() != touched);
        visible.revoke(item);
        assert!(page().is_none());
    }
}
