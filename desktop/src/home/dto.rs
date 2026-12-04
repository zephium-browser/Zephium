use super::wire::MapChange;
use serde::{Deserialize, Serialize};
use tauri_specta::Event;
use zephium_core::search::SearchEngine;

/// The searches on Home of one profile and space, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeSnapshotV1 {
    pub(crate) profile: String,
    pub(crate) space: String,
    pub(crate) searches: Vec<HomeSearchV1>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) desk: Option<HomeDeskV1>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeDeskV1 {
    pub(crate) id: zephium_core::work::WorkEnvironmentId,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) summary: Option<zephium_core::work::environment::WorkEnvironmentSummary>,
    pub(crate) pages: Vec<HomeDeskPageV1>,
    pub(crate) pictures_dropped: bool,
    pub(crate) held: u16,
    pub(crate) unreadable: u16,
    pub(crate) assets: Vec<HomeDeskAssetV1>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeDeskAssetV1 {
    pub(crate) element: zephium_core::work::WorkElementId,
    pub(crate) picture: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeDeskPageV1 {
    pub(crate) id: zephium_core::work::DeskPageId,
    pub(crate) parent: Option<zephium_core::work::DeskPageId>,
    pub(crate) search: Option<String>,
    pub(crate) tab: Option<String>,
    pub(crate) closed: bool,
    pub(crate) slot: Option<u8>,
    pub(crate) entry: Option<String>,
    pub(crate) title: String,
    pub(crate) host: String,
    pub(crate) picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) preview: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HomeSearchKindV1 {
    Place,
    Compare,
    Other,
    Address,
    Spread,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeSearchV1 {
    pub(crate) id: String,
    pub(crate) text: String,
    #[specta(type = f64)]
    pub(crate) at_ms: u64,
    pub(crate) kind: HomeSearchKindV1,
    /// The engine the search was asked with, for its mark.
    pub(crate) engine: SearchEngine,
    /// A tab shows the search's results page.
    pub(crate) results_open: bool,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) failed: bool,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) unsaved: bool,
    pub(crate) map: Option<HomeMapV1>,
    pub(crate) pages: Vec<HomePageV1>,
    /// The results page as its tab was last captured.
    #[serde(default)]
    #[specta(optional)]
    pub(crate) results_picture: Option<String>,
    /// The marks of the map's places, by slot.
    #[serde(default)]
    #[specta(optional)]
    pub(crate) places: Option<Vec<HomeMarkV1>>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) destinations: Option<std::collections::BTreeMap<String, HomeMarkV1>>,
    /// The marks of the results the map lists, by index.
    #[serde(default)]
    #[specta(optional)]
    pub(crate) also: Option<Vec<HomeMarkV1>>,
}

/// What a node wears once it is held: its host's icon, as an open tab's
/// icon is named, and its picture's address on the preview scheme.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeMarkV1 {
    #[serde(default)]
    #[specta(optional)]
    pub(crate) icon: Option<zephium_ipc::IconRef>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) colour: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) card_picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) preview: Option<String>,
}

/// A map as folded so far: replaying `changes` in order gives what the
/// stream showed; a streamed change at or below `seq` is already in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeMapV1 {
    pub(crate) id: String,
    pub(crate) seq: Option<u32>,
    /// The map can still open a page inside itself.
    pub(crate) live: bool,
    pub(crate) changes: Vec<MapChange>,
    /// `changes` hold only what a folded map shows: its first destinations,
    /// their glances' headlines and its end. The whole map is asked for again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub(crate) light: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomePageV1 {
    /// The tab while it is open.
    pub(crate) tab: Option<String>,
    pub(crate) slot: Option<u8>,
    pub(crate) entry: Option<String>,
    pub(crate) open: bool,
    pub(crate) title: String,
    pub(crate) host: String,
    /// The page as its tab was last captured, kept after it closes.
    #[serde(default)]
    #[specta(optional)]
    pub(crate) picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub(crate) preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct HomeMapChangedV1 {
    pub(crate) map: String,
    pub(crate) search: String,
    pub(crate) change: MapChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct HomeChangedV1 {
    pub(crate) profile: String,
    pub(crate) space: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct HomeShowV1 {
    pub(crate) search: String,
    /// The row the closed page was opened from, as the snapshot's pages
    /// name it (`entry` is the entry id, `site`, `social-<network>` or
    /// `also-<index>`); null for anything not opened from a row.
    pub(crate) slot: Option<u8>,
    pub(crate) entry: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HomeInsideRefusalV1 {
    /// The search has no running map any more.
    MapGone,
    SearchUnknown,
    NoPlace,
    UnknownEntry,
    NotOpenable,
    TooManyWaiting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct HomeInsideAdmissionV1 {
    pub(crate) accepted: bool,
    pub(crate) refusal: Option<HomeInsideRefusalV1>,
}

impl HomeInsideAdmissionV1 {
    pub(crate) fn refused(refusal: HomeInsideRefusalV1) -> Self {
        Self {
            accepted: false,
            refusal: Some(refusal),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
#[tauri_specta(event_name = "zephium:home-map-reading")]
pub(crate) struct HomeReadingV1 {
    pub(crate) map: String,
    pub(crate) search: String,
    pub(crate) id: String,
    pub(crate) reading: Option<zephium_ipc::map::MapReading>,
    pub(crate) glance: Option<super::wire::MapGlance>,
    pub(crate) failure: Option<super::wire::MapFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeReadAdmissionV1 {
    pub accepted: bool,
    pub refusal: Option<super::wire::MapFailure>,
}
