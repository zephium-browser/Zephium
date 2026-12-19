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
    inspect_results, Access, ConfiguredServer, Field, HiddenPage, PageFailure, Reading, Request,
    ResultsPage, ResultsSource, Source, Subject, Suggestion, WebSuggestions,
};

#[derive(Default, Clone)]
pub(super) struct HiddenReads(Arc<Mutex<HashMap<ItemId, async_channel::Sender<EngineEvent>>>>);

impl HiddenReads {
    pub(super) fn route(&self, event: &EngineEvent) -> bool {
        use EngineEvent::*;
        let id = match event {
            DocumentRead { id, .. }
            | LoadingChanged { id, loading: false }
            | ViewCreationFailed { id }
            | Crashed { id }
            | NavigationFailureReported { id, .. }
            | NavigationBlocked { id, .. } => id,
            _ => return false,
        };
        let Ok(map) = self.0.lock() else { return false };
        let Some(tx) = map.get(id) else { return false };
        if tx.try_send(event.clone()).is_err() {
            tx.close();
        }
        true
    }
}

struct Read(Search, ItemId);
impl Drop for Read {
    fn drop(&mut self) {
        if let Ok(mut reads) = self.0.hidden.0.lock() {
            reads.remove(&self.1);
        }
        let _ = self.0.engine.close(self.1);
    }
}

impl ResultsSource for Search {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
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
            let id = ItemId::generate();
            let (send, recv) = async_channel::bounded(16);
            {
                let mut reads = this.hidden.0.lock().map_err(|_| PageFailure::Unavailable)?;
                if reads.len() >= 2 {
                    return Err(PageFailure::Limit);
                }
                reads.insert(id, send);
            }
            let _lease = Read(this.clone(), id);
            if !this.engine.create_view(
                id,
                this.partition,
                url.as_str(),
                Rect::new(0., 0., 1200., 900.),
            ) {
                return Err(PageFailure::Unavailable);
            }
            let mut attempt = 0;
            loop {
                match recv.recv().await.map_err(|_| PageFailure::Unavailable)? {
                    EngineEvent::LoadingChanged { .. } if attempt == 0 => {}
                    EngineEvent::LoadingChanged { .. } => continue,
                    EngineEvent::DocumentRead { read, result, .. }
                        if read == DocumentReadId(attempt) =>
                    {
                        let doc = result.map_err(|_| PageFailure::Unreadable)?;
                        let page = ResultsPage {
                            url: url::Url::parse(&doc.url).map_err(|_| PageFailure::External)?,
                            html: doc.html.0,
                            truncated: doc.truncated,
                        };
                        if !engine.shows_results_for(&page.url, &query) {
                            return Err(PageFailure::External);
                        }
                        let words = query.clone();
                        let (page, pending) = tokio::task::spawn_blocking(move || {
                            let pending = inspect_results(&page, engine, &words).pending;
                            (page, pending)
                        })
                        .await
                        .map_err(|_| PageFailure::Unavailable)?;
                        if !pending || attempt >= 9 {
                            return Ok(page);
                        }
                        tokio::time::sleep(Duration::from_millis(750)).await;
                    }
                    _ => return Err(PageFailure::Unavailable),
                }
                attempt += 1;
                if this.engine.read_document(id, DocumentReadId(attempt))
                    != NativeDispatch::Scheduled
                {
                    return Err(PageFailure::Unavailable);
                }
            }
        })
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
        use zephium_core::preferences::{Preference, PreferenceValue};
        match self.settings.borrow().value.value(Preference::Engine) {
            PreferenceValue::Text(name) => SearchEngine::from_id(&name).unwrap_or_default(),
            _ => SearchEngine::default(),
        }
    }
    pub(crate) async fn results(
        &self,
        request: Request,
        mut update: impl FnMut(&Subject) + Send,
    ) -> zephium_search::Result<Subject> {
        request.check()?;
        let server = std::env::var("ZEPHIUM_SEARCH_ORIGIN")
            .ok()
            .map(|s| ConfiguredServer::new(&s))
            .transpose()?;
        if let Some(server) = server {
            let server = server.by(self.routes.clone());
            return server.search(request, Access::Ordinary, &mut update).await;
        }
        let engine = self.engine_choice();
        HiddenPage {
            reader: self,
            engine,
        }
        .search(request, Access::Ordinary, &mut update)
        .await
    }
    pub(super) fn stop(&self) {
        self.ready.store(false, Ordering::Release);
        if let Ok(mut reads) = self.hidden.0.lock() {
            for (_, tx) in reads.drain() {
                tx.close();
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
                let engine = self.engine_choice();
                let settings = self.settings.borrow().value.clone();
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
        if generation != current() {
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
        let subject = self.results(request, &mut update).await?;
        self.product
            .submit(scope, op.revision, subject.archive(card)?)
            .await
            .map_err(|_| Error::Unavailable)?;
        update(&subject);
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
