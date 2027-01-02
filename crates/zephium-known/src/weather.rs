//! The weather of a place: MET Norway's forecast for the days it reaches
//! (CC BY 4.0) where [`FORECAST_ON`], and otherwise what is usual then: from
//! the climate table of the town's Wikipedia page, and where there is none
//! from the ten years before by NASA POWER. No two are ever mixed.

use std::{collections::BTreeMap, pin::pin, time::Duration};

use futures_util::future::{select, Either};
use jiff::{civil::Date, tz, tz::TimeZone, Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use tokio::time::{timeout, timeout_at, Instant};
use zephium_core::thing::{Credit, Day, Sky, Weather};

use crate::{
    climate::{self, Usual},
    kept,
    net::{self, Failed},
    places::Place,
    Known, DAY,
};

pub(crate) const MAX_DAYS: i32 = 16;
/// Where the forecast is asked, in one place so that it can be moved.
const FORECAST: &str = "https://api.met.no/weatherapi/locationforecast/2.0/complete";
/// Off until the source's terms are accepted for this program.
pub(crate) const FORECAST_ON: bool = false;
/// How many days ahead a forecast can reach.
const AHEAD: i32 = 9;
const FORECAST_LEAST: i64 = 30 * 60;
const USUAL_KEPT: i64 = 60 * DAY;
const YEARS: i16 = 10;
/// Days on either side of a date that are counted as that time of year.
const AROUND: i8 = 3;
/// How long the table is waited for before the years are asked beside it.
const TABLE_ALONE: Duration = Duration::from_millis(1500);
/// The table is given up this long before the whole answer is, so that the
/// years' answer still arrives.
const SPARE: Duration = Duration::from_millis(500);

pub(crate) struct Spot {
    name: String,
    /// The encyclopedia's page to look on for its climate.
    page: String,
    lat: f64,
    lon: f64,
    zone: TimeZone,
}

impl From<Place> for Spot {
    fn from(place: Place) -> Self {
        let zone = TimeZone::get(&place.zone).unwrap_or_else(|_| solar(place.lon));
        let page = match place.state.as_str() {
            "" => place.name.clone(),
            state => format!("{}, {state}", place.name),
        };
        Self {
            page,
            name: place.name,
            lat: place.lat,
            lon: place.lon,
            zone,
        }
    }
}

impl Spot {
    /// A place only its position is known of: its clock is the sun's.
    pub fn at(name: String, (lat, lon): (f64, f64)) -> Self {
        Self {
            page: name.clone(),
            name,
            lat,
            lon,
            zone: solar(lon),
        }
    }
}

fn solar(lon: f64) -> TimeZone {
    let hours = (lon / 15.0).round().clamp(-12.0, 12.0) as i8;
    tz::offset(hours).to_time_zone()
}

/// A position as sent: two places, which is about a kilometre.
fn degrees(value: f64) -> String {
    format!("{value:.2}")
}

pub(crate) async fn of(
    known: &Known,
    spot: &Spot,
    from: Date,
    to: Date,
    deadline: Instant,
) -> Result<Weather, Failed> {
    let now = known.now();
    let today = Timestamp::from_second(now)
        .map_err(|_| Failed)?
        .to_zoned(spot.zone.clone())
        .date();
    let wanted: Vec<Date> = from.series(1.day()).take_while(|day| *day <= to).collect();
    let near =
        known.forecast && from >= today && today.until(to).map_err(|_| Failed)?.get_days() <= AHEAD;
    if near {
        let forecast = forecast(known, spot, now).await?;
        let days: Vec<Day> = wanted
            .iter()
            .filter_map(|day| {
                let date = day.to_string();
                forecast.days.iter().find(|d| d.date == date).cloned()
            })
            .collect();
        if days.len() == wanted.len() {
            let page = format!(
                "https://www.yr.no/en/forecast/daily-table/{},{}",
                degrees(spot.lat),
                degrees(spot.lon)
            );
            return Ok(answer(
                spot,
                days,
                false,
                Credit::new("MET Norway", page),
                now,
            ));
        }
    }
    let table = async {
        let table = climate::of(known, &spot.page, &spot.name, (spot.lat, spot.lon));
        let usual = timeout_at(deadline - SPARE, table).await.ok()?.ok()??;
        let days = tabled(&usual, &wanted)?;
        let credit = Credit::new("Wikipedia, CC BY-SA 4.0", usual.url);
        Some(answer(spot, days, true, credit, now))
    };
    let years = async {
        let days = years(known, spot, &wanted, today, from, to).await?;
        let page = "https://power.larc.nasa.gov/data-access-viewer/";
        let credit = Credit::new("NASA POWER", page);
        Ok(answer(spot, days, true, credit, now))
    };
    let mut table = pin!(table);
    match timeout(TABLE_ALONE, &mut table).await {
        Ok(Some(told)) => Ok(told),
        Ok(None) => years.await,
        // It is slow: the years are asked beside it, and it still goes first.
        Err(_) => match select(table, pin!(years)).await {
            Either::Left((Some(told), _)) => Ok(told),
            Either::Left((None, years)) => years.await,
            Either::Right((years, table)) => table.await.map_or(years, Ok),
        },
    }
}

fn tabled(usual: &Usual, wanted: &[Date]) -> Option<Vec<Day>> {
    wanted
        .iter()
        .map(|day| {
            let month = usual.on(*day)?;
            Some(Day {
                date: day.to_string(),
                low: tenth(month.low),
                high: tenth(month.high),
                rain: month.rain,
                sky: usual_sky(month.rain, month.high),
            })
        })
        .collect()
}

/// NASA POWER's answer for these days, kept or asked.
async fn years(
    known: &Known,
    spot: &Spot,
    wanted: &[Date],
    today: Date,
    from: Date,
    to: Date,
) -> Result<Vec<Day>, Failed> {
    let now = known.now();
    let key = kept::key(&(
        "usual/2",
        degrees(spot.lat),
        degrees(spot.lon),
        from.to_string(),
        to.to_string(),
    ));
    if let Some((days, true)) = known.kept.get::<Vec<Day>>(&key, now) {
        return Ok(days);
    }
    let days = measured(known, spot, wanted, today).await?;
    known.kept.put(&key, &days, now + USUAL_KEPT);
    Ok(days)
}

fn usual_sky(rain: Option<f32>, high: f32) -> Sky {
    match rain {
        Some(rain) if rain > 0.5 && high < 1.0 => Sky::Snow,
        Some(rain) if rain > 0.5 => Sky::Rain,
        _ => Sky::Broken,
    }
}

fn answer(spot: &Spot, days: Vec<Day>, usual: bool, from: Credit, asked: i64) -> Weather {
    Weather {
        place: spot.name.clone(),
        at: Some((spot.lat, spot.lon)),
        days,
        usual,
        from,
        asked,
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Forecast {
    days: Vec<Day>,
    expires: i64,
    modified: Option<String>,
}

async fn forecast(known: &Known, spot: &Spot, now: i64) -> Result<Forecast, Failed> {
    // Four decimals are the most the source takes.
    let (lat, lon) = (format!("{:.4}", spot.lat), format!("{:.4}", spot.lon));
    let key = kept::key(&("forecast", &lat, &lon));
    let held = match known.kept.get::<Forecast>(&key, now) {
        Some((held, _)) if now < held.expires => return Ok(held),
        held => held.map(|(held, _)| held),
    };
    let url = net::url(FORECAST, &[("lat", &lat), ("lon", &lon)])?;
    let since = held.as_ref().and_then(|h| h.modified.as_deref());
    let reply = known.net.get(&url, since).await?;
    let expires = reply
        .expires
        .unwrap_or(0)
        .clamp(now + FORECAST_LEAST, now + DAY);
    let forecast = match (reply.status, held) {
        (304, Some(held)) => Forecast { expires, ..held },
        (200, _) => Forecast {
            days: days(&reply.body, &spot.zone)?,
            expires,
            modified: reply.modified,
        },
        _ => return Err(Failed),
    };
    // Kept past its time, so that it can be asked for only if it changed.
    known.kept.put(&key, &forecast, now + DAY);
    Ok(forecast)
}

#[derive(Deserialize)]
struct Met {
    properties: Properties,
}

#[derive(Deserialize)]
struct Properties {
    timeseries: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    time: String,
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    instant: Block,
    next_1_hours: Option<Block>,
    next_6_hours: Option<Block>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(default)]
    summary: Summary,
    #[serde(default)]
    details: Details,
}

#[derive(Default, Deserialize)]
struct Summary {
    #[serde(default)]
    symbol_code: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Details {
    air_temperature: Option<f32>,
    air_temperature_min: Option<f32>,
    air_temperature_max: Option<f32>,
    precipitation_amount: Option<f32>,
    probability_of_precipitation: Option<f32>,
}

#[derive(Default)]
struct Gathered {
    temperatures: Vec<f32>,
    rain: f32,
    chance: Option<f32>,
    /// Symbols of the hours people are about, and of the rest.
    daytime: Vec<String>,
    other: Vec<String>,
}

/// The series, hour by hour at first and then in steps of six hours, as days
/// of the place's own clock.
fn days(body: &[u8], zone: &TimeZone) -> Result<Vec<Day>, Failed> {
    let met: Met = serde_json::from_slice(body).map_err(|_| Failed)?;
    let mut days: BTreeMap<Date, Gathered> = BTreeMap::new();
    for step in met.properties.timeseries {
        let time: Timestamp = step.time.parse().map_err(|_| Failed)?;
        let at = time.to_zoned(zone.clone());
        if let Some(t) = step.data.instant.details.air_temperature {
            days.entry(at.date()).or_default().temperatures.push(t);
        }
        // A step's block is the hour or the six hours that follow it; it
        // belongs where its middle falls.
        let (block, hours) = match (step.data.next_1_hours, step.data.next_6_hours) {
            (Some(hour), _) => (hour, 1),
            (None, Some(six)) => (six, 6),
            (None, None) => continue,
        };
        let middle = time
            .checked_add((hours * 30).minutes())
            .map_err(|_| Failed)?
            .to_zoned(zone.clone());
        let day = days.entry(middle.date()).or_default();
        let details = block.details;
        day.temperatures.extend(details.air_temperature_min);
        day.temperatures.extend(details.air_temperature_max);
        day.rain += details.precipitation_amount.unwrap_or(0.0);
        if let Some(chance) = details.probability_of_precipitation {
            day.chance = Some(day.chance.unwrap_or(0.0).max(chance / 100.0));
        }
        if (8..20).contains(&middle.hour()) {
            day.daytime.push(block.summary.symbol_code);
        } else {
            day.other.push(block.summary.symbol_code);
        }
    }
    let first = days.keys().next().copied();
    Ok(days
        .into_iter()
        // A later day that only its night is known of is not told.
        .filter(|(date, day)| Some(*date) == first || !day.daytime.is_empty())
        .filter(|(_, day)| !day.temperatures.is_empty())
        .map(|(date, day)| {
            let low = day.temperatures.iter().copied().fold(f32::MAX, f32::min);
            let high = day.temperatures.iter().copied().fold(f32::MIN, f32::max);
            let symbols = if day.daytime.is_empty() {
                &day.other
            } else {
                &day.daytime
            };
            Day {
                date: date.to_string(),
                low: tenth(low),
                high: tenth(high),
                rain: Some(day.chance.unwrap_or_else(|| from_amount(day.rain))),
                sky: sky(symbols),
            }
        })
        .collect())
}

fn tenth(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

/// Where no chance is given, a rough one from how much is expected.
fn from_amount(millimetres: f32) -> f32 {
    match millimetres {
        mm if mm <= 0.0 => 0.05,
        mm if mm < 0.3 => 0.2,
        mm if mm < 1.0 => 0.45,
        mm if mm < 4.0 => 0.7,
        _ => 0.9,
    }
}

fn sky(symbols: &[String]) -> Sky {
    let share = |sign: &str| {
        symbols.iter().filter(|s| s.contains(sign)).count() as f32 / symbols.len().max(1) as f32
    };
    let wet = share("rain") + share("sleet") + share("snow");
    if share("thunder") > 0.0 {
        Sky::Storm
    } else if wet >= 0.25 {
        if share("snow") + share("sleet") > share("rain") {
            Sky::Snow
        } else {
            Sky::Rain
        }
    } else if share("fog") >= 0.34 {
        Sky::Fog
    } else {
        let cloud: f32 = symbols
            .iter()
            .map(
                |symbol| match symbol.split('_').next().unwrap_or_default() {
                    "clearsky" => 0.0,
                    "fair" => 1.0,
                    "partlycloudy" => 2.0,
                    _ => 3.0,
                },
            )
            .sum::<f32>()
            / symbols.len().max(1) as f32;
        match cloud {
            c if symbols.is_empty() || (1.25..2.5).contains(&c) => Sky::Broken,
            c if c < 1.25 => Sky::Clear,
            _ => Sky::Cloudy,
        }
    }
}

#[derive(Deserialize)]
struct Power {
    properties: Measured,
}

#[derive(Deserialize)]
struct Measured {
    parameter: Parameters,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct Parameters {
    t2m_min: BTreeMap<String, f32>,
    t2m_max: BTreeMap<String, f32>,
    prectotcorr: BTreeMap<String, f32>,
}

async fn measured(
    known: &Known,
    spot: &Spot,
    wanted: &[Date],
    today: Date,
) -> Result<Vec<Day>, Failed> {
    let last = today.year() - 1;
    let first = last - YEARS + 1;
    // A week more on both sides, for the days around the year's ends; the
    // newest days are not measured yet.
    let measured = today.checked_sub(7.days()).map_err(|_| Failed)?;
    let start = format!("{}1225", first - 1);
    let end = Date::new(last + 1, 1, 7)
        .map_err(|_| Failed)?
        .min(measured)
        .strftime("%Y%m%d")
        .to_string();
    let url = net::url(
        "https://power.larc.nasa.gov/api/temporal/daily/point",
        &[
            ("parameters", "T2M_MIN,T2M_MAX,PRECTOTCORR"),
            ("community", "RE"),
            ("longitude", &degrees(spot.lon)),
            ("latitude", &degrees(spot.lat)),
            ("start", &start),
            ("end", &end),
            ("format", "JSON"),
        ],
    )?;
    let power: Power = known.net.json(&url).await?.ok_or(Failed)?;
    let measured = power.properties.parameter;
    wanted
        .iter()
        .map(|day| like(&measured, *day, first, last).ok_or(Failed))
        .collect()
}

/// The averages of the days around this date in each of the years.
fn like(measured: &Parameters, day: Date, first: i16, last: i16) -> Option<Day> {
    let (mut lows, mut highs, mut rains) = (Vec::new(), Vec::new(), Vec::new());
    for year in first..=last {
        let same = Date::new(year, day.month(), day.day())
            .or_else(|_| Date::new(year, day.month(), 28))
            .ok()?;
        for off in -AROUND..=AROUND {
            let date = same.checked_add(i64::from(off).days()).ok()?;
            let date = date.strftime("%Y%m%d").to_string();
            // -999 stands for a day that was not measured.
            let read = |of: &BTreeMap<String, f32>| of.get(&date).copied().filter(|v| *v > -900.0);
            lows.extend(read(&measured.t2m_min));
            highs.extend(read(&measured.t2m_max));
            rains.extend(read(&measured.prectotcorr));
        }
    }
    let mean = |of: &[f32]| (!of.is_empty()).then(|| of.iter().sum::<f32>() / of.len() as f32);
    let (low, high) = (mean(&lows)?, mean(&highs)?);
    // A rainy day has a millimetre or more, as weather services count it: the
    // model behind these numbers has a trace of drizzle on very many days.
    let wet = rains.iter().filter(|mm| **mm >= 1.0).count();
    let rain = (!rains.is_empty()).then(|| wet as f32 / rains.len() as f32);
    Some(Day {
        date: day.to_string(),
        low: tenth(low),
        high: tenth(high),
        rain,
        sky: usual_sky(rain, high),
    })
}
