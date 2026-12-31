//! The open database of facts, by the number the encyclopedia gives a thing.

use serde::Deserialize;
use std::collections::HashMap;
use zephium_core::thing::{Credit, Kind, Thing};

use crate::{
    net::{self, Failed, Net},
    wiki::clip,
    words,
};

pub(crate) const MOST: usize = 6;
const SHORT: usize = 80;

/// Rows of one answer, for all the things together.
const ROWS: usize = 2000;

#[derive(Default)]
pub(crate) struct Facts {
    /// What it is an instance of, in English.
    classes: Vec<String>,
    claims: Claims,
}

impl Facts {
    pub fn fits(&self, kind: Kind) -> bool {
        self.classes
            .iter()
            .any(|class| words::fits(kind, class, "en"))
    }

    /// Writes into the thing what is told of one of its kind.
    pub fn tell(&self, item: &str, thing: &mut Thing) {
        let mut facts: Vec<(String, String)> = Vec::new();
        for (name, how) in chosen(thing.kind) {
            // A name listed twice has a second place to be read from.
            if facts.len() < MOST
                && !facts.iter().any(|(known, _)| known == name)
                && let Some(value) = self.claims.say(*how)
            {
                facts.push(((*name).to_owned(), value));
            }
        }
        let home = self
            .claims
            .all("856")
            .map(|c| c.value.as_str())
            .find(|url| url.starts_with("https://") || url.starts_with("http://"))
            .map(|url| url.chars().take(500).collect::<String>())
            .unwrap_or_default();
        if facts.is_empty() && home.is_empty() {
            return;
        }
        thing.facts = facts;
        thing.home = home;
        thing.from.push(Credit::new(
            "Wikidata",
            format!("https://www.wikidata.org/wiki/{item}"),
        ));
    }
}

#[derive(Deserialize)]
struct Reply {
    results: Results,
}

#[derive(Deserialize)]
struct Results {
    bindings: Vec<HashMap<String, Value>>,
}

#[derive(Deserialize)]
struct Value {
    value: String,
}

struct Claim {
    value: String,
    label: String,
    unit: String,
    precision: u8,
    when: String,
}

/// The facts of all these things from one request: only what their kinds
/// show is asked for.
pub(crate) async fn of(
    net: &Net,
    wanted: &[(&str, Kind)],
) -> Result<HashMap<String, Facts>, Failed> {
    let number = |item: &str| {
        item.strip_prefix('Q')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut items: Vec<&str> = wanted.iter().map(|(item, _)| *item).collect();
    items.sort_unstable();
    items.dedup();
    items.retain(|item| number(item));
    if items.is_empty() {
        return Ok(HashMap::new());
    }
    let mut properties = vec!["31", "856"];
    for (_, kind) in wanted {
        properties.extend(chosen(*kind).iter().filter_map(|(_, how)| how.property()));
    }
    properties.sort_unstable();
    properties.dedup();
    let items: Vec<String> = items.iter().map(|item| format!("wd:{item}")).collect();
    let properties: Vec<String> = properties.iter().map(|p| format!("wd:P{p}")).collect();
    let query = format!(
        "SELECT ?item ?p ?v ?vLabel ?unit ?unitLabel ?prec ?when WHERE {{ \
         VALUES ?item {{ {} }} VALUES ?p {{ {} }} \
         ?p wikibase:claim ?c; wikibase:statementProperty ?ps. \
         ?item ?c ?st. ?st a wikibase:BestRank; ?ps ?v. \
         OPTIONAL {{ ?p wikibase:statementValue ?psv. ?st ?psv ?n. \
         OPTIONAL {{ ?n wikibase:quantityUnit ?unit }} \
         OPTIONAL {{ ?n wikibase:timePrecision ?prec }} }} \
         OPTIONAL {{ ?st pq:P585|pq:P577 ?when }} \
         SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en,mul\". }} }} LIMIT {ROWS}",
        items.join(" "),
        properties.join(" ")
    );
    let url = net::url(
        "https://query.wikidata.org/sparql",
        &[("format", "json"), ("query", &query)],
    )?;
    let reply: Reply = net.json(&url).await?.ok_or(Failed)?;
    Ok(read(reply.results.bindings))
}

fn read(rows: Vec<HashMap<String, Value>>) -> HashMap<String, Facts> {
    let mut things: HashMap<String, Facts> = HashMap::new();
    for mut row in rows {
        let mut take = |name: &str| row.remove(name).map(|v| v.value).unwrap_or_default();
        let (item, property) = (take("item"), take("p"));
        let (Some(item), Some(property)) = (
            item.rsplit('/').next().filter(|item| !item.is_empty()),
            property.rsplit("/P").next(),
        ) else {
            continue;
        };
        let claim = Claim {
            value: take("v"),
            label: take("vLabel"),
            unit: take("unitLabel"),
            precision: take("prec").parse().unwrap_or(0),
            when: take("when"),
        };
        let facts = things.entry(item.to_owned()).or_default();
        if property == "31" {
            facts.classes.push(claim.label.clone());
        }
        facts
            .claims
            .0
            .entry(property.to_owned())
            .or_default()
            .push(claim);
    }
    things
}

#[derive(Clone, Copy)]
enum How {
    /// The first this many names, joined.
    Names(&'static str, usize),
    Date(&'static str),
    Year(&'static str),
    Amount(&'static str),
    People,
    /// The newest version, or the day it came out.
    Version,
    Released,
}

impl How {
    fn property(self) -> Option<&'static str> {
        Some(match self {
            Self::Names(p, _) | Self::Date(p) | Self::Year(p) | Self::Amount(p) => p,
            Self::People => "1082",
            Self::Version | Self::Released => "348",
        })
    }
}

fn chosen(kind: Kind) -> &'static [(&'static str, How)] {
    use How::*;
    match kind {
        Kind::Person => &[
            ("Born", Date("569")),
            ("Died", Date("570")),
            ("Work", Names("106", 2)),
            ("Country", Names("27", 2)),
        ],
        Kind::Place => &[
            ("People", People),
            ("Height", Amount("2048")),
            ("Length", Amount("2043")),
            ("Area", Amount("2046")),
            ("Opened", Year("1619")),
            ("Built", Year("571")),
            ("Above sea", Amount("2044")),
            ("Country", Names("17", 1)),
        ],
        Kind::House => &[
            ("Founded", Year("571")),
            ("By", Names("112", 2)),
            ("Based", Names("159", 1)),
            ("Country", Names("17", 1)),
        ],
        Kind::Film => &[
            ("Year", Year("577")),
            // Who made a series, else who directed.
            ("By", Names("170", 2)),
            ("By", Names("57", 2)),
            ("Runs", Amount("2047")),
            ("Genre", Names("136", 2)),
            ("Country", Names("495", 2)),
        ],
        Kind::Book => &[
            ("By", Names("50", 2)),
            ("Year", Year("577")),
            ("Pages", Amount("1104")),
            ("Series", Names("179", 1)),
            ("Genre", Names("136", 2)),
            ("Language", Names("407", 2)),
        ],
        Kind::Music => &[
            ("By", Names("175", 2)),
            ("Year", Year("577")),
            ("Runs", Amount("2047")),
            ("Genre", Names("136", 2)),
        ],
        Kind::Game => &[
            ("By", Names("178", 2)),
            ("Publisher", Names("123", 2)),
            ("Year", Year("577")),
            ("On", Names("400", 3)),
            ("Genre", Names("136", 2)),
        ],
        Kind::Program => &[
            ("Latest", Version),
            ("Released", Released),
            ("Licence", Names("275", 2)),
            ("By", Names("178", 2)),
            ("Year", Year("571")),
        ],
        Kind::Ware => &[
            ("By", Names("176", 2)),
            ("Year", Year("577")),
            ("Height", Amount("2048")),
            ("Length", Amount("2043")),
            ("Weight", Amount("2067")),
        ],
        Kind::Dish => &[("Country", Names("495", 2))],
        Kind::Living => &[
            ("Height", Amount("2048")),
            ("Length", Amount("2043")),
            ("Weight", Amount("2067")),
        ],
        Kind::Thing => &[
            ("Height", Amount("2048")),
            ("Length", Amount("2043")),
            ("Weight", Amount("2067")),
            ("By", Names("178", 2)),
            ("Year", Year("571")),
            ("Country", Names("17", 1)),
        ],
    }
}

#[derive(Default)]
struct Claims(HashMap<String, Vec<Claim>>);

impl Claims {
    fn all(&self, property: &str) -> impl Iterator<Item = &Claim> {
        self.0.get(property).into_iter().flatten()
    }

    /// The newest of several by their date, else the first.
    fn newest(&self, property: &str) -> Option<&Claim> {
        self.all(property)
            .reduce(|best, next| if next.when > best.when { next } else { best })
    }

    fn say(&self, how: How) -> Option<String> {
        match how {
            How::Names(property, most) => {
                let mut names: Vec<&str> = Vec::new();
                for claim in self.all(property) {
                    let name = claim.label.as_str();
                    if named(name) && !names.contains(&name) && names.len() < most {
                        names.push(name);
                    }
                }
                (!names.is_empty()).then(|| clip(&names.join(", "), SHORT))
            }
            How::Date(property) => self.all(property).find_map(date),
            How::Year(property) => self
                .all(property)
                .filter(|c| c.precision >= 9)
                .filter_map(|c| parts(&c.value).map(|(year, ..)| year))
                .min()
                .map(|year| year.to_string()),
            How::Amount(property) => self.all(property).find_map(amount),
            How::People => {
                let people: f64 = self.newest("1082")?.value.parse().ok()?;
                (people >= 1.0 && people.is_finite()).then(|| many(people))
            }
            How::Version => {
                let version = &self.newest("348")?.value;
                (!version.is_empty()).then(|| clip(version, SHORT))
            }
            How::Released => {
                let (year, month, day) = parts(&self.newest("348")?.when)?;
                Some(format!("{day} {} {year}", month_name(month)?))
            }
        }
    }
}

/// A label that is a name, not the number or address of an unnamed thing.
fn named(label: &str) -> bool {
    let unnamed = label.starts_with("http")
        || label
            .strip_prefix('Q')
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    !label.is_empty() && !unnamed
}

fn parts(time: &str) -> Option<(u16, u8, u8)> {
    let mut parts = time.get(..10)?.split('-');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn month_name(month: u8) -> Option<&'static str> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    MONTHS.get(usize::from(month).checked_sub(1)?).copied()
}

fn date(claim: &Claim) -> Option<String> {
    let (year, month, day) = parts(&claim.value)?;
    match claim.precision {
        11.. => Some(format!("{day} {} {year}", month_name(month)?)),
        10 => Some(format!("{} {year}", month_name(month)?)),
        9 => Some(year.to_string()),
        _ => None,
    }
}

fn amount(claim: &Claim) -> Option<String> {
    let number: f64 = claim.value.trim_start_matches('+').parse().ok()?;
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    let unit = match claim.unit.as_str() {
        "minute" => {
            let minutes = number.round() as u64;
            return Some(match (minutes / 60, minutes % 60) {
                (0, m) => format!("{m} min"),
                (h, 0) => format!("{h} h"),
                (h, m) => format!("{h} h {m} min"),
            });
        }
        // A count, as of pages.
        "" | "1" => "",
        "millimetre" => " mm",
        "centimetre" => " cm",
        "metre" => " m",
        "kilometre" => " km",
        "inch" => " in",
        "foot" => " ft",
        "gram" => " g",
        "kilogram" => " kg",
        "tonne" => " t",
        "square kilometre" => " km²",
        "hectare" => " ha",
        _ => return None,
    };
    Some(format!("{}{unit}", short(number)))
}

fn many(number: f64) -> String {
    match number {
        n if n >= 1e9 => format!("{} billion", short(n / 1e9)),
        n if n >= 1e6 => format!("{} million", short(n / 1e6)),
        n => short(n),
    }
}

/// Large numbers whole with their thousands apart, small ones to one place.
fn short(number: f64) -> String {
    if number < 100.0 {
        let text = format!("{number:.1}");
        return text.strip_suffix(".0").unwrap_or(&text).to_owned();
    }
    let digits = format!("{number:.0}");
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
