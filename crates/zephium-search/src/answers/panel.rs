use super::{action, items, link, text, Url, Value};
use crate::hours::{Hours, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    Movie,
    Show,
    Person,
    Place,
    Company,
    Music,
    Sport,
    /// Known by its name and what it is, not by its sort.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub kind: PanelKind,
    pub name: String,
    pub subtitle: Option<String>,
    /// A few lines on what it is, and who wrote them.
    pub text: Option<String>,
    pub picture: Option<Url>,
    pub facts: Vec<Fact>,
    pub rating: Option<String>,
    /// How many people rated it.
    pub raters: Option<String>,
    /// Who plays in it, the best known first.
    pub people: Vec<Person>,
    /// Where else it speaks for itself.
    pub profiles: Vec<Watch>,
    pub watch: Vec<Watch>,
    pub official_site: Option<Url>,
    pub spot: Option<Spot>,
}

/// Where one goes to, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub address: Option<String>,
    pub phone: Option<String>,
    pub hours: Option<Hours>,
}

fn spot(row: &Value) -> Option<Spot> {
    let row = row.get("spot")?;
    let all: Vec<_> = items(row, "week", 7, |day| {
        let said = |key| text(day, key, 128);
        Some((said("name")?, said("hours")?, said("note")))
    });
    let rows: Vec<_> = all
        .iter()
        .map(|(name, hours, note)| Row {
            name,
            hours,
            note: note.as_deref(),
        })
        .collect();
    let said = text(row, "now", 96);
    let spot = Spot {
        address: text(row, "address", 256),
        phone: text(row, "phone", 48),
        hours: Hours::of_days(&rows, said.as_deref(), &jiff::Zoned::now()),
    };
    (spot.address.is_some() || spot.hours.is_some()).then_some(spot)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    /// Whom they play.
    pub role: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub service: String,
    /// "Free", "Subscription" or a price.
    pub terms: Option<String>,
    pub url: Url,
}

/// What is asked first of a thing, whatever it is. The rest follows in the
/// order the page gives it.
const FIRST: [&str; 22] = [
    "born",
    "died",
    "height",
    "opened",
    "director",
    "program creator",
    "cast",
    "architect",
    "founder",
    "founded",
    "date_founded",
    "ceo",
    "headquarters",
    "area",
    "population",
    "elevation",
    "release date",
    "first episode",
    "final episode",
    "spouse",
    "budget",
    "education",
];

fn place(id: &str) -> usize {
    let id = id.rsplit([':', '/']).next().unwrap_or(id).to_lowercase();
    let first = FIRST.iter().position(|f| id == *f);
    first
        .or_else(|| FIRST.iter().position(|f| id.contains(f)))
        .unwrap_or(FIRST.len())
}

fn sort(id: &str) -> Option<PanelKind> {
    Some(match id.strip_prefix("kc:/")?.split_once('/')?.0 {
        "music" => PanelKind::Music,
        "sports" | "soccer" | "basketball" | "baseball" => PanelKind::Sport,
        "film" => PanelKind::Movie,
        "tv" => PanelKind::Show,
        "people" => PanelKind::Person,
        "location" | "travel" | "architecture" | "geography" => PanelKind::Place,
        "business" | "organization" => PanelKind::Company,
        _ => return None,
    })
}

/// Whether that is said of a company: "Electric vehicle manufacturer".
pub(crate) fn is_house(about: &str) -> bool {
    const HOUSES: [&str; 14] = [
        "company",
        "manufacturer",
        "corporation",
        "automaker",
        "conglomerate",
        "przedsiębiorstwo",
        "korporacja",
        "unternehmen",
        "hersteller",
        "konzern",
        "entreprise",
        "constructeur",
        "fabricante",
        "azienda",
    ];
    let about = about.to_lowercase();
    let mut words = about.split(|c: char| !c.is_alphanumeric());
    words.any(|word| HOUSES.contains(&word))
}

/// "Release date: " is a release date, and "… · See more" leads elsewhere.
fn named(raw: &str) -> String {
    raw.trim_end_matches([':', ' ', '\u{a0}']).to_owned()
}
fn said(raw: &str) -> String {
    let raw = raw.split(" · ").next().unwrap_or(raw);
    raw.replace("( ", "(").replace(" )", ")").trim().to_owned()
}

fn places(row: &Value, key: &str) -> Vec<Watch> {
    let mut all: Vec<Watch> = Vec::new();
    for found in items(row, key, 8, |item| {
        Some(Watch {
            service: text(item, "service", 96)?,
            terms: text(item, "terms", 48),
            url: link(item, "url").or_else(|| action(item))?,
        })
    }) {
        // The first one is also shown on its own.
        if !all.iter().any(|w| w.service == found.service) {
            all.push(found);
        }
    }
    all
}

pub(super) fn read(row: &Value) -> Option<Panel> {
    let mut kinds: Vec<(PanelKind, usize)> = Vec::new();
    let mut facts: Vec<(usize, Fact)> = Vec::new();
    for item in row.get("facts")?.as_array()?.iter().take(24) {
        let id = item.get("id")?.as_str()?;
        if let Some(sort) = sort(id) {
            match kinds.iter_mut().find(|(kind, _)| *kind == sort) {
                Some((_, count)) => *count += 1,
                None => kinds.push((sort, 1)),
            }
        } else if !id.starts_with("kc:/") && !id.starts_with("lab/fact/") {
            continue;
        }
        let (Some(label), Some(value)) = (text(item, "label", 96), text(item, "value", 512)) else {
            continue;
        };
        let (label, value) = (named(&label), said(&value));
        // The same is told on two sides of a wide page.
        if !value.is_empty() && !facts.iter().any(|(_, f)| f.label == label) {
            facts.push((place(id), Fact { label, value }));
        }
    }
    // A church is a place, also with people buried in it. What is told of it
    // most says what it is, and of two alike the first.
    let kind = kinds
        .iter()
        .rev()
        .max_by_key(|(_, count)| *count)
        .map(|(kind, _)| *kind);
    let scores = kind == Some(PanelKind::Sport);
    if !scores {
        facts.sort_by_key(|(place, _)| *place);
    }
    let people = items(row, "people", 12, |item| {
        Some(Person {
            name: text(item, "name", 96)?,
            role: text(item, "role", 96),
        })
    });
    let subtitle = text(row, "subtitle", 160).map(|s| s.replace(" ‧ ", " · "));
    let panel = Panel {
        // Without its facts it is known by what stands under its name.
        kind: kind.unwrap_or(match subtitle.as_deref().is_some_and(is_house) {
            true => PanelKind::Company,
            false => PanelKind::Other,
        }),
        name: text(row, "name", 256)?,
        subtitle,
        text: text(row, "text", 2048),
        picture: link(row, "picture"),
        facts: facts.into_iter().map(|(_, fact)| fact).collect(),
        rating: text(row, "rating", 32).filter(|s| s.contains(|c: char| c.is_ascii_digit())),
        raters: text(row, "raters", 64)
            .map(|s| s.trim_matches(['(', ')', ' ']).to_owned())
            .filter(|s| s.contains(|c: char| c.is_ascii_digit())),
        // The last one leads to the rest of them.
        people: people.into_iter().filter(|p| p.role.is_some()).collect(),
        official_site: link(row, "site"),
        watch: places(row, "watch"),
        profiles: places(row, "profiles"),
        spot: spot(row),
    };
    let known = !panel.facts.is_empty()
        || panel.subtitle.is_some()
        || panel.text.is_some()
        || panel.spot.is_some()
        || !panel.profiles.is_empty();
    known.then_some(panel)
}
