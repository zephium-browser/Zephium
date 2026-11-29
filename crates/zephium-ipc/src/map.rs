use serde::{Deserialize, Serialize};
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
