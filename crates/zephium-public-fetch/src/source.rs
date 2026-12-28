use std::{
    collections::HashMap,
    fmt,
    future::{poll_fn, Future},
    sync::{Arc, Mutex, PoisonError, RwLock, Weak},
    task::Poll,
    time::Duration,
};

use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use zephium_core::proxy::ProxyServer;

use crate::limits::{SYSTEM_ROUTE_MIN_GAP, SYSTEM_ROUTE_REFRESH, SYSTEM_ROUTE_TIMEOUT};
use crate::route::{self, PublicRoute, Route};

pub(crate) type SystemRead = Arc<dyn Fn() -> Route + Send + Sync>;
/// What the system says for one address, where its settings alone don't.
pub(crate) type SystemResolve = Arc<dyn Fn(&url::Url) -> Route + Send + Sync>;

/// How long one address's answer is kept: a script can change under us.
const ANSWER_LIFE: Duration = Duration::from_secs(60);
const MAX_ANSWERS: usize = 256;

/// Where nothing listens: a request sent here fails instead of going direct.
const NOWHERE: &str = "http://0.0.0.0:0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cadence {
    pub(crate) refresh: Duration,
    pub(crate) timeout: Duration,
    pub(crate) min_gap: Duration,
}

impl Cadence {
    pub(crate) const PRODUCT: Self = Self {
        refresh: SYSTEM_ROUTE_REFRESH,
        timeout: SYSTEM_ROUTE_TIMEOUT,
        min_gap: SYSTEM_ROUTE_MIN_GAP,
    };
}

struct State {
    /// `None` until the app's setting is reported.
    app: Option<Option<ProxyServer>>,
    /// `None` until the first system read returns or times out.
    system: Option<Route>,
    reads: u64,
    generation: u64,
    effective: Route,
}

impl State {
    fn effective(&self) -> Route {
        match &self.app {
            None => Route::Unsupported,
            Some(manual) => route::route(manual.as_ref(), || {
                self.system.clone().unwrap_or(Route::Unsupported)
            }),
        }
    }

    fn known(&self) -> bool {
        match &self.app {
            None => false,
            Some(Some(_)) => true,
            Some(None) => self.system.is_some(),
        }
    }
}

struct Shared {
    state: watch::Sender<State>,
    class: watch::Sender<PublicRoute>,
    wake: mpsc::Sender<()>,
    resolve: SystemResolve,
    answers: Mutex<HashMap<String, (u64, std::time::Instant, Route)>>,
}

impl Shared {
    fn update(&self, change: impl FnOnce(&mut State)) {
        self.state.send_modify(|state| {
            change(state);
            let effective = state.effective();
            if effective != state.effective {
                state.effective = effective;
                state.generation = state.generation.wrapping_add(1);
                self.class.send_replace(PublicRoute::of(&state.effective));
            }
        });
    }
}

/// The one route every request of ours takes: the proxy chosen in Zephium,
/// else the operating system's, read on a blocking thread and refreshed.
/// Unsupported until the app's setting is reported and, in system mode, the
/// first system read has settled. Cheap to clone; the refresh task stops
/// once every clone is dropped.
#[derive(Clone)]
pub struct RouteSource {
    shared: Arc<Shared>,
}

impl RouteSource {
    /// Schedules the first system read at once, on `runtime`'s blocking pool.
    pub fn new(runtime: &tokio::runtime::Handle) -> Self {
        Self::start(
            runtime,
            Arc::new(crate::platform::system_route),
            Arc::new(crate::platform::resolve),
            Cadence::PRODUCT,
            None,
        )
    }

    fn start(
        runtime: &tokio::runtime::Handle,
        read: SystemRead,
        resolve: SystemResolve,
        cadence: Cadence,
        primed: Option<Route>,
    ) -> Self {
        let read_now = primed.is_none();
        let (wake, woken) = mpsc::channel(1);
        let shared = Arc::new(Shared {
            state: watch::Sender::new(State {
                app: None,
                system: primed,
                reads: 0,
                generation: 0,
                effective: Route::Unsupported,
            }),
            class: watch::Sender::new(PublicRoute::Unsupported),
            wake,
            resolve,
            answers: Mutex::default(),
        });
        runtime.spawn(refresh(
            Arc::downgrade(&shared),
            woken,
            read,
            cadence,
            read_now,
        ));
        Self { shared }
    }

    /// The proxy the person chose in Zephium, or `None` for the system's.
    pub fn set_app_proxy(&self, proxy: Option<ProxyServer>) {
        self.shared.update(|state| state.app = Some(proxy));
    }

    /// The cached route; never blocks and never asks the operating system.
    pub fn route(&self) -> PublicRoute {
        PublicRoute::of(&self.shared.state.borrow().effective)
    }

    /// Marked changed whenever the route changes, a different proxy of the
    /// same class included.
    pub fn changed(&self) -> watch::Receiver<PublicRoute> {
        self.shared.class.subscribe()
    }

    /// Resolves once the route is known, for a caller that reads at once.
    pub async fn settled(&self) {
        let mut state = self.shared.state.subscribe();
        let _ = state.wait_for(State::known).await;
    }

    /// A client for requests that aren't public reads, on the same route or
    /// not at all.
    pub async fn client(
        &self,
        builder: reqwest::ClientBuilder,
    ) -> Result<reqwest::Client, crate::ReadRefusal> {
        self.settled().await;
        if self.current().1 == Route::Unsupported {
            return Err(crate::ReadRefusal::ProxyUnsupported);
        }
        builder
            .proxy(self.rule(true))
            .build()
            .map_err(|_| crate::ReadRefusal::Transport)
    }

    /// A client for Zephium's own service: through the proxy the person chose
    /// or not at all. Without one, a system setting that can't be followed
    /// doesn't stand in the way.
    pub async fn service_client(
        &self,
        builder: reqwest::ClientBuilder,
    ) -> Result<reqwest::Client, crate::ReadRefusal> {
        self.settled().await;
        builder
            .proxy(self.rule(false))
            .build()
            .map_err(|_| crate::ReadRefusal::Transport)
    }

    /// For a client kept across requests to Zephium's own service or the
    /// person's model: each takes this profile's route as it is then.
    pub fn proxy(&self) -> reqwest::Proxy {
        self.rule(false)
    }

    /// Each request takes the hop for its own address, as settings stand when
    /// it is sent. `strict` sends nothing where the system can't be followed.
    fn rule(&self, strict: bool) -> reqwest::Proxy {
        let source = self.clone();
        reqwest::Proxy::custom(move |url| through(&source.hop_now(url, strict), strict))
    }

    /// The hop for a caller that cannot await.
    pub(crate) fn hop_now(&self, url: &url::Url, strict: bool) -> Route {
        let revision = {
            let state = self.shared.state.borrow();
            match (&state.app, &state.system) {
                (Some(Some(_)), _) => return state.effective.clone(),
                (_, Some(Route::System(revision))) => *revision,
                (_, Some(Route::Unsupported)) if !strict => 0,
                (_, Some(other)) => return other.clone(),
                (_, None) => 0,
            }
        };
        wait_here(|| self.ask(url, revision))
    }

    /// The hop for one address on an admitted route.
    pub(crate) async fn hop(&self, url: &url::Url, admitted: &Route) -> Route {
        let Route::System(revision) = *admitted else {
            return admitted.clone();
        };
        let (source, url) = (self.clone(), url.clone());
        tokio::task::spawn_blocking(move || source.ask(&url, revision))
            .await
            .unwrap_or(Route::Unsupported)
    }

    /// Blocks while the system works it out: a script is fetched and run.
    fn ask(&self, url: &url::Url, revision: u64) -> Route {
        let Some(origin) = origin_of(url) else {
            return Route::Unsupported;
        };
        if loopback(&origin) {
            return Route::Direct;
        }
        let answers = || {
            self.shared
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        if let Some((known, at, route)) = answers().get(origin.as_str())
            && *known == revision
            && at.elapsed() < ANSWER_LIFE
        {
            return route.clone();
        }
        let route = match (self.shared.resolve)(&origin) {
            Route::System(_) => Route::Unsupported,
            route => route,
        };
        crate::sign_in::seen(&route);
        let mut answers = answers();
        if answers.len() >= MAX_ANSWERS {
            answers.clear();
        }
        answers.insert(
            origin.into(),
            (revision, std::time::Instant::now(), route.clone()),
        );
        route
    }

    pub(crate) fn current(&self) -> (u64, Route) {
        let state = self.shared.state.borrow();
        (state.generation, state.effective.clone())
    }

    /// Runs one anonymous direct operation while its admitted route stays current.
    /// The operation must not access or change this route source during a poll.
    pub async fn while_direct<F: Future>(
        &self,
        operation: F,
    ) -> Result<F::Output, crate::ReadRefusal> {
        let mut changed = self.changed();
        let (generation, route) = self.current();
        if route != Route::Direct {
            return Err(crate::ReadRefusal::ProxyUnsupported);
        }
        let mut operation = std::pin::pin!(operation);
        let admitted =
            poll_fn(
                |cx| match self.at_generation(generation, || operation.as_mut().poll(cx)) {
                    Ok(polled) => polled.map(Ok),
                    Err(refusal) => Poll::Ready(Err(refusal)),
                },
            );
        let output = tokio::select! {
            biased;
            Ok(()) = changed.changed() => return Err(crate::ReadRefusal::RouteChanged),
            result = admitted => result?,
        };
        self.at_generation(generation, || output)
    }

    pub(crate) fn at_generation<T>(
        &self,
        generation: u64,
        action: impl FnOnce() -> T,
    ) -> Result<T, crate::ReadRefusal> {
        let state = self.shared.state.borrow();
        if state.generation != generation {
            return Err(crate::ReadRefusal::RouteChanged);
        }
        // The watch borrow holds route publication until this synchronous admission returns.
        Ok(action())
    }

    /// Asks for a system read soon; requests while one is due coalesce.
    pub(crate) fn request_refresh(&self) {
        let _ = self.shared.wake.try_send(());
    }
}

impl fmt::Debug for RouteSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("RouteSource")
            .field(&self.route())
            .finish()
    }
}

/// The origin is all a proxy script is told: never a path or a query.
fn origin_of(url: &url::Url) -> Option<url::Url> {
    url::Url::parse(&url.origin().ascii_serialization())
        .ok()
        .or_else(|| {
            let (host, port) = (url.host_str()?, url.port_or_known_default()?);
            let scheme = if url.scheme() == "wss" {
                "https"
            } else {
                "http"
            };
            url::Url::parse(&format!("{scheme}://{host}:{port}")).ok()
        })
}

fn loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// Runs a blocking question without stalling the runtime's other tasks.
fn wait_here<T>(question: impl FnOnce() -> T) -> T {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(question)
        }
        _ => question(),
    }
}

/// The proxy a request on `route` is sent to; `None` for a direct one.
fn through(route: &Route, strict: bool) -> Option<url::Url> {
    if *route == Route::Unsupported && strict {
        return url::Url::parse(NOWHERE).ok();
    }
    let proxy = route.proxy_url()?;
    crate::sign_in::signed(&proxy)
}

/// The route of requests that belong to no one profile, and whether it is the
/// original profile's.
static APP: RwLock<Option<(bool, RouteSource)>> = RwLock::new(None);

/// Updates, lists, the account and the model go the way this profile does:
/// the first one opened, until the original one is.
pub fn follow_for_app(routes: &RouteSource, original: bool) {
    let mut app = APP.write().unwrap_or_else(PoisonError::into_inner);
    if app.as_ref().is_none_or(|(known, _)| original && !known) {
        *app = Some((original, routes.clone()));
    }
}

/// Whether those requests go through a proxy, as far as is known.
pub fn app_is_proxied() -> bool {
    let app = APP.read().unwrap_or_else(PoisonError::into_inner);
    app.as_ref()
        .is_some_and(|(_, routes)| routes.route() != PublicRoute::Direct)
}

/// The rule for those requests.
pub fn app_proxy() -> reqwest::Proxy {
    reqwest::Proxy::custom(|url| through(&app_route(url), false))
}

/// The hop for one of those requests. Before any profile is known it is the
/// system's own setting.
pub(crate) fn app_route(url: &url::Url) -> Route {
    let app = APP.read().unwrap_or_else(PoisonError::into_inner).clone();
    match app {
        Some((_, routes)) => routes.hop_now(url, false),
        None => match origin_of(url) {
            Some(origin) if !loopback(&origin) => wait_here(|| crate::platform::resolve(&origin)),
            _ => Route::Direct,
        },
    }
}

fn apply(shared: &Weak<Shared>, change: impl FnOnce(&mut State)) -> bool {
    match shared.upgrade() {
        Some(shared) => {
            shared.update(change);
            true
        }
        None => false,
    }
}

async fn system_read(shared: &Weak<Shared>, read: &SystemRead, timeout: Duration) -> bool {
    let read = read.clone();
    let mut job = tokio::task::spawn_blocking(move || read());
    let outcome = match tokio::time::timeout(timeout, &mut job).await {
        Ok(outcome) => outcome,
        Err(_) => {
            if !apply(shared, |state| state.system = Some(Route::Unsupported)) {
                return false;
            }
            job.await
        }
    };
    let route = outcome.unwrap_or(Route::Unsupported);
    apply(shared, |state| {
        state.system = Some(route);
        state.reads = state.reads.wrapping_add(1);
    })
}

async fn refresh(
    shared: Weak<Shared>,
    mut woken: mpsc::Receiver<()>,
    read: SystemRead,
    cadence: Cadence,
    mut read_now: bool,
) {
    let mut started = Instant::now();
    loop {
        if read_now {
            started = Instant::now();
            if !system_read(&shared, &read, cadence.timeout).await {
                return;
            }
        }
        read_now = true;
        tokio::select! {
            () = tokio::time::sleep_until(started + cadence.refresh) => {}
            woke = woken.recv() => {
                if woke.is_none() {
                    return;
                }
                let gap = started + cadence.min_gap;
                loop {
                    tokio::select! {
                        () = tokio::time::sleep_until(gap) => break,
                        woke = woken.recv() => if woke.is_none() {
                            return;
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
impl RouteSource {
    pub(crate) const FIXTURE: Cadence = Cadence {
        refresh: Duration::from_secs(3600),
        timeout: Duration::from_secs(5),
        min_gap: Duration::ZERO,
    };

    /// Read once on the caller's thread, then refreshed as in the product.
    pub(crate) fn primed(read: SystemRead, cadence: Cadence) -> Self {
        let source = Self::resolving(read, Arc::new(|_| Route::Direct), cadence);
        source.set_app_proxy(None);
        source
    }

    /// As `primed`, with the system's per-address answers given, and the app's
    /// setting not yet reported.
    pub(crate) fn resolving(read: SystemRead, resolve: SystemResolve, cadence: Cadence) -> Self {
        let route = read();
        Self::start(
            &tokio::runtime::Handle::current(),
            read,
            resolve,
            cadence,
            Some(route),
        )
    }

    pub(crate) fn unread(read: SystemRead, cadence: Cadence) -> Self {
        let resolve: SystemResolve = Arc::new(|_| Route::Direct);
        let runtime = tokio::runtime::Handle::current();
        Self::start(&runtime, read, resolve, cadence, None)
    }

    pub(crate) fn reads(&self) -> u64 {
        self.shared.state.borrow().reads
    }

    /// Asks for a system read and waits until one more has returned.
    pub(crate) async fn reread(&self) {
        let mut state = self.shared.state.subscribe();
        let target = state.borrow().reads.wrapping_add(1);
        self.request_refresh();
        let _ = state.wait_for(|state| state.reads >= target).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;
    use zephium_core::proxy::from_settings;

    fn cadence(refresh: u64, timeout: u64, min_gap: u64) -> Cadence {
        Cadence {
            refresh: Duration::from_millis(refresh),
            timeout: Duration::from_millis(timeout),
            min_gap: Duration::from_millis(min_gap),
        }
    }

    fn proxy() -> Option<ProxyServer> {
        from_settings("http", "proxy.example.com:3128")
    }

    struct Gate(Mutex<Option<std::sync::mpsc::Receiver<Route>>>);

    impl Gate {
        fn read(&self) -> Route {
            self.0
                .lock()
                .unwrap()
                .take()
                .and_then(|answer| answer.recv().ok())
                .unwrap_or(Route::Direct)
        }
    }

    fn gated() -> (SystemRead, std::sync::mpsc::Sender<Route>) {
        let (answer, receive) = std::sync::mpsc::channel();
        let gate = Gate(Mutex::new(Some(receive)));
        (Arc::new(move || gate.read()), answer)
    }

    async fn eventually(mut condition: impl FnMut() -> bool) {
        for _ in 0..400 {
            if condition() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("condition never held");
    }

    #[test]
    fn the_product_cadence_is_the_named_limits() {
        assert_eq!(
            Cadence::PRODUCT,
            Cadence {
                refresh: SYSTEM_ROUTE_REFRESH,
                timeout: SYSTEM_ROUTE_TIMEOUT,
                min_gap: SYSTEM_ROUTE_MIN_GAP,
            }
        );
        assert!(SYSTEM_ROUTE_TIMEOUT < SYSTEM_ROUTE_MIN_GAP);
        assert!(SYSTEM_ROUTE_MIN_GAP < SYSTEM_ROUTE_REFRESH);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_route_is_unsupported_until_the_setting_and_the_system_are_known() {
        let (read, answer) = gated();
        let source = RouteSource::unread(read, cadence(3_600_000, 5_000, 0));
        assert_eq!(source.route(), PublicRoute::Unsupported);
        source.set_app_proxy(None);
        assert_eq!(source.route(), PublicRoute::Unsupported);
        let settled = tokio::time::timeout(Duration::from_millis(50), source.settled()).await;
        assert!(settled.is_err());
        answer.send(Route::Direct).unwrap();
        source.settled().await;
        assert_eq!(source.route(), PublicRoute::Direct);

        let fresh = RouteSource::unread(Arc::new(|| Route::Direct), RouteSource::FIXTURE);
        fresh.reread().await;
        assert_eq!(fresh.route(), PublicRoute::Unsupported);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_apps_proxy_wins_without_waiting_for_a_system_read() {
        let (read, answer) = gated();
        let source = RouteSource::unread(read, cadence(3_600_000, 5_000, 0));
        source.set_app_proxy(proxy());
        assert_eq!(source.route(), PublicRoute::Proxied);
        tokio::time::timeout(Duration::from_millis(500), source.settled())
            .await
            .unwrap();
        assert_eq!(source.reads(), 0);
        source.set_app_proxy(from_settings("socks5", "127.0.0.1:9050"));
        assert_eq!(source.route(), PublicRoute::Proxied);
        answer.send(Route::Direct).unwrap();
        eventually(|| source.reads() == 1).await;
        assert_eq!(source.route(), PublicRoute::Proxied);
        source.set_app_proxy(None);
        assert_eq!(source.route(), PublicRoute::Direct);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_system_change_at_a_refresh_is_announced_once() {
        let system = Arc::new(Mutex::new(Route::Direct));
        let seen = system.clone();
        let source = RouteSource::primed(
            Arc::new(move || seen.lock().unwrap().clone()),
            RouteSource::FIXTURE,
        );
        let mut changed = source.changed();
        source.reread().await;
        assert!(!changed.has_changed().unwrap());
        *system.lock().unwrap() = Route::Http {
            host: "proxy.example.com".into(),
            port: 3128,
        };
        source.reread().await;
        assert!(changed.has_changed().unwrap());
        assert_eq!(*changed.borrow_and_update(), PublicRoute::Proxied);
        source.reread().await;
        assert!(!changed.has_changed().unwrap());
        *system.lock().unwrap() = Route::Http {
            host: "other.example.com".into(),
            port: 3128,
        };
        source.reread().await;
        assert!(changed.has_changed().unwrap());
        assert_eq!(*changed.borrow_and_update(), PublicRoute::Proxied);
        source.set_app_proxy(proxy());
        assert!(changed.has_changed().unwrap());
        changed.borrow_and_update();
        source.set_app_proxy(proxy());
        assert!(!changed.has_changed().unwrap());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_slow_system_read_never_blocks_the_route() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let source = RouteSource::primed(
            Arc::new(move || {
                if counted.fetch_add(1, Ordering::AcqRel) > 0 {
                    std::thread::sleep(Duration::from_millis(400));
                }
                Route::Direct
            }),
            RouteSource::FIXTURE,
        );
        source.request_refresh();
        eventually(|| calls.load(Ordering::Acquire) == 2).await;
        let started = std::time::Instant::now();
        for _ in 0..1000 {
            assert_eq!(source.route(), PublicRoute::Direct);
        }
        assert!(started.elapsed() < Duration::from_millis(100));
        assert_eq!(source.reads(), 0);
        eventually(|| source.reads() == 1).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_read_past_the_timeout_is_unsupported_until_it_returns() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let source = RouteSource::primed(
            Arc::new(move || {
                if counted.fetch_add(1, Ordering::AcqRel) > 0 {
                    std::thread::sleep(Duration::from_millis(300));
                }
                Route::Direct
            }),
            cadence(3_600_000, 50, 0),
        );
        let mut changed = source.changed();
        assert_eq!(source.route(), PublicRoute::Direct);
        source.request_refresh();
        eventually(|| source.route() == PublicRoute::Unsupported).await;
        assert!(changed.has_changed().unwrap());
        changed.borrow_and_update();
        assert_eq!(source.reads(), 0);
        eventually(|| source.route() == PublicRoute::Direct).await;
        assert_eq!(source.reads(), 1);
        assert!(changed.has_changed().unwrap());

        let (read, answer) = gated();
        let first = RouteSource::unread(read, cadence(3_600_000, 50, 0));
        first.set_app_proxy(None);
        first.settled().await;
        assert_eq!(first.route(), PublicRoute::Unsupported);
        answer.send(Route::Direct).unwrap();
        eventually(|| first.route() == PublicRoute::Direct).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn asked_reads_coalesce_and_wait_for_the_minimum_gap() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let source = RouteSource::primed(
            Arc::new(move || {
                counted.fetch_add(1, Ordering::AcqRel);
                Route::Direct
            }),
            cadence(3_600_000, 5_000, 300),
        );
        for _ in 0..5 {
            source.request_refresh();
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(source.reads(), 0);
        eventually(|| source.reads() == 1).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(source.reads(), 1);
        assert_eq!(calls.load(Ordering::Acquire), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_system_is_read_again_at_every_refresh() {
        let source = RouteSource::primed(Arc::new(|| Route::Direct), cadence(40, 5_000, 0));
        eventually(|| source.reads() >= 3).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropping_every_handle_stops_the_refresh_task() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let read: SystemRead = Arc::new(move || {
            counted.fetch_add(1, Ordering::AcqRel);
            Route::Direct
        });
        let source = RouteSource::primed(read.clone(), cadence(20, 5_000, 0));
        let clone = source.clone();
        eventually(|| source.reads() >= 2).await;
        drop(source);
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(Arc::strong_count(&read) > 1);
        drop(clone);
        eventually(|| Arc::strong_count(&read) == 1).await;
        let after = calls.load(Ordering::Acquire);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(calls.load(Ordering::Acquire), after);
    }
}

#[cfg(test)]
#[tokio::test]
async fn an_old_generation_is_refused_before_admission_even_if_its_class_returns() {
    let routes = RouteSource::primed(Arc::new(|| Route::Direct), RouteSource::FIXTURE);
    let (direct, _) = routes.current();
    routes.set_app_proxy(zephium_core::proxy::from_settings(
        "http",
        "proxy.example.com:3128",
    ));
    assert_eq!(
        routes.at_generation(direct, || panic!("stale request must never dispatch")),
        Err(crate::ReadRefusal::RouteChanged)
    );
    routes.set_app_proxy(None);
    assert_eq!(routes.route(), PublicRoute::Direct);
    assert_eq!(
        routes.at_generation(direct, || panic!("stale request must never dispatch")),
        Err(crate::ReadRefusal::RouteChanged)
    );
    assert_eq!(routes.at_generation(routes.current().0, || 7), Ok(7));
}

#[cfg(test)]
#[tokio::test]
async fn a_direct_operation_cannot_start_its_fallback_after_the_route_changes() {
    let routes = RouteSource::primed(Arc::new(|| Route::Direct), RouteSource::FIXTURE);
    let (reached, first) = tokio::sync::oneshot::channel();
    let (resume, release) = tokio::sync::oneshot::channel();
    let operation = tokio::spawn({
        let routes = routes.clone();
        async move {
            routes
                .while_direct(async {
                    reached.send(()).unwrap();
                    assert!(release.await.is_ok());
                    panic!("the fallback must not run on a stale route");
                })
                .await
        }
    });
    first.await.unwrap();
    routes.set_app_proxy(zephium_core::proxy::from_settings(
        "http",
        "proxy.example.com:3128",
    ));
    let _ = resume.send(());
    assert_eq!(
        operation.await.unwrap(),
        Err(crate::ReadRefusal::RouteChanged)
    );
    routes.set_app_proxy(None);
    assert_eq!(routes.while_direct(async { 7 }).await, Ok(7));
}

#[cfg(test)]
#[tokio::test]
async fn other_requests_take_the_chosen_proxy_or_are_not_sent() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = proxy.local_addr().unwrap().to_string();
    let routes = RouteSource::primed(Arc::new(|| Route::Direct), RouteSource::FIXTURE);
    routes.set_app_proxy(zephium_core::proxy::from_settings("http", &address));
    let heard = tokio::spawn(async move {
        let (mut stream, _) = proxy.accept().await.unwrap();
        // Closing with words unread resets the connection on Windows.
        let mut heard = Vec::new();
        while !heard.ends_with(b"\r\n\r\n") {
            assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
        }
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .await
            .unwrap();
        String::from_utf8_lossy(&heard).into_owned()
    });
    for service in [false, true] {
        let builder = reqwest::Client::builder();
        let client = if service {
            routes.service_client(builder).await
        } else {
            routes.client(builder).await
        };
        assert!(client.is_ok());
        if !service {
            let reply = client.unwrap().get("http://words.test/q").send().await;
            assert_eq!(reply.unwrap().status(), 204);
        }
    }
    assert!(heard.await.unwrap().starts_with("GET http://words.test/q "));
    // A proxy that is not there: nothing goes around it.
    routes.set_app_proxy(zephium_core::proxy::from_settings("socks5", &address));
    for service in [false, true] {
        let builder = reqwest::Client::builder();
        let client = if service {
            routes.service_client(builder).await
        } else {
            routes.client(builder).await
        };
        assert!(client
            .unwrap()
            .get("http://words.test/q")
            .send()
            .await
            .is_err());
    }
}

/// Reads one request's head and answers it.
#[cfg(test)]
async fn hear(listener: &tokio::net::TcpListener) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut heard = Vec::new();
    while !heard.ends_with(b"\r\n\r\n") {
        assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
    }
    stream
        .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    String::from_utf8_lossy(&heard).into_owned()
}

#[cfg(test)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_address_takes_the_hop_the_system_names_for_it() {
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = proxy.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let routes = RouteSource::resolving(
        Arc::new(|| Route::System(1)),
        Arc::new(move |url: &url::Url| {
            seen.lock().unwrap().push(url.to_string());
            match url.host_str() {
                Some("through.test") => Route::Http {
                    host: "127.0.0.1".into(),
                    port,
                },
                _ => Route::Unsupported,
            }
        }),
        RouteSource::FIXTURE,
    );
    routes.set_app_proxy(None);
    assert_eq!(routes.route(), PublicRoute::Proxied);
    let client = routes.client(reqwest::Client::builder()).await.unwrap();
    for _ in 0..2 {
        let heard = tokio::spawn({
            let client = client.clone();
            async move { client.get("http://through.test/path?secret=1").send().await }
        });
        assert!(hear(&proxy)
            .await
            .starts_with("GET http://through.test/path"));
        assert_eq!(heard.await.unwrap().unwrap().status(), 204);
    }
    // A script is told the origin, once, and never a path or a query.
    assert_eq!(*asked.lock().unwrap(), ["http://through.test/"]);
    assert!(client.get("http://elsewhere.test/").send().await.is_err());
    // This computer is never asked about and never proxied.
    let local = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", local.local_addr().unwrap());
    let reply = tokio::spawn(async move { client.get(url).send().await });
    assert!(hear(&local).await.starts_with("GET / "));
    assert!(reply.await.unwrap().is_ok());
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[cfg(test)]
#[tokio::test]
async fn a_proxy_sign_in_reaches_only_its_proxy_until_it_is_refused() {
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = proxy.local_addr().unwrap().to_string();
    let credentials =
        zephium_core::http_auth::HttpCredentials::new("corp\\ana".into(), "a b@c".into()).unwrap();
    crate::remember_proxy_sign_in(&address, credentials);
    let routes = RouteSource::primed(Arc::new(|| Route::Direct), RouteSource::FIXTURE);
    routes.set_app_proxy(zephium_core::proxy::from_settings("http", &address));
    let client = routes.client(reqwest::Client::builder()).await.unwrap();
    for signed in [true, false] {
        let request = tokio::spawn({
            let client = client.clone();
            async move { client.get("http://words.test/").send().await }
        });
        let heard = hear(&proxy).await.to_ascii_lowercase();
        // "corp\ana:a b@c"
        let sent = heard.contains("proxy-authorization: basic y29ycfxhbme6ysbiqgm=");
        assert_eq!(sent, signed, "signed request");
        request.await.unwrap().unwrap();
        crate::forget_proxy_sign_in(&address);
    }
}

/// A system script that cannot be had is answered as no proxy (see
/// `platform`); only then does a request reach the site itself.
#[cfg(test)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_proxy_is_gone_around_where_a_lost_script_goes_direct() {
    use tokio::net::TcpListener;
    let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = site.local_addr().unwrap();
    let url = format!("http://docs.test:{}/", at.port());
    let shut = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    };
    let system = |answer: Route| {
        let source = RouteSource::resolving(
            Arc::new(|| Route::System(1)),
            Arc::new(move |_: &url::Url| answer.clone()),
            RouteSource::FIXTURE,
        );
        source.set_app_proxy(None);
        source
    };
    let send = |source: RouteSource| {
        let url = url.clone();
        async move {
            let builder = reqwest::Client::builder().resolve("docs.test", at);
            source.client(builder).await.unwrap().get(url).send().await
        }
    };
    let chosen = system(Route::Direct);
    let address = format!("127.0.0.1:{shut}");
    chosen.set_app_proxy(zephium_core::proxy::from_settings("http", &address));
    assert!(send(chosen).await.is_err(), "the proxy chosen in Zephium");
    let named = system(Route::Http {
        host: "127.0.0.1".into(),
        port: shut,
    });
    assert!(send(named).await.is_err(), "the proxy a script named");
    let refusing = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let denied = system(Route::Http {
        host: "127.0.0.1".into(),
        port: refusing.local_addr().unwrap().port(),
    });
    let proxy = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = refusing.accept().await.unwrap();
        let mut heard = Vec::new();
        while !heard.ends_with(b"\r\n\r\n") {
            assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
        }
        stream
            .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
    });
    assert_eq!(send(denied).await.unwrap().status(), 403, "a proxy's no");
    proxy.await.unwrap();
    let reached = tokio::time::timeout(Duration::from_millis(100), site.accept()).await;
    assert!(reached.is_err(), "none of them reached the site");
    let lost = tokio::spawn(send(system(Route::Direct)));
    assert!(hear(&site).await.starts_with("GET / "));
    assert_eq!(lost.await.unwrap().unwrap().status(), 204);
}
