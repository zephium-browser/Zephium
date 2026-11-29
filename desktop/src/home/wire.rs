//! Compatibility boundary until the destination driver is merged.
#[cfg(test)]
pub(super) use old::{MapAlsoKind, MapRead, MapTier};
use serde::{Deserialize, Serialize};
pub(super) use zephium_ipc::map::*;
use zephium_map_driver::wire as old;
pub(super) use zephium_map_driver::wire::{
    shown, text, MapAlso, MapConfidence, MapEntry, MapNetwork, MapOfficial, MapOpenRefusal,
    MapPlace, MapRow, MapStartRefusal, Tier, ID_BYTES, MAX_ALSO, MAX_CHILDREN, MAX_ROWS,
    MAX_SECTIONS, MAX_SOCIAL, MAX_TEXT_BYTES,
};
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapOutcome {
    Done,
    Cancelled,
    Failed { failure: MapFailure },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapOpenResult {
    Read,
    Refused { failure: MapFailure },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MapChange {
    Destinations {
        seq: u32,
        destinations: Vec<MapDestination>,
        more: bool,
    },
    Glance {
        seq: u32,
        id: String,
        glance: MapGlance,
    },
    GlanceFailed {
        seq: u32,
        id: String,
        failure: MapFailure,
    },
    FirstLayer {
        seq: u32,
        official: Option<MapOfficial>,
        social: Vec<MapNetwork>,
        organic: u8,
        also: Vec<MapAlso>,
    },
    Place {
        seq: u32,
        slot: u8,
        place: MapPlace,
        stale: bool,
        confidence: MapConfidence,
        complete: bool,
    },
    PlaceFailed {
        seq: u32,
        slot: u8,
        failure: MapFailure,
    },
    Compare {
        seq: u32,
        rows: Vec<MapRow>,
    },
    End {
        seq: u32,
        outcome: MapOutcome,
        elapsed_ms: u32,
    },
    Opened {
        seq: u32,
        slot: u8,
        id: String,
        result: MapOpenResult,
    },
}

impl MapChange {
    pub fn seq(&self) -> u32 {
        match self {
            Self::Destinations { seq, .. }
            | Self::Glance { seq, .. }
            | Self::GlanceFailed { seq, .. }
            | Self::FirstLayer { seq, .. }
            | Self::Place { seq, .. }
            | Self::PlaceFailed { seq, .. }
            | Self::Compare { seq, .. }
            | Self::End { seq, .. }
            | Self::Opened { seq, .. } => *seq,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapTarget {
    Destination { id: String },
    Sub { id: String, sub: String },
    Entry { id: String },
    Site,
    Social { network: MapNetwork },
    Also { index: u8 },
}

pub(super) fn driver_target(target: &MapTarget) -> Option<old::MapTarget> {
    Some(match target {
        MapTarget::Site => old::MapTarget::Site,
        MapTarget::Social { network } => old::MapTarget::Social { network: *network },
        MapTarget::Entry { id } => old::MapTarget::Entry { id: id.clone() },
        MapTarget::Also { index } => old::MapTarget::Also { index: *index },
        MapTarget::Destination { .. } | MapTarget::Sub { .. } => {
            return serde_json::from_value(serde_json::to_value(target).ok()?).ok()
        }
    })
}
impl TryFrom<old::MapChange> for MapChange {
    type Error = serde_json::Error;
    fn try_from(value: old::MapChange) -> Result<Self, Self::Error> {
        serde_json::from_value(serde_json::to_value(value)?)
    }
}
