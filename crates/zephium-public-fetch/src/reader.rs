use std::{
    collections::HashMap,
    future::{poll_fn, Future},
    net::ToSocketAddrs,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, PoisonError,
    },
    task::Poll,
    time::Instant,
};

use reqwest::header::{
    HeaderMap, ACCEPT, ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_TYPE, LOCATION, RETRY_AFTER,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::content::{self, Admission};
use crate::decode::{Coding, Pipeline};
use crate::guard::{self, ResolverSlots};
use crate::limits::{
    ReaderLimits, MAX_LOCATION_BYTES, MAX_RASTER_BYTES, MAX_REDIRECTS, MAX_RULES_REDIRECTS,
    RESOLVER_SLOTS_PER_READ, SESSION_IDLE_PER_HOST, SESSION_IDLE_TIMEOUT, SNIFF_BYTES,
};
use crate::pacing::Pacing;
use crate::probe::{ConnectTiming, ReadProbe};
use crate::route::Route;
use crate::source::RouteSource;
use crate::types::{
    Expect, PublicBody, ReadRefusal, ReadRequest, SizeLimit, StatusClass, StatusRefusal,
    TimeoutPhase, Timings,
};

/// The one identity every anonymous Zephium request presents.
pub const USER_AGENT: &str = "Zephium-Agent-Browser/0.1";
const ACCEPTED_CODINGS: &str = "gzip, br";

pub(crate) enum Policy {
    Product,
    #[cfg(test)]
    Fixture(Arc<crate::fixture::Fixture>),
}

impl Policy {
    fn admits(&self, url: &url::Url) -> bool {
        match self {
            Policy::Product => guard::public_target(url),
            #[cfg(test)]
            Policy::Fixture(fixture) => fixture.admits(url),
        }
    }

    fn https_only(&self) -> bool {
        match self {
            Policy::Product => true,
            #[cfg(test)]
            Policy::Fixture(_) => false,
        }
    }

    fn resolver(&self, slots: &Arc<ResolverSlots>) -> Arc<dyn reqwest::dns::Resolve> {
        match self {
            Policy::Product => guard::vetting_resolver(slots.clone()),
            #[cfg(test)]
            Policy::Fixture(fixture) => fixture.resolver(),
        }
    }
}

#[derive(Default)]
struct Counters {
    reads: AtomicU64,
    completed: AtomicU64,
    truncated: AtomicU64,
    wire_bytes: AtomicU64,
    decoded_bytes: AtomicU64,
    connections: AtomicU64,
    refusals: [AtomicU64; ReadRefusal::ALL.len()],
}

/// Aggregate counts for a bench; classes, counts and sizes only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterSnapshot {
    pub reads: u64,
    pub completed: u64,
    pub truncated: u64,
    pub wire_bytes: u64,
    pub decoded_bytes: u64,
    pub connections: u64,
    refusals: [u64; ReadRefusal::ALL.len()],
}

impl CounterSnapshot {
    pub fn refused(&self, class: ReadRefusal) -> u64 {
        self.refusals[class.index()]
    }

    pub fn refusals(&self) -> u64 {
        self.refusals.iter().sum()
    }
}

struct Inner {
    limits: ReaderLimits,
    policy: Policy,
    global: Arc<Semaphore>,
    hosts: Mutex<HashMap<String, Arc<Semaphore>>>,
    pacing: Pacing,
    resolver_slots: Arc<ResolverSlots>,
    counters: Counters,
    routes: RouteSource,
    markdown: Mutex<crate::markdown::Indexes>,
}

/// The only way the map touches the network: anonymous, bounded reads of
/// public HTTPS pages. Cheap to clone; clones share limits and counters.
#[derive(Clone)]
pub struct PublicReader {
    inner: Arc<Inner>,
}

impl PublicReader {
    /// Reads take `routes`' route; a change refuses reads in flight.
    pub fn new(limits: ReaderLimits, routes: RouteSource) -> Self {
        Self::with_policy(limits, Policy::Product, routes)
    }

    #[cfg(test)]
    pub(crate) fn fixture(limits: ReaderLimits, fixture: Arc<crate::fixture::Fixture>) -> Self {
        let system = fixture.clone();
        let routes = RouteSource::primed(
            Arc::new(move || system.system_route()),
            RouteSource::FIXTURE,
        );
        Self::fixture_with(limits, fixture, routes)
    }

    #[cfg(test)]
    pub(crate) fn fixture_with(
        limits: ReaderLimits,
        fixture: Arc<crate::fixture::Fixture>,
        routes: RouteSource,
    ) -> Self {
        Self::with_policy(limits, Policy::Fixture(fixture), routes)
    }

    #[cfg(test)]
    pub(crate) fn routes(&self) -> &RouteSource {
        &self.inner.routes
    }

    fn with_policy(limits: ReaderLimits, policy: Policy, routes: RouteSource) -> Self {
        let limits = limits.clamped();
        Self {
            inner: Arc::new(Inner {
                limits,
                policy,
                global: Arc::new(Semaphore::new(limits.max_concurrent)),
                hosts: Mutex::new(HashMap::new()),
                pacing: Pacing::default(),
                resolver_slots: Arc::new(ResolverSlots::new(
                    limits.max_concurrent * RESOLVER_SLOTS_PER_READ,
                )),
                counters: Counters::default(),
                markdown: Mutex::default(),
                routes,
            }),
        }
    }

    pub async fn admit_render(&self, url: &url::Url, search: bool) -> Result<(), ReadRefusal> {
        self.inner.pacing.admit(url, search).await
    }

    pub fn defer_origin(&self, url: &url::Url) {
        self.inner.pacing.back_off(url, None);
    }

    pub fn limits(&self) -> ReaderLimits {
        self.inner.limits
    }

    /// A short-lived session that may reuse connections between its own
    /// reads. Limits and origin pacing are shared by all sessions.
    pub fn session(&self) -> ReadSession {
        ReadSession {
            reader: self.clone(),
            client: Mutex::new(None),
            direct_only: None,
            budget: None,
            observer: None,
        }
    }

    /// Refuse proxy routes and check each request URL before sending it.
    pub fn direct_session(&self, admits: fn(&url::Url) -> bool) -> ReadSession {
        ReadSession {
            direct_only: Some(admits),
            ..self.session()
        }
    }

    pub async fn read(&self, request: ReadRequest) -> Result<PublicBody, ReadRefusal> {
        self.session().read(request).await
    }

    pub fn counters(&self) -> CounterSnapshot {
        let counters = &self.inner.counters;
        let load = |counter: &AtomicU64| counter.load(Ordering::Acquire);
        let mut refusals = [0; ReadRefusal::ALL.len()];
        for (slot, counter) in refusals.iter_mut().zip(&counters.refusals) {
            *slot = load(counter);
        }
        CounterSnapshot {
            reads: load(&counters.reads),
            completed: load(&counters.completed),
            truncated: load(&counters.truncated),
            wire_bytes: load(&counters.wire_bytes),
            decoded_bytes: load(&counters.decoded_bytes),
            connections: load(&counters.connections),
            refusals,
        }
    }
}

struct SessionClient {
    client: reqwest::Client,
    /// The route's generation and the proxy sign-ins'.
    key: (u64, u64),
    hop: Route,
}

struct MapBudget {
    remaining: AtomicU64,
}
pub struct ReadSession {
    observer: Option<Box<ContactObserver>>,
    budget: Option<MapBudget>,
    reader: PublicReader,
    client: Mutex<Option<SessionClient>>,
    direct_only: Option<fn(&url::Url) -> bool>,
}

struct HostPermit {
    inner: Arc<Inner>,
    key: String,
    semaphore: Option<Arc<Semaphore>>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Drop for HostPermit {
    fn drop(&mut self) {
        drop(self.permit.take());
        drop(self.semaphore.take());
        let mut hosts = self
            .inner
            .hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if hosts
            .get(&self.key)
            .is_some_and(|semaphore| Arc::strong_count(semaphore) == 1)
        {
            hosts.remove(&self.key);
        }
    }
}

fn host_key(url: &url::Url) -> String {
    format!(
        "{}:{}",
        url.host_str().unwrap_or_default().trim_end_matches('.'),
        url.port_or_known_default().unwrap_or_default()
    )
}

async fn host_permit(inner: &Arc<Inner>, url: &url::Url) -> Result<HostPermit, ReadRefusal> {
    let key = host_key(url);
    let semaphore = inner
        .hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(key.clone())
        .or_insert_with(|| Arc::new(Semaphore::new(inner.limits.max_per_host)))
        .clone();
    let mut permit = HostPermit {
        inner: inner.clone(),
        key,
        semaphore: Some(semaphore.clone()),
        permit: None,
    };
    permit.permit = Some(
        semaphore
            .acquire_owned()
            .await
            .map_err(|_| ReadRefusal::Transport)?,
    );
    Ok(permit)
}

struct ProxyOnly {
    host: String,
    slots: Arc<ResolverSlots>,
}

impl reqwest::dns::Resolve for ProxyOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        // Through a proxy the only name this client may look up is the
        // proxy's own; a destination resolved here would mean a direct path.
        let own = name.as_str().eq_ignore_ascii_case(&self.host);
        let host = self.host.clone();
        let slots = self.slots.clone();
        Box::pin(async move {
            if !own {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    guard::NonPublicAnswer,
                )
                .into());
            }
            Ok(guard::resolve_with(slots, move || {
                let addresses: Vec<_> = (host.as_str(), 0)
                    .to_socket_addrs()?
                    .take(guard::MAX_RESOLVED_ADDRESSES)
                    .collect();
                Ok(Box::new(addresses.into_iter()))
            })
            .await?)
        })
    }
}

fn build_client(inner: &Inner, route: &Route) -> Result<reqwest::Client, ReadRefusal> {
    let limits = &inner.limits;
    let builder = reqwest::Client::builder()
        .no_proxy()
        .https_only(inner.policy.https_only())
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .connect_timeout(limits.connect_timeout)
        .read_timeout(limits.first_byte_timeout)
        .timeout(limits.max_duration)
        .pool_max_idle_per_host(SESSION_IDLE_PER_HOST)
        .pool_idle_timeout(SESSION_IDLE_TIMEOUT)
        .http2_max_header_list_size(u32::try_from(limits.max_header_bytes).unwrap_or(u32::MAX))
        .user_agent(USER_AGENT)
        .connector_layer(ConnectTiming);
    let builder = match route {
        Route::Direct => builder.dns_resolver(inner.policy.resolver(&inner.resolver_slots)),
        Route::Http { host, .. } | Route::Socks { host, .. } => {
            let proxy = route
                .proxy_url()
                .and_then(|url| crate::sign_in::signed(&url))
                .and_then(|url| reqwest::Proxy::all(url).ok())
                .ok_or(ReadRefusal::ProxyUnsupported)?;
            builder.proxy(proxy).dns_resolver(Arc::new(ProxyOnly {
                host: host.clone(),
                slots: inner.resolver_slots.clone(),
            }))
        }
        Route::System(_) | Route::Unsupported => return Err(ReadRefusal::ProxyUnsupported),
    };
    builder.build().map_err(|_| ReadRefusal::Transport)
}

fn accept(expect: Expect) -> &'static str {
    match expect {
        Expect::Document => "text/markdown, text/html;q=0.9, application/xhtml+xml;q=0.8",
        Expect::Html => "text/html,application/xhtml+xml;q=0.9",
        Expect::Xml => "application/xml,text/xml;q=0.9,application/gzip;q=0.8",
        Expect::Text => "text/markdown,text/plain;q=0.9",
        Expect::Raster => {
            "image/png,image/jpeg,image/webp,image/gif,image/x-icon;q=0.9,image/vnd.microsoft.icon;q=0.9"
        }
    }
}

fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len() + value.len() + 4)
        .sum()
}

fn single(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Result<Option<&[u8]>, ()> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (None, _) => Ok(None),
        (Some(value), None) => Ok(Some(value.as_bytes())),
        (Some(_), Some(_)) => Err(()),
    }
}

fn coding(headers: &HeaderMap) -> Result<Coding, ReadRefusal> {
    let value = single(headers, CONTENT_ENCODING).map_err(|_| ReadRefusal::Encoding)?;
    let Some(value) = value else {
        return Ok(Coding::Identity);
    };
    let value = std::str::from_utf8(value).map_err(|_| ReadRefusal::Encoding)?;
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "identity" => Ok(Coding::Identity),
        "gzip" | "x-gzip" => Ok(Coding::Gzip),
        "br" => Ok(Coding::Brotli),
        _ => Err(ReadRefusal::Encoding),
    }
}

/// Whether a check stands in place of the page. Some of its keepers name
/// themselves on every page they let through, so for them it also has to be
/// refused.
fn challenged(status: u16, headers: &HeaderMap) -> bool {
    let marked = |name: &str, values: &[&[u8]]| {
        headers.get(name).is_some_and(|value| {
            values
                .iter()
                .any(|v| value.as_bytes().eq_ignore_ascii_case(v))
        })
    };
    marked("cf-mitigated", &[b"challenge"])
        || marked("x-amzn-waf-action", &[b"challenge", b"captcha"])
        || matches!(status, 403 | 405 | 429)
            && ["x-datadome", "x-dd-b"]
                .iter()
                .any(|name| headers.contains_key(*name))
}

fn back_off_response(pacing: &Pacing, url: &url::Url, status: u16, headers: &HeaderMap) {
    if matches!(status, 429 | 503) {
        let retry = single(headers, RETRY_AFTER)
            .ok()
            .flatten()
            .and_then(|value| std::str::from_utf8(value).ok());
        pacing.back_off(url, retry);
    }
}

fn status_refusal(status: u16) -> StatusRefusal {
    match status {
        401 => StatusRefusal::LoginRequired,
        403 | 451 => StatusRefusal::Denied,
        429 | 503 => StatusRefusal::RateLimited,
        404 | 410 => StatusRefusal::Missing,
        400..=499 => StatusRefusal::Client,
        500..=599 => StatusRefusal::Server,
        _ => StatusRefusal::Unexpected,
    }
}

fn location(headers: &HeaderMap, current: &url::Url) -> Result<url::Url, ReadRefusal> {
    let value = single(headers, LOCATION)
        .ok()
        .flatten()
        .filter(|value| value.len() <= MAX_LOCATION_BYTES)
        .ok_or(ReadRefusal::RedirectRefused)?;
    let text = std::str::from_utf8(value).map_err(|_| ReadRefusal::RedirectRefused)?;
    let mut next = current
        .join(text)
        .map_err(|_| ReadRefusal::RedirectRefused)?;
    next.set_fragment(None);
    Ok(next)
}

fn send_refusal(error: &reqwest::Error, probe: &ReadProbe) -> ReadRefusal {
    if guard::refused_answer(error) {
        ReadRefusal::DnsRefused
    } else if error.is_timeout() && error.is_connect() {
        ReadRefusal::Timeout(TimeoutPhase::Connect)
    } else if error.is_timeout() {
        probe.timeout()
    } else {
        ReadRefusal::Transport
    }
}

type ContactObserver = dyn Fn(&url::Url, &ReadRequest) + Send + Sync;

impl ReadSession {
    pub fn observe_contacts(
        mut self,
        observer: impl Fn(&url::Url, &ReadRequest) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Box::new(observer));
        self
    }
    pub fn with_map_budget(mut self, bytes: u64) -> Self {
        self.budget = Some(MapBudget {
            remaining: AtomicU64::new(bytes),
        });
        self
    }

    fn charge(&self, size: u64) -> Result<(), ReadRefusal> {
        if let Some(budget) = &self.budget {
            let before = budget
                .remaining
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    Some(n.saturating_sub(size))
                })
                .unwrap_or(0);
            if before < size {
                return Err(ReadRefusal::TooLarge(SizeLimit::Wire));
            }
        }
        Ok(())
    }

    fn admits(&self, url: &url::Url) -> bool {
        self.reader.inner.policy.admits(url) && self.direct_only.is_none_or(|admits| admits(url))
    }

    fn redirect_target(
        &self,
        headers: &HeaderMap,
        current: &url::Url,
    ) -> Result<url::Url, ReadRefusal> {
        let next = location(headers, current)?;
        if !self.admits(&next) {
            return Err(ReadRefusal::RedirectRefused);
        }
        Ok(next)
    }

    fn client(
        &self,
        generation: u64,
        admitted: &Route,
        hop: &Route,
    ) -> Result<reqwest::Client, ReadRefusal> {
        if self.direct_only.is_some() && *admitted != Route::Direct {
            return Err(ReadRefusal::ProxyUnsupported);
        }
        let inner = &self.reader.inner;
        let key = (generation, crate::sign_in::revision());
        let mut slot = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(current) = slot
            .as_ref()
            .filter(|current| current.key == key && current.hop == *hop)
        {
            return Ok(current.client.clone());
        }
        *slot = None;
        let client = build_client(inner, hop)?;
        *slot = Some(SessionClient {
            client: client.clone(),
            key,
            hop: hop.clone(),
        });
        Ok(client)
    }

    pub async fn read(&self, request: ReadRequest) -> Result<PublicBody, ReadRefusal> {
        self.read_with_redirect_policy(request, &|_| true).await
    }

    pub async fn read_with_redirect_policy(
        &self,
        request: ReadRequest,
        allows: &(dyn Fn(&url::Url) -> bool + Sync),
    ) -> Result<PublicBody, ReadRefusal> {
        let inner = &self.reader.inner;
        inner.counters.reads.fetch_add(1, Ordering::AcqRel);
        let started = Instant::now();
        let probe = Arc::new(ReadProbe::default());
        let mut changed = inner.routes.changed();
        let admission = inner.routes.current();
        let generation = admission.0;
        let deadline = request.deadline.min(started + inner.limits.max_duration);
        let outcome = if deadline <= started {
            Err(ReadRefusal::Timeout(TimeoutPhase::Queue))
        } else {
            tokio::select! {
                biased;
                Ok(()) = changed.changed() => Err(ReadRefusal::RouteChanged),
                result = tokio::time::timeout_at(
                    tokio::time::Instant::from_std(deadline),
                    self.read_document(request, &probe, started, admission, allows),
                ) => result.unwrap_or_else(|_| Err(probe.timeout())),
            }
        };
        let mut outcome = inner.routes.at_generation(generation, || outcome).flatten();
        if let Ok(body) = &mut outcome {
            body.wire_bytes = probe.wire();
            body.hops = probe.redirects.load(Ordering::Acquire);
            body.timings.total = started.elapsed();
        }
        if matches!(outcome, Err(ReadRefusal::Timeout(TimeoutPhase::Connect))) {
            inner.routes.request_refresh();
        }
        let counters = &inner.counters;
        counters
            .connections
            .fetch_add(probe.opened(), Ordering::AcqRel);
        counters
            .wire_bytes
            .fetch_add(probe.wire(), Ordering::AcqRel);
        match &outcome {
            Ok(body) => {
                counters.completed.fetch_add(1, Ordering::AcqRel);
                counters
                    .truncated
                    .fetch_add(u64::from(body.truncated), Ordering::AcqRel);
                counters
                    .decoded_bytes
                    .fetch_add(body.bytes.len() as u64, Ordering::AcqRel);
            }
            Err(refusal) => {
                counters.refusals[refusal.index()].fetch_add(1, Ordering::AcqRel);
            }
        }
        outcome
    }

    async fn read_document(
        &self,
        request: ReadRequest,
        probe: &Arc<ReadProbe>,
        started: Instant,
        admission: (u64, Route),
        allows: &(dyn Fn(&url::Url) -> bool + Sync),
    ) -> Result<PublicBody, ReadRefusal> {
        let (page, header_link) = self
            .attempt(&request, probe, started, admission.clone(), allows)
            .await?;
        if request.expect != Expect::Document
            || page.media_type.as_deref() == Some("text/markdown")
            || page.bytes.is_empty()
            || page.bytes.len() >= self.reader.inner.limits.max_decoded_bytes
        {
            return Ok(page);
        }
        let base = &page.final_url;
        let same_site =
            |url: &url::Url| base.origin() == url.origin() && allows(url) && self.admits(url);
        let mut alternate = header_link.or_else(|| crate::markdown::advertised(base, &page.bytes));
        if alternate.is_none() {
            let origin = base.origin().ascii_serialization();
            let index = base
                .join("/llms.txt")
                .map_err(|_| ReadRefusal::NotPublicHttps)?;
            if !same_site(&index) {
                return Ok(page);
            }
            let cached = self
                .reader
                .inner
                .markdown
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .lookup(&origin, admission.0, base);
            alternate = match cached {
                Some(candidate) => candidate,
                None => {
                    let lookup = ReadRequest {
                        url: index.clone(),
                        expect: Expect::Text,
                        max_bytes: request.max_bytes.min(crate::markdown::INDEX_BYTES),
                        deadline: request.deadline,
                    };
                    let (entries, cacheable) = match self
                        .attempt(&lookup, probe, started, admission.clone(), &same_site)
                        .await
                    {
                        Ok((body, _)) => (
                            crate::markdown::links(&body.final_url, &body.bytes),
                            !body.truncated,
                        ),
                        Err(
                            ReadRefusal::WrongContentType
                            | ReadRefusal::Status(StatusRefusal::Client | StatusRefusal::Missing),
                        ) => (Vec::new(), true),
                        Err(
                            ReadRefusal::Transport | ReadRefusal::Status(StatusRefusal::Server),
                        ) => return Ok(page),
                        Err(error) => return Err(error),
                    };
                    let candidate = crate::markdown::matching(&entries, base);
                    if cacheable {
                        self.reader
                            .inner
                            .markdown
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(origin, admission.0, entries);
                    }
                    candidate
                }
            };
        }
        let Some(url) = alternate.filter(|url| url != base && same_site(url)) else {
            return Ok(page);
        };
        if probe.decoded.load(Ordering::Acquire) as usize
            >= self.reader.inner.limits.max_decoded_bytes
        {
            return Ok(page);
        }
        let alternate = ReadRequest {
            url,
            expect: Expect::Text,
            ..request
        };
        match self
            .attempt(&alternate, probe, started, admission, &same_site)
            .await
        {
            Ok((body, _)) if !body.bytes.is_empty() => Ok(body),
            Ok(_)
            | Err(
                ReadRefusal::WrongContentType
                | ReadRefusal::Transport
                | ReadRefusal::Status(
                    StatusRefusal::Client | StatusRefusal::Missing | StatusRefusal::Server,
                ),
            ) => Ok(page),
            Err(error) => Err(error),
        }
    }

    async fn attempt(
        &self,
        request: &ReadRequest,
        probe: &Arc<ReadProbe>,
        started: Instant,
        admission: (u64, Route),
        allows: &(dyn Fn(&url::Url) -> bool + Sync),
    ) -> Result<(PublicBody, Option<url::Url>), ReadRefusal> {
        let inner = &self.reader.inner;
        let limits = inner.limits;
        let mut current = request.url.clone();
        current.set_fragment(None);
        if !self.admits(&current) {
            return Err(ReadRefusal::NotPublicHttps);
        }

        let (generation, route) = admission;
        let ceiling = match request.expect {
            Expect::Raster => limits.max_decoded_bytes.min(MAX_RASTER_BYTES),
            _ => limits.max_decoded_bytes,
        };
        let remaining = ceiling.saturating_sub(probe.decoded.load(Ordering::Acquire) as usize);
        if remaining == 0 {
            return Err(ReadRefusal::TooLarge(SizeLimit::Wire));
        }
        let cap = request.max_bytes.clamp(1, remaining);
        let mut host = host_permit(inner, &current).await?;
        let mut global = inner
            .global
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ReadRefusal::Transport)?;
        let queued = started.elapsed();
        let mut visited = vec![current.clone()];
        let most_redirects = match request.is_rules() {
            true => MAX_RULES_REDIRECTS,
            false => MAX_REDIRECTS,
        };
        let (response, first_byte) = loop {
            if self
                .budget
                .as_ref()
                .is_some_and(|budget| budget.remaining.load(Ordering::Acquire) == 0)
            {
                return Err(ReadRefusal::TooLarge(SizeLimit::Wire));
            }
            let hop = inner.routes.hop(&current, &route).await;
            let client = self.client(generation, &route, &hop)?;
            inner.pacing.admit(&current, false).await?;
            probe.first_byte();
            let outgoing = client
                .get(current.clone())
                .header(ACCEPT, accept(request.expect))
                .header(ACCEPT_ENCODING, ACCEPTED_CODINGS);
            let response = {
                let mut sending = std::pin::pin!(async {
                    if let Some(observer) = &self.observer {
                        observer(&current, request);
                    }
                    outgoing.send().await
                });
                let admitted = poll_fn(|cx| {
                    match inner
                        .routes
                        .at_generation(generation, || sending.as_mut().poll(cx))
                    {
                        Ok(polled) => polled.map(Ok),
                        Err(refusal) => Poll::Ready(Err(refusal)),
                    }
                });
                probe
                    .scope(tokio::time::timeout(
                        limits.connect_timeout + limits.first_byte_timeout,
                        admitted,
                    ))
                    .await
                    .map_err(|_| probe.timeout())??
                    .map_err(|error| {
                        let refusal = send_refusal(&error, probe);
                        if error.is_connect() && refusal == ReadRefusal::Transport {
                            inner.routes.request_refresh();
                        }
                        refusal
                    })?
            };
            let first_byte = started.elapsed();
            let headers = response.headers();
            let size = header_bytes(headers);
            probe.add_wire(size as u64);
            if size > limits.max_header_bytes {
                return Err(ReadRefusal::TooLarge(SizeLimit::Headers));
            }
            back_off_response(&inner.pacing, &current, response.status().as_u16(), headers);
            self.charge(size as u64)?;
            if challenged(response.status().as_u16(), headers) {
                return Err(ReadRefusal::Status(StatusRefusal::Challenge));
            }
            match response.status().as_u16() {
                200 | 203 => break (response, first_byte),
                301 | 302 | 303 | 307 | 308 => {
                    let next = self.redirect_target(headers, &current)?;
                    if !allows(&next) {
                        return Err(ReadRefusal::RedirectRefused);
                    }
                    if probe.redirects.fetch_add(1, Ordering::AcqRel) >= most_redirects
                        || visited.contains(&next)
                    {
                        return Err(ReadRefusal::TooManyRedirects);
                    }
                    drop(response);
                    if host_key(&next) != host_key(&current) {
                        drop(global);
                        drop(host);
                        probe.queue();
                        host = host_permit(inner, &next).await?;
                        global = inner
                            .global
                            .clone()
                            .acquire_owned()
                            .await
                            .map_err(|_| ReadRefusal::Transport)?;
                    }
                    visited.push(next.clone());
                    current = next;
                }
                status => return Err(ReadRefusal::Status(status_refusal(status))),
            }
        };
        let status = if response.status().as_u16() == 200 {
            StatusClass::Ok
        } else {
            StatusClass::NonAuthoritative
        };
        let declared = content::parse_content_type(
            single(response.headers(), CONTENT_TYPE).map_err(|_| ReadRefusal::WrongContentType)?,
        )?;
        let expect = content::representation(request.expect, declared.as_ref());
        let admission: Admission = content::admit(expect, declared.as_ref())?;
        let alternate = (request.expect == Expect::Document && expect == Expect::Html)
            .then(|| {
                response
                    .headers()
                    .get_all(reqwest::header::LINK)
                    .iter()
                    .filter_map(|value| value.to_str().ok())
                    .find_map(|value| crate::markdown::header_alternate(&current, value))
            })
            .flatten();
        let mut pipeline = Pipeline::new(coding(response.headers())?, admission.wrapped, cap);
        probe.body();
        let mut response = response;
        let mut checked = false;
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            if error.is_timeout() {
                ReadRefusal::Timeout(TimeoutPhase::Body)
            } else {
                ReadRefusal::Transport
            }
        })? {
            let body_wire = probe
                .body_wire
                .fetch_add(chunk.len() as u64, Ordering::AcqRel)
                .saturating_add(chunk.len() as u64);
            probe.add_wire(chunk.len() as u64);
            self.charge(chunk.len() as u64)?;
            if body_wire > limits.max_wire_bytes {
                return Err(ReadRefusal::TooLarge(SizeLimit::Wire));
            }
            let more = pipeline.push(&chunk).map_err(|_| ReadRefusal::Encoding)?;
            if !checked && pipeline.decoded().len() >= SNIFF_BYTES {
                content::check_body(expect, admission, pipeline.decoded())?;
                checked = true;
            }
            if !more {
                break;
            }
        }
        drop(response);
        let (mut bytes, mut truncated) = pipeline.finish().map_err(|_| ReadRefusal::Encoding)?;
        probe
            .decoded
            .fetch_add(bytes.len() as u64, Ordering::AcqRel);
        if !checked {
            content::check_body(expect, admission, &bytes)?;
        }
        if request.max_bytes == 0 && !bytes.is_empty() {
            bytes.clear();
            truncated = true;
        }
        if truncated && request.expect == Expect::Raster {
            return Err(ReadRefusal::TooLarge(SizeLimit::Wire));
        }
        let (media_type, charset) = declared
            .map(|declared| (Some(declared.essence), declared.charset))
            .unwrap_or_default();
        Ok((
            PublicBody {
                final_url: current,
                hops: probe.redirects.load(Ordering::Acquire),
                status,
                media_type,
                charset,
                bytes,
                truncated,
                wire_bytes: probe.wire(),
                timings: Timings {
                    queued,
                    connect: probe.connect(),
                    first_byte,
                    total: started.elapsed(),
                },
            },
            alternate,
        ))
    }
}

#[cfg(test)]
mod direct_tests {
    use super::*;

    #[test]
    fn markdown_negotiation_preserves_html_and_refuses_mislabeled_bodies() {
        assert_eq!(
            accept(Expect::Document).split(',').next(),
            Some("text/markdown")
        );
        for (mime, bytes, valid) in [
            ("text/markdown", b"# A document".as_slice(), true),
            ("text/html", b"<html>Page", true),
            ("text/markdown", b"<html>Disguised", false),
            ("application/javascript", b"42", false),
            ("text/markdown", b"%PDF-1.6", false),
        ] {
            let declared = content::parse_content_type(Some(mime.as_bytes())).unwrap();
            let kind = content::representation(Expect::Document, declared.as_ref());
            assert_eq!(
                content::admit(kind, declared.as_ref())
                    .and_then(|admission| content::check_body(kind, admission, bytes))
                    .is_ok(),
                valid
            );
        }
    }

    #[tokio::test]
    async fn map_wire_charges_are_shared_by_reads_and_isolated_by_session() {
        let reader = PublicReader::fixture(ReaderLimits::default(), Arc::default());
        let map = reader.session().with_map_budget(10);
        assert_eq!(map.charge(6), Ok(()));
        assert_eq!(map.charge(4), Ok(()));
        assert_eq!(map.charge(1), Err(ReadRefusal::TooLarge(SizeLimit::Wire)));
        let other = reader.session().with_map_budget(2);
        assert_eq!(other.charge(3), Err(ReadRefusal::TooLarge(SizeLimit::Wire)));
        assert_eq!(other.charge(1), Err(ReadRefusal::TooLarge(SizeLimit::Wire)));
        assert_eq!(reader.session().charge(11), Ok(()));
    }

    #[tokio::test]
    async fn direct_only_reads_refuse_the_proxy_route_without_connecting() {
        let fixture = Arc::new(crate::fixture::Fixture::default());
        *fixture.system.lock().unwrap() = Some(crate::route::http_proxy("proxy.example.com:8080"));
        let reader = PublicReader::fixture(ReaderLimits::default(), fixture.clone());
        let session = reader
            .direct_session(|url| url.query().is_none())
            .observe_contacts(|_, _| panic!("refused before dispatch"));
        let denied = session
            .read(ReadRequest {
                url: url::Url::parse("https://example.com/page").unwrap(),
                expect: Expect::Html,
                max_bytes: 1024,
                deadline: Instant::now() + std::time::Duration::from_secs(1),
            })
            .await;
        assert!(matches!(denied, Err(ReadRefusal::ProxyUnsupported)));
        assert_eq!(reader.counters().connections, 0);
        assert!(fixture.lookups.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn direct_only_reads_refuse_credential_queries_and_private_redirects() {
        let fixture = Arc::new(crate::fixture::Fixture::default());
        fixture.names.lock().unwrap().insert(
            "docs.example.com".into(),
            vec![std::net::Ipv4Addr::LOCALHOST.into()],
        );
        let reader = PublicReader::fixture(ReaderLimits::default(), fixture.clone());
        let session = reader.direct_session(|url| url.query().is_none());
        let initial = url::Url::parse("https://example.com/page").unwrap();
        for (expect, target) in [
            (Expect::Html, "https://example.com/reset?next=opaque"),
            (Expect::Raster, "https://example.com/image?invite=opaque"),
        ] {
            let url = url::Url::parse(target).unwrap();
            assert!(matches!(
                session
                    .read(ReadRequest {
                        url,
                        expect,
                        max_bytes: 1024,
                        deadline: Instant::now() + std::time::Duration::from_secs(1),
                    })
                    .await,
                Err(ReadRefusal::NotPublicHttps)
            ));
        }
        for target in [
            "https://127.0.0.1/image",
            "https://internal.local/image",
            "/reset?next=opaque",
            "/image?invite=opaque",
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(
                LOCATION,
                reqwest::header::HeaderValue::from_str(target).unwrap(),
            );
            assert_eq!(
                session.redirect_target(&headers, &initial),
                Err(ReadRefusal::RedirectRefused)
            );
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            LOCATION,
            reqwest::header::HeaderValue::from_static("https://docs.example.com/public"),
        );
        let url = session.redirect_target(&headers, &initial).unwrap();
        let result = session
            .read(ReadRequest {
                url,
                expect: Expect::Raster,
                max_bytes: 1024,
                deadline: Instant::now() + std::time::Duration::from_secs(2),
            })
            .await;
        assert!(matches!(result, Err(ReadRefusal::DnsRefused)));
        assert_eq!(*fixture.lookups.lock().unwrap(), ["docs.example.com"]);
        assert_eq!(reader.counters().connections, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::dns::Resolve;

    #[tokio::test]
    async fn a_retry_after_fixture_is_shared_before_any_new_connection() {
        let reader = PublicReader::fixture(
            ReaderLimits::default(),
            Arc::new(crate::fixture::Fixture::default()),
        );
        let refusal = ReadRefusal::Status(StatusRefusal::RateLimited);
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, "120".parse().unwrap());
        for (port, status) in [(81, 429), (82, 503)] {
            let url = url::Url::parse(&format!("http://127.0.0.1:{port}/read")).unwrap();
            back_off_response(&reader.inner.pacing, &url, status, &headers);
            let map = reader.session().with_map_budget(1024);
            let work = reader.clone().session().with_map_budget(1024);
            let spread = reader.session();
            for session in [map, work, spread] {
                let session =
                    session.observe_contacts(|_, _| panic!("a cooled-down origin was contacted"));
                let result = session
                    .read(ReadRequest {
                        url: url.clone(),
                        expect: Expect::Html,
                        max_bytes: 4096,
                        deadline: Instant::now() + std::time::Duration::from_secs(2),
                    })
                    .await;
                assert_eq!(result, Err(refusal));
            }
            assert_eq!(reader.admit_render(&url, false).await, Err(refusal));
        }
        assert_eq!(reader.counters().connections, 0);
    }

    #[test]
    fn equivalent_dns_names_share_one_host_key() {
        let bare = url::Url::parse("https://example.com/").unwrap();
        let rooted = url::Url::parse("https://example.com./").unwrap();
        assert_eq!(host_key(&bare), host_key(&rooted));
    }

    #[tokio::test]
    async fn proxy_dns_refuses_when_the_physical_resolver_slot_is_busy() {
        let slots = Arc::new(ResolverSlots::new(1));
        let proxy = ProxyOnly {
            host: "127.0.0.1".into(),
            slots: slots.clone(),
        };
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, released) = std::sync::mpsc::channel();
        let worker = tokio::spawn(guard::resolve_with(slots, move || {
            started.send(()).unwrap();
            released.recv().unwrap();
            Ok(Box::new(std::iter::empty()))
        }));
        ready.await.unwrap();
        let refused = proxy.resolve("127.0.0.1".parse().unwrap()).await;
        release.send(()).unwrap();
        assert_eq!(worker.await.unwrap().unwrap().count(), 0);
        assert!(
            matches!(refused, Err(error) if error.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::WouldBlock))
        );
    }
}
