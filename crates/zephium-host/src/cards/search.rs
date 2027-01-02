mod looks;
mod owner;
pub use owner::*;
mod over;
mod rates;
mod steps;
pub use steps::{Guide, Visit};
mod drawn;
mod tiles;
use super::*;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};
use zephium_core::{
    geometry::Rect,
    ids::ItemId,
    product::{self, Change, FieldEntry, FieldTarget, Intent, Open, Origin, Scope},
    search::{remote_query_allowed, SearchEngine},
    thing,
};
use zephium_product::workspace::blocks::{self, Sight};
use zephium_public_fetch::RouteSource;
use zephium_search::{
    asks_about_cookies, come, inspect_results, Access, Come, ConfiguredServer, Depth, Field,
    HiddenPage, Offers, PageFailure, Reading, Request, ResultReader, ResultsInspection,
    ResultsPage, ResultsSource, Source, Subject, Suggestion, WebSuggestions,
};

/// How long rows that are there wait for what belongs to them.
const FILLING: Duration = Duration::from_millis(900);

/// How long the page of an engine has to refuse its cookies and go on.
const REFUSING: Duration = Duration::from_millis(3000);

/// This one soon wants to see a person, and then it is the person's own next
/// search there that has to prove itself.
const DOUBTS: SearchEngine = SearchEngine::Google;

/// Who is asked for an agent, one after the other: the person's own engine
/// first, if it is not one that comes to doubt them for it.
fn asked_by_agents(own: SearchEngine) -> Vec<SearchEngine> {
    let free = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Bing,
        SearchEngine::Brave,
    ];
    let (first, last) = match own {
        DOUBTS => (None, Some(own)),
        _ => (Some(own), None),
    };
    let others = free.into_iter().filter(|engine| *engine != own);
    first.into_iter().chain(others).chain(last).collect()
}

/// Result pages an agent has open at once. More wait their turn.
const AGENT_READS: usize = 3;
/// How long an agent leaves an engine alone that shut it out.
const SHUT_OUT: Duration = Duration::from_secs(20 * 60);

/// What is read now, how agents share it, and word of each that ended.
#[derive(Default, Clone)]
pub(super) struct HiddenReads {
    slots: Arc<Mutex<HashMap<ItemId, Slot>>>,
    agents: Arc<Agents>,
    ended: Arc<tokio::sync::Notify>,
    /// Single reads of a page the person has open. Everything else such a
    /// page tells goes to its window.
    open: Arc<Mutex<HashMap<DocumentReadId, oneshot::Sender<OpenRead>>>>,
}

type OpenRead = Result<zephium_core::ports::engine::DocumentSnapshot, DocumentReadRefusal>;

struct Agents {
    turns: Arc<tokio::sync::Semaphore>,
    shut: Mutex<Vec<(SearchEngine, tokio::time::Instant)>>,
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            turns: Arc::new(tokio::sync::Semaphore::new(AGENT_READS)),
            shut: Default::default(),
        }
    }
}

/// Whom a results page is read for. An agent never takes the person's place.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Person,
    /// More of a search the person is looking at.
    More,
    Agent,
}

struct Slot {
    events: async_channel::Sender<EngineEvent>,
    yield_slot: Option<oneshot::Receiver<()>>,
    of: For,
}

impl HiddenReads {
    pub(super) fn route(&self, event: &EngineEvent) -> bool {
        use EngineEvent::*;
        if let DocumentRead { read, result, .. } = event {
            let asked = self.open.lock().ok();
            if let Some(asked) = asked.and_then(|mut open| open.remove(read)) {
                let _ = asked.send(result.clone());
                return true;
            }
        }
        let id = match event {
            UrlChanged { id, .. } | TitleChanged { id, .. } => {
                // A background read has no chrome, visit or address to publish.
                return self.slots.lock().is_ok_and(|slots| slots.contains_key(id));
            }
            PresentationPending { id, .. }
            | DocumentRead { id, .. }
            | LoadingChanged { id, loading: false }
            | ViewCreationFailed { id }
            | Crashed { id }
            | NavigationFailureReported { id, .. }
            | NavigationBlocked { id, .. } => id,
            _ => return false,
        };
        let Ok(map) = self.slots.lock() else {
            return false;
        };
        let Some(Slot { events: tx, .. }) = map.get(id) else {
            return false;
        };
        if tx.try_send(event.clone()).is_err() {
            tx.close();
        }
        true
    }

    /// The document of a page that is open, once.
    async fn once(&self, engine: &WebviewEngine, item: ItemId) -> Option<OpenRead> {
        /// Far from the numbers a page's own tools give their reads.
        static NEXT: AtomicU64 = AtomicU64::new(1 << 48);
        let read = DocumentReadId(NEXT.fetch_add(1, Ordering::Relaxed));
        let (send, came) = oneshot::channel();
        self.open.lock().ok()?.insert(read, send);
        let sent = engine.read_document(item, read) == NativeDispatch::Scheduled;
        let result = match sent {
            true => tokio::time::timeout(Duration::from_secs(3), came)
                .await
                .ok(),
            false => None,
        };
        if let Ok(mut open) = self.open.lock() {
            open.remove(&read);
        }
        result?.ok()
    }
}

struct Read {
    search: Search,
    id: ItemId,
    _released: oneshot::Sender<()>,
    _turn: Option<tokio::sync::OwnedSemaphorePermit>,
}
impl Read {
    async fn begin(
        this: &Search,
        url: &str,
        of: For,
        turn: Option<tokio::sync::OwnedSemaphorePermit>,
    ) -> Result<
        (
            Self,
            async_channel::Sender<EngineEvent>,
            async_channel::Receiver<EngineEvent>,
        ),
        PageFailure,
    > {
        let id = ItemId::generate();
        let (send, recv) = async_channel::bounded(16);
        let (released, wait) = oneshot::channel();
        let slot = Slot {
            events: send.clone(),
            yield_slot: (of == For::More).then_some(wait),
            of,
        };
        loop {
            let wait = {
                let mut reads = this
                    .hidden
                    .slots
                    .lock()
                    .map_err(|_| PageFailure::Unavailable)?;
                if !this.ready.load(Ordering::Acquire) {
                    return Err(PageFailure::Denied);
                }
                let people = reads.values().filter(|r| r.of != For::Agent).count();
                if of == For::Agent || people < 2 {
                    reads.insert(id, slot);
                    break;
                }
                if of == For::More {
                    return Err(PageFailure::Limit);
                }
                let old = reads
                    .values_mut()
                    .find(|r| r.yield_slot.is_some())
                    .ok_or(PageFailure::Limit)?;
                old.events.close();
                old.yield_slot.take().ok_or(PageFailure::Limit)?
            };
            // A new search takes precedence, but only after close was dispatched.
            let _ = wait.await;
        }
        let lease = Read {
            search: this.clone(),
            id,
            _released: released,
            _turn: turn,
        };
        if !this
            .engine
            .create_view(id, this.partition, url, Rect::new(0., 0., 1200., 900.))
        {
            return Err(PageFailure::Unavailable);
        }
        Ok((lease, send, recv))
    }
}
impl Drop for Read {
    fn drop(&mut self) {
        let _ = self.search.engine.close(self.id);
        if let Ok(mut reads) = self.search.hidden.slots.lock() {
            reads.remove(&self.id);
            self.search.hidden.ended.notify_waiters();
        }
    }
}

/// Only the app check can register a workflow page in an ephemeral partition.
/// The results fixture uses the same port and the normal document snapshot.
/// It never gets a workflow reader or a messaging channel.
#[cfg(debug_assertions)]
pub(super) fn check_results(partition: Partition) -> Option<String> {
    if !matches!(partition, Partition::Ephemeral(_)) {
        return None;
    }
    let port = std::env::var("ZEPHIUM_CHECK_PORT")
        .ok()?
        .parse::<u16>()
        .ok()?;
    let origin = format!("http://127.0.0.1:{port}");
    zephium_engine::workflow::workflow_allowed(partition, Some(&format!("{origin}/workflow")))
        .then(|| format!("{origin}/results"))
}

impl ResultsSource for Search {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let read = self.shown(url, For::Person);
        Box::pin(async move { read.await.map(|(page, _)| page) })
    }

    fn misread(&self, what: &'static str) {
        // A private window leaves nothing behind.
        if !matches!(self.partition, Partition::Ephemeral(_)) {
            crate::diagnostics::misread(what);
        }
    }

    fn illustrated(
        &self,
        url: url::Url,
        continuation: bool,
    ) -> Reading<Result<zephium_search::IllustratedPage, PageFailure>> {
        self.shown(url, if continuation { For::More } else { For::Person })
    }

    fn open(
        &self,
        url: url::Url,
        continuation: bool,
    ) -> Reading<Result<zephium_search::OpenResults, PageFailure>> {
        self.open_page(url, if continuation { For::More } else { For::Person })
    }
}

/// The same results pages, read for an agent.
struct ForAgent<'a>(&'a Search);

impl ResultsSource for ForAgent<'_> {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let read = self.0.shown(url, For::Agent);
        Box::pin(async move { read.await.map(|(page, _)| page) })
    }

    fn misread(&self, what: &'static str) {
        self.0.misread(what)
    }

    fn illustrated(
        &self,
        url: url::Url,
        _: bool,
    ) -> Reading<Result<zephium_search::IllustratedPage, PageFailure>> {
        self.0.shown(url, For::Agent)
    }
}

impl Search {
    fn shown(
        &self,
        url: url::Url,
        of: For,
    ) -> Reading<Result<zephium_search::IllustratedPage, PageFailure>> {
        let read = self.open_page(url, of);
        Box::pin(async move { read.await.map(|(page, _)| page) })
    }

    fn open_page(
        &self,
        url: url::Url,
        of: For,
    ) -> Reading<Result<zephium_search::OpenResults, PageFailure>> {
        let this = self.clone();
        let continuation = of == For::More;
        Box::pin(async move {
            let engine = SearchEngine::of_results_url(&url).ok_or(PageFailure::External)?;
            let query = url
                .query_pairs()
                .find(|(k, _)| k == "q")
                .ok_or(PageFailure::External)?
                .1
                .into_owned();
            if !engine.shows_results_for(&url, &query) {
                return Err(PageFailure::Denied);
            }
            let given = this.given.as_ref().filter(|_| !continuation);
            let given = given.and_then(|given| given.lock().ok()?.take());
            if let Some(page) = given.filter(|page| same_tab(&page.url, &url)) {
                zephium_search::check_results_url(engine, &page.url, &query)?;
                return Ok(((page, vec![]), None));
            }
            // A search typed into the first frame can precede both native
            // policy settlements. Keep the read cancellable during startup.
            if !this.ready.load(Ordering::Acquire) {
                super::wait_for_admission(this.admission.clone())
                    .await
                    .map_err(|_| PageFailure::Denied)?;
            }
            let turn = match of {
                For::Agent => Some(
                    this.hidden
                        .agents
                        .turns
                        .clone()
                        .acquire_owned()
                        .await
                        .map_err(|_| PageFailure::Unavailable)?,
                ),
                _ => None,
            };
            let started = tokio::time::Instant::now();
            if !this.ready.load(Ordering::Acquire) {
                return Err(PageFailure::Denied);
            }
            #[cfg(debug_assertions)]
            let fixture = (query == "Lume" && !this.private)
                .then(|| check_results(this.partition))
                .flatten();
            #[cfg(not(debug_assertions))]
            let fixture: Option<String> = None;
            let (lease, send, recv) =
                Read::begin(&this, fixture.as_deref().unwrap_or(url.as_str()), of, turn).await?;
            let id = lease.id;
            let mut lease = Some(lease);
            let mut stays = None;
            let read = async {
                let mut attempt = 0;
                let mut first_tile = None;
                let mut rows = None;
                // Give the default engine one bounded load.
                // Keep the same view through slow hydration and redirects.
                let primary = engine == SearchEngine::Google && !continuation;
                let budget = match (continuation, primary) {
                    (true, _) => 6,
                    (_, true) => 5,
                    _ => 7,
                };
                let (mut until, mut most) = (started + Duration::from_secs(budget), 32);
                let mut refusing = None;
                let wanted = zephium_search::tile_limit(engine, &url, continuation);
                let look = |attempt| {
                    let read = DocumentReadId(attempt);
                    let dispatch = if wanted > 0 && fixture.is_none() {
                        this.engine.read_hidden_results(id, read, wanted)
                    } else {
                        this.engine.read_document(id, read)
                    };
                    (dispatch == NativeDispatch::Scheduled)
                        .then_some(())
                        .ok_or(PageFailure::Unavailable)
                };
                loop {
                    match recv.recv().await.map_err(|_| PageFailure::Unavailable)? {
                        EngineEvent::PresentationPending { .. }
                        | EngineEvent::LoadingChanged { .. }
                            if attempt == 0 => {}
                        EngineEvent::PresentationPending { .. }
                        | EngineEvent::LoadingChanged { .. } => continue,
                        // A commit can reach the host just before the document-start script.
                        EngineEvent::DocumentRead {
                            read,
                            result:
                                Err(
                                    DocumentReadRefusal::Empty
                                    | DocumentReadRefusal::NotCommitted
                                    | DocumentReadRefusal::DocumentChanged
                                    | DocumentReadRefusal::Evaluation,
                                ),
                            ..
                        } if read == DocumentReadId(attempt)
                            && tokio::time::Instant::now() < until
                            && attempt < most =>
                        {
                            tokio::time::sleep(Duration::from_millis(90)).await;
                        }
                        EngineEvent::DocumentRead { read, result, .. }
                            if read == DocumentReadId(attempt) =>
                        {
                            let doc = result.map_err(|error| match error {
                                DocumentReadRefusal::Limit => PageFailure::Limit,
                                DocumentReadRefusal::NoView
                                | DocumentReadRefusal::CallbackDropped => PageFailure::Unavailable,
                                _ => PageFailure::Unreadable,
                            })?;
                            let page = ResultsPage {
                                url: match &fixture {
                                    Some(at) if *at == doc.url => url.clone(),
                                    Some(_) => return Err(PageFailure::External),
                                    None => url::Url::parse(&doc.url)
                                        .map_err(|_| PageFailure::External)?,
                                },
                                html: doc.html.0,
                                truncated: doc.truncated,
                            };
                            let asks = match zephium_search::check_results_url(
                                engine, &page.url, &query,
                            ) {
                                Ok(()) => asks_about_cookies(&page.html),
                                Err(PageFailure::Consent) => true,
                                Err(why) => return Err(why),
                            };
                            // The page refuses by itself and goes on to what
                            // was looked for, which then has its time.
                            if asks {
                                let now = tokio::time::Instant::now();
                                if now >= *refusing.get_or_insert(now + REFUSING) {
                                    return Err(PageFailure::Consent);
                                }
                                (until, most) = (now + Duration::from_secs(budget), attempt + 33);
                                tokio::time::sleep(Duration::from_millis(90)).await;
                                attempt += 1;
                                look(attempt)?;
                                continue;
                            }
                            // It names all of its pictures, so none is drawn.
                            if page.html.contains("</main><!--wall:") {
                                return Ok((page, vec![]));
                            }
                            #[cfg(feature = "pages-check")]
                            super::runs::saved::results(&query, &page.url, &page.html);
                            // The source validates and parses it off thread. Avoid
                            // parsing the whole page twice for readiness.
                            let come = if engine == SearchEngine::Google
                                && (continuation || wanted == 0)
                            {
                                come(&page.html)
                            } else {
                                Come::Nothing
                            };
                            let since = (come == Come::Filling)
                                .then(|| *rows.get_or_insert_with(tokio::time::Instant::now));
                            if matches!(come, Come::Whole | Come::Unknown)
                                || since.is_some_and(|since| since.elapsed() >= FILLING)
                            {
                                stays = Some((doc.url, doc.navigation));
                                return Ok((page, vec![]));
                            }
                            let words = query.clone();
                            let (page, inspection) = if since.is_some() {
                                let filling = ResultsInspection {
                                    pending: true,
                                    ..Default::default()
                                };
                                (page, filling)
                            } else {
                                tokio::task::spawn_blocking(move || {
                                    let inspection = inspect_results(&page, engine, &words);
                                    (page, inspection)
                                })
                                .await
                                .map_err(|_| PageFailure::Unavailable)?
                            };
                            // Wait briefly for neighbouring thumbnails, never for lazy
                            // images outside the viewport.
                            let partial = wanted > 0
                                && !inspection.tiles.is_empty()
                                && (inspection.tiles.len() >= wanted
                                    || attempt > *first_tile.get_or_insert(attempt));
                            // Give a committed but empty document a few frames to hydrate.
                            // Never reload it or keep polling a settled, unknown layout.
                            let over = tokio::time::Instant::now() >= until || attempt >= most;
                            if !inspection.pending || over || partial {
                                let is_tiled = wanted > 0 && !inspection.tiles.is_empty();
                                if let Some(lease) =
                                    lease.take_if(|_| fixture.is_none() && is_tiled)
                                {
                                    let capture = tiles::capture(
                                        lease,
                                        doc.url,
                                        doc.navigation,
                                        inspection.tiles,
                                        wanted,
                                    );
                                    return Ok(tiles::illustrate(page, started, capture).await);
                                }
                                return Ok((page, vec![]));
                            }
                            tokio::time::sleep(Duration::from_millis(if primary && wanted == 0 {
                                if attempt < 16 {
                                    40
                                } else {
                                    190
                                }
                            } else if first_tile.is_some() {
                                65
                            } else if attempt < 7 {
                                90
                            } else if attempt < 14 {
                                190
                            } else {
                                325
                            }))
                            .await;
                        }
                        _ => return Err(PageFailure::Unavailable),
                    }
                    attempt += 1;
                    look(attempt)?;
                }
            };
            let page = tokio::select! {
                biased;
                _ = send.closed() => Err(PageFailure::Unavailable),
                result = read => result,
            }?;
            let stays = stays.filter(|_| of == For::Person && !continuation);
            let pictures = lease.zip(stays).map(|(read, at)| {
                let page = drawn::Drawn {
                    read,
                    events: send,
                    at,
                    names: Arc::default(),
                    side: 0,
                };
                page.pictures()
            });
            Ok((page, pictures))
        })
    }
}

/// Both are the engine's first page, or both the same one of its others.
fn same_tab(a: &url::Url, b: &url::Url) -> bool {
    let tab = |url: &url::Url| {
        let pairs = url.query_pairs();
        let tabs = pairs.filter(|(key, _)| matches!(&**key, "udm" | "tbm"));
        tabs.map(|(_, tab)| tab.into_owned()).collect::<Vec<_>>()
    };
    tab(a) == tab(b)
}

fn configured(partition: Partition) -> Option<ConfiguredServer> {
    let address = std::env::var("ZEPHIUM_SEARCH_ORIGIN").ok()?;
    // A development copy that keeps things asks the local service or none.
    if crate::launch::development() && !matches!(partition, Partition::Ephemeral(_)) {
        runs::local_address(&address)?;
    }
    ConfiguredServer::new(&address).ok()
}

/// Zephium's own service: the configured one, else that of the signed-in
/// account.
enum Service {
    Configured(ConfiguredServer),
    Account(crate::account::Hosted),
}

impl Service {
    async fn offers(&self) -> zephium_search::Result<Offers> {
        match self {
            Self::Configured(server) => server.offers().await,
            Self::Account(hosted) => zephium_search::Server(hosted.session()).offers().await,
        }
    }
    async fn search(&self, request: Request) -> zephium_search::Result<Subject> {
        match self {
            Self::Configured(server) => server.search(request, Access::Ordinary, |_| {}).await,
            Self::Account(hosted) => {
                let server = zephium_search::Server(hosted.session());
                let found = server.search(request, Access::Ordinary, |_| {}).await;
                hosted.session().usage_changed();
                found
            }
        }
    }
}

/// The free search as it always is, and beside it what `service` adds. The
/// free results are shown as soon as they are there and wait for nothing.
/// The service is asked once the engine lets the search through: a question
/// of the engine's comes first, and nothing is paid for behind it.
async fn added(
    page: HiddenPage<'_>,
    request: Request,
    service: impl Future<Output = Option<Service>> + Send,
    mut update: impl FnMut(&Subject) + Send,
) -> zephium_search::Result<Subject> {
    let Depth::With(extra) = request.depth else {
        return Err(zephium_search::Error::Invalid);
    };
    let (free, paid) = request.apart();
    let (through, comes) = oneshot::channel();
    let mut through = Some(through);
    let free = async {
        let found = page
            .search(free, Access::Ordinary, |s| {
                let shows = !s.hits().is_empty() || !s.answers().is_empty();
                if let Some(through) = through.take_if(|_| shows) {
                    let _ = through.send(());
                }
                update(s);
            })
            .await;
        let through = through
            .take()
            .filter(|_| !found.as_ref().is_err_and(asks_first));
        if let Some(through) = through {
            let _ = through.send(());
        }
        found
    };
    let paid = async {
        comes
            .await
            .map_err(|_| zephium_search::Error::Unavailable)?;
        let service = service.await.ok_or(zephium_search::Error::Unavailable)?;
        service
            .search(paid.ok_or(zephium_search::Error::Invalid)?)
            .await
    };
    let (free, paid) = tokio::join!(free, paid);
    let found = match (free, paid) {
        (Ok(mut free), Ok(paid)) => {
            free.join(paid);
            free
        }
        (Ok(mut free), Err(_)) => {
            free.without(extra);
            free
        }
        (Err(_), Ok(paid)) => paid,
        (Err(why), Err(_)) => return Err(why),
    };
    update(&found);
    Ok(found)
}

/// The engine wants something from the person before it shows anything.
fn asks_first(error: &zephium_search::Error) -> bool {
    use zephium_search::{Error, Wall};
    matches!(
        error,
        Error::Wall(Wall::Consent | Wall::Challenge | Wall::LoginRequired)
    )
}

async fn dispatch(
    page: HiddenPage<'_>,
    request: Request,
    access: Access,
    server: impl FnOnce() -> Option<ConfiguredServer>,
    update: impl FnMut(&Subject) + Send,
) -> zephium_search::Result<(Subject, Option<ResultReader>)> {
    match request.depth {
        Depth::Engine => page
            .search(request, access, update)
            .await
            .map(|s| (s, None)),
        Depth::Deeper if access == Access::Ordinary => {
            server()
                .ok_or(zephium_search::Error::Unavailable)?
                .search_reading(request, update)
                .await
        }
        Depth::Deeper | Depth::With(_) => Err(zephium_search::Error::Refused),
    }
}

type Index = ((Scope, i64, u64, u64), Arc<Field>, SearchEngine, bool);

/// Profile search facilities shared by every window.
#[derive(Clone)]
pub struct Search {
    owner: Weak<Searches>,
    store: Arc<SqliteStore>,
    /// Whether its account may be asked: never that of a private window, a
    /// throwaway profile or a test.
    account: bool,
    product: Product,
    visible: runs::Presentation,
    partition: Partition,
    private: bool,
    hidden: HiddenReads,
    /// The engine's page for one search, read already.
    given: Option<Arc<Mutex<Option<ResultsPage>>>>,
    engine: Arc<WebviewEngine>,
    ready: Arc<AtomicBool>,
    admission: tokio::sync::watch::Receiver<Option<bool>>,
    rate_path: PathBuf,
    index: Arc<tokio::sync::Mutex<Option<Index>>>,
    history: crate::owner::Feed<crate::history::HistoryPage>,
    settings: crate::owner::Feed<crate::settings::Settings>,
    /// The profile's way to the network, its proxy included.
    pub(super) routes: RouteSource,
    asking: Asking,
    /// Open sources that know of a thing by its name, for no private window.
    pub(super) known: Option<Arc<zephium_known::Known>>,
    atlas: Option<Arc<zephium_atlas::Atlas>>,
    looks: Arc<looks::Looks>,
}

impl Search {
    pub(super) fn new(
        profile: &Profile,
        routes: RouteSource,
        hidden: HiddenReads,
        visible: runs::Presentation,
        engine: Arc<WebviewEngine>,
        ready: Arc<AtomicBool>,
        admission: tokio::sync::watch::Receiver<Option<bool>>,
    ) -> Self {
        Self {
            owner: Arc::downgrade(&profile.searches),
            store: profile.store.clone(),
            account: !profile.private && !profile.temporary() && !cfg!(test),
            product: profile.product(),
            partition: profile.partition,
            private: profile.private,
            hidden,
            given: None,
            visible,
            engine,
            ready,
            admission,
            rate_path: profile.dir.path.join(format!(".rates-{}", profile.id())),
            looks: Arc::new(looks::Looks::new(
                profile.dir.path.join(format!(".looks-{}", profile.id())),
            )),
            index: Default::default(),
            history: profile.history.feed(),
            settings: profile.settings.feed(),
            known: runs::known::of(&profile.dir.path, routes.clone(), profile.private),
            atlas: runs::known::atlas(&profile.dir.path, routes.clone(), profile.private),
            routes,
            asking: Asking::default(),
        }
    }
    /// Who draws maps. In a private window nobody is told which part of the
    /// world is looked at.
    pub fn atlas(&self) -> Option<Arc<zephium_atlas::Atlas>> {
        self.atlas.clone()
    }
    /// Where pictures of something are that only has a name.
    pub(super) async fn pictures_of(&self, name: &str) -> Option<Vec<Sight>> {
        const MOST: usize = 3;
        /// Smaller ones are not looked at large.
        const WIDE: u32 = 500;
        if self.private || !self.can_map() {
            return None;
        }
        let page = HiddenPage {
            reader: &ForAgent(self),
            engine: asked_by_agents(self.engine_choice())[0],
        };
        let found = self.looks.take(page.pictures(name)).await?;
        let is_of = |piece: &&zephium_search::Piece| {
            piece.wide.is_none_or(|wide| wide >= WIDE)
                && blocks::about(&piece.title, name)
                && !blocks::ranks(&piece.title)
        };
        let shown = found.iter().filter(is_of);
        let shown = shown.filter_map(|piece| sights(piece).into_iter().next());
        let shown: Vec<_> = shown.take(MOST).collect();
        (!shown.is_empty()).then_some(shown)
    }
    /// Films or pictures that show this, and the pages they are on.
    pub(super) async fn to_look_at(&self, about: &str, films: bool) -> Option<Vec<blocks::Clip>> {
        /// Smaller ones show nothing at the size they stand there.
        const WIDE: u32 = 300;
        if self.private || !self.can_map() {
            return None;
        }
        let page = HiddenPage {
            reader: &ForAgent(self),
            engine: asked_by_agents(self.engine_choice())[0],
        };
        let found = match films {
            true => self.looks.take(page.films(about)).await?,
            false => self.looks.take(page.pictures(about)).await?,
        };
        let clip = |piece: zephium_search::Piece| {
            let pictures = sights(&piece);
            let size = piece.picture.and_then(|p| p.width.zip(p.height));
            let shape = size.and_then(|(wide, high)| (wide * 100).checked_div(high));
            let clip = piece.clip;
            let by = clip
                .iter()
                .flat_map(|clip| [Some(&clip.by), clip.when.as_ref()]);
            let by = by.flatten().filter(|by| !by.is_empty()).cloned().collect();
            Some(blocks::Clip {
                url: piece.url.filter(|_| !pictures.is_empty())?.into(),
                title: piece.title,
                site: piece.site,
                by,
                length: clip
                    .and_then(|clip| clip.length.clone())
                    .unwrap_or_default(),
                pictures,
                shape: shape.unwrap_or(0),
            })
        };
        let mut seen = std::collections::HashSet::new();
        let found = found
            .into_iter()
            .filter(|p| p.wide.is_none_or(|wide| wide >= WIDE));
        let found = found
            .filter_map(clip)
            .filter(|c| seen.insert(c.url.clone()));
        let found: Vec<_> = found.take(if films { 4 } else { 8 }).collect();
        (!found.is_empty()).then_some(found)
    }
    /// Whose session its pages are read in.
    pub(super) fn partition(&self) -> Partition {
        self.partition
    }
    pub(super) fn anonymous(mut self, partition: Partition) -> Self {
        self.partition = partition;
        self
    }
    fn engine_choice(&self) -> SearchEngine {
        self.settings.borrow().value.search_engine()
    }

    /// The page a search shortcut names, opened without a search.
    pub fn shortcut(&self, words: &str) -> Option<url::Url> {
        if !words.contains([' ', '!']) {
            return None;
        }
        match Suggestion::shortcut(&self.settings.borrow().value.shortcuts(), words)?.action {
            zephium_search::Action::Address(url) => Some(url),
            _ => None,
        }
    }

    pub fn field_target(&self, words: &str) -> Option<url::Url> {
        if let Some(url) = self.shortcut(words) {
            return Some(url);
        }
        use zephium_core::preferences::{Preference, PreferenceValue};
        let PreferenceValue::Text(template) =
            self.settings.borrow().value.value(Preference::CustomSearch)
        else {
            return None;
        };
        self.engine_choice().configured_classify(words, &template)
    }

    pub fn can_map(&self) -> bool {
        use zephium_core::preferences::{Preference, PreferenceValue};
        let engine = self.engine_choice();
        let settings = self.settings.borrow();
        engine != SearchEngine::Custom
            && matches!(settings.value.value(Preference::Map), PreferenceValue::Text(s) if s == "on")
            && (!self.private
                || (matches!(self.partition, Partition::Ephemeral(_))
                    && self.ready.load(Ordering::Acquire)
                    && settings.value.checked_proxy().is_ok()))
    }

    pub fn offers_deeper(&self) -> bool {
        !self.private && configured(self.partition).is_some()
    }

    async fn service(&self) -> Option<Service> {
        if self.private {
            return None;
        }
        if let Some(server) = configured(self.partition) {
            return Some(Service::Configured(server.by(self.routes.clone())));
        }
        if !self.account {
            return None;
        }
        use zephium_agentic::lead::keys;
        let store = self.store.clone();
        let read = move || {
            let hosted = crate::account::card_session(&store)?;
            hosted.session().bearer().ok()?;
            Some(Service::Account(hosted))
        };
        let until = tokio::time::Instant::now() + keys::KEY_READ_TIMEOUT;
        keys::read_before(until, read).await.ok().flatten()
    }

    /// What a search can be given on top now, each with its price. Nothing
    /// where nobody is signed in, or the service does not say.
    pub async fn offers(&self) -> Option<Offers> {
        let offers = self.service().await?.offers().await.ok()?;
        Some(offers).filter(|offers| !offers.is_empty())
    }

    /// What an agent asks for: one free results page after the other, until
    /// one answers.
    pub(crate) async fn agent_results(
        &self,
        request: Request,
        mut update: impl FnMut(&Subject) + Send,
    ) -> zephium_search::Result<(Subject, Option<ResultReader>)> {
        use zephium_search::{Error, Wall};
        let reader = ForAgent(self);
        if request.depth != Depth::Engine {
            return self
                .results_of(&reader, self.engine_choice(), request, update)
                .await;
        }
        let own = self.engine_choice();
        let mut order = asked_by_agents(own);
        if let Ok(mut shut) = self.hidden.agents.shut.lock() {
            shut.retain(|(_, at)| at.elapsed() < SHUT_OUT);
            let open = |engine: &SearchEngine| !shut.iter().any(|(e, _)| e == engine);
            if order.iter().any(open) {
                order.retain(open);
            } else if let Some((engine, _)) = shut.first() {
                // Shut out everywhere: the one that did so first may have
                // changed its mind, and nothing is found without asking.
                order = vec![*engine];
            }
        }
        let mut why = None;
        for engine in order {
            let asks = self.results_of(&reader, engine, request.clone(), &mut update);
            let found = match engine {
                // One after the other, and no more on a day it wanted a proof.
                DOUBTS => {
                    let found = self.looks.take(asks).await;
                    found.ok_or(Error::Unavailable)
                }
                _ => asks.await,
            };
            #[cfg(debug_assertions)]
            if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                let said = found.as_ref().map(|(s, _)| s.hits().len());
                eprintln!("TRACE {engine:?} found {said:?}");
            }
            let error = match found {
                Ok(found) => return Ok(found),
                Err(e) => e,
            };
            match &error {
                Error::Invalid => return Err(error),
                Error::Wall(
                    Wall::Consent | Wall::Challenge | Wall::LoginRequired | Wall::Denied,
                ) => {
                    if engine == own {
                        self.looks.end();
                    }
                    if let Ok(mut shut) = self.hidden.agents.shut.lock() {
                        shut.retain(|(e, _)| *e != engine);
                        shut.push((engine, tokio::time::Instant::now()));
                    }
                }
                _ => {}
            }
            // What the first of them said is why there is nothing.
            why.get_or_insert(error);
        }
        Err(why.unwrap_or(Error::Unavailable))
    }

    pub(crate) async fn results(
        &self,
        request: Request,
        update: impl FnMut(&Subject) + Send,
    ) -> zephium_search::Result<(Subject, Option<ResultReader>)> {
        self.results_of(self, self.engine_choice(), request, update)
            .await
    }

    async fn results_of(
        &self,
        reader: &dyn ResultsSource,
        engine: SearchEngine,
        request: Request,
        update: impl FnMut(&Subject) + Send,
    ) -> zephium_search::Result<(Subject, Option<ResultReader>)> {
        let mut request = request;
        if request.depth != Depth::Deeper {
            request.system_languages()
        }
        if matches!(request.depth, Depth::With(_)) && !self.private {
            let page = HiddenPage { reader, engine };
            let found = added(page, request, self.service(), update).await?;
            return Ok((found, None));
        }
        dispatch(
            HiddenPage { reader, engine },
            request,
            if self.private {
                Access::Private
            } else {
                Access::Ordinary
            },
            || configured(self.partition).map(|server| server.by(self.routes.clone())),
            update,
        )
        .await
    }
    pub(super) fn stop(&self) {
        self.ready.store(false, Ordering::Release);
        if let Ok(mut reads) = self.hidden.slots.lock() {
            for (_, slot) in reads.drain() {
                slot.events.close();
            }
        }
    }

    pub fn workspace(self, scope: Scope, revision: i64) -> WorkspaceSearch {
        WorkspaceSearch {
            search: self,
            scope,
            revision,
        }
    }
    /// The field owner cancels its previous future on every keystroke.
    async fn suggest(
        &self,
        scope: Scope,
        revision: i64,
        input: String,
        mut publish: impl FnMut(Vec<Suggestion>) + Send,
    ) -> zephium_search::Result<()> {
        use zephium_search::Error;
        let profile = self.partition.profile();
        if self.visible.window_scope() != Some(scope)
            || profile != scope.profile
            || input.len() > 2048
        {
            return Err(Error::Refused);
        }
        let mut cache = self.index.lock().await;
        let current = || {
            (
                scope,
                revision,
                self.history.borrow().revision,
                self.settings.borrow().revision,
            )
        };
        let generation = current();
        let (_, index, engine, enabled) = if let Some(entry) =
            cache.as_ref().filter(|v| v.0 == generation)
        {
            entry.clone()
        } else {
            *cache = None;
            let product::View::Field(mut rows) = self
                .product
                .read(scope, product::Query::Field)
                .await
                .map_err(|_| Error::Unavailable)?
            else {
                return Err(Error::Unavailable);
            };
            let store = self.store.clone();
            use zephium_core::preferences::Preference;
            let settings = self.settings.borrow().value.clone();
            let engine = settings.search_engine();
            let enabled = !self.private && settings.enabled(Preference::Suggestions);
            let (entry, bytes) = tokio::task::spawn_blocking(move || {
                if !settings.enabled(Preference::History) {
                    rows.retain(|row| row.target != FieldTarget::History);
                } else {
                    rows.extend(
                        store
                            .history_page(profile, "", None, None, 1000)
                            .into_iter()
                            .map(|h| FieldEntry {
                                title: h.title,
                                address: h.url,
                                target: FieldTarget::History,
                            }),
                    );
                }
                let bytes = rows
                    .iter()
                    .take(12_000)
                    .map(|r| size_of_val(r) + r.title.capacity() + r.address.capacity())
                    .sum::<usize>();
                (
                    (
                        generation,
                        Arc::new(Field::new(profile, rows).with_shortcuts(settings.shortcuts())),
                        engine,
                        enabled,
                    ),
                    bytes,
                )
            })
            .await
            .map_err(|_| Error::Unavailable)?;
            // Keep the full result for this query, but never pin a large index between queries.
            if bytes <= 4 << 20 {
                *cache = Some(entry.clone());
            }
            entry
        };
        drop(cache);
        if generation != current() {
            return Ok(());
        }
        let mut rows = index.suggest(profile, &input, None)?;
        if index.shortcut(profile, &input).is_some() {
            publish(rows);
            return Ok(());
        }
        if zephium_search::currency_query(&input) {
            if let Some(answer) = self.clone().workspace(scope, revision).answer(&input).await {
                rows.insert(
                    0,
                    Suggestion {
                        kind: None,
                        title: answer.local(),
                        action: zephium_search::Action::Answer(answer),
                        shortcut_query: None,
                    },
                );
                rows.truncate(zephium_core::search::MAX_RESULTS);
            }
            if generation == current() && self.visible.active_scope(scope) {
                publish(rows)
            }
            return Ok(());
        }
        let local = rows
            .first()
            .is_some_and(|r| matches!(r.action, zephium_search::Action::Answer(_)));
        publish(rows);
        if local || !enabled || !remote_query_allowed(&input) {
            return Ok(());
        }
        let Some(url) = engine.suggestions(&input) else {
            return Ok(());
        };
        tokio::time::sleep(Duration::from_millis(180)).await;
        if generation != current()
            || !self.visible.active_scope(scope)
            || !self.ready.load(Ordering::Acquire)
        {
            return Ok(());
        }
        let bytes = self.completions(url).await?;
        let web = WebSuggestions::parse(profile, &input, &bytes)?;
        if generation == current() && self.visible.active_scope(scope) {
            publish(index.suggest(profile, &input, Some(&web))?);
        }
        Ok(())
    }

    /// What the person's search engine goes on with, as it answers.
    async fn completions(&self, url: url::Url) -> zephium_search::Result<Vec<u8>> {
        use zephium_search::Error;
        let mut response = (self.asking.client(&self.routes).await)
            .map_err(|_| Error::Unavailable)?
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        if !response.status().is_success() {
            return Err(Error::Unavailable);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if bytes.len() + chunk.len() > 32768 {
                return Err(Error::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

/// The client suggestions are asked with, kept while the way out is the
/// same, so that each word typed is not a connection set up again.
#[derive(Clone, Default)]
struct Asking {
    kept: Arc<Mutex<Option<Way>>>,
    #[cfg(test)]
    made: Arc<AtomicU64>,
}
/// A client, and whether the way it was made for has changed since.
type Way = (
    tokio::sync::watch::Receiver<zephium_public_fetch::PublicRoute>,
    reqwest::Client,
);

impl Asking {
    async fn client(
        &self,
        routes: &RouteSource,
    ) -> std::result::Result<reqwest::Client, zephium_public_fetch::ReadRefusal> {
        routes.settled().await;
        let kept = || self.kept.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((way, client)) = &*kept()
            && !way.has_changed().unwrap_or(true)
        {
            return Ok(client.clone());
        }
        // Taken before it is made, so a change during the making is seen.
        let way = routes.changed();
        let builder = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(2));
        let client = routes.client(builder).await?;
        #[cfg(test)]
        self.made.fetch_add(1, Ordering::Relaxed);
        *kept() = Some((way, client.clone()));
        Ok(client)
    }
}

/// Says why a chosen result wasn't opened, and never which: its address is
/// what the person looked for.
fn unfollowed(why: &str) -> Option<url::Url> {
    eprintln!("A search result wasn’t followed: {why}.");
    None
}

#[derive(Clone)]
pub struct WorkspaceSearch {
    search: Search,
    scope: Scope,
    revision: i64,
}

/// What a search has found so far, and the card that stands for it. Where it
/// is drawn is for whoever draws it.
pub struct SearchView<'a> {
    pub card: product::CardId,
    pub subject: &'a Subject,
}

/// A blank page keeps the temporary store between the answer and its tabs.
#[cfg(windows)]
pub struct SearchSession {
    engine: Arc<WebviewEngine>,
    id: ItemId,
}

#[cfg(windows)]
impl Drop for SearchSession {
    fn drop(&mut self) {
        let _ = self.engine.close(self.id);
    }
}

impl WorkspaceSearch {
    #[cfg(windows)]
    pub async fn hold_answer(&self, item: ItemId, request: &Request) -> Option<SearchSession> {
        let search = &self.search;
        if search.private
            || request.depth != Depth::Engine
            || !request.parts.is_empty()
            || !search.visible.active_scope(self.scope)
            || self.scope.profile != search.partition.profile()
            || !search.ready.load(Ordering::Acquire)
            || !search.can_map()
        {
            return None;
        }
        let id = ItemId::generate();
        let (ready, opened) = oneshot::channel();
        let opened_store = search
            .engine
            .hold_search_store(item, id, search.partition, move || {
                let _ = ready.send(());
            });
        if !opened_store {
            return None;
        }
        let session = SearchSession {
            engine: search.engine.clone(),
            id,
        };
        tokio::time::timeout(Duration::from_secs(2), opened)
            .await
            .ok()?
            .ok()?;
        Some(session)
    }

    /// Called only on an explicit open. The temporary view never
    /// belongs to a card, so its intermediate URL cannot enter history.
    pub async fn follow_result(&self, subject: &Subject, link: &url::Url) -> Option<url::Url> {
        let search = &self.search;
        let active = || {
            search.visible.active_scope(self.scope)
                && self.scope.profile == search.partition.profile()
                && search.can_map()
                && search.ready.load(Ordering::Acquire)
        };
        if !active()
            || subject.engine() != Some(SearchEngine::Google)
            || !zephium_search::is_result_redirect(link)
            || !subject.contains_action(link)
        {
            return None;
        }
        // Several opened at once are followed one after another.
        let turn = async {
            loop {
                let ended = search.hidden.ended.notified();
                match Read::begin(search, link.as_str(), For::Person, None).await {
                    Err(PageFailure::Limit) if active() => ended.await,
                    read => return read.ok(),
                }
            }
        };
        let read = tokio::time::timeout(Duration::from_secs(20), turn).await;
        let Some((_lease, _send, recv)) = read.ok().flatten() else {
            return unfollowed("no hidden page for it");
        };
        let follow = async {
            while let Ok(event) = recv.recv().await {
                if !active() {
                    return Err("the search was left");
                }
                match event {
                    EngineEvent::PresentationPending { url, .. } => {
                        if url != link.as_str() {
                            return zephium_search::result_destination(&url)
                                .ok_or("it led somewhere that is no page");
                        }
                    }
                    EngineEvent::LoadingChanged { .. } => (),
                    EngineEvent::NavigationBlocked { .. } => return Err("blocked"),
                    EngineEvent::NavigationFailureReported { .. } => return Err("it didn’t load"),
                    EngineEvent::Crashed { .. } => return Err("its page stopped"),
                    _ => return Err("no page could be made"),
                }
            }
            Err("closed for another read")
        };
        match tokio::time::timeout(Duration::from_secs(5), follow).await {
            Ok(Ok(destination)) => Some(destination),
            Ok(Err(why)) => unfollowed(why),
            Err(_) => unfollowed("no address within five seconds"),
        }
    }

    /// All pictures or videos of what was found, read once when they are asked
    /// for.
    pub async fn spread(
        &self,
        subject: &Subject,
        kind: zephium_search::Kind,
    ) -> zephium_search::Result<(zephium_search::Spread, Subject)> {
        // Only the window that holds the search may open another tab of it.
        if !self.search.visible.active_scope(self.scope)
            || self.scope.profile != self.search.partition.profile()
            || !self.search.can_map()
        {
            return Err(zephium_search::Error::Refused);
        }
        let page = HiddenPage {
            reader: &self.search,
            engine: self.search.engine_choice(),
        };
        page.spread(subject, kind).await
    }

    pub async fn suggest(
        &self,
        input: String,
        publish: impl FnMut(Vec<Suggestion>) + Send,
    ) -> zephium_search::Result<()> {
        self.search
            .suggest(self.scope, self.revision, input, publish)
            .await
    }
    /// The picture the open page names as its own. Nothing is asked of its
    /// site: the address is read off the page as it stands.
    pub async fn own_picture(&self, item: ItemId, address: String) -> Option<url::Url> {
        let search = &self.search;
        let doc = search.hidden.once(&search.engine, item).await?.ok()?;
        if doc.url != address {
            return None;
        }
        let page = ResultsPage {
            url: url::Url::parse(&doc.url).ok()?,
            html: doc.html.0,
            truncated: doc.truncated,
        };
        tokio::task::spawn_blocking(move || zephium_search::named_picture(&page))
            .await
            .ok()?
    }

    /// What the engine shows on its own page, which the person has open to
    /// answer a question it had. None for as long as it still asks, and where
    /// nothing on it is known here.
    pub async fn read_open(&self, item: ItemId, request: &Request) -> Option<ResultsPage> {
        let search = &self.search;
        let engine = search.engine_choice();
        let mut rows = None;
        loop {
            if !search.visible.active_scope(self.scope) || !search.can_map() {
                return None;
            }
            let doc = search.hidden.once(&search.engine, item).await?.ok()?;
            let page = ResultsPage {
                url: url::Url::parse(&doc.url).ok()?,
                html: doc.html.0,
                truncated: doc.truncated,
            };
            let words = request.query.clone();
            let shows = tokio::task::spawn_blocking(move || {
                let come = zephium_search::come_open(&page, engine, &words);
                (page, come)
            });
            let (page, come) = shows.await.ok()?;
            let since = *rows.get_or_insert_with(tokio::time::Instant::now);
            match come {
                Come::Whole => return Some(page),
                Come::Filling if since.elapsed() >= FILLING => return Some(page),
                Come::Filling => tokio::time::sleep(Duration::from_millis(190)).await,
                Come::Nothing | Come::Unknown => return None,
            }
        }
    }

    /// Admission is synchronous. Dropping this subscription only stops drawing.
    pub fn start(&self, request: Request) -> zephium_search::Result<SearchTicket> {
        self.begin(request, None)
    }

    /// Goes on from the engine's page as `read_open` found it.
    pub fn start_from(
        &self,
        page: ResultsPage,
        request: Request,
    ) -> zephium_search::Result<SearchTicket> {
        self.begin(request, Some(page))
    }

    fn begin(
        &self,
        request: Request,
        given: Option<ResultsPage>,
    ) -> zephium_search::Result<SearchTicket> {
        use zephium_search::Error;
        if self.search.visible.window_scope() != Some(self.scope)
            || self.scope.profile != self.search.partition.profile()
            || self.scope.workspace.is_none()
            || (self.search.private && request.depth != Depth::Engine)
        {
            return Err(Error::Refused);
        }
        let mut search = self.search.clone();
        search.given = given.map(|page| Arc::new(Mutex::new(Some(page))));
        let owner = search.owner.upgrade().ok_or(Error::Unavailable)?;
        owner.start(
            search.product.clone(),
            self.scope,
            self.revision,
            request,
            move |request, update| async move {
                search
                    .results(request, update)
                    .await
                    .map(|(subject, _)| subject)
            },
        )
    }

    pub async fn run(
        &self,
        request: Request,
        mut publish: impl FnMut(SearchView<'_>) + Send,
    ) -> zephium_search::Result<product::CardId> {
        use zephium_search::Error;
        let mut ticket = self.start(request)?;
        let mut last = None;
        loop {
            let row = ticket.borrow_and_update().clone();
            if let (Some(card), Some(subject)) = (row.card, row.subject)
                && !last.as_ref().is_some_and(|s| Arc::ptr_eq(s, &subject))
            {
                publish(SearchView {
                    card,
                    subject: &subject,
                });
                last = Some(subject);
            }
            match row.state {
                SearchState::Finished(card) => return Ok(card),
                SearchState::Failed(e) => return Err(e),
                SearchState::Stopped => return Err(Error::Refused),
                _ => ticket.changed().await.map_err(|_| Error::Unavailable)?,
            }
        }
    }
}

/// Reads public pages and pictures with no profile behind it, for a map that
/// is shown without its window.
pub async fn public_pictures() -> zephium_search::Pictures {
    zephium_search::Pictures::new(&zephium_public_fetch::PublicReader::new(
        Default::default(),
        public_routes().await,
    ))
}

/// What open sources know of these things, in their order.
pub(super) async fn named(
    known: &zephium_known::Known,
    asks: &[(String, thing::Kind)],
    language: &str,
) -> Vec<thing::Thing> {
    let ask = |(name, kind): &(String, thing::Kind)| (name.clone(), *kind);
    let asks: Vec<_> = asks.iter().map(ask).collect();
    let asks = asks.iter().map(|(name, kind)| zephium_known::Ask {
        name,
        kind: *kind,
        near: "",
    });
    let things = known.things(&asks.collect::<Vec<_>>(), language).await;
    things.into_iter().map(Option::unwrap_or_default).collect()
}

/// Where the clocks of a town are set. It is known here, and asked nowhere.
pub fn zone_of(town: &str) -> Option<String> {
    zephium_known::place(town).map(|place| place.zone)
}

/// What tells two things apart.
pub(super) async fn apart(
    known: &zephium_known::Known,
    two: &[String; 2],
    kind: thing::Kind,
) -> Option<(Vec<zephium_search::Row>, Vec<zephium_search::form::By>)> {
    let sides = known.sides([&two[0], &two[1]], kind).await?;
    let row = |side: zephium_known::Side| zephium_search::Row {
        name: side.name,
        of: side.of,
        better: side.better,
        rest: side.rest,
    };
    let by = sides.from.into_iter();
    let by = by.filter_map(|from| Some((from.name, from.url.parse().ok()?)));
    Some((sides.rows.into_iter().map(row).collect(), by.collect()))
}

/// The same with no profile behind it.
pub async fn public_apart(
    folder: PathBuf,
    two: &[String; 2],
    kind: thing::Kind,
) -> Option<(Vec<zephium_search::Row>, Vec<zephium_search::form::By>)> {
    let known = zephium_known::Known::new(public_routes().await, Some(folder));
    apart(&known, two, kind).await
}

/// The same with no profile behind it, and what was said before in `folder`.
pub async fn public_things(
    folder: PathBuf,
    asks: &[(String, thing::Kind)],
    language: &str,
) -> Vec<thing::Thing> {
    let known = zephium_known::Known::new(public_routes().await, Some(folder));
    named(&known, asks, language).await
}

/// Draws maps in the same way, and keeps their tiles in `folder`.
pub async fn public_atlas(folder: PathBuf) -> zephium_atlas::Atlas {
    zephium_atlas::Atlas::new(public_routes().await, Some(folder))
}

async fn public_routes() -> RouteSource {
    let routes = RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let mut ready = routes.changed();
    // Without a route yet, the first reads say so themselves.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), ready.changed()).await;
    routes
}

/// Where one of these can be looked at, the best first. What the page of
/// results itself drew is gone with it, and the address of a film is none of
/// its still. Where the engine keeps its copy for itself, the page the picture
/// stands on is asked for it.
fn sights(piece: &zephium_search::Piece) -> Vec<Sight> {
    let page = piece.url.as_ref();
    let film = page.filter(|_| piece.clip.is_some());
    let still = film.and_then(zephium_search::still_of);
    let small = piece.picture.as_ref().map(|p| &p.url);
    let small = small.filter(|url| Some(*url) != page && !zephium_search::is_kept_for_itself(url));
    let all = [piece.full.as_ref(), still.as_ref(), small];
    let pictures = all.into_iter().flatten().map(ToString::to_string);
    let mut out: Vec<_> = pictures.map(Sight::Picture).collect();
    if out.is_empty() {
        out.extend(page.map(|page| Sight::On {
            page: page.to_string(),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_search::{Error, Mode};

    #[tokio::test]
    async fn suggestions_are_asked_with_one_client_while_the_way_out_stands() {
        let routes = RouteSource::new(&tokio::runtime::Handle::current());
        let through = |port: &str| {
            let address = format!("proxy.example.com:{port}");
            zephium_core::proxy::from_settings("http", &address)
        };
        routes.set_app_proxy(through("3128"));
        let asking = Asking::default();
        for _ in 0..3 {
            asking.client(&routes).await.unwrap();
        }
        assert_eq!(asking.made.load(Ordering::Relaxed), 1);
        routes.set_app_proxy(through("3129"));
        asking.client(&routes).await.unwrap();
        assert_eq!(asking.made.load(Ordering::Relaxed), 2);
    }

    /// An engine that wants its cookie question answered first.
    struct AskingPage;
    impl ResultsSource for AskingPage {
        fn load(&self, _: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
            Box::pin(async {
                Ok(ResultsPage {
                    url: "https://consent.google.com/ml?continue=x".parse().unwrap(),
                    truncated: false,
                    html: "<html><body><form action=\"https://consent.google.com/save\">\
                           <button>Reject all</button></form></body></html>"
                        .into(),
                })
            })
        }
    }

    #[derive(Default)]
    struct EnginePage(std::sync::atomic::AtomicUsize);
    impl ResultsSource for EnginePage {
        fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move {
                assert_eq!(
                    SearchEngine::of_results_url(&url),
                    Some(SearchEngine::Google)
                );
                let html = match url
                    .query_pairs()
                    .find(|(k, _)| k == "udm")
                    .as_ref()
                    .map(|(_, v)| v.as_ref())
                {
                    Some("2") => include_str!(
                        "../../../zephium-map/tests/fixtures/results/google-pictures.html"
                    ),
                    Some("7") => include_str!(
                        "../../../zephium-map/tests/fixtures/results/google-videos.html"
                    ),
                    _ => include_str!("../../../zephium-map/tests/fixtures/results/google.html"),
                };
                Ok(ResultsPage {
                    url,
                    truncated: false,
                    html: html.into(),
                })
            })
        }
    }

    #[test]
    fn an_open_page_keeps_all_it_tells_but_the_one_read_asked_for() {
        let reads = HiddenReads::default();
        let (id, read) = (ItemId::generate(), DocumentReadId(1 << 48));
        let (send, mut came) = oneshot::channel();
        reads.open.lock().unwrap().insert(read, send);
        let told = |read| EngineEvent::DocumentRead {
            id,
            read,
            result: Err(DocumentReadRefusal::Empty),
        };
        assert!(!reads.route(&EngineEvent::LoadingChanged { id, loading: false }));
        assert!(!reads.route(&told(DocumentReadId(1))));
        assert!(reads.route(&told(read)));
        assert_eq!(came.try_recv(), Ok(Err(DocumentReadRefusal::Empty)));
        assert!(!reads.route(&told(read)));
    }

    #[test]
    fn a_page_given_for_a_search_is_not_taken_for_its_news() {
        let url = |url: &str| url::Url::parse(url).unwrap();
        let first = url("https://www.google.com/search?q=rust&sei=1");
        assert!(same_tab(
            &first,
            &url("https://www.google.com/search?q=rust")
        ));
        let news = url("https://www.google.com/search?q=rust&tbm=nws");
        assert!(!same_tab(&first, &news));
    }

    #[tokio::test]
    async fn map_agent_and_watch_never_contact_a_configured_service() {
        // Set the address only for this test process, never for parallel tests.
        const CHILD: &str = "ZEPHIUM_SEARCH_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env(CHILD, "1")
                .env("ZEPHIUM_SEARCH_ORIGIN", origin)
                .status()
                .unwrap();
            assert!(status.success());
            listener.set_nonblocking(true).unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            return;
        }
        assert!(std::env::var("ZEPHIUM_SEARCH_ORIGIN")
            .unwrap()
            .starts_with("http://127.0.0.1:"));
        let server = configured(Partition::Ephemeral(1.into())).unwrap();
        let map = Request::new("rust async runtime", Mode::Everything);
        let agent = runs::agent_search(
            "Look deeper: model text".into(),
            &runs::asks_deeper("What does ‘look deeper’ mean?").into(),
        );
        let mut original = map.clone();
        original.depth = Depth::Deeper;
        let watch = crate::watching::watch_request(&original);
        for (request, in_front) in [(map, true), (agent, false), (watch, false)] {
            let engine = EnginePage::default();
            let page = HiddenPage {
                reader: &engine,
                engine: SearchEngine::Google,
            };
            let (subject, reader) = tokio::time::timeout(
                Duration::from_secs(2),
                dispatch(
                    page,
                    request,
                    Access::Ordinary,
                    || configured(Partition::Ephemeral(1.into())),
                    |_| {},
                ),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(engine.0.load(Ordering::Relaxed), 1);
            assert!(reader.is_none());
            assert!(subject.at_address("https://tokio.rs/").is_some());
            if in_front {
                let page = HiddenPage {
                    reader: &engine,
                    engine: SearchEngine::Google,
                };
                let pictures = page
                    .media(&subject, zephium_search::Kind::Image)
                    .await
                    .unwrap();
                let full = page
                    .media(&pictures, zephium_search::Kind::Video)
                    .await
                    .unwrap();
                assert!(full.hits().len() > pictures.hits().len());
                assert_eq!(engine.0.load(Ordering::Relaxed), 3);
            }
        }
        let choice = runs::asks_deeper("Please look deeper into Rust").into();
        let once = runs::agent_search("Rust".into(), &choice);
        assert_eq!(once.depth, Depth::Deeper);
        let again = runs::agent_search("Rust".into(), &choice);
        let saved: Request = serde_json::from_slice(&serde_json::to_vec(&once).unwrap()).unwrap();
        for ordinary in [again, saved] {
            assert!(matches!(
                server.search_reading(ordinary, |_| panic!()).await,
                Err(Error::Refused)
            ));
        }
        assert!(matches!(
            dispatch(
                HiddenPage {
                    reader: &EnginePage::default(),
                    engine: SearchEngine::Google
                },
                once,
                Access::Private,
                || Some(server),
                |_| {}
            )
            .await,
            Err(Error::Refused)
        ));
    }

    /// Answers `replies` requests one after another, each once it was let go,
    /// and hands back what each asked for.
    fn service(
        replies: Vec<(String, std::sync::mpsc::Receiver<()>)>,
    ) -> (Service, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Read as _, Write as _};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (reply, go) in replies {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut head).unwrap() > 0);
                }
                let head = head.to_lowercase();
                let count = head
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: ")?.parse().ok());
                let mut body = vec![0; count.unwrap()];
                reader.read_exact(&mut body).unwrap();
                asked.push(String::from_utf8(body).unwrap());
                go.recv_timeout(Duration::from_secs(5)).unwrap();
                socket.write_all(reply.as_bytes()).unwrap();
            }
            asked
        });
        let server = ConfiguredServer::new(&origin).unwrap();
        (Service::Configured(server), thread)
    }

    #[tokio::test]
    async fn a_source_is_added_to_the_free_search_and_never_takes_its_place() {
        use zephium_search::{Extra, Kind};
        let item = serde_json::json!({"id":"paid","kind":"product",
            "url":"https://shop.example.org/","site":{"name":"Shop"},"title":"Lamp",
            "facts":[],"keep":"session"});
        let page = serde_json::json!({"part":"product","items":[item]});
        let found = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/event-stream\r\n\r\n\
             event: start\ndata: {{\"search\":\"one\",\"expect\":[\"product\"]}}\n\n\
             event: items\ndata: {page}\n\nevent: done\ndata: {{\"cost\":{{}}}}\n\n"
        );
        let broken = "HTTP/1.1 500 No\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
        let mut request = Request::new("rust async runtime", Mode::Everything);
        request.depth = Depth::With(Extra::Products);
        for (reply, comes) in [(found.as_str(), true), (broken, false)] {
            let (go, wait) = std::sync::mpsc::channel();
            let (service, thread) = service(vec![(reply.to_owned(), wait)]);
            let engine = EnginePage::default();
            let page = HiddenPage {
                reader: &engine,
                engine: SearchEngine::Google,
            };
            // The service answers only once the free results were shown.
            let mut shown = 0;
            let subject = added(page, request.clone(), async { Some(service) }, |s| {
                if s.at_address("https://tokio.rs/").is_some() {
                    if shown == 0 {
                        go.send(()).unwrap();
                    }
                    shown += 1;
                }
            })
            .await
            .unwrap();
            assert!(shown > 1);
            assert_eq!(engine.0.load(Ordering::Relaxed), 1);
            assert_eq!(subject.request().depth, Depth::Engine);
            assert!(subject.at_address("https://tokio.rs/").is_some());
            assert_eq!(
                subject.at_address("https://shop.example.org/").is_some(),
                comes
            );
            assert_eq!(subject.lacks(Extra::Products), !comes);
            let asked = thread.join().unwrap();
            let asked: serde_json::Value = serde_json::from_str(&asked[0]).unwrap();
            assert_eq!(asked["parts"], serde_json::json!([Kind::Product]));
            assert_eq!(asked["query"], "rust async runtime");
        }
        // Behind a question of the engine's nothing is paid for.
        let asking = AskingPage;
        let page = HiddenPage {
            reader: &asking,
            engine: SearchEngine::Google,
        };
        let service = async { panic!("asked the service") };
        let found = added(page, request.clone(), service, |s| {
            assert!(s.hits().is_empty())
        })
        .await;
        assert!(matches!(
            found,
            Err(Error::Wall(zephium_search::Wall::Consent))
        ));
        let engine = EnginePage::default();
        let page = HiddenPage {
            reader: &engine,
            engine: SearchEngine::Google,
        };
        let private = dispatch(
            page,
            request,
            Access::Private,
            || configured(Partition::Ephemeral(1.into())),
            |_| panic!(),
        );
        assert!(matches!(private.await, Err(Error::Refused)));
    }
}

#[test]
fn a_run_asks_the_one_that_doubts_people_last() {
    use SearchEngine::{Bing, Brave, DuckDuckGo, Google};
    assert_eq!(asked_by_agents(Google), [DuckDuckGo, Bing, Brave, Google]);
    assert_eq!(asked_by_agents(Brave), [Brave, DuckDuckGo, Bing]);
}

#[cfg(test)]
mod lifetime {
    use super::*;
    use crate::contract::Window;
    use zephium_search::Mode;

    fn start(
        profile: &Profile,
        window: &Window,
        wait: oneshot::Receiver<()>,
    ) -> zephium_search::Result<SearchTicket> {
        let frame = window.current();
        profile.searches.start(profile.product(),frame.canvas.scope,frame.revision,Request::new("orchards",Mode::Everything),
            move |request,update|async move{
                let _=wait.await;
                let data=br#"event: start
data: {"search":"one","expect":["web"]}

event: items
data: {"part":"web","items":[{"kind":"web","id":"a","title":"Fruit","url":"https://fruit.example.org","site":{"name":"Fruit"},"facts":[],"keep":"session"}]}

event: done
data: {"cost":{}}

"#;
                zephium_search::replay(request,[data.as_slice()],update)
            })
    }

    #[tokio::test]
    async fn leaving_a_window_keeps_its_search_and_leaving_private_mode_ends_it() {
        let (dir, _root) = ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut window, writer) = Window::connect(&profile).await.unwrap();
        let scope = window.current().canvas.scope;
        let mut feed = window.feeds().searches.clone();
        let (release, wait) = oneshot::channel();
        let mut ticket = start(&profile, &window, wait).unwrap();
        let card = ticket
            .wait_for(|row| row.card.is_some())
            .await
            .unwrap()
            .card
            .unwrap();
        let (_hold, wait) = oneshot::channel();
        let mut second = start(&profile, &window, wait).unwrap();
        let id = second.borrow().id;
        let (_hold_third, wait) = oneshot::channel();
        let mut third = start(&profile, &window, wait).unwrap();
        assert_eq!(third.borrow().state, SearchState::Queued);
        assert!(window.stop_search(id));
        drop(
            second
                .wait_for(|v| v.state == SearchState::Stopped)
                .await
                .unwrap(),
        );
        let third_id = tokio::time::timeout(
            Duration::from_secs(5),
            third.wait_for(|v| matches!(v.state, SearchState::Running(_))),
        )
        .await
        .unwrap()
        .unwrap()
        .id;
        assert!(window.stop_search(third_id));
        // Layout edits while reading must not discard the result.
        let mut canvas = window.feeds().canvas.clone();
        drop(
            tokio::time::timeout(
                Duration::from_secs(5),
                canvas.wait_for(|v| v.card(card).is_some()),
            )
            .await
            .unwrap()
            .unwrap(),
        );
        window.advance();
        let moved = window.ask(crate::contract::Ask::Place(vec![(
            card,
            product::Bounds {
                x: 44,
                y: 28,
                width: 360,
                height: 200,
            },
        )]));
        assert!(matches!(
            moved.settled.await.unwrap(),
            crate::contract::Outcome::Done(_)
        ));
        drop((ticket, window));
        assert!(writer.finish().await);
        release.send(()).unwrap();
        drop(
            tokio::time::timeout(
                Duration::from_secs(5),
                feed.wait_for(|rows| rows.iter().any(|v| v.state == SearchState::Finished(card))),
            )
            .await
            .unwrap()
            .unwrap(),
        );
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        assert_eq!(link.current().canvas.scope, scope);
        assert!(link.current().canvas.searches.is_empty());
        assert!(matches!(
            link.ask(crate::contract::Ask::Visible(vec![card]))
                .settled
                .await
                .unwrap(),
            crate::contract::Outcome::Done(_)
        ));
        assert!(link.advance().canvas.search(card).is_some());
        let (dir, _private) = ProfileDirectory::throwaway().unwrap();
        let private = profile.private(dir).await.unwrap();
        let (other, other_writer) = Window::connect(&private).await.unwrap();
        assert!(other.feeds().searches.borrow().is_empty());
        let (_hold, wait) = oneshot::channel();
        let mut incognito = start(&private, &other, wait).unwrap();
        drop(incognito.wait_for(|r| r.card.is_some()).await.unwrap());
        assert!(!link.stop_search(incognito.borrow().id));
        drop(other);
        assert!(other_writer.finish().await);
        assert!(private.close().await);
        assert!(incognito.has_changed().is_err());
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
}
