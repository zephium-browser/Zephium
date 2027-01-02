//! Profile-scoped runs. Only the product worker writes checkpoints.
mod owner;
pub(crate) use owner::Book;
pub(super) use owner::{recover, AtWork};
pub use owner::{DecisionView, Fate, Line, RunAsk, RunView, RunsView};
mod beside;
mod browser;
pub mod desk;
mod guest;
pub(crate) mod hands;
pub(super) mod known;
mod pages;
mod real;
mod reply;
#[cfg(any(test, feature = "pages-check"))]
pub mod saved;
pub(super) use guest::Guests;
pub use pages::public_page;
pub(super) use real::Sites;
mod model;
pub(crate) use model::{local_address, local_service};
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
use crate::door::Product;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
#[cfg(test)]
use zephium_core::ids::ItemId;
use zephium_core::ports::engine::Partition;
use zephium_engine::{page_reader, WebviewEngine};
pub use zephium_product::workspace::blocks;
pub use zephium_product::workspace::hands as own;
pub use zephium_product::workspace::{
    currency, regional, regional_english, Activity, Asks, Block, Cell, Control, ControlFormat,
    Document, Effect, Error, Event, Fetch, Input, Key, Op, Output, Part, Permission, Picked, Reply,
    Request, Result, Said, Selection, Source,
};
pub use zephium_product::workspace::{
    spoken, taken, Basis, By, Chapter, Cost, Costs, Day, Drawn, Hand, Item, Known, Layout, Leg,
    Place, Road, Row, Section, Shows, Span, Spot, Stands, Stop, Style, Thing, Travel, Wait, Words,
    MOST_WORDS,
};
use zephium_product::{
    self as p,
    workspace::{self as w, LeadModel},
    CardId, Query, ResourceId, Scope, View,
};
use zephium_store::SqliteStore;

pub use crate::door::presentation::Window;
pub(crate) use crate::door::presentation::{Page, Presentation};

#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    NotSetUp,
    SignIn,
    /// The person turned the agent off.
    Off,
    Run(Error),
}
impl From<Error> for StartError {
    fn from(e: Error) -> Self {
        Self::Run(e)
    }
}

/// The run says that it waits for a page, until this is dropped.
pub(crate) struct NeedsPage(CardId, Option<mpsc::OwnedPermit<Update>>);
impl NeedsPage {
    // Reserves its closing event too, so cancellation cannot leave a prompt.
    pub(crate) fn say(card: CardId, events: &mpsc::Sender<Update>) -> Result<Self> {
        let permit = events
            .clone()
            .try_reserve_owned()
            .map_err(|_| Error::Capacity)?;
        events
            .try_send(Update::NeedsPage(card, true))
            .map_err(|_| Error::Capacity)?;
        Ok(Self(card, Some(permit)))
    }
}
impl Drop for NeedsPage {
    fn drop(&mut self) {
        if let Some(permit) = self.1.take() {
            permit.send(Update::NeedsPage(self.0, false));
        }
    }
}

pub enum Update {
    NeedsPage(CardId, bool),
    Found(CardId, usize),
    /// The agent is waiting to read this page: it reads only what is on screen.
    Show(CardId),
    Responding,
    Agent(Event),
    /// A page a program from outside opened is there. True once what was
    /// asked of it last is done, and nothing else was asked since.
    Resting(bool),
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
    /// The work of a program from outside, with a switch of its own.
    outside: bool,
    visible: Presentation,
    product: Product,
    engine: Arc<WebviewEngine>,
    jobs: Arc<workflows::Jobs>,
    partition: Partition,
    search: Search,
    store: Arc<SqliteStore>,
    media: zephium_store::MediaStore,
    hands: Option<Arc<hands::Hands>>,
}
pub(super) fn asks_deeper(question: &str) -> bool {
    let words = question.trim_start().to_ascii_lowercase();
    let words = words
        .strip_prefix("can you ")
        .or_else(|| words.strip_prefix("could you "))
        .unwrap_or(&words);
    let words = words.strip_prefix("please ").unwrap_or(words);
    words.strip_prefix("look deeper").is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with([':', ','])
            || [" into ", " at ", " for ", " on "]
                .iter()
                .any(|prefix| rest.starts_with(prefix))
    })
}

pub(super) fn agent_search(
    query: String,
    deeper: &std::sync::atomic::AtomicBool,
) -> zephium_search::Request {
    use zephium_search::{Depth, Kind, Mode, Request};
    let mut request = Request::new(query, Mode::Everything);
    request.parts = vec![Kind::Web];
    if deeper.swap(false, std::sync::atomic::Ordering::AcqRel) {
        request.depth = Depth::Deeper;
    }
    request
}

struct Host {
    question: Option<String>,
    runs: Runs,
    offers: Mutex<Vec<browser::Offer>>,
    deeper: std::sync::atomic::AtomicBool,
    readers: Mutex<HashMap<CardId, zephium_search::ResultReader>>,
    /// The latest search as it came, before the canvas kept part of it.
    found: Mutex<Option<zephium_search::Subject>>,
    selected: HashMap<CardId, Page>,
    events: mpsc::Sender<Update>,
    web: pages::Web,
}
struct Owner {
    visible: Presentation,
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
        visible: Presentation,
        product: Product,
        engine: Arc<WebviewEngine>,
        jobs: Arc<workflows::Jobs>,
        partition: Partition,
        search: Search,
        (store, media): (Arc<SqliteStore>, zephium_store::MediaStore),
    ) -> Option<Self> {
        let scope = visible.0.lock().ok()?.window.scope?;
        if scope.profile != partition.profile() || scope.workspace.is_none() {
            return None;
        }
        Some(Self {
            scope,
            outside: false,
            visible,
            product,
            engine,
            jobs,
            partition,
            search,
            store,
            media,
            hands: None,
        })
    }
    /// Whether the person lets the agent work at all.
    fn allowed(&self) -> std::result::Result<(), StartError> {
        if self.jobs.enabled(true) {
            Ok(())
        } else {
            Err(StartError::Off)
        }
    }
    fn current(&self) -> Result<()> {
        let on = if self.outside {
            self.jobs.guests()
        } else {
            self.jobs.enabled(true)
        };
        if self.scope.profile != self.partition.profile() || *self.jobs.stopping.borrow() || !on {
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
    /// Runs as they are kept, with nothing under way to tell anyone about.
    fn at_rest(&self) -> w::RunService<Host> {
        let nobody = mpsc::channel(1).0;
        self.service(None, nobody, HashMap::new(), false, Default::default())
    }
    fn service(
        &self,
        question: Option<String>,
        events: mpsc::Sender<Update>,
        selected: HashMap<CardId, Page>,
        deeper: bool,
        held: pages::Held,
    ) -> w::RunService<Host> {
        self.product.runs(Arc::new(
            self.host(question, events, selected, deeper, held),
        ))
    }
    fn host(
        &self,
        question: Option<String>,
        events: mpsc::Sender<Update>,
        selected: HashMap<CardId, Page>,
        deeper: bool,
        held: pages::Held,
    ) -> Host {
        Host {
            question,
            runs: self.clone(),
            events,
            selected,
            offers: Mutex::default(),
            deeper: deeper.into(),
            readers: Mutex::default(),
            found: Mutex::default(),
            web: pages::Web::by(self.search.routes.clone(), held),
        }
    }
    async fn start_request(
        &self,
        request: Request,
        base: p::Revision,
    ) -> std::result::Result<Session, StartError> {
        self.allowed()?;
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
        Ok(self.launch(Ok((request, base)), model, selected).await?)
    }
    fn pin(&self, request: &Request) -> Result<HashMap<CardId, Page>> {
        if request.selected.len() > zephium_core::work::context::MAX_CONTEXT_ITEMS {
            return Err(Error::Capacity);
        }
        let s = self.visible.0.lock().map_err(|_| Error::Unavailable)?;
        let mut selected = HashMap::new();
        // What a task brings is the person's choice too, also where its
        // workspace is not the one they look at now.
        if self.product.assignment().is_some() && s.window.scope != Some(self.scope) {
            return Ok(selected);
        }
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
                } else if selection.quote.is_some()
                    || request.beside && request.selected.first().is_some_and(|s| s.card == *id)
                {
                    return Err(Error::Stale);
                }
            }
        }
        Ok(selected)
    }
    /// What these pages say to a question, in two sentences of ours. It is no
    /// run: one call that somebody asked for, and nothing of it is kept.
    pub async fn brief(
        &self,
        question: &str,
        pages: &[(String, String)],
    ) -> Option<Vec<zephium_product::workspace::Sentence>> {
        self.allowed().ok()?;
        let disabled = self.jobs.until_disabled(true);
        tokio::select! {
            biased;
            _ = disabled => None,
            said = async {
                let model = self.model().await.ok()?;
                let said = zephium_product::workspace::brief(&model, question, pages);
                said.await.ok()
            } => said,
        }
    }
    async fn continue_run(
        &self,
        key: Key,
        reply: Option<Reply>,
    ) -> std::result::Result<Session, StartError> {
        self.allowed()?;
        self.check(key)?;
        let mut stop = self.jobs.stopping.subscribe();
        let model = tokio::select! {
            _ = stop.wait_for(|b| *b) => return Err(Error::Stale.into()),
            result = self.model() => result?,
        };
        Ok(self
            .launch(Err((key, reply)), model, HashMap::new())
            .await?)
    }
    fn check(&self, key: Key) -> Result<()> {
        self.current()?;
        if super::Profile::admit(
            p::authority::Caller::Agent(key),
            &p::authority::Ask::Run(self.scope),
        ) != p::authority::Decision::Allowed
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub async fn document(&self, card: CardId) -> Result<Document> {
        self.current()?;
        self.at_rest().document(self.scope, card).await
    }
    /// Load only the public page image saved with this option. The view
    /// supplies a block identity, never an address from model output.
    pub async fn listing_picture(&self, card: CardId, block: u16) -> Result<Vec<u8>> {
        let document = self.document(card).await?;
        let url = document
            .listing(block)
            .and_then(|v| v.picture)
            .ok_or(Error::Missing)?;
        let address = url::Url::parse(url).map_err(|_| Error::Invalid)?;
        if !self.allowed_site(address.as_str()) || !pages::public_page(&address) {
            return Err(Error::Invalid);
        }
        self.current()?;
        if !self.rules().unrestricted() {
            return Err(Error::Unavailable);
        }
        let web = pages::Web::by(self.search.routes.clone(), Default::default());
        let bytes = tokio::time::timeout(Duration::from_secs(8), web.picture(address))
            .await
            .map_err(|_| Error::Unavailable)??;
        if self
            .document(card)
            .await?
            .listing(block)
            .and_then(|v| v.picture)
            != Some(url)
        {
            return Err(Error::Stale);
        }
        self.current()?;
        Ok(bytes)
    }
    pub async fn progress(&self, key: Key) -> Result<(Vec<String>, Vec<Activity>)> {
        self.check(key)?;
        self.at_rest().progress(key).await
    }
    pub(super) async fn talk(&self, key: Key) -> Result<w::Talk> {
        self.check(key)?;
        self.at_rest().talk(key).await
    }
    pub async fn serves(&self, key: Key) -> Result<Vec<(CardId, usize)>> {
        self.check(key)?;
        self.at_rest().serves(key).await
    }
    pub async fn history(&self, key: Key) -> Result<Vec<Activity>> {
        self.check(key)?;
        self.at_rest().history(key).await
    }
    /// Reopen a closed answer without resolving or calling a model.
    async fn adjust(&self, key: Key, id: u16, value: i64) -> Result<Vec<Event>> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        let View::Task(task) = self.product.read(self.scope, Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        if !task.state.closed() {
            return Err(Error::Stale);
        }
        self.at_rest().resume(key).await?.adjust(id, value).await
    }
    /// What the person changes in a finished answer themselves.
    async fn by_hand(&self, key: Key, hand: &Hand) -> Result<()> {
        self.check(key)?;
        let service = self.at_rest();
        // One from outside may still be at work. What was kept last decides.
        if service.outside(key).await? {
            return service.by_hand(key, hand).await;
        }
        let _owner = self.claim(key.run)?;
        service.resume(key).await?.by_hand(hand).await
    }
    async fn undone(&self, key: Key, many: usize) -> Result<()> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        self.at_rest().resume(key).await?.undone(many).await
    }
    /// They want nothing more of what it asked them about.
    async fn drop_question(&self, key: Key) -> Result<()> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        let at = self.product.snapshot(key.scope()).await?.revision;
        let dropped = p::Intent::SetRun {
            run: key.run,
            state: p::TaskState::Cancelled,
            result: None,
        };
        self.product.submit(key.scope(), at, dropped).await?;
        Ok(())
    }
    async fn on_road(&self, key: Key, change: Travel) -> Result<()> {
        self.check(key)?;
        let _owner = self.claim(key.run)?;
        self.at_rest().resume(key).await?.on_road(change).await
    }
    async fn launch(
        &self,
        input: std::result::Result<(Request, p::Revision), (Key, Option<Reply>)>,
        model: LeadModel,
        selected: HashMap<CardId, Page>,
    ) -> Result<Session> {
        self.current()?;
        let (tx, events) = mpsc::channel(512);
        let terminal = tx
            .clone()
            .try_reserve_owned()
            .map_err(|_| Error::Capacity)?;
        let held = pages::Held::default();
        // Only the person's starting question can authorize one deeper search.
        let deeper =
            input.as_ref().is_ok_and(|(r, _)| asks_deeper(&r.words)) && self.search.offers_deeper();
        let question = input
            .as_ref()
            .ok()
            .filter(|(r, _)| r.beside)
            .map(|(r, _)| r.words.clone());
        let service = self.service(question, tx.clone(), selected, deeper, held.clone());
        // Reserve a worker before creating durable state. The capacity
        // refusal must never strand a running task without its session.
        let (start, ready) = oneshot::channel();
        let runs = self.clone();
        let shutdown = self.jobs.until_disabled(true);
        let task = async move {
            let begin = async {
                runs.current()?;
                match input {
                    Ok((request, base)) => {
                        let run = service.start_at(runs.scope, request, base).await?;
                        let owner = runs.claim(run.key().run)?;
                        Ok((run, owner))
                    }
                    Err((key, reply)) => {
                        let owner = runs.claim(key.run)?;
                        let run = match reply {
                            Some(words) => service.reply(key, words).await?,
                            None => service.resume(key).await?,
                        };
                        Ok((run, owner))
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
                    held.hear(&event);
                    tx.try_send(Update::Agent(event))
                        .map_err(|_| Error::Capacity)
                };
                while !run.status_now().closed()
                    && run.status_now() != p::TaskState::Waiting
                    && !run.waits()
                {
                    if let Ok((id, n, reply)) = changes.try_recv() {
                        let result = run.adjust(id, n).await;
                        let _ = reply.send(result.as_ref().map(|_| ()).map_err(|e| *e));
                        for event in result? {
                            emit(event)?;
                        }
                    }
                    let before = run.answer_card();
                    let events = run.advance(&model).await;
                    // A final checkpoint can leave a cited explanation of a
                    // pause. Tell the view which document to load on End.
                    if events.is_err()
                        && before.is_none()
                        && run.status_now() == p::TaskState::Waiting
                        && let Some((id, _)) = run.answer_card()
                    {
                        emit(Event::Step(Activity::Answer(id)))?;
                    }
                    for event in events? {
                        if matches!(event, Event::Text(_)) {
                            tx.send(Update::Agent(event))
                                .await
                                .map_err(|_| Error::Stale)?;
                        } else {
                            emit(event)?;
                        }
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
        let visible = Presentation::default();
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
        let visible = Presentation::default();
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
    #[tokio::test]
    async fn a_search_says_that_it_needs_a_window_and_goes_on_in_it() {
        let visible = Presentation::default();
        let card = CardId::generate();
        let (tx, mut rx) = mpsc::channel(4);
        let wait = visible.until_window(card, &tx);
        tokio::pin!(wait);
        tokio::select! {
            _ = &mut wait => panic!("there is no window"),
            event = rx.recv() => assert!(matches!(event, Some(Update::NeedsPage(id, true)) if id == card)),
        }
        visible.bind(Arc::new(Window {
            scope: Some(Scope {
                profile: 1.into(),
                space: 2.into(),
                workspace: Some(3.into()),
            }),
            ..Window::default()
        }));
        wait.await.unwrap();
        assert!(matches!(rx.try_recv(), Ok(Update::NeedsPage(id, false)) if id == card));
        // With a window it says nothing.
        visible.until_window(card, &tx).await.unwrap();
        assert!(rx.try_recv().is_err());
        // Once nobody listens any more it ends.
        visible.close();
        drop(rx);
        assert_eq!(visible.until_window(card, &tx).await, Err(Error::Capacity));
    }
    #[test]
    fn a_page_is_held_only_while_its_window_is_shown() {
        let visible = Presentation::default();
        let card = CardId::generate();
        let window = |cards| Window {
            cards,
            ..Window::default()
        };
        visible.bind(Arc::new(window([(card, 1)].into())));
        visible.hold(card, true);
        assert!(!visible.holds(card));
        visible.active(true);
        assert!(visible.holds(card));
        visible.hold(card, false);
        assert!(!visible.holds(card));
        visible.hold(card, true);
        visible.bind(Arc::new(window(Default::default())));
        assert!(!visible.holds(card));
    }
    #[test]
    fn only_a_presented_matching_partition_can_hold_an_action() {
        let visible = Presentation::default();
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
