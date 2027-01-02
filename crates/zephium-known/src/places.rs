//! Towns and where they are, without asking anyone: GeoNames' list of places
//! of 15,000 people and more (CC BY 4.0), packed by `data/places.py`. It is
//! unpacked a line at a time for each question and never held whole.

use std::io::{BufRead, BufReader};

use crate::words::fold;

const TOWNS: &[u8] = include_bytes!("../data/places.zz");

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub country: String,
    /// North and east.
    pub lat: f64,
    pub lon: f64,
    /// Its time zone, as "Europe/Warsaw".
    pub zone: String,
    /// The American state it is in, as "Oregon"; empty elsewhere.
    pub(crate) state: String,
}

/// The largest town of this name, in any of its spellings. A country or a
/// region after a comma decides: "Porto, Portugal", "Paris, Texas".
pub fn place(name: &str) -> Option<Place> {
    let (name, within) = match name.split_once(',') {
        Some((name, within)) => (name, Some(fold(within.trim()))),
        None => (name, None),
    };
    let asked = fold(&name.split_whitespace().collect::<Vec<_>>().join(" "));
    if asked.is_empty() {
        return None;
    }
    let mut lines = BufReader::new(flate2::read::ZlibDecoder::new(TOWNS)).lines();
    let zones = lines.next()?.ok()?;
    let zones: Vec<&str> = zones.split('\t').collect();
    let countries = lines.next()?.ok()?;
    let countries: Vec<(&str, &str)> = countries
        .split('\t')
        .filter_map(|pair| pair.split_once(':'))
        .collect();
    let within = match &within {
        Some(within) if !within.is_empty() => Some(Within::read(within, &countries)?),
        _ => None,
    };
    // The largest come first, so the first that matches is the one.
    for line in lines.map_while(Result::ok) {
        let mut fields = line.split('\t');
        let (name, spellings) = (fields.next()?, fields.next()?);
        let plain = if name.is_ascii() {
            name.eq_ignore_ascii_case(&asked)
        } else {
            fold(name) == asked
        };
        if !plain && !spellings.split('|').any(|spelling| spelling == asked) {
            continue;
        }
        let (country, region) = (fields.next()?, fields.next()?);
        if within.as_ref().is_some_and(|w| !w.holds(country, region)) {
            continue;
        }
        return Some(Place {
            name: name.to_owned(),
            country: countries
                .iter()
                .find(|(code, _)| *code == country)
                .map(|(_, name)| (*name).to_owned())
                .unwrap_or_default(),
            lat: fields.next()?.parse().ok()?,
            lon: fields.next()?.parse().ok()?,
            zone: zones
                .get(fields.next()?.parse::<usize>().ok()?)?
                .to_string(),
            state: state(country, region),
        });
    }
    None
}

fn state(country: &str, region: &str) -> String {
    if country != "US" {
        return String::new();
    }
    if region == "DC" {
        return "D.C.".to_owned();
    }
    let name = REGIONS
        .iter()
        .find(|(_, of, code)| *of == country && *code == region)
        .map_or("", |(name, ..)| name);
    let capital = |word: &str| {
        let mut letters = word.chars();
        let first = letters.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(letters).collect::<String>()
    };
    name.split(' ').map(capital).collect::<Vec<_>>().join(" ")
}

/// What an encyclopedia of this country is written in, of those that are asked.
pub(crate) fn spoken(country: &str) -> Option<&'static str> {
    const SPOKEN: [(&str, &str); 8] = [
        ("pl", "Poland"),
        ("de", "Germany|Austria"),
        ("fr", "France|Monaco"),
        (
            "es",
            "Spain|Mexico|Argentina|Chile|Colombia|Peru|Uruguay|Ecuador|Costa Rica|Cuba",
        ),
        ("it", "Italy|San Marino"),
        ("pt", "Portugal|Brazil"),
        ("nl", "Netherlands|The Netherlands"),
        ("cs", "Czechia|Czech Republic"),
    ];
    let is = |(_, all): &&(&str, &str)| all.split('|').any(|one| one == country);
    SPOKEN.iter().find(is).map(|(language, _)| *language)
}

/// Whether the words name a country.
pub(crate) fn is_country(words: &str) -> bool {
    let mut lines = BufReader::new(flate2::read::ZlibDecoder::new(TOWNS))
        .lines()
        .map_while(Result::ok);
    let Some(countries) = lines.nth(1) else {
        return false;
    };
    let countries: Vec<(&str, &str)> = countries
        .split('\t')
        .filter_map(|pair| pair.split_once(':'))
        .collect();
    let words = fold(words.trim());
    words.len() > 2 && Within::read(&words, &countries).is_some_and(|w| !w.countries.is_empty())
}

/// The distance over the earth between two positions.
pub(crate) fn kilometres(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat, lon) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let half = (lat / 2.0).sin().powi(2)
        + a.0.to_radians().cos() * b.0.to_radians().cos() * (lon / 2.0).sin().powi(2);
    12_742.0 * half.clamp(0.0, 1.0).sqrt().asin()
}

/// What may follow the comma, beside a country's English name and code.
const ALSO: &[(&str, &str)] = &[
    ("usa", "US"),
    ("united states of america", "US"),
    ("america", "US"),
    ("uk", "GB"),
    ("united kingdom", "GB"),
    ("great britain", "GB"),
    ("czechia", "CZ"),
    ("south korea", "KR"),
    ("holland", "NL"),
    ("polska", "PL"),
    ("polen", "PL"),
    ("niemcy", "DE"),
    ("deutschland", "DE"),
    ("niemczech", "DE"),
    ("francja", "FR"),
    ("frankreich", "FR"),
    ("wlochy", "IT"),
    ("italien", "IT"),
    ("italia", "IT"),
    ("hiszpania", "ES"),
    ("spanien", "ES"),
    ("espana", "ES"),
    ("portugalia", "PT"),
    ("grecja", "GR"),
    ("griechenland", "GR"),
    ("austria", "AT"),
    ("osterreich", "AT"),
    ("szwajcaria", "CH"),
    ("schweiz", "CH"),
    ("czechy", "CZ"),
    ("tschechien", "CZ"),
    ("ukraina", "UA"),
    ("україна", "UA"),
    ("польща", "PL"),
    ("japonia", "JP"),
    ("japan", "JP"),
];

/// American states and the nations of the United Kingdom, by the codes the
/// list uses for them.
const REGIONS: &[(&str, &str, &str)] = &[
    ("alabama", "US", "AL"),
    ("alaska", "US", "AK"),
    ("arizona", "US", "AZ"),
    ("arkansas", "US", "AR"),
    ("california", "US", "CA"),
    ("colorado", "US", "CO"),
    ("connecticut", "US", "CT"),
    ("delaware", "US", "DE"),
    ("florida", "US", "FL"),
    ("georgia", "US", "GA"),
    ("hawaii", "US", "HI"),
    ("idaho", "US", "ID"),
    ("illinois", "US", "IL"),
    ("indiana", "US", "IN"),
    ("iowa", "US", "IA"),
    ("kansas", "US", "KS"),
    ("kentucky", "US", "KY"),
    ("louisiana", "US", "LA"),
    ("maine", "US", "ME"),
    ("maryland", "US", "MD"),
    ("massachusetts", "US", "MA"),
    ("michigan", "US", "MI"),
    ("minnesota", "US", "MN"),
    ("mississippi", "US", "MS"),
    ("missouri", "US", "MO"),
    ("montana", "US", "MT"),
    ("nebraska", "US", "NE"),
    ("nevada", "US", "NV"),
    ("new hampshire", "US", "NH"),
    ("new jersey", "US", "NJ"),
    ("new mexico", "US", "NM"),
    ("new york", "US", "NY"),
    ("north carolina", "US", "NC"),
    ("north dakota", "US", "ND"),
    ("ohio", "US", "OH"),
    ("oklahoma", "US", "OK"),
    ("oregon", "US", "OR"),
    ("pennsylvania", "US", "PA"),
    ("rhode island", "US", "RI"),
    ("south carolina", "US", "SC"),
    ("south dakota", "US", "SD"),
    ("tennessee", "US", "TN"),
    ("texas", "US", "TX"),
    ("utah", "US", "UT"),
    ("vermont", "US", "VT"),
    ("virginia", "US", "VA"),
    ("washington", "US", "WA"),
    ("west virginia", "US", "WV"),
    ("wisconsin", "US", "WI"),
    ("wyoming", "US", "WY"),
    ("england", "GB", "ENG"),
    ("scotland", "GB", "SCT"),
    ("wales", "GB", "WLS"),
    ("northern ireland", "GB", "NIR"),
];

/// Countries and regions the words after a comma may mean.
struct Within {
    countries: Vec<String>,
    regions: Vec<(&'static str, &'static str)>,
    state: String,
}

impl Within {
    /// None where the words are not understood: better nothing than the
    /// largest town of the name somewhere else.
    fn read(within: &str, names: &[(&str, &str)]) -> Option<Self> {
        let code = (within.len() == 2 && within.is_ascii()).then(|| within.to_ascii_uppercase());
        let countries: Vec<String> = names
            .iter()
            .filter(|(known, name)| {
                let name = fold(name);
                code.as_deref() == Some(*known)
                    || name == within
                    || name.split(" (").next() == Some(within)
            })
            .map(|(code, _)| (*code).to_owned())
            .chain(
                ALSO.iter()
                    .filter(|(name, _)| fold(name) == within)
                    .map(|(_, code)| (*code).to_owned()),
            )
            .collect();
        let regions: Vec<_> = REGIONS
            .iter()
            .filter(|(name, ..)| *name == within)
            .map(|(_, country, region)| (*country, *region))
            .collect();
        let state = code.unwrap_or_default();
        (!countries.is_empty() || !regions.is_empty() || !state.is_empty()).then_some(Self {
            countries,
            regions,
            state,
        })
    }

    fn holds(&self, country: &str, region: &str) -> bool {
        self.countries.iter().any(|c| c == country)
            || self.regions.contains(&(country, region))
            || (country == "US" && region == self.state)
    }
}
