mod tiles;
use super::*;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use zephium_core::{
    geometry::Rect,
    ids::ItemId,
    product::{self, Change, FieldEntry, FieldTarget, Intent, Open, Origin, Scope},
    search::{remote_query_allowed, SearchEngine},
};
use zephium_public_fetch::RouteSource;
use zephium_search::{
    inspect_results, Access, ConfiguredServer, Depth, Field, HiddenPage, PageFailure, Reading,
    Request, ResultReader, ResultsPage, ResultsSource, Source, Subject, Suggestion, WebSuggestions,
};

#[derive(Default, Clone)]
pub(super) struct HiddenReads(Arc<Mutex<HashMap<ItemId, Slot>>>);

struct Slot {
    events: async_channel::Sender<EngineEvent>,
    yield_slot: Option<oneshot::Receiver<()>>,
}

impl HiddenReads {
    pub(super) fn route(&self, event: &EngineEvent) -> bool {
        use EngineEvent::*;
        let id = match event {
            PresentationPending { id, .. }
            | DocumentRead { id, .. }
            | LoadingChanged { id, loading: false }
            | ViewCreationFailed { id }
            | Crashed { id }
            | NavigationFailureReported { id, .. }
            | NavigationBlocked { id, .. } => id,
            _ => return false,
        };
        let Ok(map) = self.0.lock() else { return false };
        let Some(Slot { events: tx, .. }) = map.get(id) else {
            return false;
        };
        if tx.try_send(event.clone()).is_err() {
            tx.close();
        }
        true
    }
}

struct Read {
    search: Search,
    id: ItemId,
    _released: oneshot::Sender<()>,
}
impl Drop for Read {
    fn drop(&mut self) {
        let _ = self.search.engine.close(self.id);
        if let Ok(mut reads) = self.search.hidden.0.lock() {
            reads.remove(&self.id);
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
        let read = self.illustrated(url, false);
        Box::pin(async move { read.await.map(|(page, _)| page) })
    }

    fn illustrated(
        &self,
        url: url::Url,
        continuation: bool,
    ) -> Reading<Result<zephium_search::IllustratedPage, PageFailure>> {
        let this = self.clone();
        Box::pin(async move {
            let engine = SearchEngine::of_results_url(&url).ok_or(PageFailure::External)?;
            let query = url
                .query_pairs()
                .find(|(k, _)| k == "q")
                .ok_or(PageFailure::External)?
                .1
                .into_owned();
            if !this.ready.load(Ordering::Acquire) || !engine.shows_results_for(&url, &query) {
                return Err(PageFailure::Denied);
            }
            #[cfg(debug_assertions)]
            let fixture = (query == "Lume" && !this.private)
                .then(|| check_results(this.partition))
                .flatten();
            #[cfg(not(debug_assertions))]
            let fixture: Option<String> = None;
            let id = ItemId::generate();
            let (send, recv) = async_channel::bounded(16);
            let (released, wait) = oneshot::channel();
            let slot = Slot {
                events: send.clone(),
                yield_slot: continuation.then_some(wait),
            };
            loop {
                let wait = {
                    let mut reads = this.hidden.0.lock().map_err(|_| PageFailure::Unavailable)?;
                    if !this.ready.load(Ordering::Acquire) {
                        return Err(PageFailure::Denied);
                    }
                    if reads.len() < 2 {
                        reads.insert(id, slot);
                        break;
                    }
                    if continuation {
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
            let _lease = Read {
                search: this.clone(),
                id,
                _released: released,
            };
            if !this.engine.create_view(
                id,
                this.partition,
                fixture.as_deref().unwrap_or(url.as_str()),
                Rect::new(0., 0., 1200., 900.),
            ) {
                return Err(PageFailure::Unavailable);
            }
            let read = async {
                let mut attempt = 0;
                let mut first_tile = None;
                let wanted = zephium_search::tile_limit(engine, &url, continuation);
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
                            result: Err(DocumentReadRefusal::Empty),
                            ..
                        } if read == DocumentReadId(attempt) && attempt < 4 => {
                            tokio::time::sleep(Duration::from_millis(90)).await;
                        }
                        EngineEvent::DocumentRead { read, result, .. }
                            if read == DocumentReadId(attempt) =>
                        {
                            let doc = result.map_err(|_| PageFailure::Unreadable)?;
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
                            zephium_search::check_results_url(engine, &page.url, &query)?;
                            let words = query.clone();
                            let (page, inspection) = tokio::task::spawn_blocking(move || {
                                let inspection = inspect_results(&page, engine, &words);
                                (page, inspection)
                            })
                            .await
                            .map_err(|_| PageFailure::Unavailable)?;
                            // Wait briefly for neighbouring thumbnails, never for lazy
                            // images outside the viewport.
                            let partial = !inspection.tiles.is_empty()
                                && (inspection.tiles.len() >= wanted
                                    || attempt > *first_tile.get_or_insert(attempt));
                            if !inspection.pending || attempt >= 14 || partial {
                                let tiles = if fixture.is_none()
                                    && wanted > 0
                                    && !inspection.tiles.is_empty()
                                {
                                    tiles::capture(
                                        &this.engine,
                                        id,
                                        doc.url,
                                        doc.navigation,
                                        inspection.tiles,
                                        wanted,
                                    )
                                    .await
                                } else {
                                    vec![]
                                };
                                return Ok((page, tiles));
                            }
                            tokio::time::sleep(Duration::from_millis(if first_tile.is_some() {
                                65
                            } else if attempt < 7 {
                                90
                            } else {
                                190
                            }))
                            .await;
                        }
                        _ => return Err(PageFailure::Unavailable),
                    }
                    attempt += 1;
                    let read = DocumentReadId(attempt);
                    let dispatch = if wanted > 0 && fixture.is_none() {
                        this.engine.read_hidden_results(id, read)
                    } else {
                        this.engine.read_document(id, read)
                    };
                    if dispatch != NativeDispatch::Scheduled {
                        return Err(PageFailure::Unavailable);
                    }
                }
            };
            tokio::select! {
                biased;
                _ = send.closed() => Err(PageFailure::Unavailable),
                result = read => result,
            }
        })
    }
}

fn configured() -> Option<ConfiguredServer> {
    ConfiguredServer::new(&std::env::var("ZEPHIUM_SEARCH_ORIGIN").ok()?).ok()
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
        Depth::Deeper => Err(zephium_search::Error::Refused),
    }
}

type Index = ((Scope, i64, u64, u64), Arc<Field>, SearchEngine, bool);

/// A subject is a durable card. Drop a running future to cancel its read.
#[derive(Clone)]
pub struct Search {
    store: Arc<SqliteStore>,
    product: Product,
    visible: runs::Presentation,
    partition: Partition,
    private: bool,
    hidden: HiddenReads,
    engine: Arc<WebviewEngine>,
    ready: Arc<AtomicBool>,
    index: Arc<tokio::sync::Mutex<Option<Index>>>,
    history: crate::owner::Feed<crate::history::HistoryPage>,
    settings: crate::owner::Feed<crate::settings::Settings>,
    /// The profile's way to the network, its proxy included.
    pub(super) routes: RouteSource,
}

impl Search {
    pub(super) fn new(
        profile: &Profile,
        routes: RouteSource,
        hidden: HiddenReads,
        visible: runs::Presentation,
        engine: Arc<WebviewEngine>,
        ready: Arc<AtomicBool>,
    ) -> Self {
        Self {
            store: profile.store.clone(),
            product: profile.product(),
            partition: profile.partition,
            private: profile.private,
            hidden,
            visible,
            engine,
            ready,
            index: Default::default(),
            history: profile.history.feed(),
            settings: profile.settings.feed(),
            routes,
        }
    }
    pub(super) fn anonymous(mut self, partition: Partition) -> Self {
        self.partition = partition;
        self
    }
    fn engine_choice(&self) -> SearchEngine {
        self.settings.borrow().value.search_engine()
    }

    pub fn field_target(&self, words: &str) -> Option<url::Url> {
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
        !self.private && configured().is_some()
    }

    pub(crate) async fn results(
        &self,
        request: Request,
        update: impl FnMut(&Subject) + Send,
    ) -> zephium_search::Result<(Subject, Option<ResultReader>)> {
        dispatch(
            HiddenPage {
                reader: self,
                engine: self.engine_choice(),
            },
            request,
            if self.private {
                Access::Private
            } else {
                Access::Ordinary
            },
            || configured().map(|server| server.by(self.routes.clone())),
            update,
        )
        .await
    }
    pub(super) fn stop(&self) {
        self.ready.store(false, Ordering::Release);
        if let Ok(mut reads) = self.hidden.0.lock() {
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
        let (_, index, engine, enabled) =
            if let Some(entry) = cache.as_ref().filter(|v| v.0 == generation) {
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
                let enabled = settings.enabled(Preference::Suggestions);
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
                            Arc::new(Field::new(profile, rows)),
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
        publish(index.suggest(profile, &input, None)?);
        if !enabled || !remote_query_allowed(&input) {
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
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(2));
        let mut response = self
            .routes
            .client(client)
            .await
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
        let web = WebSuggestions::parse(profile, &input, &bytes)?;
        if generation == current() {
            publish(index.suggest(profile, &input, Some(&web))?);
        }
        Ok(())
    }

    async fn run(
        &self,
        scope: Scope,
        revision: i64,
        request: Request,
        mut publish: impl FnMut(SearchView<'_>) + Send,
    ) -> zephium_search::Result<product::CardId> {
        use zephium_search::Error;
        if self.visible.window_scope() != Some(scope)
            || scope.profile != self.partition.profile()
            || scope.workspace.is_none()
        {
            return Err(Error::Refused);
        }
        request.check()?;
        let op = self
            .product
            .submit(
                scope,
                revision,
                Intent::Open {
                    content: Open::Search(request.query.clone()),
                    origin: Origin::Field,
                },
            )
            .await
            .map_err(|_| Error::Unavailable)?;
        let card = op
            .changes
            .iter()
            .find_map(|c| {
                if let Change::Card(_, id) = c {
                    Some(*id)
                } else {
                    None
                }
            })
            .ok_or(Error::Unavailable)?;
        let places = SearchPlaces::default();
        let mut update = |subject: &Subject| {
            publish(SearchView {
                card,
                subject,
                places: places.clone(),
            })
        };
        // The DOM arrives as one page. Publish its layout once, before storage.
        let (subject, _) = self
            .results(request, |s| {
                if s.engine().is_none() || s.hits().is_empty() {
                    update(s);
                }
            })
            .await?;
        update(&subject);
        self.product
            .submit(scope, op.revision, subject.archive(card)?)
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok(card)
    }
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
    pub places: SearchPlaces,
}

pub use zephium_search::SearchPlaces;

impl WorkspaceSearch {
    /// Only the window holding the original map may open another engine tab.
    pub async fn media(
        &self,
        subject: &Subject,
        kind: zephium_search::Kind,
    ) -> zephium_search::Result<zephium_search::MediaTab> {
        if !self.search.visible.active_scope(self.scope)
            || self.scope.profile != self.search.partition.profile()
            || !self.search.can_map()
        {
            return Err(zephium_search::Error::Refused);
        }
        HiddenPage {
            reader: &self.search,
            engine: self.search.engine_choice(),
        }
        .read_tab(subject, kind)
        .await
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
    pub async fn run(
        &self,
        request: Request,
        publish: impl FnMut(SearchView<'_>) + Send,
    ) -> zephium_search::Result<product::CardId> {
        self.search
            .run(self.scope, self.revision, request, publish)
            .await
    }
}

/// Reads public pages and pictures with no profile behind it, for a map that
/// is shown without its window.
pub async fn public_pictures() -> zephium_search::Pictures {
    use zephium_public_fetch::PublicReader;
    let routes = RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let mut ready = routes.changed();
    // Without a route yet, the first reads say so themselves.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), ready.changed()).await;
    zephium_search::Pictures::new(&PublicReader::new(Default::default(), routes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_search::{Error, Mode};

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
        let server = configured().unwrap();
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
                dispatch(page, request, Access::Ordinary, configured, |_| {}),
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
}
