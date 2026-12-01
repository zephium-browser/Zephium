//! Hosts Home's maps: one driver for each search whose words read as a map,
//! its changes folded beside the search for the next snapshot and streamed to
//! the main window. The results page each map reads comes from the shell,
//! which loads it in a background tab; the pages a map offers are resolved
//! here once and never reach the frame as addresses.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zephium_app::home::{
    HomeCommand, HomeMaps, HomeMapsAttachment, HomeMark, HomeRecords, MapKind, MapRefusal,
    MapRestore, MapStart, PictureKey, PictureRef, Reply,
};
use zephium_core::home::{MapId, SearchId, SearchKind};
use zephium_core::ids::{ProfileId, WindowId};
use zephium_core::work::{desk::DeskPictureNode, WorkEnvironmentId};
use zephium_map::query::Confidence;
use zephium_map::QueryKind;
use zephium_map_driver::wire::{self, MapChange, MapOpenRefusal, MapStartRefusal, MapTarget};
use zephium_map_driver::{Driver, Io, MapRequest, MemoryMemo, PublicIo, SystemClock};

use super::*;

mod dto;
mod durable;
mod link_pictures;
mod media;
mod results;
#[cfg(test)]
mod tests;

pub(crate) use dto::*;
use media::{Ledger, Log, MapMedia, SearchLine, SlotClass};
use results::ShellResults;

/// Maps a window keeps running at once; a further search loads its results
/// page as before.
pub(crate) const MAX_LIVE_MAPS_PER_WINDOW: usize = 4;
/// Longest a snapshot waits for the shell's records.
pub(crate) const RECORDS_TIMEOUT: Duration = Duration::from_secs(4);
const SLOTS: u8 = 2;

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
    end: Option<MapChange>,
}

impl Folded {
    /// Keeps `change` when it is newer than everything folded so far.
    pub(crate) fn fold(&mut self, change: &MapChange) -> bool {
        let seq = change.seq();
        if self.seq.is_some_and(|held| seq <= held) {
            return false;
        }
        self.seq = Some(seq);
        match change {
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
            .chain(self.end.iter())
            .cloned()
            .collect();
        changes.sort_by_key(MapChange::seq);
        changes
    }

    pub(crate) fn seq(&self) -> Option<u32> {
        self.seq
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
        self.0
            .retain(|(held, target, _)| *held != slot || matches!(target, MapTarget::Also { .. }));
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
        MapTarget::Entry { id } => id.clone(),
        MapTarget::Site => "site".into(),
        MapTarget::Social { network } => serde_json::to_value(network)
            .ok()
            .and_then(|value| value.as_str().map(|name| format!("social-{name}")))
            .unwrap_or_else(|| "social".into()),
        MapTarget::Also { index } => format!("also-{index}"),
    }
}

struct LiveMap {
    search: SearchId,
    window: WindowId,
    profile: ProfileId,
    driver: Option<Driver>,
    private: bool,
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
    /// Icon and picture reads in flight across every map.
    reads: Arc<tokio::sync::Semaphore>,
    log: Log,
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
            reads: Arc::new(tokio::sync::Semaphore::new(media::MAX_MEDIA_READS)),
            log,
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

    fn fold(self: &Arc<Self>, map: MapId, change: MapChange) {
        let (event, job, ended, body) = {
            let mut maps = self.maps();
            let Some(live) = maps.get_mut(&map) else {
                return;
            };
            if !live.folded.fold(&change) && !matches!(change, MapChange::Opened { .. }) {
                return;
            }
            let mut job = None;
            if let Some(driver) = &live.driver {
                live.targets
                    .resolve(&change, |slot, target| driver.target(slot, target));
                if let Some(media) = &live.media {
                    job = media::plan(media, driver, &change, &live.ledger)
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
                first_layer: matches!(event.change, MapChange::FirstLayer { .. }),
            })));
        }
        (self.emit)(EVENT_HOME_MAP_CHANGED, &event);
        if let Some((media, ledger, job)) = job {
            media::spawn(self, map, media, ledger, job);
        }
        if let Some((ledger, line)) = ended {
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

    /// The map view beside a search for a snapshot.
    pub(crate) fn view(&self, map: MapId) -> Option<HomeMapV1> {
        let maps = self.maps();
        let live = maps.get(&map)?;
        Some(HomeMapV1 {
            id: map.to_string(),
            seq: live.folded.seq(),
            live: live.driver.is_some(),
            changes: live.folded.changes(),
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

/// Which searches stay on Home as a map: a place read at high confidence,
/// and every comparison.
pub(crate) fn map_kind(query: &str) -> Result<MapKind, MapRefusal> {
    let read = zephium_map::read_query(query).map_err(|_| MapRefusal::NotAMap)?;
    match read.kind() {
        QueryKind::Place { .. } if read.confidence() == Confidence::High => Ok(MapKind::Place),
        QueryKind::Compare { .. } => Ok(MapKind::Compare),
        _ => Err(MapRefusal::NotAMap),
    }
}

/// The shell's port onto the host.
pub(crate) struct HostPort(pub(crate) Arc<Host>);

impl HomeMaps for HostPort {
    fn start(&self, start: MapStart) -> Result<MapKind, MapRefusal> {
        let kind = map_kind(&start.query)?;
        let Some(reader) = &self.0.reader else {
            return Err(MapRefusal::Unavailable);
        };
        let mut maps = self.0.maps();
        if !Host::make_room(&mut maps, start.window) {
            return Err(MapRefusal::Busy);
        }
        let ledger = Arc::new(Ledger::default());
        let public = Arc::new(PublicIo::new(reader));
        let io = Io {
            results: Arc::new(ShellResults {
                desk: None,
                dispatch: self.0.dispatch.clone(),
                map: start.map,
                engine: start.engine,
                query: start.query.clone(),
                budgets: results::Budgets::default(),
                stats: ledger.reads.clone(),
            }),
            fetch: public.clone(),
            memo: self.0.memo(start.profile),
            clock: Arc::new(SystemClock::new()),
        };
        let request = map_request(&start);
        let (driver, changes) =
            Driver::start(request, io, &self.0.runtime).map_err(|refusal| match refusal {
                MapStartRefusal::NotAMap => MapRefusal::NotAMap,
                MapStartRefusal::UnsupportedEngine | MapStartRefusal::Invalid => {
                    MapRefusal::Unavailable
                }
            })?;
        maps.insert(
            start.map,
            LiveMap {
                search: start.search,
                window: start.window,
                profile: start.profile,
                driver: Some(driver),
                private: start.private,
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
        Ok(kind)
    }

    fn restore(&self, start: MapRestore<'_>) -> bool {
        let Some((mut folded, targets)) = durable::decode(start.body) else {
            return false;
        };
        if !folded.ended() {
            let Some(seq) = folded.seq().and_then(|seq| seq.checked_add(1)) else {
                return false;
            };
            folded.fold(&quiet_map_end(seq));
        }
        self.0.maps().insert(
            start.map,
            LiveMap {
                search: start.search,
                window: start.window,
                profile: start.profile,
                driver: None,
                private: false,
                folded,
                targets,
                ledger: Arc::new(Ledger::default()),
                media: None,
            },
        );
        true
    }

    fn holds(&self, map: MapId) -> bool {
        self.0
            .maps()
            .get(&map)
            .is_some_and(|live| live.driver.is_some())
    }

    fn forget(&self, map: MapId) {
        self.0.maps().remove(&map);
    }

    fn forget_profile(&self, profile: ProfileId) {
        self.0.link_pictures.forget_profile(profile);
        self.0.maps().retain(|_, map| map.profile != profile);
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
pub(crate) fn snapshot(host: &Host, records: HomeRecords) -> HomeSnapshotV1 {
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
    let page_picture =
        |page: &zephium_core::work::desk::DeskPage| match (page.search, &page.row, page.parent) {
            (Some(search), None, None) => desk_picture(&DeskPictureNode::Results { search }),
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
                        HomeMarkV1 {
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
            let map = search.map.and_then(|map| host.view(map)).or_else(|| {
                (failed && matches!(search.kind, SearchKind::Place | SearchKind::Compare)).then(
                    || HomeMapV1 {
                        id: search.id.to_string(),
                        seq: Some(1),
                        live: false,
                        changes: vec![quiet_map_end(1)],
                    },
                )
            });
            HomeSearchV1 {
                id: search.id.to_string(),
                text: wire::text(&search.text),
                at_ms: search.at_ms,
                kind: match search.kind {
                    SearchKind::Place => HomeSearchKindV1::Place,
                    SearchKind::Compare => HomeSearchKindV1::Compare,
                    SearchKind::Other => HomeSearchKindV1::Other,
                    SearchKind::Address => HomeSearchKindV1::Address,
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
                results_picture: desk_picture(&DeskPictureNode::Results { search: search.id })
                    .or_else(|| picture(marks.results)),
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

fn search_id(raw: &str) -> Option<SearchId> {
    (raw.len() == zephium_core::home::ID_HEX_BYTES)
        .then(|| SearchId::parse(raw))
        .flatten()
}

fn entry_id(raw: &str) -> bool {
    raw.len() == wire::ID_BYTES && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The search `homeOpenTarget` names, when the request is well formed.
pub(crate) fn target_request(search: &str, slot: u8, target: &MapTarget) -> Option<SearchId> {
    let entry_ok = match target {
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
    let reader = Some(zephium_public_fetch::PublicReader::new(
        zephium_public_fetch::ReaderLimits::default(),
        routes,
    ));
    let dispatch_shell = shell.clone();
    let emit_app = app.clone();
    let host = Host::new(
        Arc::new(move |command| dispatch_shell.dispatch(command)),
        Arc::new(move |event, payload| emit_to_privileged(&emit_app, MAIN_LABEL, event, payload)),
        tauri::async_runtime::handle().inner().clone(),
        reader,
    );
    if !app.manage(HomeHost(host.clone())) {
        return false;
    }
    shell.dispatch(Command::Home(Box::new(HomeCommand::Attach(
        HomeMapsAttachment(Arc::new(HostPort(host))),
    ))))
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
) -> Option<HomeSnapshotV1> {
    if !authorize(&caller, HOME_POLICY, "home_snapshot") || shutdown_started(&app) {
        return None;
    }
    let host = app.try_state::<HomeHost>()?.0.clone();
    let shell = app.state::<Handle>().inner().clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::Home(Box::new(HomeCommand::Records {
        done: Reply::new(move |records| {
            let _ = send.send(records);
        }),
    }))) {
        return None;
    }
    let records = tokio::time::timeout(RECORDS_TIMEOUT, receive)
        .await
        .ok()?
        .ok()??;
    Some(snapshot(&host, records))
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
    if kind.len() > MAX_KIND_BYTES {
        return Err(WorkError::Capacity);
    }
    for (name, field) in fields {
        let limit = match name.as_str() {
            "kind" => continue,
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
                "request" | "page" | "element" => ULID_BYTES,
                _ => return Err(WorkError::Invalid),
            };
            if id.as_str().ok_or(WorkError::Invalid)?.len() > limit {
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
    let response = dispatch_desk_call(&app, intent.decoded).await;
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
    if !authorize(&caller, HOME_POLICY, "home_open_target") {
        return rejected_operation();
    }
    let (Some(search), Some(host)) = (
        target_request(&search, slot, &target),
        app.try_state::<HomeHost>(),
    ) else {
        return rejected_operation();
    };
    let url = host.0.target(search, slot, &target);
    dispatch_operation(
        &app,
        &shell,
        Command::Home(Box::new(HomeCommand::OpenPage {
            search,
            slot,
            entry: entry_of(&target),
            url,
        })),
    )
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
