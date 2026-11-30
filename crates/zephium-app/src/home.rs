//! What the shell and the host of Home's maps say to each other. The shell
//! keeps the searches and the tabs opened from them; the host keeps each live
//! map and reads results pages only through the shell.

use std::fmt;
use std::sync::{Arc, Mutex};

use zephium_core::home::{HomeNode, MapId, Search, SearchId};
use zephium_core::ids::{ProfileId, SpaceId, WindowId};
use zephium_core::ports::engine::PageHtml;
use zephium_core::search::SearchEngine;

/// The map drawn for a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    Destinations,
    Place,
    Compare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapRefusal {
    /// The words are not a map, or not surely one: they search as before.
    NotAMap,
    /// The window holds as many live maps as it may.
    Busy,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapStart {
    pub custom_template: String,
    pub map: MapId,
    pub search: SearchId,
    pub window: WindowId,
    pub profile: ProfileId,
    pub private: bool,
    pub engine: SearchEngine,
    pub query: String,
}

pub struct MapRestore<'a> {
    pub map: MapId,
    pub search: SearchId,
    pub window: WindowId,
    pub profile: ProfileId,
    pub body: &'a zephium_core::work::desk::DeskSearchBody,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResultsState {
    Reading,
    NeedsPerson,
    Failed,
    Finished,
}

/// Hosts the maps. Calls come from the shell's thread and never wait on it.
pub trait HomeMaps: Send + Sync {
    fn start(&self, start: MapStart) -> Result<MapKind, MapRefusal>;
    /// The host still holds the map's driver, running or finished.
    fn holds(&self, map: MapId) -> bool;
    fn results_state(&self, _map: MapId) -> ResultsState {
        ResultsState::Reading
    }
    fn restore(&self, _start: MapRestore<'_>) -> bool {
        false
    }
    fn forget(&self, map: MapId);
    /// Drops everything the host remembers for a profile.
    fn forget_profile(&self, profile: ProfileId);
}

type ResolveDestination =
    dyn Fn(SearchId, &str) -> Option<(url::Url, String, String, u8)> + Send + Sync;
type HeldIcon = dyn Fn(MapId, &str, &[u8]) + Send + Sync;
pub(crate) struct MapServices {
    pub(crate) held_icon: Box<HeldIcon>,
    pub(crate) store: std::sync::Weak<zephium_store::SqliteStore>,
    pub(crate) destination: Box<ResolveDestination>,
}
#[derive(Clone)]
pub struct HomeMapsAttachment {
    pub(crate) maps: Arc<dyn HomeMaps>,
    pub(crate) services: Option<Arc<MapServices>>,
}

impl HomeMapsAttachment {
    pub fn new(maps: Arc<dyn HomeMaps>) -> Self {
        Self {
            maps,
            services: None,
        }
    }
    pub fn with_cache(
        maps: Arc<dyn HomeMaps>,
        held_icon: impl Fn(MapId, &str, &[u8]) + Send + Sync + 'static,
        cache: &Arc<zephium_store::SqliteStore>,
        destination: impl Fn(SearchId, &str) -> Option<(url::Url, String, String, u8)>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            maps,
            services: Some(Arc::new(MapServices {
                held_icon: Box::new(held_icon),
                store: Arc::downgrade(cache),
                destination: Box::new(destination),
            })),
        }
    }
}

impl fmt::Debug for HomeMapsAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HomeMapsAttachment")
    }
}

/// The results page the shell read for a map.
#[derive(Clone, PartialEq, Eq)]
pub struct ResultsDocument {
    pub url: url::Url,
    pub html: PageHtml,
    pub truncated: bool,
}

impl fmt::Debug for ResultsDocument {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResultsDocument")
            .field("html", &self.html)
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsRefusal {
    /// No search on Home has this map, or the address is not its results.
    Unknown,
    /// No tab could load the page, or it closed or failed before it read.
    Unavailable,
    /// The page left the engine's results, for a consent or sign-in page.
    Redirected,
    Challenge,
    Dispatch,
    Document(zephium_core::ports::engine::DocumentReadRefusal),
}

type Done<T> = Arc<Mutex<Option<Box<dyn FnOnce(T) + Send>>>>;

/// Answers once; dropping it unanswered answers nothing.
pub struct Reply<T>(Done<T>);
impl<T> Reply<T> {
    pub fn new(done: impl FnOnce(T) + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Some(Box::new(done)))))
    }
    pub fn finish(self, value: T) {
        let done = self
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(done) = done {
            done(value);
        }
    }
}
impl<T> Clone for Reply<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> fmt::Debug for Reply<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Reply")
    }
}

pub type ResultsReply = Reply<Result<ResultsDocument, ResultsRefusal>>;

/// The page open from a search, as Home lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomePage {
    pub tab: Option<zephium_core::ids::ItemId>,
    pub row: Option<zephium_core::home::PageRow>,
    pub open: bool,
    pub title: String,
    pub host: String,
    /// The picture its tab was last captured as.
    pub picture: Option<PictureRef>,
}

/// A held picture of a search's node, by the revision it was made at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureRef {
    pub node: HomeNode,
    pub revision: u64,
}

/// What Home draws for a node beside its words, once held: the icon of its
/// host and its picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeMark {
    pub icon: Option<zephium_ipc::IconRef>,
    pub picture: Option<PictureRef>,
}

/// The marks of one search's nodes: its results page, each place by slot
/// and each listed result by index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeMarks {
    pub results: Option<PictureRef>,
    pub places: Vec<HomeMark>,
    pub also: Vec<HomeMark>,
}

/// A picture a snapshot named, as the main frame asks for it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureKey {
    pub profile: ProfileId,
    pub search: SearchId,
    pub node: HomeNode,
    pub revision: u64,
}

/// The searches on Home of the focused profile and space, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeRecords {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub searches: Vec<Search>,
    /// Pages of each search, with titles read from the tabs still open.
    pub pages: Vec<Vec<HomePage>>,
    /// Marks of each search.
    pub marks: Vec<HomeMarks>,
    pub desk: Option<DeskProjection>,
    pub unsaved: Vec<SearchId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskProjection {
    pub profile: ProfileId,
    pub id: zephium_core::work::WorkEnvironmentId,
    pub summary: Option<zephium_core::work::environment::WorkEnvironmentSummary>,
    pub pages: Vec<zephium_core::work::desk::DeskPage>,
    pub pictures: Vec<zephium_core::work::desk::DeskPictureEntry>,
    pub failed: Vec<SearchId>,
    pub pictures_dropped: bool,
    pub held_pictures: u16,
    pub unreadable: u16,
}

#[derive(Default)]
pub struct MarkRequests {
    pub wanted: Vec<String>,
    pub held: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeskAgentScope {
    pub profile: ProfileId,
    pub space: SpaceId,
}

pub enum DeskAgentResult {
    Read {
        records: Box<zephium_core::work::desk::DeskAgentRecords>,
        pictures: Vec<zephium_core::work::desk::DeskPictureEntry>,
        pages: Vec<zephium_core::work::desk::DeskPage>,
        tabs: Vec<(
            zephium_core::work::WorkId,
            zephium_core::work::WorkStepId,
            zephium_core::ids::ItemId,
        )>,
        elsewhere: Vec<zephium_ipc::desk_agent::DeskAgentElsewhereV1>,
    },
    Start {
        work: zephium_core::work::WorkId,
        revision: zephium_core::work::WorkRevision,
        command: zephium_core::work::WorkCommandId,
        context: Option<zephium_core::work::desk::DeskAgentSelection>,
        replayed: bool,
        started: bool,
    },
    Artifact(Box<zephium_core::work::artifact::WorkArtifactDataV1>),
    Replay(zephium_core::work::desk::DeskAgentReceipt),
    Applied,
}

pub type DeskAgentCheck = (
    DeskAgentScope,
    Option<zephium_core::work::desk::DeskAgentReceipt>,
);

#[derive(Clone)]
pub enum DeskCanvasNotes {
    Contents(Box<zephium_core::work::desk::DeskCanvas>),
    Add {
        command: zephium_core::work::WorkCommandId,
        resource: zephium_core::ids::ResourceId,
        at: Option<zephium_core::work::desk::DeskPoint>,
    },
}

/// Its `Debug` names the variant only: no address or words reach a log.
#[derive(Clone)]
pub enum HomeCommand {
    FrameReady {
        request: u64,
        bytes: Option<Vec<u8>>,
        scroll: Option<i32>,
    },
    MomentContact {
        profile: ProfileId,
        moment: String,
        contact: zephium_core::work::threads::MomentContact,
    },
    Attach(HomeMapsAttachment),
    Desk {
        intent: Box<zephium_ipc::desk::DeskIntentV1>,
        done: Reply<zephium_ipc::desk::DeskResponseV1>,
    },
    DeskNotes {
        window: WindowId,
        profile: ProfileId,
        space: SpaceId,
        desk: zephium_core::work::WorkEnvironmentId,
        pending: DeskCanvasNotes,
        titles: Result<zephium_core::notes::DeskNoteTitles, zephium_core::work::WorkError>,
        done: Reply<zephium_ipc::desk::DeskResponseV1>,
    },
    DeskCanvasChanged {
        profile: ProfileId,
        space: SpaceId,
    },
    DeskAgentScope {
        intent: Box<zephium_ipc::desk_agent::DeskAgentIntentV1>,
        done: Reply<Result<DeskAgentCheck, zephium_ipc::desk_agent::DeskAgentRefusalV1>>,
    },
    DeskAgent {
        scope: DeskAgentScope,
        intent: Box<zephium_ipc::desk_agent::DeskAgentIntentV1>,
        active: Vec<zephium_core::work::WorkId>,
        may_start: Result<(), zephium_ipc::desk_agent::DeskAgentRefusalV1>,
        done: Reply<Result<DeskAgentResult, zephium_ipc::desk_agent::DeskAgentRefusalV1>>,
    },
    DeskPictureScope {
        profile: ProfileId,
        desk: zephium_core::work::WorkEnvironmentId,
        done: Reply<bool>,
    },
    DeskPicture {
        profile: ProfileId,
        desk: zephium_core::work::WorkEnvironmentId,
        name: zephium_core::work::desk::DeskPictureName,
        done: Reply<Option<(zephium_core::work::desk::DeskPictureMime, Vec<u8>)>>,
    },
    DeliverFrame {
        profile: ProfileId,
        work: zephium_core::work::WorkId,
        bytes: Arc<Vec<u8>>,
        done: Reply<Option<Arc<Vec<u8>>>>,
    },
    Folded {
        map: MapId,
        first_layer: bool,
        body: zephium_core::work::desk::DeskSearchBody,
    },
    Records {
        done: Reply<Option<HomeRecords>>,
    },
    ReadDeskResults {
        reread: bool,
        search: SearchId,
        owner: crate::ImportDestination,
        map: MapId,
        url: url::Url,
        ready: Reply<()>,
        done: ResultsReply,
    },
    /// The map's driver asks for its results page.
    ReadResults {
        map: MapId,
        url: url::Url,
        ready: Reply<()>,
        done: ResultsReply,
    },
    /// The page read had no results drawn yet: read it again as it is now.
    ReadAgain {
        map: MapId,
        done: ResultsReply,
    },
    ResultsFinished {
        map: MapId,
    },
    /// The driver stopped waiting for the read.
    ReadAbandoned {
        map: MapId,
    },
    /// A page the map offers, at the address the host resolved for it;
    /// none when the map offers no page there.
    OpenPage {
        background: bool,
        search: SearchId,
        slot: u8,
        entry: String,
        url: Option<url::Url>,
    },
    RetryResults {
        search: SearchId,
    },
    OpenResults {
        search: SearchId,
    },
    FocusSearch {
        search: SearchId,
    },
    ForgetSearch {
        search: SearchId,
    },
    /// The origin of each place and result of a map; answered with those
    /// whose icon the profile does not hold, to fetch.
    Marks {
        map: MapId,
        icons: Vec<(HomeNode, String)>,
        done: Reply<MarkRequests>,
    },
    /// An icon fetched for a map's nodes, as the fixed raster.
    Icon {
        from_results_page: bool,
        map: MapId,
        origin: String,
        rgba: Vec<u8>,
    },
    /// A picture made for a node of a map's search.
    Picture {
        map: MapId,
        node: HomeNode,
        bytes: Vec<u8>,
    },
    ReadPicture {
        key: PictureKey,
        done: Reply<Option<Vec<u8>>>,
    },
}

impl fmt::Debug for HomeCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::FrameReady { .. } => "Home::FrameReady",
            Self::MomentContact { .. } => "Home::MomentContact",
            Self::Attach(_) => "Home::Attach",
            Self::Desk { .. } => "Home::Desk",
            Self::DeskNotes { .. } => "Home::DeskNotes",
            Self::DeskCanvasChanged { .. } => "Home::DeskCanvasChanged",
            Self::DeskAgentScope { .. } => "Home::DeskAgentScope",
            Self::DeskAgent { .. } => "Home::DeskAgent",
            Self::DeskPictureScope { .. } => "Home::DeskPictureScope",
            Self::DeskPicture { .. } => "Home::DeskPicture",
            Self::Folded { .. } => "Home::Folded",
            Self::DeliverFrame { .. } => "Home::DeliverFrame",
            Self::Records { .. } => "Home::Records",
            Self::ReadDeskResults { .. } => "Home::ReadDeskResults",
            Self::ReadResults { .. } => "Home::ReadResults",
            Self::ReadAgain { .. } => "Home::ReadAgain",
            Self::ResultsFinished { .. } => "Home::ResultsFinished",
            Self::ReadAbandoned { .. } => "Home::ReadAbandoned",
            Self::OpenPage { .. } => "Home::OpenPage",
            Self::RetryResults { .. } => "Home::RetryResults",
            Self::OpenResults { .. } => "Home::OpenResults",
            Self::FocusSearch { .. } => "Home::FocusSearch",
            Self::ForgetSearch { .. } => "Home::ForgetSearch",
            Self::Marks { .. } => "Home::Marks",
            Self::Icon { .. } => "Home::Icon",
            Self::Picture { .. } => "Home::Picture",
            Self::ReadPicture { .. } => "Home::ReadPicture",
        })
    }
}

impl HomeCommand {
    /// What a person asks for, admitted and settled as an operation.
    pub fn is_intent(&self) -> bool {
        matches!(
            self,
            Self::OpenPage { .. }
                | Self::OpenResults { .. }
                | Self::FocusSearch { .. }
                | Self::ForgetSearch { .. }
        )
    }
}
