use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MapKind {
    Page,
    Article,
    Video,
    Discussion,
    Product,
    Recipe,
    Event,
    Place,
    Software,
    Official,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MapTextSource {
    Description,
    Lead,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MapDateFact {
    Published,
    Starts,
    Updated,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapFact {
    Price {
        amount: String,
        currency: String,
    },
    PriceRange {
        low: String,
        high: String,
        currency: String,
    },
    Rating {
        tenths: u8,
        count: Option<u32>,
    },
    Duration {
        seconds: u32,
    },
    Date {
        which: MapDateFact,
        date: String,
    },
    Location {
        value: String,
    },
    Author {
        value: String,
    },
    InStock {
        value: bool,
    },
    Version {
        value: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
pub struct MapGlance {
    pub title: Option<String>,
    pub site: Option<String>,
    pub text: Option<String>,
    pub text_source: MapTextSource,
    pub published: Option<String>,
    pub author: Option<String>,
    pub kind: Option<MapKind>,
    pub facts: Vec<MapFact>,
    pub picture: bool,
    pub readable: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
pub struct MapDestination {
    pub id: String,
    pub rank: u8,
    pub kind: MapKind,
    pub title: String,
    pub host: String,
    pub site: String,
    pub official: bool,
    pub snippet: Option<String>,
    pub subpages: Vec<MapSub>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, specta::Type)]
pub struct MapSub {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MapFailure {
    Cancelled,
    Blocked,
    Challenge,
    Consent,
    NoResults,
    Unreadable,
    Unavailable,
    Timeout,
    Limit,
    Missing,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct MapReading {
    pub title: String,
    pub site: String,
    pub byline: Option<String>,
    pub published: Option<String>,
    pub minutes: u16,
    pub lead_picture: Option<u16>,
    pub blocks: Vec<MapBlock>,
    pub truncated: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        runs: Vec<MapRun>,
    },
    List {
        ordered: bool,
        items: Vec<Vec<MapRun>>,
    },
    Quote {
        runs: Vec<MapRun>,
    },
    Code {
        text: String,
        language: Option<String>,
    },
    Image {
        index: u16,
        alt: Option<String>,
        caption: Option<String>,
        ratio_milli: Option<u16>,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct MapRun {
    pub text: String,
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
    pub link: Option<u16>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HomeReadAdmissionV1 {
    pub accepted: bool,
    pub refusal: Option<MapFailure>,
}
