use super::wire::MapChange;
use serde::{Deserialize, Serialize};

use zephium_core::search::SearchEngine;

/// The searches on Home of one profile and space, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HomeSnapshotV1 {
    pub profile: String,
    pub space: String,
    pub searches: Vec<HomeSearchV1>,
    #[serde(default)]
    #[specta(optional)]
    pub desk: Option<HomeDeskV1>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeDeskV1 {
    pub id: zephium_core::work::WorkEnvironmentId,
    #[serde(default)]
    #[specta(optional)]
    pub summary: Option<zephium_core::work::environment::WorkEnvironmentSummary>,
    pub pages: Vec<HomeDeskPageV1>,
    pub pictures_dropped: bool,
    pub held: u16,
    pub unreadable: u16,
    pub assets: Vec<HomeDeskAssetV1>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeDeskAssetV1 {
    pub element: zephium_core::work::WorkElementId,
    pub picture: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeDeskPageV1 {
    pub id: zephium_core::work::DeskPageId,
    pub parent: Option<zephium_core::work::DeskPageId>,
    pub search: Option<String>,
    pub tab: Option<String>,
    pub closed: bool,
    pub slot: Option<u8>,
    pub entry: Option<String>,
    pub title: String,
    pub host: String,
    pub picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub preview: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HomeSearchKindV1 {
    Place,
    Compare,
    Other,
    Address,
    Spread,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HomeSearchV1 {
    pub id: String,
    pub text: String,
    #[specta(type = f64)]
    pub at_ms: u64,
    pub kind: HomeSearchKindV1,
    /// The engine the search was asked with, for its mark.
    pub engine: SearchEngine,
    /// A tab shows the search's results page.
    pub results_open: bool,
    #[serde(default)]
    #[specta(optional)]
    pub failed: bool,
    #[serde(default)]
    #[specta(optional)]
    pub unsaved: bool,
    pub map: Option<HomeMapV1>,
    pub pages: Vec<HomePageV1>,
    /// The results page as its tab was last captured.
    #[serde(default)]
    #[specta(optional)]
    pub results_picture: Option<String>,
    /// The marks of the map's places, by slot.
    #[serde(default)]
    #[specta(optional)]
    pub places: Option<Vec<HomeMarkV1>>,
    #[serde(default)]
    #[specta(optional)]
    pub destinations: Option<std::collections::BTreeMap<String, HomeMarkV1>>,
    /// The marks of the results the map lists, by index.
    #[serde(default)]
    #[specta(optional)]
    pub also: Option<Vec<HomeMarkV1>>,
}

/// What a node wears once it is held: its host's icon, as an open tab's
/// icon is named, and its picture's address on the preview scheme.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeMarkV1 {
    #[serde(default)]
    #[specta(optional)]
    pub icon: Option<zephium_ipc::IconRef>,
    #[serde(default)]
    #[specta(optional)]
    pub colour: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub card_picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub preview: Option<String>,
}

/// A map as folded so far: replaying `changes` in order gives what the
/// stream showed; a streamed change at or below `seq` is already in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HomeMapV1 {
    pub id: String,
    pub seq: Option<u32>,
    /// The map can still open a page inside itself.
    pub live: bool,
    pub changes: Vec<MapChange>,
    /// `changes` hold only what a folded map shows: its first destinations,
    /// their glances' headlines and its end. The whole map is asked for again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub light: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomePageV1 {
    /// The tab while it is open.
    pub tab: Option<String>,
    pub slot: Option<u8>,
    pub entry: Option<String>,
    pub open: bool,
    pub title: String,
    pub host: String,
    /// The page as its tab was last captured, kept after it closes.
    #[serde(default)]
    #[specta(optional)]
    pub picture: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HomeMapChangedV1 {
    pub map: String,
    pub search: String,
    pub change: MapChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeChangedV1 {
    pub profile: String,
    pub space: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeShowV1 {
    pub search: String,
    /// The row the closed page was opened from, as the snapshot's pages
    /// name it (`entry` is the entry id, `site`, `social-<network>` or
    /// `also-<index>`); null for anything not opened from a row.
    pub slot: Option<u8>,
    pub entry: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HomeInsideRefusalV1 {
    /// The search has no running map any more.
    MapGone,
    SearchUnknown,
    NoPlace,
    UnknownEntry,
    NotOpenable,
    TooManyWaiting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeInsideAdmissionV1 {
    pub accepted: bool,
    pub refusal: Option<HomeInsideRefusalV1>,
}

impl HomeInsideAdmissionV1 {
    pub fn refused(refusal: HomeInsideRefusalV1) -> Self {
        Self {
            accepted: false,
            refusal: Some(refusal),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]

pub struct HomeReadingV1 {
    pub map: String,
    pub search: String,
    pub id: String,
    pub reading: Option<zephium_ipc::map::MapReading>,
    pub glance: Option<super::wire::MapGlance>,
    pub failure: Option<super::wire::MapFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeReadAdmissionV1 {
    pub accepted: bool,
    pub refusal: Option<super::wire::MapFailure>,
}
