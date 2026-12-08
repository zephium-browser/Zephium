//! A map's marks and its one line. Each place and listed result gets its
//! host's icon and each read place the picture it names, through the map's
//! own anonymous reader and its robots rules; what fails is simply absent.
//! When the search has ended and its marks have settled, one line says how
//! it went, in classes and counts only.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use super::wire::{MapChange, MapFailure, MapOutcome};
use zephium_app::home::{HomeCommand, MarkRequests, Reply};
use zephium_core::{home::HomeNode, ports::store::Store};
use zephium_map::session::Failure;
use zephium_map_driver::media::{
    icon_candidates, icon_origin, read_raster, IconAsk, MediaPlan, MediaRefusal, RobotsBook,
    ICON_READ_TIMEOUT, MAX_ICON_BYTES, MAX_PICTURE_BYTES, PICTURE_READ_TIMEOUT,
};
use zephium_map_driver::wire::ResultDelivery;
use zephium_map_driver::{Counts, Driver, Fetcher, RasterFetcher};

use super::{
    durable::DestinationIcon, results::ReadStats, Dispatch, Folded, Host, RECORDS_TIMEOUT,
};
use crate::Command;

/// Icon and picture reads in flight across every map at once.
pub(crate) use zephium_map_driver::media::MAX_MEDIA_READS;

pub(crate) type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Where a map's marks are read from: its own reader session. A private
/// map reads none: a mark request is a request from outside its partition,
/// so its nodes wear only what the window already holds.
#[derive(Default)]
pub(crate) struct MapMedia {
    io: Option<Arc<MediaIo>>,
    reads: bool,
    plan: Mutex<MediaPlan>,
    marks: Mutex<BTreeMap<HomeNode, super::HomeMarkV1>>,
    origins: Mutex<BTreeMap<HomeNode, String>>,
    ranks: Mutex<BTreeMap<String, u8>>,
}

struct MediaIo {
    fetch: Arc<dyn Fetcher>,
    rasters: Arc<dyn RasterFetcher>,
    robots: RobotsBook,
}

impl MediaIo {
    fn new(fetch: Arc<dyn Fetcher>, rasters: Arc<dyn RasterFetcher>) -> Arc<Self> {
        Arc::new(Self {
            fetch,
            rasters,
            robots: RobotsBook::default(),
        })
    }
}

impl MapMedia {
    pub(super) fn restored() -> Self {
        Self {
            reads: true,
            ..Default::default()
        }
    }

    pub(super) fn marks(&self) -> BTreeMap<HomeNode, super::HomeMarkV1> {
        self.marks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    pub(super) fn record_icon(&self, origin: &str, rgba: &[u8]) {
        let Some(revision) = zephium_core::icon::revision(rgba) else {
            return;
        };
        let colour = super::super::raster::dominant_colour(rgba);
        let origins = self.origins.lock().unwrap_or_else(PoisonError::into_inner);
        let mut marks = self.marks.lock().unwrap_or_else(PoisonError::into_inner);
        for (&node, _) in origins.iter().filter(|(_, o)| o.as_str() == origin) {
            let mark = marks.entry(node).or_default();
            mark.colour.clone_from(&colour);
            mark.icon = Some(zephium_ipc::IconRef {
                origin: origin.into(),
                revision: revision.clone(),
            });
        }
    }
    pub(crate) fn new(
        fetch: Arc<dyn Fetcher>,
        rasters: Arc<dyn RasterFetcher>,
        private: bool,
    ) -> Self {
        Self {
            io: Some(MediaIo::new(fetch, rasters)),
            reads: !private,
            ..Default::default()
        }
    }
}

/// The marks one change asks for, planned within the search's bounds.
#[derive(Default)]
pub(crate) struct MediaJob {
    binds: Vec<(HomeNode, String)>,
    fetch: Vec<IconAsk>,
    picture: Option<(HomeNode, tauri::Url)>,
    disk_only: Vec<String>,
}

impl MediaJob {
    fn is_empty(&self) -> bool {
        self.binds.is_empty() && self.fetch.is_empty() && self.picture.is_none()
    }
}

/// What a folded change asks for: the icon of each listed result, or the
/// icon and picture of a place that was read.
pub(crate) fn plan(
    media: &MapMedia,
    driver: &Driver,
    change: &MapChange,
    ledger: &Ledger,
    icons: &mut BTreeMap<String, DestinationIcon>,
) -> Option<MediaJob> {
    if matches!(change, MapChange::End { .. }) {
        driver.release_result_icons();
        media
            .plan
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release_inline_icons();
        return None;
    }
    let io = media.io.as_ref()?;
    let mut asks = Vec::new();
    let mut job = MediaJob::default();
    match change {
        MapChange::Destinations { destinations, .. } => {
            let mut ranks = media.ranks.lock().unwrap_or_else(PoisonError::into_inner);
            ranks.clear();
            for dest in destinations {
                ranks.insert(dest.id.clone(), dest.rank);
                let target = super::MapTarget::Destination {
                    id: dest.id.clone(),
                };
                let Some(page) = driver.target(0, &target) else {
                    continue;
                };
                if let Some(origin) = icon_origin(&page) {
                    if media.reads {
                        icons
                            .entry(dest.id.clone())
                            .or_insert_with(|| DestinationIcon {
                                origin: origin.clone(),
                                linked: None,
                            });
                    }
                    asks.push(IconAsk {
                        node: HomeNode::Destination(dest.rank),
                        origin,
                        candidates: icon_candidates(&page, None),
                    });
                }
            }
        }
        MapChange::Glance { id, .. } => {
            let rank = *media
                .ranks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(id)?;
            let place = driver.destination_media(id)?;
            io.robots.learn(&place.robots);
            let node = HomeNode::Destination(rank);
            if let Some(entry) = place.entry.as_ref() {
                if let Some(origin) = icon_origin(entry) {
                    if let Some(icon) = icons.get_mut(id) {
                        icon.linked = place
                            .icon
                            .as_ref()
                            .filter(|url| zephium_map_driver::media::admitted(url))
                            .map(|url| url.as_str().to_owned());
                    }
                    asks.push(IconAsk {
                        node,
                        origin,
                        candidates: icon_candidates(entry, place.icon.as_ref()),
                    });
                }
            }
            if let Some(url) = place.picture {
                match media
                    .plan
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .node_picture(node, &url)
                {
                    Ok(true) if media.reads => job.picture = Some((node, url)),
                    Ok(true) => ledger.picture_outcome(MarkClass::Private),
                    Err(e) => ledger.picture_outcome(e.into()),
                    Ok(false) => {}
                }
            }
        }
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
            io.robots.learn(&place.robots);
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
                    Ok(true) if media.reads => job.picture = Some((HomeNode::Place(*slot), url)),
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
    for ask in &mut asks {
        use zephium_map::results::ResultIcon;
        match driver.result_icon(&ask.origin) {
            ResultIcon::Source(icon) => ask.candidates = vec![(*icon).clone()],
            ResultIcon::Unavailable => job.disk_only.push(ask.origin.clone()),
            ResultIcon::Missing
                if matches!(ask.node, HomeNode::Destination(i) if usize::from(i) >= zephium_map::destinations::EAGER_GLANCES)
                    || matches!(ask.node, HomeNode::Also(_)) =>
            {
                job.disk_only.push(ask.origin.clone())
            }
            ResultIcon::Missing => {}
        }
    }
    let mut plan = media.plan.lock().unwrap_or_else(PoisonError::into_inner);
    plan_icons(&mut plan, media, ledger, asks, &mut job);
    (!job.is_empty()).then_some(job)
}

pub(super) fn restored_icons(
    media: &MapMedia,
    folded: &mut Folded,
    ledger: &Ledger,
) -> Option<MediaJob> {
    let saved = std::mem::take(&mut folded.icons);
    let asks = folded.destination_list().iter().filter_map(|dest| {
        let icon = saved.get(&dest.id)?;
        let page = tauri::Url::parse(&icon.origin).ok()?;
        let linked = icon.linked.as_ref().and_then(|s| tauri::Url::parse(s).ok());
        Some(IconAsk {
            node: HomeNode::Destination(dest.rank),
            origin: icon.origin.clone(),
            candidates: icon_candidates(&page, linked.as_ref()),
        })
    });
    let mut job = MediaJob::default();
    plan_icons(&mut MediaPlan::default(), media, ledger, asks, &mut job);
    job.fetch.clear();
    (!job.is_empty()).then_some(job)
}

fn plan_icons(
    plan: &mut MediaPlan,
    media: &MapMedia,
    ledger: &Ledger,
    asks: impl IntoIterator<Item = IconAsk>,
    job: &mut MediaJob,
) {
    for mut ask in asks {
        let request = if job.disk_only.contains(&ask.origin) {
            plan.bind_icon(&ask)
                .map(|bind| zephium_map_driver::media::Planned { bind, fetch: false })
        } else {
            plan.icon(&mut ask)
        };
        let planned = match request {
            Ok(planned) => planned,
            Err(reason) => {
                ledger.icon_outcome(reason.into());
                continue;
            }
        };
        if planned.bind || planned.fetch {
            media
                .origins
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(ask.node, ask.origin.clone());
            job.binds.push((ask.node, ask.origin.clone()));
        }
        if planned.fetch {
            job.fetch.push(ask);
        }
    }
}

pub(super) fn requested_glance(
    host: &Arc<Host>,
    map: zephium_core::home::MapId,
    id: &str,
    glance: &zephium_map::glance::Glance,
) {
    let (media, ledger, job) = {
        let maps = host.maps();
        let Some(live) = maps.get(&map).filter(|live| !live.private) else {
            return;
        };
        let Some(media) = &live.media else { return };
        let Some(destination) = live
            .folded
            .destination_list()
            .iter()
            .find(|dest| dest.id == id)
        else {
            return;
        };
        let Some(page) = live
            .targets
            .get(0, &super::MapTarget::Destination { id: id.into() })
        else {
            return;
        };
        let Some(origin) = icon_origin(&page) else {
            return;
        };
        let mut job = MediaJob::default();
        let node = HomeNode::Destination(destination.rank);
        let mut plan = media.plan.lock().unwrap_or_else(PoisonError::into_inner);
        if live.driver.as_ref().is_some_and(|driver| {
            driver.result_icon(&origin) == zephium_map::results::ResultIcon::Missing
        }) {
            let ask = IconAsk {
                node,
                origin,
                candidates: icon_candidates(&page, glance.icon.as_deref()),
            };
            plan_icons(&mut plan, media, &live.ledger, [ask], &mut job);
        }
        if let Some(picture) = &glance.picture {
            if media.io.is_some() && plan.node_picture(node, picture) == Ok(true) {
                job.picture = Some((node, picture.clone()));
            }
        }
        (media.clone(), live.ledger.clone(), job)
    };
    if !job.is_empty() {
        spawn(host, map, media, ledger, job);
    }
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
    destinations: usize,
    glances: usize,
    failed_glances: usize,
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
        MapFailure::Offline => "offline",
        MapFailure::Cancelled => "cancelled",
        MapFailure::Blocked => "blocked",
        MapFailure::Challenge => "challenge",
        MapFailure::Consent => "consent",
        MapFailure::LoginRequired => "login_required",
        MapFailure::RateLimited => "rate_limited",
        MapFailure::Denied => "denied",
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
             destinations={} glances={} failed_glances={} icon_outcomes={icon_outcomes} pictures={pictures} icons={icons}",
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
            media.destinations, media.glances, media.failed_glances,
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
    pub(super) fn observe(&self, change: &MapChange) {
        match change {
            MapChange::Destinations { destinations, .. } => {
                self.media
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .destinations = destinations.len()
            }
            MapChange::Glance { .. } => {
                self.media
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .glances += 1
            }
            MapChange::GlanceFailed { .. } => {
                self.media
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .failed_glances += 1
            }
            _ => {}
        }
    }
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
        let mut requests = if job.binds.is_empty() {
            MarkRequests::default()
        } else {
            marks(&host.dispatch, map, job.binds).await
        };
        let profile = host
            .maps()
            .get(&map)
            .filter(|live| !live.private)
            .map(|live| live.profile);
        if let (Some(profile), Some(store)) = (profile, host.store.get()) {
            if !requests.wanted.is_empty() {
                let store = store.clone();
                let wanted = requests.wanted.clone();
                let cached =
                    tokio::task::spawn_blocking(move || store.favicon_rasters(profile, &wanted))
                        .await
                        .unwrap_or_default();
                for (origin, rgba) in cached {
                    if !host.has(map) {
                        return;
                    }
                    publish_icon(&host, map, &media, &origin, rgba, false);
                    requests.wanted.retain(|wanted| wanted != &origin);
                    requests.held.push(origin);
                }
            }
        }
        let io = media.io.clone().or_else(|| {
            if requests.wanted.is_empty() {
                return None;
            }
            let public = Arc::new(host.map_reader(map)?);
            Some(MediaIo::new(public.clone(), public))
        });
        for ask in job.fetch {
            let private_inline = !media.reads
                && matches!(ask.candidates.as_slice(), [url] if url.scheme() == "data");
            if requests.held.contains(&ask.origin) {
                ledger.icon_outcome(MarkClass::Held);
            } else if !media.reads && !private_inline {
                ledger.icon_outcome(MarkClass::Private);
            } else if private_inline || requests.wanted.contains(&ask.origin) {
                let Some(io) = io.clone() else {
                    continue;
                };
                let pending = Pending::new(&ledger, &host.log);
                let (weak, media, ledger) = (Arc::downgrade(&host), media.clone(), ledger.clone());
                host.runtime.spawn(async move {
                    let _pending = pending;
                    ledger.icon_outcome(icon(weak, map, &media, &io, ask).await);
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

fn inline_icon(source: &tauri::Url) -> Option<Vec<u8>> {
    use base64::Engine;
    if source.as_str().len() > zephium_map::results::MAX_RESULT_ICON_CHARS
        || source.scheme() != "data"
    {
        return None;
    }
    let (header, data) = source.path().split_once(";base64,")?;
    let format = match header {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/gif" => image::ImageFormat::Gif,
        "image/webp" => image::ImageFormat::WebP,
        "image/x-icon" | "image/vnd.microsoft.icon" => image::ImageFormat::Ico,
        _ => return None,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    (image::guess_format(&bytes).ok()? == format).then_some(bytes)
}

async fn icon(
    host: Weak<Host>,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    io: &MediaIo,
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
        let decodes = live.decodes.clone();
        drop(live);
        let read = if candidate.scheme() == "data" {
            inline_icon(candidate).ok_or(MediaRefusal::Read(Failure::ContentType))
        } else {
            read_raster(
                io.fetch.as_ref(),
                io.rasters.as_ref(),
                &io.robots,
                candidate,
                MAX_ICON_BYTES,
                ICON_READ_TIMEOUT,
            )
            .await
        };
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(reason) => {
                outcome = reason.into();
                continue;
            }
        };
        let Ok(decode) = decodes.acquire_owned().await else {
            return MarkClass::Unavailable;
        };
        let Some(rgba) = tokio::task::spawn_blocking(move || {
            let _permits = (permit, decode);
            crate::raster::icon(&bytes)
        })
        .await
        .ok()
        .flatten() else {
            outcome = MarkClass::Decode;
            continue;
        };
        let Some(live) = host.upgrade().filter(|live| live.has(map)) else {
            return MarkClass::Unavailable;
        };
        return if publish_icon(
            &live,
            map,
            media,
            &ask.origin,
            rgba,
            candidate.scheme() == "data",
        ) {
            MarkClass::Fetched
        } else {
            MarkClass::Unavailable
        };
    }
    outcome
}

fn publish_icon(
    host: &Host,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    origin: &str,
    rgba: Vec<u8>,
    from_results_page: bool,
) -> bool {
    media.record_icon(origin, &rgba);
    send(
        &host.dispatch,
        HomeCommand::Icon {
            from_results_page,
            map,
            origin: origin.to_owned(),
            rgba,
        },
    )
}

impl Host {
    pub(super) fn held_icon(&self, map: zephium_core::home::MapId, origin: &str, rgba: &[u8]) {
        let Some(media) = self.maps().get(&map).and_then(|live| live.media.clone()) else {
            return;
        };
        if media.io.is_none() {
            publish_icon(self, map, &media, origin, rgba.to_vec(), false);
        } else {
            media.record_icon(origin, rgba);
        }
    }
}

async fn picture(
    host: Weak<Host>,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    node: HomeNode,
    url: tauri::Url,
) -> MarkClass {
    let Some((live, permit)) = permit(&host).await else {
        return MarkClass::Unavailable;
    };
    if !live.has(map) {
        return MarkClass::Unavailable;
    }
    let decodes = live.decodes.clone();
    drop(live);
    let Some(io) = &media.io else {
        return MarkClass::Unavailable;
    };
    let read = read_raster(
        io.fetch.as_ref(),
        io.rasters.as_ref(),
        &io.robots,
        &url,
        MAX_PICTURE_BYTES,
        PICTURE_READ_TIMEOUT,
    )
    .await;
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(reason) => return reason.into(),
    };
    let Ok(decode) = decodes.acquire_owned().await else {
        return MarkClass::Unavailable;
    };
    let Some(bytes) = tokio::task::spawn_blocking(move || {
        let _permits = (permit, decode);
        crate::raster::map_pictures(&bytes)
    })
    .await
    .ok()
    .flatten() else {
        return MarkClass::Decode;
    };
    let Some(live) = host.upgrade().filter(|live| live.has(map)) else {
        return MarkClass::Unavailable;
    };
    publish_pictures(&live, map, media, node, bytes, true, None)
}

fn publish_pictures(
    live: &Host,
    map: zephium_core::home::MapId,
    media: &MapMedia,
    node: HomeNode,
    bytes: crate::raster::MapPictures,
    fresh: bool,
    colour: Option<u32>,
) -> MarkClass {
    let card_node = match node {
        HomeNode::Place(i) => HomeNode::PlaceCard(i),
        HomeNode::Destination(i) => HomeNode::DestinationCard(i),
        _ => return MarkClass::Unavailable,
    };
    let Some((profile, search)) = live.maps().get(&map).map(|m| (m.profile, m.search)) else {
        return MarkClass::Unavailable;
    };
    let address = |node, jpeg: &[u8]| {
        crate::tab_previews::home_picture_url(&zephium_app::home::PictureKey {
            profile,
            search,
            node,
            revision: zephium_core::home::picture_revision(jpeg),
        })
    };
    {
        let mut marks = media.marks.lock().unwrap_or_else(PoisonError::into_inner);
        let mark = marks.entry(node).or_default();
        if !fresh && mark.card_picture.is_some() {
            return MarkClass::Held;
        }
        if mark.colour.is_none() {
            mark.colour = colour.map(|rgb| format!("#{rgb:06x}"));
        }
        mark.card_picture = Some(address(card_node, &bytes.card));
        if matches!(node, HomeNode::Destination(_)) {
            mark.picture = Some(address(node, &bytes.node));
        }
    }
    if let (HomeNode::Destination(rank), Some(store)) = (node, live.store.get().filter(|_| fresh)) {
        let maps = live.maps();
        if let Some(destination) = maps
            .get(&map)
            .filter(|m| !m.private)
            .and_then(|m| m.folded.destination_list().get(usize::from(rank)))
        {
            if let Ok(key) = u64::from_str_radix(&destination.id, 16) {
                let colour = media
                    .marks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&node)
                    .and_then(|m| {
                        u32::from_str_radix(m.colour.as_deref()?.strip_prefix('#')?, 16).ok()
                    });
                store.queue_map_pictures(
                    profile,
                    key.to_be_bytes(),
                    &bytes.node,
                    &bytes.card,
                    colour,
                );
            }
        }
    }
    if send(
        &live.dispatch,
        HomeCommand::Picture {
            map,
            node: card_node,
            bytes: bytes.card,
        },
    ) && send(
        &live.dispatch,
        HomeCommand::Picture {
            map,
            node,
            bytes: bytes.node,
        },
    ) {
        MarkClass::Fetched
    } else {
        MarkClass::Unavailable
    }
}

pub(super) fn restore_pictures(
    host: &Arc<Host>,
    map: zephium_core::home::MapId,
    destinations: &[super::wire::MapDestination],
) {
    let Some(store) = host.store.get().cloned() else {
        return;
    };
    let Some((profile, media)) = host
        .maps()
        .get(&map)
        .filter(|m| !m.private)
        .and_then(|m| Some((m.profile, m.media.clone()?)))
    else {
        return;
    };
    let keys: Vec<_> = destinations
        .iter()
        .filter_map(|d| Some((d.rank, u64::from_str_radix(&d.id, 16).ok()?)))
        .collect();
    let weak = Arc::downgrade(host);
    host.runtime.spawn_blocking(move || {
        for (rank, id) in keys {
            let Some(host) = weak.upgrade().filter(|h| h.has(map)) else {
                return;
            };
            let Some(cached) = store.map_glance(profile, id.to_be_bytes()) else {
                continue;
            };
            let Some((node, card)) = cached.node_picture.zip(cached.card_picture) else {
                continue;
            };
            let Some(node) = store
                .map_picture(profile, node)
                .filter(|b| b.len() <= 28 * 1024)
            else {
                continue;
            };
            let Some(card) = store.map_picture(profile, card) else {
                continue;
            };
            let still_matches = host
                .maps()
                .get(&map)
                .and_then(|m| m.folded.destination_list().get(usize::from(rank)))
                .is_some_and(|d| u64::from_str_radix(&d.id, 16) == Ok(id));
            if still_matches {
                publish_pictures(
                    &host,
                    map,
                    &media,
                    HomeNode::Destination(rank),
                    crate::raster::MapPictures { node, card },
                    false,
                    cached.colour,
                );
            }
        }
    });
}

#[cfg(test)]
mod tests;
