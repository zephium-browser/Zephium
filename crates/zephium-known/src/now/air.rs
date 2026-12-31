//! The air now, from the nearest station: Germany's by the Umweltbundesamt
//! (dl-de/by-2-0), Poland's by GIOŚ. Other countries' are not asked for, and
//! a reading hours old is not told as now.

use std::collections::HashMap;

use jiff::{civil::DateTime, tz::TimeZone, Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zephium_core::thing::{Credit, Fact};

use crate::{
    kept,
    net::{self, Failed, Net},
    places::{self, Place},
    say::Tongue,
    wiki::clip,
    Known, DAY,
};

const UBA: &str = "https://luftdaten.umweltbundesamt.de/api/air-data/v4";
const UBA_PAGE: &str = "https://www.umweltbundesamt.de/daten/luft/luftdaten";
const GIOS: &str = "https://api.gios.gov.pl/pjp-api/v1/rest";
const GIOS_PAGE: &str = "https://powietrze.gios.gov.pl";
const FAR_KM: f64 = 25.0;
const OLD: i64 = 6 * super::HOUR;
/// Stations asked before the town is given up.
const TRIED: usize = 2;

#[derive(Serialize, Deserialize)]
struct Station {
    id: u64,
    name: String,
    lat: f64,
    lon: f64,
    /// Away from roads and works, and so as the town breathes.
    background: bool,
}

/// What a station last measured: the worst class, each pollutant, and when.
struct Reading {
    class: usize,
    rows: Vec<(String, String)>,
    at: Timestamp,
}

/// The names of the classes, from the best.
const UBA_CLASSES: [[&str; 3]; 5] = [
    ["very good", "bardzo dobra", "sehr gut"],
    ["good", "dobra", "gut"],
    ["moderate", "umiarkowana", "mäßig"],
    ["poor", "zła", "schlecht"],
    ["very poor", "bardzo zła", "sehr schlecht"],
];
const GIOS_CLASSES: [[&str; 3]; 6] = [
    ["very good", "bardzo dobra", "sehr gut"],
    ["good", "dobra", "gut"],
    ["moderate", "umiarkowana", "mäßig"],
    ["fair", "dostateczna", "ausreichend"],
    ["poor", "zła", "schlecht"],
    ["very poor", "bardzo zła", "sehr schlecht"],
];
/// The Umweltbundesamt's numbers for what it measures.
const POLLUTANTS: [(u64, &str); 5] = [(9, "PM2.5"), (1, "PM10"), (5, "NO₂"), (3, "O₃"), (4, "SO₂")];

pub(super) async fn now(known: &Known, town: &str, tongue: Tongue) -> Result<Option<Fact>, Failed> {
    let Some(place) = places::place(town) else {
        return Ok(None);
    };
    let german = place.country == "Germany";
    if !german && !(place.country == "Poland" && known.asks_gios) {
        return Ok(None);
    }
    let stations = stations(known, german).await?;
    let now = known.now();
    for station in nearest(&stations, &place) {
        let reading = if german {
            uba(&known.net, station.id, now, tongue).await?
        } else {
            gios(&known.net, station.id, tongue).await?
        };
        let Some(reading) = reading.filter(|r| now - r.at.as_second() <= OLD) else {
            continue;
        };
        let zone = if german {
            "Europe/Berlin"
        } else {
            "Europe/Warsaw"
        };
        let zone = TimeZone::get(zone).map_err(|_| Failed)?;
        let at = reading.at.to_zoned(zone);
        let classes: &[[&str; 3]] = if german { &UBA_CLASSES } else { &GIOS_CLASSES };
        let Some(class) = classes.get(reading.class) else {
            continue;
        };
        let (url, by) = if german {
            (UBA_PAGE, "Umweltbundesamt, dl-de/by-2-0")
        } else {
            (GIOS_PAGE, "GIOŚ")
        };
        let air = tongue.pick("Air", "Powietrze", "Luft");
        let at_time = tongue.pick("measured at", "pomiar z", "gemessen um");
        return Ok(Some(Fact {
            name: format!("{air}: {}", place.name),
            is: class[tongue as usize].to_owned(),
            also: format!(
                "{at_time} {:02}:{:02}, {}",
                at.hour(),
                at.minute(),
                station.name
            ),
            rows: reading.rows,
            url: url.to_owned(),
            from: vec![Credit::new(by, url)],
            ..Fact::default()
        }));
    }
    Ok(None)
}

/// The stations within reach of a town, those that speak for it first.
fn nearest<'a>(stations: &'a [Station], place: &Place) -> impl Iterator<Item = &'a Station> {
    let mut near: Vec<(bool, f64, &Station)> = stations
        .iter()
        .filter_map(|station| {
            let north = (station.lat - place.lat) * 111.0;
            let east = (station.lon - place.lon) * 111.0 * place.lat.to_radians().cos();
            let far = north.hypot(east);
            (far <= FAR_KM).then_some((!station.background, far, station))
        })
        .collect();
    near.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    near.into_iter().take(TRIED).map(|(.., station)| station)
}

async fn stations(known: &Known, german: bool) -> Result<Vec<Station>, Failed> {
    let key = kept::key(&("stations", german));
    let now = known.now();
    if let Some((stations, true)) = known.kept.get::<Vec<Station>>(&key, now) {
        return Ok(stations);
    }
    let url = if german {
        net::url(
            &format!("{UBA}/stations/json"),
            &[("lang", "en"), ("use", "airquality")],
        )?
    } else {
        net::url(&format!("{GIOS}/station/findAll"), &[("size", "500")])?
    };
    let reply: Value = known.net.json(&url).await?.ok_or(Failed)?;
    let stations: Vec<Station> = if german {
        reply["data"]
            .as_object()
            .into_iter()
            .flat_map(|all| all.values())
            // The sixth field is the day the station closed.
            .filter(|row| row[6].is_null())
            .filter_map(|row| {
                Some(Station {
                    id: row[0].as_str()?.parse().ok()?,
                    name: clip(row[2].as_str()?, 80),
                    lon: row[7].as_str()?.parse().ok()?,
                    lat: row[8].as_str()?.parse().ok()?,
                    background: row[16].as_str() == Some("background"),
                })
            })
            .collect()
    } else {
        reply["Lista stacji pomiarowych"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                Some(Station {
                    id: row["Identyfikator stacji"].as_u64()?,
                    name: clip(row["Nazwa stacji"].as_str()?, 80),
                    lat: row["WGS84 φ N"].as_str()?.parse().ok()?,
                    lon: row["WGS84 λ E"].as_str()?.parse().ok()?,
                    background: true,
                })
            })
            .collect()
    };
    if stations.is_empty() {
        return Err(Failed);
    }
    known.kept.put(&key, &stations, now + 7 * DAY);
    Ok(stations)
}

/// A time as the sources write it, in the zone they keep.
fn moment(written: &str, zone: &str) -> Option<Timestamp> {
    let time: DateTime = written.replacen(' ', "T", 1).parse().ok()?;
    let zone = TimeZone::get(zone).ok()?;
    Some(time.to_zoned(zone).ok()?.timestamp())
}

#[derive(Deserialize)]
struct Hours {
    #[serde(default)]
    data: HashMap<String, HashMap<String, Vec<Value>>>,
}

async fn uba(net: &Net, station: u64, now: i64, tongue: Tongue) -> Result<Option<Reading>, Failed> {
    let today = Timestamp::from_second(now)
        .map_err(|_| Failed)?
        .to_zoned(TimeZone::get("Europe/Berlin").map_err(|_| Failed)?)
        .date();
    let before = today.checked_sub(1.day()).map_err(|_| Failed)?;
    let url = net::url(
        &format!("{UBA}/airquality/json"),
        &[
            ("date_from", &before.to_string()),
            ("date_to", &today.to_string()),
            ("time_from", "1"),
            ("time_to", "24"),
            ("station", &station.to_string()),
            ("lang", "en"),
        ],
    )?;
    let reply: Hours = net.json(&url).await?.ok_or(Failed)?;
    // Each hour by when it began: its end, its class, whether all is in, and
    // then [pollutant, value, class, share] for each.
    let newest = reply
        .data
        .into_values()
        .flatten()
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((began, hour)) = newest else {
        return Ok(None);
    };
    let (Some(began), Some(class)) = (
        moment(&began, "Europe/Berlin"),
        hour.get(1).and_then(Value::as_u64),
    ) else {
        return Ok(None);
    };
    let measured: Vec<(u64, f64, u64)> = hour
        .iter()
        .skip(3)
        .filter_map(|one| Some((one[0].as_u64()?, one[1].as_f64()?, one[2].as_u64()?)))
        .collect();
    let rows = POLLUTANTS
        .iter()
        .filter_map(|(number, name)| {
            let (_, value, class) = measured.iter().find(|m| m.0 == *number)?;
            let class = UBA_CLASSES.get(*class as usize)?[tongue as usize];
            Some(((*name).to_owned(), format!("{value} µg/m³, {class}")))
        })
        .collect();
    Ok(Some(Reading {
        class: class as usize,
        rows,
        at: began.checked_add(1.hour()).map_err(|_| Failed)?,
    }))
}

async fn gios(net: &Net, station: u64, tongue: Tongue) -> Result<Option<Reading>, Failed> {
    let url = net::url(&format!("{GIOS}/aqindex/getIndex/{station}"), &[])?;
    let reply: Value = net.json(&url).await?.ok_or(Failed)?;
    let index = &reply["AqIndex"];
    let written = index
        ["Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika st"]
        .as_str()
        .and_then(|at| moment(at, "Europe/Warsaw"));
    let (Some(at), Some(class)) = (written, index["Wartość indeksu"].as_u64()) else {
        return Ok(None);
    };
    let rows = ["PM2.5", "PM10", "NO2", "O3", "SO2"]
        .iter()
        .filter_map(|name| {
            let class = index[format!("Wartość indeksu dla wskaźnika {name}")].as_u64()?;
            let class = GIOS_CLASSES.get(class as usize)?[tongue as usize];
            Some(((*name).to_owned(), class.to_owned()))
        })
        .collect();
    Ok(Some(Reading {
        class: class as usize,
        rows,
        at,
    }))
}
