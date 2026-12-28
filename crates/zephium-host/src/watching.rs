//! One serial, cancellable reader per ordinary profile.
mod cloud;
mod system;
use crate::{
    cards::{CardPages, Profile, Search},
    contract::Frame,
    door::Product,
    moments::{self, now_ms as now},
};
pub(crate) use cloud::allowance;
pub use cloud::Allowance;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use system::battery;
use tokio::sync::watch;
use zephium_core::{
    ports::engine::Partition,
    preferences::Preference,
    product::{Change, Condition, Error, Scope},
};
use zephium_engine::WebviewEngine;
pub use zephium_product::watching::{
    public_address, watch_address, Finding, Key, Method, Options, Rule, Sample, Start, Target,
    Waiting, WatchAsk, Watching, HOURLY, LOCAL_LIMIT, LOCAL_MINUTES,
};
use zephium_product::watching::{Problem, Reading};
use zephium_public_fetch::PublicReader;
pub use zephium_search::PriceReading;
use zephium_search::{PageFailure, Pictures, Wall};
use zephium_workflows::{Browser, Reason};

pub(crate) type Status = watch::Sender<Option<(Key, Waiting)>>;

pub(crate) fn permitted(frame: &Frame, ask: &WatchAsk) -> bool {
    match ask {
        WatchAsk::Pin(changed, o) => frame.canvas.bindings.cards.get(&o.card) == Some(changed),
        WatchAsk::Edit(..)
        | WatchAsk::Seen(..)
        | WatchAsk::UndoSeen(..)
        | WatchAsk::MakeTask(..) => true,
        WatchAsk::Start(start) => {
            frame.canvas.bindings.cards.get(&start.card) == Some(&start.changed)
        }
        // The worker verifies the scope and the generation from the list again.
        WatchAsk::Limit(..)
        | WatchAsk::Stop(_)
        | WatchAsk::Interval(..)
        | WatchAsk::Pause(..)
        | WatchAsk::UseSignIn(..) => true,
    }
}

pub(crate) async fn list(
    service: &Product,
    scope: Scope,
) -> Result<Vec<(Watching, Waiting)>, Error> {
    let rows = service.watches(scope).await?;
    let status = *service.watching.borrow();
    let time = now();
    Ok(rows
        .into_iter()
        .map(|row| {
            let waiting = match status {
                Some((key, wait)) if key == row.key => wait,
                Some((_, wait @ (Waiting::Disabled | Waiting::Battery | Waiting::Offline)))
                    if row.waiting(time, true) == Waiting::Due =>
                {
                    wait
                }
                _ => row.waiting(time, true),
            };
            (row, waiting)
        })
        .collect())
}

pub(crate) fn start(
    profile: &Profile,
    pages: &CardPages,
    search: Search,
    public: Partition,
    stop: watch::Receiver<bool>,
) -> Option<tokio::task::JoinHandle<()>> {
    if !matches!(profile.partition, Partition::Persistent(_))
        || !matches!(public, Partition::Ephemeral(_))
    {
        return None;
    }
    let clock = Clock {
        store: profile.store.clone(),
        service: profile.product(),
        engine: pages.engine(),
        ready: pages.ready.clone(),
        signed_in: profile.partition,
        public,
        search,
        reader: pages.icons.reader.clone(),
        settings: profile.settings.feed(),
    };
    Some(tokio::spawn(async move {
        let mut stop = stop;
        tokio::select! {
            biased;
            _=stop.wait_for(|b|*b)=>{},
            _=clock.run()=>{},
        }
    }))
}

struct Clock {
    store: Arc<zephium_store::SqliteStore>,
    service: Product,
    engine: Arc<WebviewEngine>,
    ready: Arc<AtomicBool>,
    signed_in: Partition,
    public: Partition,
    search: Search,
    reader: PublicReader,
    settings: crate::owner::Feed<crate::settings::Settings>,
}

impl Clock {
    async fn run(self) {
        let mut settings = self.settings.clone();
        let mut changes = self.service.subscribe();
        let mut supply = moments::supply();
        let mut failures = 0;
        loop {
            self.service.watching.send_replace(None);
            let row = match self.service.next_watch().await {
                Ok(row) => row,
                Err(_) => {
                    // 30 seconds at first, 32 minutes at most.
                    let wait = Duration::from_secs(30 << failures);
                    failures = (failures + 1).min(6);
                    tokio::select! {
                        _=changed(&mut changes,None)=>{},
                        _=tokio::time::sleep(wait)=>{},
                    }
                    continue;
                }
            };
            failures = 0;
            let Some(row) = row else {
                if changed(&mut changes, None).await.is_err() {
                    break;
                }
                continue;
            };
            let enabled = settings.borrow_and_update().value.enabled(Preference::Work);
            if !enabled {
                self.service
                    .watching
                    .send_replace(Some((row.key, Waiting::Disabled)));
            }
            tokio::select! {
                _=changed(&mut changes,None)=>continue,
                _=settings.changed()=>continue,
                _=moments::until(row.next_ms),if enabled=>{},
            }
            if !self.ready.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            supply.mark_unchanged();
            let waiting = if battery().await {
                Waiting::Battery
            } else if !connected().await {
                Waiting::Offline
            } else {
                Waiting::Due
            };
            if waiting != Waiting::Due {
                self.service.watching.send_replace(Some((row.key, waiting)));
                tokio::select! {
                    _=changed(&mut changes,None)=>{},
                    _=settings.changed()=>{},
                    _=supply.changed()=>{},
                    // The level could not be read, or a report was missed.
                    _=tokio::time::sleep(Duration::from_secs(15 * 60))=>{},
                }
                continue;
            }
            if row.remote().is_none() {
                tokio::select! {
                    _=changed(&mut changes,Some(row.key))=>continue,
                    _=settings.changed()=>continue,
                    _=system::reserve(&row)=>{},
                }
                if battery().await {
                    continue;
                }
            }
            self.service
                .watching
                .send_replace(Some((row.key, Waiting::Looking)));
            let begun = now();
            let reading = tokio::select! {
                biased;
                _=changed(&mut changes,Some(row.key))=>continue,
                _=settings.changed()=>continue,
                read=tokio::time::timeout(Duration::from_secs(40),self.read(&row))=>read.unwrap_or(Err(Problem::Timeout)),
            };
            // A look that the computer slept through says nothing about the page.
            let slept = now().saturating_sub(begun) > 60_000;
            if reading.is_err() && (slept || !connected().await) {
                continue;
            }
            let stored = self.service.finish_look(&row, reading).await;
            if stored.is_ok()
                && row
                    .plan
                    .as_ref()
                    .is_some_and(|p| p.options.urgent && !p.muted)
                && let Ok(rows) = self.service.watches(row.scope).await
                && let Some(plan) = rows
                    .iter()
                    .find(|r| r.key == row.key)
                    .and_then(|r| r.plan.as_ref())
                && plan.findings.iter().any(|f| {
                    !f.seen
                        && row
                            .plan
                            .as_ref()
                            .is_some_and(|p| !p.findings.iter().any(|old| old.id == f.id))
                })
            {
                system::notify().await;
            }
            self.service.watching.send_replace(None);
            // Overdue watches after sleep share one slot, separated even on fast replies.
            tokio::time::sleep(Duration::from_secs(if stored.is_err() { 15 } else { 2 })).await;
        }
    }

    async fn read(&self, row: &Watching) -> Result<Reading, Problem> {
        if row.remote().is_some() {
            return cloud::sync(self.store.clone(), row).await;
        }
        if row.ended(now()) {
            return Err(Problem::Changed);
        }
        match &row.target {
            Target::Place(w) => {
                if !zephium_engine::page_reader::public_target(&w.at.url) {
                    return Err(Problem::Unsafe);
                }
                let address = url::Url::parse(&w.at.url).map_err(|_| Problem::Unsafe)?;
                let pages = Pictures::new(&self.reader);
                if !row.signed_in && w.at.selector == "main" && row.plan.is_some() {
                    return pages
                        .watched_text(&address)
                        .await
                        .map(Reading::Passages)
                        .map_err(|e| match e {
                            PageFailure::Robots | PageFailure::Denied => Problem::Blocked,
                            PageFailure::LoginRequired => Problem::SignIn,
                            PageFailure::Client => Problem::Gone,
                            PageFailure::Unreadable => Problem::Changed,
                            _ => Problem::Unavailable,
                        });
                }
                if !pages.allows_watch(&address).await {
                    return Err(Problem::Blocked);
                }
                let partition = if row.signed_in {
                    self.signed_in
                } else {
                    self.public
                };
                let result = if w.at.selector == "main" && row.plan.is_some() {
                    Browser::watch_passages(self.engine.clone(), partition, &w.at.url)
                        .await
                        .map(Reading::Passages)
                } else {
                    Browser::read_place(self.engine.clone(), partition, w)
                        .await
                        .map(|(value, display)| Reading::Place(value, display))
                };
                match result {
                    Ok(reading) => Ok(reading),
                    Err(zephium_workflows::Error::Refused(why)) => match why {
                        Reason::ItemGone if w.condition == Condition::Appeared => {
                            Ok(Reading::Absent)
                        }
                        Reason::HttpError => Err(Problem::Gone),
                        Reason::SignIn => Err(Problem::SignIn),
                        Reason::Challenge => Err(Problem::Person),
                        Reason::Timeout | Reason::TimeLimit => Err(Problem::Timeout),
                        Reason::Changed
                        | Reason::ItemGone
                        | Reason::Ambiguous
                        | Reason::InvalidTarget
                        | Reason::ValueChanged => Err(Problem::Changed),
                        _ => Err(Problem::Unavailable),
                    },
                    Err(_) => Err(Problem::Unavailable),
                }
            }
            Target::Price { url, product, .. } => {
                let address = url::Url::parse(url).map_err(|_| Problem::Unsafe)?;
                if !zephium_engine::page_reader::public_target(url) {
                    return Err(Problem::Unsafe);
                }
                match Pictures::new(&self.reader)
                    .watched_price(&address, product.clone())
                    .await
                {
                    Ok((money, how)) => Ok(Reading::Price(money, how)),
                    Err(PageFailure::Missing) if product.is_none() && row.request.is_some() => {
                        let results = self.results(row).await?;
                        let price = results
                            .at_address(url)
                            .and_then(|h| h.result_price())
                            .ok_or(Problem::Changed)?;
                        Ok(Reading::Price(price, PriceReading::Result))
                    }
                    Err(PageFailure::Client) => Err(Problem::Gone),
                    Err(PageFailure::LoginRequired) => Err(Problem::SignIn),
                    Err(PageFailure::Challenge | PageFailure::Consent) => Err(Problem::Person),
                    Err(PageFailure::Denied | PageFailure::Robots) => Err(Problem::Blocked),
                    Err(PageFailure::Missing | PageFailure::External) => Err(Problem::Changed),
                    Err(PageFailure::Timeout) => Err(Problem::Timeout),
                    Err(_) => Err(Problem::Unavailable),
                }
            }
            Target::Search { .. } => self
                .results(row)
                .await
                .map(|s| Reading::Results(Box::new(s))),
        }
    }

    async fn results(&self, row: &Watching) -> Result<zephium_search::Subject, Problem> {
        let request = watch_request(row.request.as_ref().ok_or(Problem::Search)?);
        self.search
            .results(request, |_| {})
            .await
            .map(|(subject, _)| subject)
            .map_err(|error| match error {
                zephium_search::Error::Wall(Wall::Challenge | Wall::Consent) => Problem::Person,
                zephium_search::Error::Wall(Wall::LoginRequired) => Problem::SignIn,
                zephium_search::Error::Wall(Wall::Denied) | zephium_search::Error::Refused => {
                    Problem::Blocked
                }
                _ => Problem::Search,
            })
    }
}

pub(crate) fn watch_request(original: &zephium_search::Request) -> zephium_search::Request {
    zephium_search::Request {
        depth: zephium_search::Depth::Engine,
        ..original.clone()
    }
}

async fn changed(
    changes: &mut tokio::sync::broadcast::Receiver<zephium_core::product::Operation>,
    current: Option<Key>,
) -> Result<(), ()> {
    loop {
        match changes.recv().await {
            Ok(op) => {
                if op.changes.iter().any(|change| {
                    matches!(change, Change::Task(id) if current.is_none_or(|k| k.task == *id))
                }) {
                    return Ok(());
                }
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => return Ok(()),
            Err(_) => return Err(()),
        }
    }
}

async fn connected() -> bool {
    tokio::task::spawn_blocking(online).await.unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn online() -> bool {
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;
    SCDynamicStoreBuilder::new("Zephium")
        .build()
        .is_none_or(|store| {
            store.get("State:/Network/Global/IPv4").is_some()
                || store.get("State:/Network/Global/IPv6").is_some()
        })
}

#[cfg(windows)]
fn online() -> bool {
    use windows::Win32::{
        NetworkManagement::IpHelper::GetNetworkConnectivityHint, Networking::WinSock::*,
    };
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: the OS writes one hint synchronously to this local value.
    (unsafe { GetNetworkConnectivityHint(&mut hint) != windows::Win32::Foundation::ERROR_SUCCESS })
        || hint.ConnectivityLevel != NetworkConnectivityLevelHintNone
}
