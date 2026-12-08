//! Hosts Home's maps: one driver for each search whose words read as a map,
//! its changes folded beside the search for the next snapshot and streamed to
//! the main window. The results page each map reads comes from the shell,
//! which loads it in a background tab; the pages a map offers are resolved
//! here once and never reach the frame as addresses.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use self::wire::{MapChange, MapOpenRefusal, MapStartRefusal, MapTarget};
use zephium_app::home::{
    HomeCommand, HomeMaps, HomeMapsAttachment, HomeMark, HomeRecords, MapKind as ShellMapKind,
    MapRefusal, MapRestore, MapStart, PictureKey, PictureRef, Reply,
};
use zephium_core::home::{MapId, SearchId, SearchKind};
use zephium_core::ids::{ProfileId, WindowId};
use zephium_core::work::{desk::DeskPictureNode, WorkEnvironmentId};
pub(crate) use zephium_map::query::MapIntent as MapKind;
use zephium_map_driver::{Driver, Io, MapRequest, MemoryMemo, PublicIo, SystemClock};

use super::*;

mod cache;
mod dto;
mod durable;
mod link_pictures;
mod media;
pub(crate) mod reading;
mod results;
#[cfg(test)]
mod tests;
use zephium_map_driver::wire;

pub(crate) use dto::*;
use media::{Ledger, Log, MapMedia, SearchLine, SlotClass};
use results::{ShellResults, SpreadSource};

/// Maps a window keeps running at once; a further search loads its results
/// page as before.
pub(crate) const MAX_LIVE_MAPS_PER_WINDOW: usize = 4;
/// Longest a snapshot waits for the shell's records.
pub(crate) const RECORDS_TIMEOUT: Duration = Duration::from_secs(4);
const SLOTS: u8 = 2;
/// Destinations a folded map keeps: enough for its chip's marks and its stack's line.
const LIGHT_DESTINATIONS: usize = 4;
/// Maps a snapshot sends whole beside every running one: those the frame draws open.
pub(crate) const MAX_OPEN_MAPS: usize = 8;

pub(crate) const EVENT_HOME_MAP_CHANGED: &str = "zephium:home-map-changed";
pub(crate) const EVENT_HOME_CHANGED: &str = "zephium:home-changed";
pub(crate) const EVENT_HOME_SHOW: &str = "zephium:home-show";

/// The latest change of each kind a map sent, newest sequence last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Folded {
    seq: Option<u32>,
    first: Option<MapChange>,
    slots: [Option<MapChange>; SLOTS as usize],
    compare: Option<MapChange>,
    destinations: Option<MapChange>,
    glances: std::collections::BTreeMap<String, MapChange>,
    icons: std::collections::BTreeMap<String, durable::DestinationIcon>,
    end: Option<MapChange>,
}

impl Folded {
    /// Keeps `change` when it is newer than everything folded so far.
    pub(crate) fn fold(&mut self, change: &MapChange) -> bool {
        let seq = change.seq();
        if self.seq.is_some_and(|held| seq <= held) {
            return false;
        }
        if let MapChange::Glance { id, .. } | MapChange::GlanceFailed { id, .. } = change {
            if !self.destination_list().iter().any(|d| &d.id == id) {
                return false;
            }
        }
        self.seq = Some(seq);
        match change {
            MapChange::Destinations { destinations, .. } => {
                self.icons
                    .retain(|id, _| destinations.iter().any(|d| &d.id == id));
                self.glances
                    .retain(|id, _| destinations.iter().any(|d| &d.id == id));
                self.destinations = Some(change.clone());
            }
            MapChange::Glance { id, .. } | MapChange::GlanceFailed { id, .. } => {
                self.glances.insert(id.clone(), change.clone());
            }
            MapChange::FirstLayer { .. } => self.first = Some(change.clone()),
            MapChange::Place { slot, .. } | MapChange::PlaceFailed { slot, .. } => {
                if let Some(held) = self.slots.get_mut(usize::from(*slot)) {
                    *held = Some(change.clone());
                }
            }
            MapChange::Compare { .. } => self.compare = Some(change.clone()),
            MapChange::End { .. } => self.end = Some(change.clone()),
            MapChange::Opened { .. } => {}
        }
        true
    }

    fn destination_list(&self) -> &[wire::MapDestination] {
        match &self.destinations {
            Some(MapChange::Destinations { destinations, .. }) => destinations,
            _ => &[],
        }
    }

    pub(crate) fn ended(&self) -> bool {
        self.end.is_some()
    }

    /// The folded changes in the order they were sent, to replay.
    pub(crate) fn changes(&self) -> Vec<MapChange> {
        let mut changes: Vec<MapChange> = self
            .first
            .iter()
            .chain(self.slots.iter().flatten())
            .chain(self.compare.iter())
            .chain(self.destinations.iter())
            .chain(self.glances.values())
            .chain(self.end.iter())
            .cloned()
            .collect();
        changes.sort_by_key(MapChange::seq);
        changes
    }

    pub(crate) fn seq(&self) -> Option<u32> {
        self.seq
    }

    /// What a folded map keeps: its first destinations bare, their glances'
    /// headlines, the results' count and its end. None for a map that names
    /// no destinations, which is small and is replayed whole.
    pub(crate) fn light(&self) -> Option<Vec<MapChange>> {
        let Some(MapChange::Destinations {
            seq, destinations, ..
        }) = &self.destinations
        else {
            return None;
        };
        let kept: Vec<wire::MapDestination> = destinations
            .iter()
            .enumerate()
            .filter(|(index, d)| *index < LIGHT_DESTINATIONS || d.official)
            .take(LIGHT_DESTINATIONS + 1)
            .map(|(_, d)| wire::MapDestination {
                snippet: None,
                subpages: Vec::new(),
                ..d.clone()
            })
            .collect();
        let first = self.first.iter().map(|change| match change {
            MapChange::FirstLayer {
                seq,
                official,
                organic,
                ..
            } => MapChange::FirstLayer {
                seq: *seq,
                official: official.clone(),
                social: Vec::new(),
                organic: *organic,
                also: Vec::new(),
            },
            other => other.clone(),
        });
        let ids: Vec<&str> = kept.iter().map(|d| d.id.as_str()).collect();
        let glances: Vec<MapChange> = self
            .glances
            .values()
            .filter_map(|change| match change {
                MapChange::Glance { seq, id, glance } if ids.contains(&id.as_str()) => {
                    Some(MapChange::Glance {
                        seq: *seq,
                        id: id.clone(),
                        glance: wire::MapGlance {
                            title: glance.title.clone(),
                            site: glance.site.clone(),
                            text: None,
                            text_source: glance.text_source,
                            published: None,
                            author: None,
                            kind: glance.kind,
                            facts: Vec::new(),
                            picture: false,
                            readable: glance.readable,
                            social: Vec::new(),
                        },
                    })
                }
                _ => None,
            })
            .collect();
        let mut changes: Vec<MapChange> = first
            .chain(std::iter::once(MapChange::Destinations {
                seq: *seq,
                destinations: kept,
                more: false,
            }))
            .chain(glances)
            .chain(self.end.iter().cloned())
            .collect();
        changes.sort_by_key(MapChange::seq);
        Some(changes)
    }

    fn slot_classes(&self) -> [SlotClass; SLOTS as usize] {
        self.slots.clone().map(|slot| match slot {
            Some(MapChange::Place { stale: true, .. }) => SlotClass::Stale,
            Some(MapChange::Place { .. }) => SlotClass::Read,
            Some(MapChange::PlaceFailed { failure, .. }) => SlotClass::Failed(failure),
            _ => SlotClass::None,
        })
    }
}

/// Where each page a map offers leads, resolved once as it is shown.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Targets(Vec<(u8, MapTarget, tauri::Url)>);

impl Targets {
    pub(crate) fn resolve(
        &mut self,
        change: &MapChange,
        lookup: impl Fn(u8, &MapTarget) -> Option<tauri::Url>,
    ) {
        match change {
            MapChange::Destinations { destinations, .. } => {
                self.0.retain(|(_, t, _)| {
                    !matches!(t, MapTarget::Destination { .. } | MapTarget::Sub { .. })
                });
                for dest in destinations {
                    let target = MapTarget::Destination {
                        id: dest.id.clone(),
                    };
                    let targets = std::iter::once(target).chain(dest.subpages.iter().map(|sub| {
                        MapTarget::Sub {
                            id: dest.id.clone(),
                            sub: sub.id.clone(),
                        }
                    }));
                    for target in targets {
                        if let Some(url) = lookup(0, &target) {
                            self.0.push((0, target, url));
                        }
                    }
                }
            }
            MapChange::Glance { .. } | MapChange::GlanceFailed { .. } => {}
            MapChange::FirstLayer { also, .. } => {
                self.0
                    .retain(|(_, target, _)| !matches!(target, MapTarget::Also { .. }));
                for index in 0..also.len().min(wire::MAX_ALSO) {
                    let target = MapTarget::Also {
                        index: u8::try_from(index).unwrap_or(u8::MAX),
                    };
                    if let Some(url) = lookup(0, &target) {
                        self.0.push((0, target, url));
                    }
                }
            }
            MapChange::Place { slot, place, .. } => {
                let slot = *slot;
                self.clear_slot(slot);
                let mut targets = vec![MapTarget::Site];
                targets.extend(
                    place
                        .social
                        .iter()
                        .map(|network| MapTarget::Social { network: *network }),
                );
                let mut pending: Vec<&wire::MapEntry> = place.sections.iter().collect();
                while let Some(entry) = pending.pop() {
                    targets.push(MapTarget::Entry {
                        id: entry.id.clone(),
                    });
                    pending.extend(entry.children.iter());
                }
                for target in targets {
                    if let Some(url) = lookup(slot, &target) {
                        self.0.push((slot, target, url));
                    }
                }
            }
            MapChange::PlaceFailed { slot, .. } => self.clear_slot(*slot),
            MapChange::Compare { .. } | MapChange::End { .. } | MapChange::Opened { .. } => {}
        }
    }

    fn clear_slot(&mut self, slot: u8) {
        self.0.retain(|(held, target, _)| {
            *held != slot
                || matches!(
                    target,
                    MapTarget::Also { .. } | MapTarget::Destination { .. } | MapTarget::Sub { .. }
                )
        });
    }

    pub(crate) fn get(&self, slot: u8, target: &MapTarget) -> Option<tauri::Url> {
        self.0
            .iter()
            .find(|(held, candidate, _)| {
                candidate == target && (matches!(target, MapTarget::Also { .. }) || *held == slot)
            })
            .map(|(_, _, url)| url.clone())
    }
}

/// The row a tab opened from `target` is kept under.
pub(crate) fn entry_of(target: &MapTarget) -> String {
    match target {
        MapTarget::Destination { id } => id.clone(),
        MapTarget::Sub { id, sub } => format!("{id}-{sub}"),
        MapTarget::Entry { id } => id.clone(),
        MapTarget::Site => "site".into(),
        MapTarget::Social { network } => serde_json::to_value(network)
            .ok()
            .and_then(|value| value.as_str().map(|name| format!("social-{name}")))
            .unwrap_or_else(|| "social".into()),
        MapTarget::Also { index } => format!("also-{index}"),
    }
}

#[derive(Clone)]
struct ProfileMemo {
    profile: ProfileId,
    store: Arc<zephium_store::SqliteStore>,
    memory: Arc<MemoryMemo>,
    host: std::sync::Weak<Host>,
}

// Persist only same-host, query-free navigation paths. A memo with external targets
// stays in the driver's bounded memory cache.
fn site_memo_bytes(site: &zephium_map::PlaceKey, bytes: &[u8], restore: bool) -> Option<Vec<u8>> {
    use serde_json::Value;
    fn visit(value: &mut Value, host: &str, restore: bool) -> Option<()> {
        match value {
            Value::Array(values) => {
                for v in values {
                    visit(v, host, restore)?;
                }
            }
            Value::Object(fields)
                if restore && fields.len() == 1 && fields.contains_key("$site_path") =>
            {
                let (www, path): (bool, String) =
                    serde_json::from_value(fields.remove("$site_path")?).ok()?;
                if !path.starts_with('/') || path.starts_with("//") || path.contains(['?', '#']) {
                    return None;
                }
                *value = Value::String(format!(
                    "https://{}{host}{path}",
                    if www { "www." } else { "" }
                ));
            }
            Value::Object(fields) => {
                for (key, v) in fields {
                    // A robots origin is a permitted cache key. A URL with a path is not.
                    if key.contains("://")
                        && !tauri::Url::parse(key)
                            .is_ok_and(|url| url.origin().ascii_serialization() == *key)
                    {
                        return None;
                    }
                    if key == "$site_path" {
                        return None;
                    }
                    visit(v, host, restore)?;
                }
            }
            Value::String(s) if s.contains("://") => {
                if restore {
                    return None;
                }
                let url = tauri::Url::parse(s).ok()?;
                let domain = url.domain()?;
                let www = domain.strip_prefix("www.") == Some(host);
                if (!www && domain != host)
                    || !zephium_public_fetch::guard::public_target(&url)
                    || url.query().is_some()
                    || url.fragment().is_some()
                    || url.path().contains("://")
                {
                    return None;
                }
                *value = serde_json::json!({"$site_path":[www,url.path()]});
            }
            _ => {}
        }
        Some(())
    }
    let mut value = serde_json::from_slice(bytes).ok()?;
    visit(&mut value, &site.host, restore)?;
    serde_json::to_vec(&value).ok()
}
impl zephium_map_driver::Memo for ProfileMemo {
    fn destination_cache(
        &self,
        profile: &str,
    ) -> Option<Arc<dyn zephium_map::session::DestinationCache>> {
        (profile == self.profile.to_string()).then(|| Arc::new(self.clone()) as _)
    }

    fn lookup(&self, profile: &str, site: &zephium_map::PlaceKey) -> Option<Vec<u8>> {
        if profile != self.profile.to_string() {
            return None;
        }
        self.memory.lookup(profile, site).or_else(|| {
            let stored = self
                .store
                .map_site(self.profile, &serde_json::to_string(site).ok()?)?;
            let bytes = site_memo_bytes(site, &stored, true)?;
            zephium_map::session::SiteMemo::decode(&bytes, site).ok()?;
            Some(bytes)
        })
    }
    fn remember(&self, profile: &str, site: &zephium_map::PlaceKey, bytes: Vec<u8>) {
        if profile != self.profile.to_string() {
            return;
        }
        self.while_current(|| {
            if let (Ok(key), Some(compact)) = (
                serde_json::to_string(site),
                site_memo_bytes(site, &bytes, false),
            ) {
                self.store.save_map_site(self.profile, &key, compact);
            }
            self.memory.remember(profile, site, bytes);
        });
    }
}

impl ProfileMemo {
    fn while_current<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        let host = self.host.upgrade()?;
        let memos = host
            .memos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        memos
            .get(&self.profile)
            .filter(|m| Arc::ptr_eq(m, &self.memory))
            .map(|_| work())
    }
}

struct LiveMap {
    search: SearchId,
    window: WindowId,
    profile: ProfileId,
    driver: Option<Driver>,
    private: bool,
    /// A page the person spread: every read of it passes the public test, every hop too.
    spread: bool,
    folded: Folded,
    targets: Targets,
    ledger: Arc<Ledger>,
    media: Option<Arc<MapMedia>>,
}

pub(crate) type Dispatch = Arc<dyn Fn(Command) -> bool + Send + Sync>;
pub(crate) type Emit = Arc<dyn Fn(&str, &HomeMapChangedV1) + Send + Sync>;

/// The maps of every window, the memo of every profile and the reader their
/// pages are fetched through.
pub(crate) struct Host {
    dispatch: Dispatch,
    emit: Emit,
    runtime: tokio::runtime::Handle,
    reader: Option<zephium_public_fetch::PublicReader>,
    maps: Mutex<HashMap<MapId, LiveMap>>,
    link_pictures: link_pictures::LinkPictures,
    memos: Mutex<HashMap<ProfileId, Arc<MemoryMemo>>>,
    store: std::sync::OnceLock<Arc<zephium_store::SqliteStore>>,
    /// Icon and picture reads in flight across every map.
    reads: Arc<tokio::sync::Semaphore>,
    log: Log,
    reading: reading::Shelf,
    decodes: Arc<tokio::sync::Semaphore>,
}

impl Host {
    pub(crate) fn new(
        dispatch: Dispatch,
        emit: Emit,
        runtime: tokio::runtime::Handle,
        reader: Option<zephium_public_fetch::PublicReader>,
    ) -> Arc<Self> {
        Self::logged(
            dispatch,
            emit,
            runtime,
            reader,
            Arc::new(|line| write_diagnostic(format_args!("{line}"))),
        )
    }

    pub(crate) fn logged(
        dispatch: Dispatch,
        emit: Emit,
        runtime: tokio::runtime::Handle,
        reader: Option<zephium_public_fetch::PublicReader>,
        log: Log,
    ) -> Arc<Self> {
        Arc::new(Self {
            dispatch,
            emit,
            runtime,
            reader,
            maps: Mutex::new(HashMap::new()),
            link_pictures: Default::default(),
            memos: Mutex::new(HashMap::new()),
            store: Default::default(),
            reads: Arc::new(tokio::sync::Semaphore::new(media::MAX_MEDIA_READS)),
            log,
            reading: Default::default(),
            decodes: Arc::new(tokio::sync::Semaphore::new(1)),
        })
    }

    fn has(&self, map: MapId) -> bool {
        self.maps().contains_key(&map)
    }

    fn maps(&self) -> std::sync::MutexGuard<'_, HashMap<MapId, LiveMap>> {
        self.maps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn memo(&self, profile: ProfileId) -> Arc<MemoryMemo> {
        self.memos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(profile)
            .or_default()
            .clone()
    }

    /// Room for one more running map in `window`: a finished map gives up its
    /// driver first, oldest first; its view and pages stay.
    fn make_room(maps: &mut HashMap<MapId, LiveMap>, window: WindowId) -> bool {
        let running = |maps: &HashMap<MapId, LiveMap>| {
            maps.values()
                .filter(|map| map.window == window && map.driver.is_some())
                .count()
        };
        while running(maps) >= MAX_LIVE_MAPS_PER_WINDOW {
            let Some(oldest) = maps
                .iter()
                .filter(|(_, map)| {
                    map.window == window && map.driver.is_some() && map.folded.ended()
                })
                .map(|(id, _)| *id)
                .min_by_key(|id| id.0)
            else {
                return false;
            };
            if let Some(map) = maps.get_mut(&oldest) {
                map.driver = None;
            }
        }
        true
    }

    fn fold(self: &Arc<Self>, map: MapId, mut change: MapChange) {
        durable::normalize_glance(&mut change);
        let (event, job, ended, body) = {
            let mut maps = self.maps();
            let Some(live) = maps.get_mut(&map) else {
                return;
            };
            if !live.folded.fold(&change) && !matches!(change, MapChange::Opened { .. }) {
                return;
            }
            live.ledger.observe(&change);
            let mut job = None;
            if let Some(driver) = &live.driver {
                live.targets
                    .resolve(&change, |slot, target| driver.target(slot, target));
                if let Some(media) = &live.media {
                    job = media::plan(media, driver, &change, &live.ledger, &mut live.folded.icons)
                        .map(|job| (media.clone(), live.ledger.clone(), job));
                }
            }
            let ended = match &change {
                MapChange::End {
                    outcome,
                    elapsed_ms,
                    ..
                } => Some((
                    live.ledger.clone(),
                    SearchLine {
                        outcome: *outcome,
                        slots: live.folded.slot_classes(),
                        results: live
                            .driver
                            .as_ref()
                            .map(Driver::result_delivery)
                            .unwrap_or_default(),
                        session_ms: *elapsed_ms,
                        counts: live.driver.as_ref().map(Driver::counts).unwrap_or_default(),
                    },
                )),
                _ => None,
            };
            let event = HomeMapChangedV1 {
                map: map.to_string(),
                search: live.search.to_string(),
                change,
            };
            let body = if live.private || matches!(event.change, MapChange::Opened { .. }) {
                None
            } else {
                Some(
                    durable::encode(&live.folded, &live.targets)
                        .unwrap_or_else(zephium_core::work::desk::DeskSearchBody::failed),
                )
            };
            (event, job, ended, body)
        };
        if let Some(body) = body {
            (self.dispatch)(Command::Home(Box::new(HomeCommand::Folded {
                map,
                body,
                first_layer: matches!(
                    event.change,
                    MapChange::FirstLayer { .. }
                        | MapChange::Destinations { .. }
                        | MapChange::End { .. }
                ),
            })));
        }
        (self.emit)(EVENT_HOME_MAP_CHANGED, &event);
        if let MapChange::Destinations { destinations, .. } = &event.change {
            media::restore_pictures(self, map, destinations);
        }
        if let Some((media, ledger, job)) = job {
            media::spawn(self, map, media, ledger, job);
        }
        if let Some((ledger, line)) = ended {
            (self.dispatch)(Command::Home(Box::new(HomeCommand::ResultsFinished {
                map,
            })));
            ledger.ended(line, &self.log);
        }
    }

    pub(crate) fn target(
        &self,
        search: SearchId,
        slot: u8,
        target: &MapTarget,
    ) -> Option<tauri::Url> {
        self.maps()
            .values()
            .find(|map| map.search == search)
            .and_then(|map| map.targets.get(slot, target))
    }

    pub(crate) fn open_inside(
        &self,
        search: SearchId,
        slot: u8,
        entry: &str,
    ) -> Result<(), HomeInsideRefusalV1> {
        let maps = self.maps();
        let map = maps
            .values()
            .find(|map| map.search == search)
            .ok_or(HomeInsideRefusalV1::MapGone)?;
        let driver = map.driver.as_ref().ok_or(HomeInsideRefusalV1::MapGone)?;
        driver.open(slot, entry).map_err(HomeInsideRefusalV1::from)
    }

    /// The map view beside a search for a snapshot: whole, or light when it
    /// is folded and done. A map still reading is always sent whole.
    pub(crate) fn view(&self, map: MapId, light: bool) -> Option<HomeMapV1> {
        let maps = self.maps();
        let live = maps.get(&map)?;
        let running = live.driver.is_some() && !live.folded.ended();
        let held = (light && !running).then(|| live.folded.light()).flatten();
        Some(HomeMapV1 {
            id: map.to_string(),
            seq: live.folded.seq(),
            live: live.driver.is_some(),
            light: held.is_some(),
            changes: held.unwrap_or_else(|| live.folded.changes()),
        })
    }

    fn pump(self: &Arc<Self>, map: MapId, mut changes: tokio::sync::mpsc::Receiver<MapChange>) {
        let host = Arc::downgrade(self);
        self.runtime.spawn(async move {
            while let Some(change) = changes.recv().await {
                let Some(host) = host.upgrade() else {
                    return;
                };
                host.fold(map, change);
            }
        });
    }
}

pub(crate) fn map_kind(query: &str) -> Result<MapKind, MapRefusal> {
    zephium_map::query::map_intent(query)
        .ok()
        .flatten()
        .ok_or(MapRefusal::NotAMap)
}

/// The shell's port onto the host.
pub(crate) struct HostPort(pub(crate) Arc<Host>);

impl Host {
    fn moment_reader(
        &self,
        reader: &zephium_public_fetch::PublicReader,
        profile: ProfileId,
        search: SearchId,
        private: bool,
    ) -> PublicIo {
        let session = reader.session();
        let session = if private {
            session
        } else {
            use zephium_core::work::threads::{ContactKind, MomentContact, LEDGER_LIMIT};
            let dispatch = self.dispatch.clone();
            let seen = std::sync::Mutex::new(std::collections::BTreeSet::new());
            session.observe_contacts(move |url, request| {
                let kind = if request.expect == zephium_public_fetch::Expect::Raster
                    && request.max_bytes == zephium_map_driver::media::MAX_ICON_BYTES
                {
                    if matches!(
                        request.url.host_str(),
                        Some("icons.duckduckgo.com" | "imgs.search.brave.com")
                    ) {
                        ContactKind::EngineIcon
                    } else {
                        ContactKind::FallbackIcon
                    }
                } else {
                    ContactKind::CookielessRead
                };
                let Some(contact) = MomentContact::from_url(url, kind) else {
                    return;
                };
                let mut seen = seen
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let key = (contact.host.clone(), kind as u8);
                if seen.len() < LEDGER_LIMIT
                    && !seen.contains(&key)
                    && dispatch(Command::Home(Box::new(HomeCommand::MomentContact {
                        profile,
                        moment: search.to_string(),
                        contact,
                    })))
                {
                    seen.insert(key);
                }
            })
        };
        PublicIo::from_session(session)
    }
    fn map_reader(&self, map: MapId) -> Option<PublicIo> {
        let reader = self.reader.as_ref()?;
        let maps = self.maps();
        let live = maps.get(&map)?;
        let io = self.moment_reader(reader, live.profile, live.search, live.private);
        Some(if live.spread {
            io.only(zephium_map::spread::public)
        } else {
            io
        })
    }
}

impl HomeMaps for HostPort {
    fn start(&self, start: MapStart) -> Result<ShellMapKind, MapRefusal> {
        let kind = match start.page {
            Some(_) => MapKind::Destinations,
            None => map_kind(&start.query)?,
        };
        let Some(reader) = &self.0.reader else {
            return Err(MapRefusal::Unavailable);
        };
        let mut maps = self.0.maps();
        if !Host::make_room(&mut maps, start.window) {
            return Err(MapRefusal::Busy);
        }
        let ledger = Arc::new(Ledger::default());
        let spread = start.page.is_some();
        let public = self
            .0
            .moment_reader(reader, start.profile, start.search, start.private);
        let public = Arc::new(if spread {
            public.only(zephium_map::spread::public)
        } else {
            public
        });
        let memory = self.0.memo(start.profile);
        let memo: Arc<dyn zephium_map_driver::Memo> =
            match self.0.store.get().filter(|_| !start.private) {
                Some(store) => Arc::new(ProfileMemo {
                    profile: start.profile,
                    store: store.clone(),
                    memory,
                    host: Arc::downgrade(&self.0),
                }),
                None => memory,
            };
        let results: Arc<dyn zephium_map_driver::ResultsSource> = match &start.page {
            Some(page) => Arc::new(SpreadSource {
                dispatch: self.0.dispatch.clone(),
                map: start.map,
                page: page.clone(),
                stats: ledger.reads.clone(),
            }),
            None => Arc::new(results::MapResults {
                public: public.clone(),
                opened: ShellResults {
                    desk: None,
                    dispatch: self.0.dispatch.clone(),
                    map: start.map,
                    engine: start.engine,
                    query: start.query.clone(),
                    budgets: results::Budgets::default(),
                    stats: ledger.reads.clone(),
                },
            }),
        };
        let io = Io {
            results,
            fetch: public.clone(),
            memo,
            clock: Arc::new(SystemClock::new()),
        };
        let request = map_request(&start);
        let (driver, changes) =
            Driver::start_configured(request, io, &self.0.runtime, start.custom_template).map_err(
                |refusal| match refusal {
                    MapStartRefusal::NotAMap => MapRefusal::NotAMap,
                    MapStartRefusal::UnsupportedEngine | MapStartRefusal::Invalid => {
                        MapRefusal::Unavailable
                    }
                },
            )?;
        maps.insert(
            start.map,
            LiveMap {
                search: start.search,
                window: start.window,
                profile: start.profile,
                driver: Some(driver),
                private: start.private,
                spread,
                folded: Folded::default(),
                targets: Targets::default(),
                ledger,
                media: Some(Arc::new(MapMedia::new(
                    public.clone(),
                    public,
                    start.private,
                ))),
            },
        );
        drop(maps);
        self.0.pump(start.map, changes);
        Ok(match kind {
            MapKind::Place => ShellMapKind::Place,
            MapKind::Compare => ShellMapKind::Compare,
            MapKind::Destinations => ShellMapKind::Destinations,
        })
    }
    fn restore(&self, start: MapRestore<'_>) -> bool {
        // A map cut off before it read anything ends unanswered, offering to ask again.
        let (mut folded, targets) = match durable::decode(start.body) {
            Some(read) => read,
            None if durable::asked(start.body) => Default::default(),
            None => return false,
        };
        if !folded.ended() {
            let Some(seq) = folded.seq().map_or(Some(0), |seq| seq.checked_add(1)) else {
                return false;
            };
            folded.fold(&quiet_map_end(seq));
        }
        let media = (!folded.icons.is_empty()).then(|| Arc::new(MapMedia::restored()));
        let ledger = Arc::new(Ledger::default());
        let job = media
            .as_ref()
            .and_then(|media| media::restored_icons(media, &mut folded, &ledger));
        self.0.maps().insert(
            start.map,
            LiveMap {
                search: start.search,
                window: start.window,
                profile: start.profile,
                driver: None,
                private: false,
                spread: start.spread,
                folded,
                targets,
                ledger: ledger.clone(),
                media: media.clone(),
            },
        );
        if let (Some(media), Some(job)) = (media, job) {
            media::spawn(&self.0, start.map, media, ledger, job);
        }
        true
    }

    fn holds(&self, map: MapId) -> bool {
        self.0
            .maps()
            .get(&map)
            .is_some_and(|live| live.driver.is_some())
    }

    fn results_state(&self, map: MapId) -> zephium_app::home::ResultsState {
        use zephium_app::home::ResultsState;
        match self
            .0
            .maps()
            .get(&map)
            .and_then(|live| live.folded.end.as_ref())
        {
            Some(MapChange::End {
                outcome:
                    wire::MapOutcome::Failed {
                        failure:
                            wire::MapFailure::Challenge
                            | wire::MapFailure::Consent
                            | wire::MapFailure::LoginRequired,
                    },
                ..
            }) => ResultsState::NeedsPerson,
            Some(MapChange::End {
                outcome: wire::MapOutcome::Failed { .. },
                ..
            }) => ResultsState::Failed,
            Some(MapChange::End { .. }) => ResultsState::Finished,
            _ => ResultsState::Reading,
        }
    }

    fn forget(&self, map: MapId) {
        self.0.maps().remove(&map);
        self.0.reading.forget(map);
    }

    fn forget_profile(&self, profile: ProfileId) {
        self.0.link_pictures.forget_profile(profile);
        self.0.maps().retain(|_, map| map.profile != profile);
        self.0.reading.forget_profile(profile);
        self.0
            .memos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&profile);
    }
}

/// What the driver is asked: a private search keeps its private flag, so
/// its map neither reads nor writes the memo.
pub(crate) fn map_request(start: &MapStart) -> MapRequest {
    MapRequest {
        query: start.query.clone(),
        engine: start.engine,
        session_id: start.map.0,
        profile: start.profile.to_string(),
        private: start.private,
        page: start.page.as_ref().map(|page| page.url.clone()),
    }
}

fn quiet_map_end(seq: u32) -> MapChange {
    MapChange::End {
        seq,
        outcome: wire::MapOutcome::Failed {
            failure: wire::MapFailure::Unavailable,
        },
        elapsed_ms: 0,
    }
}

/// The snapshot of Home for the focused profile and space.
pub(crate) fn snapshot(
    host: &Host,
    records: HomeRecords,
    open: &std::collections::BTreeSet<SearchId>,
) -> HomeSnapshotV1 {
    let none = zephium_app::home::HomeMarks::default();
    let desk_picture = |node: &DeskPictureNode| {
        let desk = records.desk.as_ref()?;
        let picture = desk.pictures.iter().find(|entry| &entry.node == node)?;
        Some(super::media::desk_picture_url(
            desk.profile,
            desk.id,
            &picture.name,
            picture.seen_ms,
        ))
    };
    let results_picture = |search: &zephium_core::home::Search| {
        let desk = records.desk.as_ref()?;
        let picture = desk.results_picture(search)?;
        Some(super::media::desk_picture_url(
            desk.profile,
            desk.id,
            &picture.name,
            picture.seen_ms,
        ))
    };
    let page_picture =
        |page: &zephium_core::work::desk::DeskPage| match (page.search, &page.row, page.parent) {
            (Some(search), None, None) => records
                .searches
                .iter()
                .find(|held| held.id == search)
                .and_then(results_picture),
            _ => desk_picture(&DeskPictureNode::Page { page: page.id }),
        };
    let preview = |url: &str| {
        let desk = records.desk.as_ref()?;
        host.link_pictures.name((desk.profile, desk.id), url)
    };
    let searches = records
        .searches
        .iter()
        .zip(records.pages.iter())
        .enumerate()
        .map(|(at, (search, pages))| {
            let marks = records.marks.get(at).unwrap_or(&none);
            let picture = |held: Option<PictureRef>| {
                held.map(|held| {
                    crate::tab_previews::home_picture_url(&PictureKey {
                        profile: records.profile,
                        search: search.id,
                        node: held.node,
                        revision: held.revision,
                    })
                })
            };
            let page_at = |entry: &str, slot: u8| {
                records.desk.as_ref()?.pages.iter().rev().find(|page| {
                    page.search == Some(search.id)
                        && page
                            .row
                            .as_ref()
                            .is_some_and(|row| row.slot == slot && row.entry == entry)
                })
            };
            let fetched = search
                .map
                .and_then(|map| host.maps().get(&map)?.media.as_ref().map(|m| m.marks()))
                .unwrap_or_default();
            let views = |held: &[HomeMark], is_place: bool| {
                let count = if is_place {
                    usize::from(SLOTS)
                } else {
                    wire::MAX_ALSO
                };
                let mut views: Vec<HomeMarkV1> = (0..count)
                    .map(|index| {
                        let slot = if is_place { index as u8 } else { 0 };
                        let entry = if is_place {
                            "site".into()
                        } else {
                            format!("also-{index}")
                        };
                        let page = page_at(&entry, slot);
                        let mark = held.get(index);
                        let named = desk_picture(&DeskPictureNode::Row {
                            search: search.id,
                            slot,
                            entry,
                        })
                        .or_else(|| picture(mark.and_then(|mark| mark.picture)));
                        let preview = (!is_place && named.is_none())
                            .then(|| {
                                let url = host.target(
                                    search.id,
                                    slot,
                                    &MapTarget::Also { index: index as u8 },
                                );
                                preview(
                                    url.as_ref()
                                        .map(tauri::Url::as_str)
                                        .or_else(|| page.map(|page| page.url.as_str()))?,
                                )
                            })
                            .flatten();
                        let node = if is_place {
                            zephium_core::home::HomeNode::Place(slot)
                        } else {
                            zephium_core::home::HomeNode::Also(index as u8)
                        };
                        let fetched = fetched.get(&node);
                        HomeMarkV1 {
                            colour: fetched.and_then(|m| m.colour.clone()),
                            card_picture: fetched.and_then(|m| m.card_picture.clone()),
                            icon: mark.and_then(|mark| mark.icon.clone()),
                            picture: named.or_else(|| page.and_then(page_picture)),
                            preview,
                        }
                    })
                    .collect();
                let last = views
                    .iter()
                    .rposition(|view| *view != HomeMarkV1::default())?;
                views.truncate(last + 1);
                Some(views)
            };
            let failed = records
                .desk
                .as_ref()
                .is_some_and(|desk| desk.failed.contains(&search.id));
            let map = search
                .map
                .and_then(|map| host.view(map, !open.contains(&search.id)))
                .or_else(|| {
                    (failed && matches!(search.kind, SearchKind::Place | SearchKind::Compare)).then(
                        || HomeMapV1 {
                            id: search.id.to_string(),
                            seq: Some(1),
                            live: false,
                            changes: vec![quiet_map_end(1)],
                            light: false,
                        },
                    )
                });
            let destinations = map.as_ref().and_then(|map| {
                map.changes.iter().find_map(|change| {
                    let MapChange::Destinations { destinations, .. } = change else {
                        return None;
                    };
                    Some(
                        destinations
                            .iter()
                            .map(|d| {
                                let mut mark = fetched
                                    .get(&zephium_core::home::HomeNode::Destination(d.rank))
                                    .cloned()
                                    .unwrap_or_default();
                                if let Some(picture) = desk_picture(&DeskPictureNode::Row {
                                    search: search.id,
                                    slot: 0,
                                    entry: format!("destination-{}", d.rank),
                                }) {
                                    mark.picture = Some(picture);
                                }
                                (d.id.clone(), mark)
                            })
                            .collect(),
                    )
                })
            });
            HomeSearchV1 {
                destinations,
                id: search.id.to_string(),
                text: wire::text(&search.text),
                at_ms: search.at_ms,
                kind: match search.kind {
                    SearchKind::Place => HomeSearchKindV1::Place,
                    SearchKind::Compare => HomeSearchKindV1::Compare,
                    SearchKind::Other => HomeSearchKindV1::Other,
                    SearchKind::Address => HomeSearchKindV1::Address,
                    SearchKind::Spread => HomeSearchKindV1::Spread,
                },
                engine: search.engine,
                results_open: search.results.is_some(),
                failed,
                unsaved: records.unsaved.contains(&search.id),
                map,
                pages: pages
                    .iter()
                    .enumerate()
                    .map(|(index, page)| {
                        let saved = search.pages.get(index).and_then(|local| {
                            let name = zephium_core::work::DeskPageId::from(u128::from_be_bytes(
                                local.tab.bytes(),
                            ));
                            let desk = records.desk.as_ref()?;
                            desk.pages
                                .iter()
                                .find(|page| page.tab == Some(local.tab) || page.id == name)
                        });
                        page_view(
                            page,
                            saved
                                .and_then(page_picture)
                                .or_else(|| picture(page.picture)),
                            saved.and_then(|page| preview(&page.url)),
                        )
                    })
                    .collect(),
                results_picture: results_picture(search).or_else(|| picture(marks.results)),
                places: views(&marks.places, true),
                also: views(&marks.also, false),
            }
        })
        .collect();
    HomeSnapshotV1 {
        profile: records.profile.to_string(),
        space: records.space.to_string(),
        searches,
        desk: records.desk.as_ref().map(|desk| HomeDeskV1 {
            id: desk.id,
            summary: desk.summary.clone(),
            pages: desk
                .pages
                .iter()
                .map(|page| {
                    let (slot, entry) = shown_row(page.row.as_ref());
                    HomeDeskPageV1 {
                        id: page.id,
                        parent: page.parent,
                        search: page.search.map(|id| id.to_string()),
                        tab: page.tab.map(|id| id.to_string()),
                        closed: page.closed_ms.is_some(),
                        slot,
                        entry,
                        title: wire::shown(&page.title).unwrap_or_default(),
                        host: shown_host(&page.host),
                        picture: page_picture(page),
                        preview: page.agent.is_none().then(|| preview(&page.url)).flatten(),
                    }
                })
                .collect(),
            pictures_dropped: desk.pictures_dropped,
            held: desk.held_pictures,
            unreadable: desk.unreadable,
            assets: desk
                .pictures
                .iter()
                .filter_map(|picture| {
                    let DeskPictureNode::Asset { element, .. } = &picture.node else {
                        return None;
                    };
                    Some(HomeDeskAssetV1 {
                        element: *element,
                        picture: super::media::desk_picture_url(
                            desk.profile,
                            desk.id,
                            &picture.name,
                            picture.seen_ms,
                        ),
                    })
                })
                .collect(),
        }),
    }
}

fn page_view(
    page: &zephium_app::home::HomePage,
    picture: Option<String>,
    preview: Option<String>,
) -> HomePageV1 {
    let (slot, entry) = shown_row(page.row.as_ref());
    HomePageV1 {
        tab: page.tab.map(|tab| tab.to_string()),
        slot,
        entry,
        open: page.open,
        title: wire::shown(&page.title).unwrap_or_default(),
        host: shown_host(&page.host),
        picture,
        preview,
    }
}

fn shown_row(row: Option<&zephium_core::home::PageRow>) -> (Option<u8>, Option<String>) {
    match row.filter(|row| row.slot < SLOTS && row_entry(&row.entry)) {
        Some(row) => (Some(row.slot), Some(row.entry.clone())),
        None => (None, None),
    }
}

fn row_entry(entry: &str) -> bool {
    !entry.is_empty()
        && entry.len() <= zephium_core::work::desk::MAX_DESK_ROW_ENTRY_BYTES
        && entry
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// A host as Home names it: its labels only, without `www.`.
pub(crate) fn shown_host(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host.is_empty()
        || host.len() > zephium_core::home::MAX_PAGE_HOST_BYTES
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return String::new();
    }
    host.to_owned()
}

/// Only the main window's chrome asks for Home.
const HOME_POLICY: CallerPolicy = CallerPolicy::Main;

pub(super) fn search_id(raw: &str) -> Option<SearchId> {
    (raw.len() == zephium_core::home::ID_HEX_BYTES)
        .then(|| SearchId::parse(raw))
        .flatten()
}

pub(super) fn entry_id(raw: &str) -> bool {
    raw.len() == wire::ID_BYTES && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The search `homeOpenTarget` names, when the request is well formed.
pub(crate) fn target_request(search: &str, slot: u8, target: &MapTarget) -> Option<SearchId> {
    let entry_ok = match target {
        MapTarget::Destination { id } => slot == 0 && entry_id(id),
        MapTarget::Sub { id, sub } => slot == 0 && entry_id(id) && entry_id(sub),
        MapTarget::Entry { id } => entry_id(id),
        MapTarget::Also { index } => usize::from(*index) < wire::MAX_ALSO,
        MapTarget::Site | MapTarget::Social { .. } => true,
    };
    (slot < SLOTS && entry_ok)
        .then(|| search_id(search))
        .flatten()
}

/// The search `homeOpenInside` names, or why the request is refused.
pub(crate) fn inside_request(
    search: &str,
    slot: u8,
    entry: &str,
) -> Result<SearchId, HomeInsideRefusalV1> {
    let search = search_id(search).ok_or(HomeInsideRefusalV1::SearchUnknown)?;
    if slot >= SLOTS || !entry_id(entry) {
        return Err(HomeInsideRefusalV1::UnknownEntry);
    }
    Ok(search)
}

/// Starts the host and hands the shell its port. Without a public reader no
/// map starts and every search loads its results page.
pub(crate) fn install(
    app: &tauri::AppHandle,
    shell: &Handle,
    routes: zephium_public_fetch::RouteSource,
) -> bool {
    let reader = zephium_public_fetch::PublicReader::new(
        zephium_public_fetch::ReaderLimits::default(),
        routes,
    );
    app.manage(reader.clone());
    let dispatch_shell = shell.clone();
    let emit_app = app.clone();
    let host = Host::new(
        Arc::new(move |command| dispatch_shell.dispatch(command)),
        Arc::new(move |event, payload| emit_to_privileged(&emit_app, MAIN_LABEL, event, payload)),
        tauri::async_runtime::handle().inner().clone(),
        Some(reader),
    );
    let store = app
        .try_state::<StartupStore>()
        .and_then(|owner| owner.inner.lock().ok()?.clone());
    if let Some(store) = &store {
        let _ = host.store.set(store.clone());
    }
    if !app.manage(HomeHost(host.clone())) {
        return false;
    }
    shell.dispatch(Command::Home(Box::new(HomeCommand::Attach(match store {
        Some(store) => {
            let icon_host = Arc::downgrade(&host);
            let destination_host = Arc::downgrade(&host);
            HomeMapsAttachment::with_cache(
                Arc::new(HostPort(host)),
                move |map, origin, rgba| {
                    if let Some(host) = icon_host.upgrade() {
                        host.held_icon(map, origin, rgba);
                    }
                },
                &store,
                move |search, id| {
                    let host = destination_host.upgrade()?;
                    let maps = host.maps();
                    let live = maps.values().find(|map| map.search == search)?;
                    let dest = live.folded.destination_list().iter().find(|d| d.id == id)?;
                    let url = live
                        .targets
                        .get(0, &MapTarget::Destination { id: id.to_owned() })?;
                    Some((url, dest.title.clone(), dest.host.clone(), dest.rank))
                },
            )
        }
        None => HomeMapsAttachment::new(Arc::new(HostPort(host))),
    }))))
}

pub(crate) struct HomeHost(Arc<Host>);

pub(crate) enum LinkPicture {
    Ready(Arc<[u8]>),
    Missing,
    Retry,
}

#[cfg(feature = "work-product")]
#[derive(Default)]
pub(crate) struct LinkDescription {
    pub(crate) title: Option<String>,
    pub(crate) has_picture: bool,
}

impl HomeHost {
    pub(crate) async fn control_results(
        &self,
        map: MapId,
        search: SearchId,
        owner: zephium_app::ImportDestination,
        engine: zephium_core::search::SearchEngine,
        query: String,
    ) -> Option<Vec<serde_json::Value>> {
        use zephium_map::{read_query, read_results, ResultsRead, Wall};
        use zephium_map_driver::ResultsSource;
        let url = engine.search(&query)?;
        let words = read_query(&query).ok()?;
        let source = ShellResults {
            map,
            desk: Some((search, owner)),
            dispatch: self.0.dispatch.clone(),
            engine,
            query,
            budgets: Default::default(),
            stats: Default::default(),
        };
        let read = async move {
            let page = source.load(url).await.ok()?;
            tokio::task::spawn_blocking(move || {
                let doc = zephium_map_driver::parse_results_page(&page).ok()?;
                match read_results(engine, None, &words, &doc) {
                    ResultsRead::Wall {
                        wall: Wall::NoResults,
                    } => Some(Vec::new()),
                    ResultsRead::Wall { .. } => None,
                    ResultsRead::FirstLayer { layer } => Some(
                        layer
                            .organic
                            .into_iter()
                            .take(10)
                            .map(|row| {
                                serde_json::json!({
                                    "url": row.url.as_str(),
                                    "host": row.url.host_str().unwrap_or_default(),
                                    "title": row.title,
                                    "snippet": row.snippet.unwrap_or_default(),
                                })
                            })
                            .collect(),
                    ),
                }
            })
            .await
            .ok()?
        };
        tokio::time::timeout(Duration::from_secs(15), read)
            .await
            .ok()?
    }

    #[cfg(all(test, feature = "work-product"))]
    pub(crate) fn for_preview_test() -> Self {
        Self(Host::logged(
            Arc::new(|_| false),
            Arc::new(|_, _| {}),
            tokio::runtime::Handle::current(),
            None,
            Arc::new(|_| {}),
        ))
    }

    pub(crate) async fn link_picture(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        id: u64,
    ) -> LinkPicture {
        self.0
            .link_pictures
            .read(&self.0, (profile, desk), id)
            .await
    }

    #[cfg(feature = "work-product")]
    pub(crate) async fn link_description(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        url: &str,
    ) -> LinkDescription {
        self.0
            .link_pictures
            .describe(&self.0, (profile, desk), url)
            .await
    }

    #[cfg(feature = "work-product")]
    pub(crate) fn link_picture_url(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        url: &str,
    ) -> Option<String> {
        self.0.link_pictures.name((profile, desk), url)
    }
}

pub(crate) fn emit_home_changed(app: &tauri::AppHandle, profile: String, space: String) {
    emit_to_privileged(
        app,
        MAIN_LABEL,
        EVENT_HOME_CHANGED,
        &HomeChangedV1 { profile, space },
    );
}

pub(crate) fn emit_home_show(app: &tauri::AppHandle, mut show: HomeShowV1) {
    if show.slot.is_some_and(|slot| slot >= SLOTS)
        || show.entry.as_deref().is_some_and(|entry| !row_entry(entry))
    {
        show.slot = None;
        show.entry = None;
    }
    emit_to_privileged(app, MAIN_LABEL, EVENT_HOME_SHOW, &show);
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_snapshot(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    open: Option<Vec<String>>,
) -> Option<HomeSnapshotV1> {
    if !authorize(&caller, HOME_POLICY, "home_snapshot") || shutdown_started(&app) {
        return None;
    }
    let host = app.try_state::<HomeHost>()?.0.clone();
    let records = home_records(&app).await?;
    Some(snapshot(&host, records, &open_maps(open.as_deref())))
}

/// The searches a frame draws open, the first few it names that are searches at all.
pub(crate) fn open_maps(open: Option<&[String]>) -> std::collections::BTreeSet<SearchId> {
    open.unwrap_or_default()
        .iter()
        .filter_map(|id| search_id(id))
        .take(MAX_OPEN_MAPS)
        .collect()
}

async fn home_records(app: &tauri::AppHandle) -> Option<HomeRecords> {
    let shell = app.state::<Handle>().inner().clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::Home(Box::new(HomeCommand::Records {
        done: Reply::new(move |records| {
            let _ = send.send(records);
        }),
    }))) {
        return None;
    }
    tokio::time::timeout(RECORDS_TIMEOUT, receive)
        .await
        .ok()?
        .ok()?
}

/// One search's map for the focused profile and space: whole to draw it
/// open, or light once it folds. None when the search is not Home's or has
/// no map any more; `map` must name the map the frame holds.
#[tauri::command]
#[specta::specta]
pub(crate) async fn home_map(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    map: String,
    light: bool,
) -> Option<HomeMapV1> {
    if !authorize(&caller, HOME_POLICY, "home_map") || shutdown_started(&app) {
        return None;
    }
    let search = search_id(&search)?;
    let host = app.try_state::<HomeHost>()?.0.clone();
    let records = home_records(&app).await?;
    let held = records.searches.iter().find(|one| one.id == search)?.map?;
    if held.to_string() != map {
        return None;
    }
    {
        let maps = host.maps();
        let live = maps.get(&held)?;
        if live.profile != records.profile || live.search != search {
            return None;
        }
    }
    host.view(held, light)
}

pub(crate) struct BoundedDeskIntent {
    decoded: Result<zephium_ipc::desk::DeskIntentV1, zephium_core::work::WorkError>,
    canvas_write: bool,
}

impl specta::function::FunctionArg for BoundedDeskIntent {
    fn to_datatype(types: &mut specta::Types) -> Option<specta::datatype::DataType> {
        <zephium_ipc::desk::DeskIntentV1 as specta::function::FunctionArg>::to_datatype(types)
    }
}

impl<'de, R: tauri::Runtime> tauri::ipc::CommandArg<'de, R> for BoundedDeskIntent {
    fn from_command(
        command: tauri::ipc::CommandItem<'de, R>,
    ) -> Result<Self, tauri::ipc::InvokeError> {
        let value = match command.message.payload() {
            tauri::ipc::InvokeBody::Json(payload) => payload.get(command.key),
            tauri::ipc::InvokeBody::Raw(_) => None,
        };
        let canvas_write = matches!(
            value
                .and_then(|value| value.get("kind"))
                .and_then(serde_json::Value::as_str),
            Some("place" | "tidy" | "add" | "remove")
        );
        Ok(Self {
            decoded: decode_desk_intent(value),
            canvas_write,
        })
    }
}

fn decode_desk_intent(
    value: Option<&serde_json::Value>,
) -> Result<zephium_ipc::desk::DeskIntentV1, zephium_core::work::WorkError> {
    use serde::Deserialize;
    use zephium_core::work::{
        desk::MAX_DESK_FIND_QUERY_BYTES, environment::MAX_ENVIRONMENT_TITLE_BYTES, WorkError,
    };
    const MAX_KIND_BYTES: usize = "confirm_delete".len();
    const ID_BYTES: usize = 26;
    const MAX_KEY_BYTES: usize = 20;
    const MAX_REVISION_BYTES: usize = 19;
    let value = value.ok_or(WorkError::Invalid)?;
    let fields = value.as_object().ok_or(WorkError::Invalid)?;
    let kind = fields
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or(WorkError::Invalid)?;
    if !matches!(kind, "keep_destination" | "thread_move_moment") && kind.len() > MAX_KIND_BYTES {
        return Err(WorkError::Capacity);
    }
    for (name, field) in fields {
        let limit = match name.as_str() {
            "kind" => continue,
            "id" | "search" if kind == "keep_destination" => {
                let raw = field.as_str().ok_or(WorkError::Invalid)?;
                if !entry_id(raw) || (name == "search" && search_id(raw).is_none()) {
                    return Err(WorkError::Invalid);
                }
                continue;
            }
            "pinned" if kind == "page_pin" && field.is_boolean() => continue,
            "moment" | "after"
                if (name == "moment" || kind == "desk_threads")
                    && field
                        .as_str()
                        .is_some_and(zephium_core::work::threads::valid_moment) =>
            {
                continue
            }
            "thread" if kind == "thread_move_moment" => ID_BYTES,
            "limit" if field.is_u64() => continue,
            "changes" if kind == "place" => {
                validate_desk_batch(field, true)?;
                continue;
            }
            "things" if kind == "tidy" => {
                validate_desk_batch(field, false)?;
                continue;
            }
            "at" if kind == "add" => {
                if !field.is_null() {
                    let point = field
                        .as_object()
                        .filter(|point| point.len() == 2)
                        .ok_or(WorkError::Invalid)?;
                    validate_desk_point(point)?;
                }
                continue;
            }
            "after" if field.is_null() => continue,
            "title" => MAX_ENVIRONMENT_TITLE_BYTES,
            "query" => MAX_DESK_FIND_QUERY_BYTES,
            "key" => MAX_KEY_BYTES,
            "after" if kind == "held_list" => MAX_KEY_BYTES,
            "id" | "after" | "desk" | "page" | "space" | "command" | "resource" | "element" => {
                ID_BYTES
            }
            "revision" | "confirmation" | "expected" => MAX_REVISION_BYTES,
            "resource_kind" if kind == "add" => "checklist".len(),
            _ => return Err(WorkError::Invalid),
        };
        let raw = field.as_str().ok_or(WorkError::Invalid)?;
        if raw.len() > limit {
            return Err(WorkError::Capacity);
        }
        match name.as_str() {
            "key" | "after"
                if (name == "key" || kind == "held_list")
                    && raw
                        .parse::<i64>()
                        .ok()
                        .is_none_or(|key| key.to_string() != raw) =>
            {
                return Err(WorkError::Invalid);
            }
            "resource"
                if zephium_core::ids::ResourceId::parse(raw)
                    .is_none_or(|id| id.to_string() != raw) =>
            {
                return Err(WorkError::Invalid);
            }
            "space"
                if zephium_core::ids::SpaceId::parse(raw)
                    .is_none_or(|id| id.to_string() != raw) =>
            {
                return Err(WorkError::Invalid);
            }
            _ => {}
        }
    }
    use zephium_core::work::{
        desk::{validate_desk_find, validate_held_desk_limit},
        environment::{normalize_environment_title, validate_environment_list_limit},
    };
    use zephium_ipc::desk::DeskIntentV1 as Intent;

    let mut intent = Intent::deserialize(value).map_err(|_| WorkError::Invalid)?;
    match &mut intent {
        Intent::List { limit, .. } => validate_environment_list_limit(*limit)?,
        Intent::DeskThreads { after, limit, .. }
            if !zephium_core::work::threads::valid_thread_page(after.as_deref(), *limit) =>
        {
            return Err(WorkError::Invalid);
        }
        Intent::HeldList { limit, .. } => validate_held_desk_limit(*limit)?,
        Intent::Find { query, limit } => validate_desk_find(query, *limit)?,
        Intent::Create { title } | Intent::Rename { title, .. }
            if normalize_environment_title(title)?.is_empty() =>
        {
            title.clear();
        }
        _ => {}
    }
    Ok(intent)
}

fn validate_desk_batch(
    value: &serde_json::Value,
    place: bool,
) -> Result<(), zephium_core::work::WorkError> {
    use zephium_core::work::{desk::validate_desk_placement_count, WorkError};
    const ULID_BYTES: usize = 26;
    const SEARCH_ID_BYTES: usize = 16;
    let entries = value.as_array().ok_or(WorkError::Invalid)?;
    validate_desk_placement_count(entries.len())?;
    for entry in entries {
        let thing = if place {
            let fields = entry
                .as_object()
                .filter(|fields| fields.len() == 3)
                .ok_or(WorkError::Invalid)?;
            validate_desk_point(fields)?;
            fields.get("thing").ok_or(WorkError::Invalid)?
        } else {
            entry
        };
        let fields = thing
            .as_object()
            .filter(|fields| fields.len() == 1)
            .ok_or(WorkError::Invalid)?;
        for (name, id) in fields {
            let limit = match name.as_str() {
                "search" => SEARCH_ID_BYTES,
                "request" | "page" | "element" | "session" => ULID_BYTES,
                _ => return Err(WorkError::Invalid),
            };
            let raw = id.as_str().ok_or(WorkError::Invalid)?;
            if name == "session"
                && raw.len() <= limit
                && zephium_core::work::WorkAreaId::parse(raw).is_none()
            {
                return Err(WorkError::Invalid);
            }
            if raw.len() > limit {
                return Err(WorkError::Capacity);
            }
        }
    }
    Ok(())
}

fn validate_desk_point(
    fields: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), zephium_core::work::WorkError> {
    use zephium_core::work::{environment::valid_work_coordinates, WorkError};
    let coordinate = |name| {
        fields
            .get(name)
            .and_then(serde_json::Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .ok_or(WorkError::Invalid)
    };
    if !valid_work_coordinates(coordinate("x")?, coordinate("y")?) {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn desk_call(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    intent: BoundedDeskIntent,
) -> zephium_ipc::desk::DeskResponseV1 {
    use zephium_ipc::{desk::DeskResponseV1, work::WorkFailureV1};
    if !authorize(&caller, HOME_POLICY, "desk_call") {
        return DeskResponseV1::Error {
            error: WorkFailureV1::Unavailable,
        };
    }
    let mut response = dispatch_desk_call(&app, intent.decoded).await;
    if let DeskResponseV1::Threads { view } = &mut response {
        for page in view
            .threads
            .iter_mut()
            .flat_map(|t| &mut t.moments)
            .flat_map(|m| &mut m.pages)
        {
            page.frame_ref = page
                .frame_ref
                .take()
                .and_then(|name| zephium_core::work::desk::DeskPictureName::parse(&name))
                .map(|name| {
                    super::media::desk_picture_url(
                        view.profile,
                        view.desk,
                        &name,
                        page.frame_revision,
                    )
                });
        }
    }
    if let (true, DeskResponseV1::Error { error }) = (intent.canvas_write, &response) {
        write_diagnostic(format_args!("desk: canvas write refused: {error:?}"));
    }
    response
}

async fn dispatch_desk_call(
    app: &tauri::AppHandle,
    intent: Result<zephium_ipc::desk::DeskIntentV1, zephium_core::work::WorkError>,
) -> zephium_ipc::desk::DeskResponseV1 {
    use zephium_ipc::{desk::DeskResponseV1, work::WorkFailureV1};
    let unavailable = || DeskResponseV1::Error {
        error: WorkFailureV1::Unavailable,
    };
    if shutdown_started(app) {
        return unavailable();
    }
    let intent = match intent {
        Ok(intent) => intent,
        Err(error) => {
            return DeskResponseV1::Error {
                error: error.into(),
            }
        }
    };
    let Some(shell) = app.try_state::<Handle>() else {
        return unavailable();
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::Home(Box::new(HomeCommand::Desk {
        intent: Box::new(intent),
        done: Reply::new(move |reply| {
            let _ = send.send(reply);
        }),
    }))) {
        return unavailable();
    }
    tokio::time::timeout(RECORDS_TIMEOUT, receive)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(DeskResponseV1::Error {
            error: WorkFailureV1::OutcomeUnknown,
        })
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_open_target(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
    slot: u8,
    target: MapTarget,
) -> zephium_ipc::OperationAdmission {
    open_target(&caller, &app, &shell, &search, slot, target, false)
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_open_target_behind(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
    slot: u8,
    target: MapTarget,
) -> zephium_ipc::OperationAdmission {
    open_target(&caller, &app, &shell, &search, slot, target, true)
}

fn open_target(
    caller: &WebviewWindow,
    app: &tauri::AppHandle,
    shell: &Handle,
    search: &str,
    slot: u8,
    target: MapTarget,
    background: bool,
) -> zephium_ipc::OperationAdmission {
    if !authorize(caller, HOME_POLICY, "home_open_target") {
        return rejected_operation();
    }
    let (Some(search), Some(host)) = (
        target_request(search, slot, &target),
        app.try_state::<HomeHost>(),
    ) else {
        return rejected_operation();
    };
    let url = host.0.target(search, slot, &target);
    dispatch_operation(
        app,
        shell,
        Command::Home(Box::new(HomeCommand::OpenPage {
            background,
            search,
            slot,
            entry: entry_of(&target),
            url,
        })),
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn home_keep_destination(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    id: String,
) -> zephium_ipc::desk::DeskResponseV1 {
    use zephium_core::work::WorkError;
    if !authorize(&caller, HOME_POLICY, "home_keep_destination") {
        return zephium_ipc::desk::DeskResponseV1::Error {
            error: WorkError::Unavailable.into(),
        };
    }
    let intent = (search_id(&search).is_some() && entry_id(&id))
        .then_some(zephium_ipc::desk::DeskIntentV1::KeepDestination { search, id })
        .ok_or(WorkError::Invalid);
    dispatch_desk_call(&app, intent).await
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_open_inside(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    search: String,
    slot: u8,
    entry: String,
) -> HomeInsideAdmissionV1 {
    if !authorize(&caller, HOME_POLICY, "home_open_inside") {
        return HomeInsideAdmissionV1::refused(HomeInsideRefusalV1::SearchUnknown);
    }
    let search = match inside_request(&search, slot, &entry) {
        Ok(search) => search,
        Err(refusal) => return HomeInsideAdmissionV1::refused(refusal),
    };
    let Some(host) = app.try_state::<HomeHost>() else {
        return HomeInsideAdmissionV1::refused(HomeInsideRefusalV1::MapGone);
    };
    match host.0.open_inside(search, slot, &entry) {
        Ok(()) => HomeInsideAdmissionV1 {
            accepted: true,
            refusal: None,
        },
        Err(refusal) => HomeInsideAdmissionV1::refused(refusal),
    }
}

fn home_intent(
    caller: &WebviewWindow,
    app: &tauri::AppHandle,
    shell: &Handle,
    name: &str,
    search: &str,
    intent: impl FnOnce(SearchId) -> HomeCommand,
) -> zephium_ipc::OperationAdmission {
    if !authorize(caller, HOME_POLICY, name) {
        return rejected_operation();
    }
    let Some(search) = search_id(search) else {
        return rejected_operation();
    };
    dispatch_operation(app, shell, Command::Home(Box::new(intent(search))))
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_open_results(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
) -> zephium_ipc::OperationAdmission {
    home_intent(
        &caller,
        &app,
        &shell,
        "home_open_results",
        &search,
        |search| HomeCommand::OpenResults { search },
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_retry_results(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
) -> zephium_ipc::OperationAdmission {
    home_intent(
        &caller,
        &app,
        &shell,
        "home_retry_results",
        &search,
        |search| HomeCommand::RetryResults { search },
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_focus_search(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
) -> zephium_ipc::OperationAdmission {
    home_intent(
        &caller,
        &app,
        &shell,
        "home_focus_search",
        &search,
        |search| HomeCommand::FocusSearch { search },
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) fn home_forget_search(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    shell: State<'_, Handle>,
    search: String,
) -> zephium_ipc::OperationAdmission {
    home_intent(
        &caller,
        &app,
        &shell,
        "home_forget_search",
        &search,
        |search| HomeCommand::ForgetSearch { search },
    )
}

impl From<MapOpenRefusal> for HomeInsideRefusalV1 {
    fn from(refusal: MapOpenRefusal) -> Self {
        match refusal {
            MapOpenRefusal::NoPlace => Self::NoPlace,
            MapOpenRefusal::UnknownEntry => Self::UnknownEntry,
            MapOpenRefusal::NotOpenable => Self::NotOpenable,
            MapOpenRefusal::TooManyWaiting => Self::TooManyWaiting,
            MapOpenRefusal::Cancelled => Self::MapGone,
        }
    }
}
