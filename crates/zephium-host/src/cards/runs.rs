//! Profile-scoped runs. Only the product worker writes checkpoints.
mod owner;
pub(super) use owner::recover;
pub(crate) use owner::Book;
pub use owner::{Fate, RunAsk, RunView, RunsView};
mod browser;
mod pages;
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
    readers: HashMap<ItemId, usize>,
    /// Pages whose view died and were not loaded again.
    stopped: HashSet<CardId>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    item: ItemId,
    epoch: u64,
    serial: u64,
    anonymous: bool,
}
#[derive(Clone, Default)]
pub(super) struct Visible(Arc<Mutex<State>>, watch::Sender<()>);
struct ReadingPage(Visible, ItemId);
impl Drop for ReadingPage {
    fn drop(&mut self) {
        let Visible(state, _) = &self.0;
        if let Ok(mut s) = state.lock()
            && let Some(n) = s.readers.get_mut(&self.1)
        {
            *n -= 1;
            if *n == 0 {
                s.readers.remove(&self.1);
            }
        }
    }
}
impl Visible {
    fn reading(&self, page: Page) -> Result<ReadingPage> {
        let mut s = self.0.lock().map_err(|_| Error::Stale)?;
        if !s.active || !s.shown.values().any(|p| *p == page) {
            return Err(Error::Stale);
        }
        *s.readers.entry(page.item).or_default() += 1;
        Ok(ReadingPage(self.clone(), page.item))
    }
    pub(super) fn in_use(&self, item: ItemId) -> bool {
        self.0
            .lock()
            .map_or(true, |s| s.readers.contains_key(&item))
    }
    pub fn bind(&self, window: Arc<Window>) {
        if let Ok(mut s) = self.0.lock() {
            if s.window.scope != window.scope {
                s.shown.clear()
            }
            s.shown.retain(|card, p| {
                window.cards.contains_key(card) && window.anonymous.contains(card) == p.anonymous
            });
            s.stopped.retain(|card| window.cards.contains_key(card));
            s.window = window;
        }
        self.1.send_replace(());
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
        self.1.send_replace(());
    }
    pub fn close(&self) {
        self.bind(Arc::default());
        self.active(false)
    }
    pub fn revoke(&self, item: ItemId) {
        if let Ok(mut s) = self.0.lock() {
            s.shown.retain(|_, p| p.item != item)
        }
        self.1.send_replace(());
    }
    pub fn stopped(&self, card: CardId) {
        if let Ok(mut s) = self.0.lock() {
            s.stopped.insert(card);
        }
        self.1.send_replace(());
    }
    /// Ends when the page's view has died: nothing more comes from it.
    async fn until_stopped(&self, card: CardId) {
        let mut shown = self.1.subscribe();
        while self.0.lock().is_ok_and(|s| !s.stopped.contains(&card)) {
            if shown.changed().await.is_err() {
                return std::future::pending().await;
            }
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
            s.stopped.remove(&card);
            s.shown.insert(card, page);
        }
        self.1.send_replace(());
    }
    // A signed-in read needs the exact card a person can currently see.
    // Reserve its closing event too, so cancellation cannot leave a prompt.
    async fn wait_for_page(
        &self,
        scope: Scope,
        card: CardId,
        revision: p::Revision,
        events: &mpsc::Sender<Update>,
    ) -> Result<()> {
        struct Waiting(CardId, Option<mpsc::OwnedPermit<Update>>);
        impl Drop for Waiting {
            fn drop(&mut self) {
                if let Some(permit) = self.1.take() {
                    permit.send(Update::NeedsPage(self.0, false));
                }
            }
        }
        let mut shown = self.1.subscribe();
        let mut waiting = Waiting(card, None);
        loop {
            if self.page(scope, card, Some(revision)).is_some() {
                return Ok(());
            }
            {
                let state = self.0.lock().map_err(|_| Error::Stale)?;
                if state.window.scope == Some(scope)
                    && state.window.cards.get(&card) != Some(&revision)
                {
                    return Err(Error::Stale);
                }
            }
            if waiting.1.is_none() {
                let permit = events
                    .clone()
                    .try_reserve_owned()
                    .map_err(|_| Error::Capacity)?;
                events
                    .try_send(Update::NeedsPage(card, true))
                    .map_err(|_| Error::Capacity)?;
                waiting.1 = Some(permit);
            }
            shown.changed().await.map_err(|_| Error::Stale)?;
        }
    }
    fn knows(&self, scope: Scope, card: CardId) -> bool {
        self.0
            .lock()
            .is_ok_and(|s| s.window.scope == Some(scope) && s.window.cards.contains_key(&card))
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
    NeedsPage(CardId, bool),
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
    web: pages::Web,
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
        if self.scope.profile != self.partition.profile()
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
        if !self.visible.active_scope(self.scope) {
            return Err(Error::Stale);
        }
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
                web: pages::Web::default(),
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
        let mut stop = self.jobs.stopping.subscribe();
        let model = tokio::select! {
            _ = stop.wait_for(|b| *b) => return Err(Error::Stale.into()),
            result = self.model() => result?,
        };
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
            if s.window.scope != Some(self.scope)
                || s.window.cards.get(id) != Some(&selection.changed)
            {
                return Err(Error::Stale);
            }
            if s.window.pages.contains(id) {
                if let Some(page) = s.shown.get(id) {
                    selected.insert(selection.card, *page);
                } else if selection.quote.is_some() {
                    return Err(Error::Stale);
                }
            }
        }
        Ok(selected)
    }
    pub async fn continue_run(&self, key: Key) -> std::result::Result<Session, StartError> {
        self.check(key)?;
        let mut stop = self.jobs.stopping.subscribe();
        let model = tokio::select! {
            _ = stop.wait_for(|b| *b) => return Err(Error::Stale.into()),
            result = self.model() => result?,
        };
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
                biased;
                result = &mut drive => result,
                _ = cancel => {
                    let _ = control.pause();
                    tokio::time::timeout(Duration::from_secs(5), drive).await.unwrap_or(Err(Error::Unknown))
                }
            };
            if *runs.jobs.stopping.borrow() && result.is_err() {
                runs.jobs
                    .unsaved
                    .store(true, std::sync::atomic::Ordering::Release);
            }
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
    #[tokio::test]
    async fn a_page_that_died_is_let_go_at_once() {
        let visible = Visible::default();
        let (card, other) = (CardId::generate(), CardId::generate());
        visible.bind(Arc::new(Window {
            cards: [(card, 1), (other, 1)].into(),
            ..Default::default()
        }));
        let soon = std::time::Duration::from_millis(20);
        visible.stopped(other);
        assert!(tokio::time::timeout(soon, visible.until_stopped(card))
            .await
            .is_err());
        let (_, gone) = tokio::join!(
            async { visible.stopped(card) },
            tokio::time::timeout(soon * 50, visible.until_stopped(card))
        );
        gone.unwrap();
    }

    #[tokio::test]
    async fn a_hidden_read_waits_for_its_own_scope_and_blocks_discard() {
        let visible = Visible::default();
        let card = CardId::generate();
        let scope = Scope {
            profile: 1.into(),
            space: 2.into(),
            workspace: Some(3.into()),
        };
        let binding = |workspace| {
            Arc::new(Window {
                scope: Some(Scope { workspace, ..scope }),
                cards: [(card, 5)].into(),
                pages: [card].into(),
                anonymous: Default::default(),
            })
        };
        visible.bind(binding(Some(4.into())));
        visible.active(true);
        let item = ItemId::generate();
        visible.present(card, item, 6, false);
        let (tx, mut rx) = mpsc::channel(4);
        let wait = visible.wait_for_page(scope, card, 5, &tx);
        tokio::pin!(wait);
        tokio::select! {
            _ = &mut wait => panic!("a different workspace disclosed its page"),
            event = rx.recv() => assert!(matches!(event, Some(Update::NeedsPage(id, true)) if id == card)),
        }
        visible.bind(binding(scope.workspace));
        visible.present(card, item, 7, false);
        wait.await.unwrap();
        assert!(matches!(rx.try_recv(), Ok(Update::NeedsPage(id, false)) if id == card));
        let lease = visible
            .reading(visible.page(scope, card, Some(5)).unwrap())
            .unwrap();
        visible.revoke(item);
        assert!(visible.in_use(item));
        drop(lease);
        assert!(!visible.in_use(item));
        assert_eq!(
            visible.wait_for_page(scope, card, 4, &tx).await,
            Err(Error::Stale)
        );
    }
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
