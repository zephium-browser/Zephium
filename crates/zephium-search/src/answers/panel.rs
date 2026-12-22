use super::{items, link, text, Url, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    Movie,
    Show,
    Person,
    Place,
    Company,
    Music,
    Sport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub kind: PanelKind,
    pub name: String,
    pub subtitle: Option<String>,
    pub picture: Option<Url>,
    pub facts: Vec<Fact>,
    pub rating: Option<String>,
    pub watch: Vec<Watch>,
    pub official_site: Option<Url>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub service: String,
    pub url: Url,
}

pub(super) fn read(row: &Value) -> Option<Panel> {
    let mut kind = None;
    let mut facts = Vec::new();
    for item in row.get("facts")?.as_array()?.iter().take(16) {
        let id = item.get("id")?.as_str()?;
        let category = match id.strip_prefix("kc:/")?.split_once('/')?.0 {
            "music" => PanelKind::Music,
            "sports" | "soccer" | "basketball" | "baseball" => PanelKind::Sport,
            "film" => PanelKind::Movie,
            "tv" => PanelKind::Show,
            "people" => PanelKind::Person,
            "location" | "travel" => PanelKind::Place,
            "business" | "organization" => PanelKind::Company,
            _ => continue,
        };
        if kind.is_some_and(|k| k != category) {
            return None;
        }
        let (Some(label), Some(value)) = (text(item, "label", 96), text(item, "value", 512)) else {
            continue;
        };
        kind = Some(category);
        facts.push(Fact { label, value });
    }
    let watch = items(row, "watch", 8, |item| {
        Some(Watch {
            service: text(item, "service", 96)?,
            url: link(item, "url")?,
        })
    });
    Some(Panel {
        kind: kind?,
        name: text(row, "name", 256)?,
        subtitle: text(row, "subtitle", 160),
        picture: link(row, "picture"),
        facts,
        rating: text(row, "rating", 32).filter(|s| s.contains(|c: char| c.is_ascii_digit())),
        official_site: link(row, "site"),
        watch,
    })
}
