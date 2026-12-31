//! Public and school holidays from the OpenHolidays project (ODbL), and the
//! bank holidays of the United Kingdom from its government (OGL).

use jiff::{civil::Date, ToSpan};
use serde::Deserialize;
use serde_json::Value;
use zephium_core::thing::{Credit, Fact};

use super::{shops, written, MAX_DAYS, MAX_ROWS};
use crate::{
    net::{self, Failed, Net},
    say::Tongue,
    wiki::clip,
};

const OPEN: &str = "https://openholidaysapi.org";
const OPEN_PAGE: &str = "https://www.openholidaysapi.org";
const BRITISH: &str = "https://www.gov.uk/bank-holidays.json";
const BRITISH_PAGE: &str = "https://www.gov.uk/bank-holidays";
const SHORT: usize = 80;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Holiday {
    start_date: String,
    end_date: String,
    #[serde(default)]
    name: Vec<Named>,
    #[serde(default)]
    subdivisions: Vec<Part>,
}

#[derive(Deserialize)]
struct Named {
    language: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    #[serde(default)]
    short_name: String,
}

struct Off {
    from: Date,
    to: Date,
    name: String,
    regions: Vec<String>,
}

/// The countries' names in English, Polish and German.
const PLACES: &[(&str, [&str; 3])] = &[
    ("PL", ["Poland", "Polska", "Polen"]),
    ("DE", ["Germany", "Niemcy", "Deutschland"]),
    (
        "GB",
        ["England and Wales", "Anglia i Walia", "England und Wales"],
    ),
    ("GB-SCT", ["Scotland", "Szkocja", "Schottland"]),
    (
        "GB-NIR",
        ["Northern Ireland", "Irlandia Północna", "Nordirland"],
    ),
    ("AT", ["Austria", "Austria", "Österreich"]),
    ("CH", ["Switzerland", "Szwajcaria", "Schweiz"]),
    ("FR", ["France", "Francja", "Frankreich"]),
    ("IT", ["Italy", "Włochy", "Italien"]),
    ("ES", ["Spain", "Hiszpania", "Spanien"]),
    ("PT", ["Portugal", "Portugalia", "Portugal"]),
    ("NL", ["Netherlands", "Holandia", "Niederlande"]),
    ("BE", ["Belgium", "Belgia", "Belgien"]),
    ("CZ", ["Czechia", "Czechy", "Tschechien"]),
    ("SK", ["Slovakia", "Słowacja", "Slowakei"]),
    ("LT", ["Lithuania", "Litwa", "Litauen"]),
    ("HU", ["Hungary", "Węgry", "Ungarn"]),
    ("IE", ["Ireland", "Irlandia", "Irland"]),
    ("PL-DS", ["Dolnośląskie"; 3]),
    ("PL-KP", ["Kujawsko-pomorskie"; 3]),
    ("PL-LB", ["Lubelskie"; 3]),
    ("PL-LU", ["Lubuskie"; 3]),
    ("PL-LD", ["Łódzkie"; 3]),
    ("PL-MA", ["Małopolskie"; 3]),
    ("PL-MZ", ["Mazowieckie"; 3]),
    ("PL-OP", ["Opolskie"; 3]),
    ("PL-PD", ["Podkarpackie"; 3]),
    ("PL-PK", ["Podlaskie"; 3]),
    ("PL-PM", ["Pomorskie"; 3]),
    ("PL-SK", ["Śląskie"; 3]),
    ("PL-SL", ["Świętokrzyskie"; 3]),
    ("PL-WN", ["Warmińsko-mazurskie"; 3]),
    ("PL-WP", ["Wielkopolskie"; 3]),
    ("PL-ZP", ["Zachodniopomorskie"; 3]),
    ("DE-BB", ["Brandenburg"; 3]),
    ("DE-BE", ["Berlin"; 3]),
    ("DE-BW", ["Baden-Württemberg"; 3]),
    ("DE-BY", ["Bavaria", "Bawaria", "Bayern"]),
    ("DE-HB", ["Bremen"; 3]),
    ("DE-HE", ["Hessen"; 3]),
    ("DE-HH", ["Hamburg"; 3]),
    ("DE-MV", ["Mecklenburg-Vorpommern"; 3]),
    ("DE-NI", ["Niedersachsen"; 3]),
    ("DE-NW", ["Nordrhein-Westfalen"; 3]),
    ("DE-RP", ["Rheinland-Pfalz"; 3]),
    ("DE-SH", ["Schleswig-Holstein"; 3]),
    ("DE-SL", ["Saarland"; 3]),
    ("DE-SN", ["Sachsen"; 3]),
    ("DE-ST", ["Sachsen-Anhalt"; 3]),
    ("DE-TH", ["Thüringen"; 3]),
];

/// "{} in Poland", or as close as the language allows without its cases.
fn title(what: &str, country: &str, region: &str, tongue: Tongue) -> String {
    let code = if region.is_empty() { country } else { region };
    let place = PLACES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(code, |(_, names)| names[tongue as usize]);
    match tongue {
        Tongue::Pl => format!("{what}, {place}"),
        _ => format!("{what} in {place}"),
    }
}

async fn open(
    net: &Net,
    what: &str,
    country: &str,
    region: &str,
    (from, to): (Date, Date),
    tongue: Tongue,
) -> Result<Vec<Off>, Failed> {
    let language = tongue.code().to_ascii_uppercase();
    let (from, to) = (from.to_string(), to.to_string());
    let mut query = vec![
        ("countryIsoCode", country),
        ("languageIsoCode", language.as_str()),
        ("validFrom", from.as_str()),
        ("validTo", to.as_str()),
    ];
    if !region.is_empty() {
        query.push(("subdivisionCode", region));
    }
    let url = net::url(&format!("{OPEN}/{what}"), &query)?;
    let mut found: Vec<Holiday> = net.json(&url).await?.ok_or(Failed)?;
    found.sort_by(|a, b| a.start_date.cmp(&b.start_date));
    Ok(found
        .into_iter()
        .filter_map(|holiday| {
            let from = holiday.start_date.parse().ok()?;
            let to = holiday.end_date.parse().ok()?;
            let name = holiday
                .name
                .iter()
                .find(|n| n.language.eq_ignore_ascii_case(&language))
                .or(holiday.name.first())
                .map_or("", |n| &n.text);
            Some(Off {
                from,
                to,
                name: clip(name, SHORT),
                regions: holiday
                    .subdivisions
                    .into_iter()
                    .map(|part| clip(&part.short_name, 8))
                    .collect(),
            })
        })
        .collect())
}

async fn british(net: &Net, region: &str, (from, to): (Date, Date)) -> Result<Vec<Off>, Failed> {
    let url = net::url(BRITISH, &[])?;
    let all: Value = net.json(&url).await?.ok_or(Failed)?;
    let division = match region {
        "GB-SCT" => "scotland",
        "GB-NIR" => "northern-ireland",
        _ => "england-and-wales",
    };
    let events = all[division]["events"].as_array().ok_or(Failed)?;
    Ok(events
        .iter()
        .filter_map(|event| {
            let day: Date = event["date"].as_str()?.parse().ok()?;
            (from..=to).contains(&day).then(|| Off {
                from: day,
                to: day,
                name: clip(event["title"].as_str().unwrap_or_default(), SHORT),
                regions: Vec::new(),
            })
        })
        .collect())
}

pub(super) async fn public(
    net: &Net,
    country: &str,
    region: &str,
    year: Option<i16>,
    tongue: Tongue,
    today: Date,
) -> Result<Option<Fact>, Failed> {
    let within = match year {
        Some(year) => (
            Date::new(year, 1, 1).map_err(|_| Failed)?,
            Date::new(year, 12, 31).map_err(|_| Failed)?,
        ),
        None => (today, today.saturating_add(1.year())),
    };
    let british_one = country == "GB";
    let mut off = if british_one {
        british(net, region, within).await?
    } else {
        open(net, "PublicHolidays", country, region, within, tongue).await?
    };
    if off.is_empty() {
        return Ok(None);
    }
    let mut fact = if british_one {
        Fact {
            url: BRITISH_PAGE.to_owned(),
            from: vec![Credit::new(
                "GOV.UK, Open Government Licence v3.0",
                BRITISH_PAGE,
            )],
            ..Fact::default()
        }
    } else {
        Fact {
            url: OPEN_PAGE.to_owned(),
            from: vec![Credit::new("OpenHolidays API, ODbL", OPEN_PAGE)],
            ..Fact::default()
        }
    };
    let what = tongue.pick("Public holidays", "Dni wolne od pracy", "Feiertage");
    match year {
        None => fact.name = title("{}", country, region, tongue),
        Some(year) => {
            fact.name = format!("{} {year}", title(what, country, region, tongue));
            let count = off.len();
            fact.is = match tongue {
                Tongue::En => format!("{count} days off"),
                Tongue::Pl => format!("dni wolne: {count}"),
                Tongue::De => format!("{count} Feiertage"),
            };
            // More than fit are told: those on a Sunday give way first.
            if count > MAX_DAYS {
                let sunday = |o: &Off| o.from.weekday() == jiff::civil::Weekday::Sunday;
                let names: Vec<&str> = off
                    .iter()
                    .filter(|o| sunday(o))
                    .map(|o| o.name.as_str())
                    .collect();
                let label = tongue.pick("On Sundays", "W niedziele", "An Sonntagen");
                fact.rows
                    .push((label.to_owned(), clip(&names.join(", "), SHORT)));
                off.retain(|o| !sunday(o));
            }
        }
    }
    if country == "PL" {
        fact.rows.extend(shops::closed_on_holidays(tongue));
    }
    fact.rows.truncate(MAX_ROWS);
    fact.days = off
        .into_iter()
        .take(MAX_DAYS)
        .map(|o| (written(o.from, o.to), o.name))
        .collect();
    Ok(Some(fact))
}

pub(super) async fn school(
    net: &Net,
    country: &str,
    region: &str,
    which: &str,
    tongue: Tongue,
    today: Date,
) -> Result<Option<Fact>, Failed> {
    // The government's list holds no school's holidays.
    if country == "GB" {
        return Ok(None);
    }
    let within = (today, today.saturating_add(14.months()));
    let mut off = open(net, "SchoolHolidays", country, region, within, tongue).await?;
    off.retain(|o| match which {
        "winter" => matches!(o.from.month(), 1 | 2),
        "summer" => matches!(o.from.month(), 6..=8),
        _ => true,
    });
    let Some(first) = off.first() else {
        return Ok(None);
    };
    let mut fact = Fact {
        name: title("{}", country, region, tongue),
        url: OPEN_PAGE.to_owned(),
        from: vec![Credit::new("OpenHolidays API, ODbL", OPEN_PAGE)],
        ..Fact::default()
    };
    // Without a region they may differ: then each region's dates are told.
    if region.is_empty() && !first.regions.is_empty() {
        let same = first.name.clone();
        fact.name = title(&same, country, region, tongue);
        fact.is = tongue
            .pick(
                "it depends on the region",
                "zależy od województwa",
                "je nach Bundesland",
            )
            .to_owned();
        fact.rows = off
            .iter()
            .filter(|o| o.name == same && !o.regions.is_empty())
            .take(MAX_ROWS)
            .map(|o| (o.regions.join(", "), tongue.span(o.from, o.to)))
            .collect();
        return Ok(Some(fact));
    }
    fact.days = off
        .into_iter()
        .take(MAX_DAYS)
        .map(|o| (written(o.from, o.to), o.name))
        .collect();
    Ok(Some(fact))
}
