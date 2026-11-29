//! A map's marks and its one line. Each place and listed result gets its
//! host's icon and each read place the picture it names, through the map's
//! own anonymous reader and its robots rules; what fails is simply absent.
//! When the search has ended and its marks have settled, one line says how
//! it went, in classes and counts only.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use zephium_app::home::{HomeCommand, MarkRequests, Reply};
use zephium_core::home::HomeNode;
use zephium_map::session::Failure;
use zephium_map_driver::media::{
    icon_candidates, icon_origin, read_raster, IconAsk, MediaPlan, MediaRefusal, RobotsBook,
    ICON_READ_TIMEOUT, MAX_ICON_BYTES, MAX_PICTURE_BYTES, PICTURE_READ_TIMEOUT,
};
use zephium_map_driver::wire::{MapChange, MapFailure, MapOutcome, ResultDelivery};
use zephium_map_driver::{Counts, Driver, Fetcher, RasterFetcher};

use super::{results::ReadStats, Dispatch, Host, RECORDS_TIMEOUT};
use crate::Command;

/// Icon and picture reads in flight across every map at once.
pub(crate) const MAX_MEDIA_READS: usize = 4;

pub(crate) type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Where a map's marks are read from: its own reader session. A private
/// map reads none: a mark request is a request from outside its partition,
/// so its nodes wear only what the window already holds.
pub(crate) struct MapMedia {
    pub(crate) fetch: Arc<dyn Fetcher>,
    pub(crate) rasters: Arc<dyn RasterFetcher>,
    reads: bool,
    robots: RobotsBook,
    plan: Mutex<MediaPlan>,
}

impl MapMedia {
    pub(crate) fn new(
        fetch: Arc<dyn Fetcher>,
        rasters: Arc<dyn RasterFetcher>,
        private: bool,
    ) -> Self {
        Self {
            fetch,
            rasters,
            reads: !private,
            robots: RobotsBook::default(),
            plan: Mutex::default(),
        }
    }
}

/// The marks one change asks for, planned within the search's bounds.
#[derive(Default)]
pub(crate) struct MediaJob {
    binds: Vec<(HomeNode, String)>,
    fetch: Vec<IconAsk>,
    picture: Option<(u8, tauri::Url)>,
}

impl MediaJob {
    fn is_empty(&self) -> bool {
        self.binds.is_empty() && self.picture.is_none()
    }
}

/// What a folded change asks for: the icon of each listed result, or the
/// icon and picture of a place that was read.
pub(crate) fn plan(
    media: &MapMedia,
    driver: &Driver,
    change: &MapChange,
    ledger: &Ledger,
) -> Option<MediaJob> {
    let mut asks = Vec::new();
    let mut job = MediaJob::default();
    match change {
        MapChange::FirstLayer { .. } => {
            for (index, url) in driver.also().iter().enumerate() {
                ledger.picture_outcome(MarkClass::NoImageLink);
                let (Ok(index), Some(origin)) = (u8::try_from(index), icon_origin(url)) else {
                    ledger.icon_outcome(MarkClass::NotPublic);
                    continue;
                };
                asks.push(IconAsk {
                    node: HomeNode::Also(index),
                    origin,
                    candidates: icon_candidates(url, None),
                });
            }
        }
        MapChange::Place { slot, complete, .. } => {
            let place = driver.media(*slot)?;
            media.robots.learn(&place.robots);
            if let Some((entry, origin)) = place
                .entry
                .as_ref()
                .and_then(|entry| Some((entry, icon_origin(entry)?)))
            {
                asks.push(IconAsk {
                    node: HomeNode::Place(*slot),
                    origin,
                    candidates: icon_candidates(entry, place.icon.as_ref()),
                });
            }
            let mut plan = media.plan.lock().unwrap_or_else(PoisonError::into_inner);
            match place.picture {
                Some(url) => match plan.picture(*slot, &url) {
                    Ok(true) if media.reads => job.picture = Some((*slot, url)),
                    Ok(true) => ledger.picture_outcome(MarkClass::Private),
                    Ok(false) => {}
                    Err(reason) => ledger.picture_outcome(reason.into()),
                },
                None if *complete => ledger.picture_outcome(MarkClass::NoImageLink),
                None => {}
            }
        }
        _ => return None,
    }
    let mut plan = media.plan.lock().unwrap_or_else(PoisonError::into_inner);
    for ask in asks {
        let planned = match plan.icon(&ask) {
            Ok(planned) => planned,
            Err(reason) => {
                ledger.icon_outcome(reason.into());
                continue;
            }
        };
        if planned.bind {
            job.binds.push((ask.node, ask.origin.clone()));
        }
        if planned.fetch {
            job.fetch.push(ask);
        }
    }
    (!job.is_empty()).then_some(job)
}

/// How a slot of the map ended, as its line names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotClass {
    None,
    Read,
    Stale,
    Failed(MapFailure),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MarkClass {
    Fetched,
    Held,
    Robots,
    Missing,
    Timeout,
    Limit,
    Decode,
    NoImageLink,
    NotPublic,
    Private,
    Unavailable,
}

impl MarkClass {
    fn name(self) -> &'static str {
        match self {
            Self::Fetched => "fetched",
            Self::Held => "held",
            Self::Robots => "robots",
            Self::Missing => "missing",
            Self::Timeout => "timeout",
            Self::Limit => "limit",
            Self::Decode => "decode",
            Self::NoImageLink => "no_image_link",
            Self::NotPublic => "not_public",
            Self::Private => "private",
            Self::Unavailable => "unavailable",
        }
    }
}

impl From<MediaRefusal> for MarkClass {
    fn from(refusal: MediaRefusal) -> Self {
        match refusal {
            MediaRefusal::NotPublic => Self::NotPublic,
            MediaRefusal::Robots | MediaRefusal::Read(Failure::Robots) => Self::Robots,
            MediaRefusal::Bound | MediaRefusal::Read(Failure::Limit) => Self::Limit,
            MediaRefusal::Read(Failure::Missing) => Self::Missing,
            MediaRefusal::Read(Failure::Timeout) => Self::Timeout,
            MediaRefusal::Read(Failure::ContentType | Failure::Unreadable) => Self::Decode,
            MediaRefusal::Read(_) => Self::Unavailable,
        }
    }
}

#[derive(Default)]
struct MarkOutcomes {
    icons: BTreeMap<MarkClass, u32>,
    pictures: BTreeMap<MarkClass, u32>,
}

fn class_counts(classes: impl Iterator<Item = (&'static str, u32)>) -> String {
    let counts: Vec<_> = classes
        .map(|(class, count)| format!("{class}:{count}"))
        .collect();
    if counts.is_empty() {
        "none".to_owned()
    } else {
        counts.join(",")
    }
}

/// One finished search in classes and counts. Built only from enums and
/// numbers, so no address, word or page text can reach it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SearchLine {
    pub(crate) outcome: MapOutcome,
    pub(crate) slots: [SlotClass; 2],
    pub(crate) results: ResultDelivery,
    pub(crate) session_ms: u32,
    pub(crate) counts: Counts,
}

pub(crate) fn failure_class(failure: MapFailure) -> &'static str {
    match failure {
        MapFailure::Cancelled => "cancelled",
        MapFailure::Blocked => "blocked",
        MapFailure::Challenge => "challenge",
        MapFailure::Consent => "consent",
        MapFailure::NoResults => "no_results",
        MapFailure::Unreadable => "unreadable",
        MapFailure::Unavailable => "unavailable",
        MapFailure::Timeout => "timeout",
        MapFailure::Limit => "limit",
        MapFailure::Missing => "missing",
    }
}

fn slot_class(slot: SlotClass) -> &'static str {
    match slot {
        SlotClass::None => "none",
        SlotClass::Read => "read",
        SlotClass::Stale => "stale",
        SlotClass::Failed(failure) => failure_class(failure),
    }
}

impl SearchLine {
    fn text(&self, reads: &ReadStats, media: &MarkOutcomes) -> String {
        let (outcome, failure) = match self.outcome {
            MapOutcome::Done => ("done", "none"),
            MapOutcome::Cancelled => ("cancelled", "none"),
            MapOutcome::Failed { failure } => ("failed", failure_class(failure)),
        };
        let read_drops = class_counts(reads.dropped.iter().map(|(&class, &n)| (class, n)));
        let parse_limits = class_counts(reads.parse_limits.iter().map(|(&class, &n)| (class, n)));
        let icon_outcomes = class_counts(media.icons.iter().map(|(&class, &n)| (class.name(), n)));
        let picture_outcomes =
            class_counts(media.pictures.iter().map(|(&class, &n)| (class.name(), n)));
        let icons = media
            .icons
            .get(&MarkClass::Fetched)
            .copied()
            .unwrap_or_default();
        let pictures = media
            .pictures
            .get(&MarkClass::Fetched)
            .copied()
            .unwrap_or_default();
        format!(
            "home: search outcome={outcome} failure={failure} slots={},{} results_ms={} \
             load_ms={} first_read_ms={} reads_asked={} reads_answered={} reads_dropped={read_drops} \
             rereads={} parse_limits={parse_limits} truncated_results={} results_found={} \
             results_sent={} results_dropped=official_site:{},social:{},repeat:{},limit:{},invalid:{} \
             session_ms={} fetches={} bytes={} anonymous_unavailable={} picture_outcomes={picture_outcomes} \
             icon_outcomes={icon_outcomes} pictures={pictures} icons={icons}",
            slot_class(self.slots[0]),
            slot_class(self.slots[1]),
            reads.results_ms,
            reads.load_ms,
            reads.first_read_ms,
            reads.asked,
            reads.answered,
            reads.rereads,
            self.counts.truncated_results,
            self.results.found,
            self.results.sent,
            self.results.official_site,
            self.results.social,
            self.results.repeat,
            self.results.limit,
            self.results.invalid,
            self.session_ms,
            self.counts.fetches,
            self.counts.bytes,
            self.counts.anonymous_unavailable,
        )
    }
}

/// What a search's line waits on: its end and every mark still being read.
#[derive(Default)]
pub(crate) struct Ledger {
    pub(super) reads: Arc<Mutex<ReadStats>>,
    media: Mutex<MarkOutcomes>,
    pending: AtomicU32,
    end: Mutex<Option<SearchLine>>,
    written: AtomicBool,
}

impl Ledger {
    fn begin(&self) {
        self.pending.fetch_add(1, Ordering::AcqRel);
    }

    fn finish(&self, log: &Log) {
        let _ = self
            .pending
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
        self.settle(log);
    }

    fn icon_outcome(&self, class: MarkClass) {
        let mut media = self.media.lock().unwrap_or_else(PoisonError::into_inner);
        *media.icons.entry(class).or_default() += 1;
    }

    fn picture_outcome(&self, class: MarkClass) {
        let mut media = self.media.lock().unwrap_or_else(PoisonError::into_inner);
        *media.pictures.entry(class).or_default() += 1;
    }

    pub(crate) fn ended(&self, line: SearchLine, log: &Log) {
        self.end
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(line);
        self.settle(log);
    }

    fn settle(&self, log: &Log) {
        if self.pending.load(Ordering::Acquire) != 0 {
            return;
        }
        let Some(line) = *self.end.lock().unwrap_or_else(PoisonError::into_inner) else {
            return;
        };
        if self.written.swap(true, Ordering::AcqRel) {
            return;
        }
        let text = line.text(
            &self.reads.lock().unwrap_or_else(PoisonError::into_inner),
            &self.media.lock().unwrap_or_else(PoisonError::into_inner),
        );
        log(&text);
    }
}

/// Settles the ledger however the read it guards ends.
struct Pending {
    ledger: Arc<Ledger>,
    log: Log,
}

impl Pending {
    fn new(ledger: &Arc<Ledger>, log: &Log) -> Self {
        ledger.begin();
        Self {
            ledger: ledger.clone(),
            log: log.clone(),
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.ledger.finish(&self.log);
    }
}

fn send(dispatch: &Dispatch, command: HomeCommand) -> bool {
    dispatch(Command::Home(Box::new(command)))
}

/// Runs `job` for `map`: binds its nodes, then reads the icons the profile
/// lacks and the picture, each under the host's read bound.
pub(crate) fn spawn(
    host: &Arc<Host>,
    map: zephium_core::home::MapId,
    media: Arc<MapMedia>,
    ledger: Arc<Ledger>,
    job: MediaJob,
) {
    let pending = Pending::new(&ledger, &host.log);
    let weak = Arc::downgrade(host);
    host.runtime.spawn(async move {
        let _pending = pending;
        let Some(host) = weak.upgrade() else {
            return;
        };
        let requests = if job.binds.is_empty() {
            MarkRequests::default()
        } else {
            marks(&host.dispatch, map, job.binds).await
        };
        for ask in job.fetch {
            if requests.held.contains(&ask.origin) {
                ledger.icon_outcome(MarkClass::Held);
            } else if !media.reads {
                ledger.icon_outcome(MarkClass::Private);
            } else if requests.wanted.contains(&ask.origin) {
                let pending = Pending::new(&ledger, &host.log);
                let (weak, media, ledger) = (Arc::downgrade(&host), media.clone(), ledger.clone());
                host.runtime.spawn(async move {
                    let _pending = pending;
                    ledger.icon_outcome(icon(weak, map, &media, ask).await);
                });
            } else {
                ledger.icon_outcome(MarkClass::Unavailable);
            }
        }
        if let Some((slot, url)) = job.picture {
            let pending = Pending::new(&ledger, &host.log);
            let weak = Arc::downgrade(&host);
            host.runtime.spawn(async move {
                let _pending = pending;
                ledger.picture_outcome(picture(weak, map, &media, slot, url).await);
            });
        }
    });
}

async fn marks(
    dispatch: &Dispatch,
    map: zephium_core::home::MapId,
    icons: Vec<(HomeNode, String)>,
) -> MarkRequests {
    let (answer, answered) = tokio::sync::oneshot::channel();
    let done = Reply::new(move |wanted| {
        let _ = answer.send(wanted);
    });
    if !send(dispatch, HomeCommand::Marks { map, icons, done }) {
        return MarkRequests::default();
    }
    tokio::time::timeout(RECORDS_TIMEOUT, answered)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

/// A permit to read, held while the read runs; none once the host is gone.
async fn permit(host: &Weak<Host>) -> Option<(Arc<Host>, tokio::sync::OwnedSemaphorePermit)> {
    let reads = host.upgrade()?.reads.clone();
    let permit = reads.acquire_owned().await.ok()?;
    Some((host.upgrade()?, permit))
}

async fn icon(
    host: Weak<Host>,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    ask: IconAsk,
) -> MarkClass {
    let mut outcome = MarkClass::Missing;
    for candidate in &ask.candidates {
        let Some((live, permit)) = permit(&host).await else {
            return MarkClass::Unavailable;
        };
        if !live.has(map) {
            return MarkClass::Unavailable;
        }
        drop(live);
        let read = read_raster(
            media.fetch.as_ref(),
            media.rasters.as_ref(),
            &media.robots,
            candidate,
            MAX_ICON_BYTES,
            ICON_READ_TIMEOUT,
        )
        .await;
        drop(permit);
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(reason) => {
                outcome = reason.into();
                continue;
            }
        };
        let Some(rgba) = tokio::task::spawn_blocking(move || crate::raster::icon(&bytes))
            .await
            .ok()
            .flatten()
        else {
            outcome = MarkClass::Decode;
            continue;
        };
        let Some(live) = host.upgrade().filter(|live| live.has(map)) else {
            return MarkClass::Unavailable;
        };
        let origin = ask.origin.clone();
        return if send(&live.dispatch, HomeCommand::Icon { map, origin, rgba }) {
            MarkClass::Fetched
        } else {
            MarkClass::Unavailable
        };
    }
    outcome
}

async fn picture(
    host: Weak<Host>,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    slot: u8,
    url: tauri::Url,
) -> MarkClass {
    let Some((live, permit)) = permit(&host).await else {
        return MarkClass::Unavailable;
    };
    if !live.has(map) {
        return MarkClass::Unavailable;
    }
    drop(live);
    let read = read_raster(
        media.fetch.as_ref(),
        media.rasters.as_ref(),
        &media.robots,
        &url,
        MAX_PICTURE_BYTES,
        PICTURE_READ_TIMEOUT,
    )
    .await;
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(reason) => return reason.into(),
    };
    let Some(bytes) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crate::raster::picture(&bytes)
    })
    .await
    .ok()
    .flatten() else {
        return MarkClass::Decode;
    };
    let Some(live) = host.upgrade().filter(|live| live.has(map)) else {
        return MarkClass::Unavailable;
    };
    let node = HomeNode::Place(slot);
    if send(&live.dispatch, HomeCommand::Picture { map, node, bytes }) {
        MarkClass::Fetched
    } else {
        MarkClass::Unavailable
    }
}

#[cfg(test)]
mod tests;
