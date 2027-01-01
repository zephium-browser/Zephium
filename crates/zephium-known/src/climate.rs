//! What is usual in a town, from the climate table on its page of the English
//! Wikipedia (CC BY-SA 4.0). Two requests: one for the page's headings and
//! where it says it is, one for the section with the table.

use std::{cmp::Reverse, collections::HashMap};

use jiff::{civil::Date, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    find::SAME_TOWN_KM,
    kept,
    net::{self, Failed},
    places,
    wiki::plain,
    words::fold,
    Known, DAY,
};

const API: &str = "https://en.wikipedia.org/w/api.php";
const PAGE: &str = "https://en.wikipedia.org/wiki";
const TABLE_KEPT: i64 = 90 * DAY;
/// A page with no table may have one tomorrow.
const NONE_KEPT: i64 = DAY;
const LENGTHS: [f32; 12] = [
    31.0, 28.25, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Month {
    pub high: f32,
    pub low: f32,
    /// The share of its days with rain.
    pub rain: Option<f32>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Usual {
    /// The page it is from.
    pub url: String,
    months: [Month; 12],
}

impl Usual {
    /// A month's numbers stand at its middle; between two middles they go
    /// evenly from one to the other.
    pub fn on(&self, day: Date) -> Option<Month> {
        let middle = |of: Date| (f32::from(of.days_in_month()) + 1.0) / 2.0;
        let (at, mid) = (f32::from(day.day()), middle(day));
        let (other, share) = if at < mid {
            let other = day.first_of_month().checked_sub(1.day()).ok()?;
            let apart = f32::from(other.days_in_month()) - middle(other) + mid;
            (other, (mid - at) / apart)
        } else {
            let other = day.last_of_month().checked_add(1.day()).ok()?;
            let apart = f32::from(day.days_in_month()) - mid + middle(other);
            (other, (at - mid) / apart)
        };
        let this = self.month(day)?;
        let other = self.month(other)?;
        let between = |a: f32, b: f32| a + (b - a) * share;
        Some(Month {
            high: between(this.high, other.high),
            low: between(this.low, other.low),
            rain: this.rain.map(|a| between(a, other.rain.unwrap_or(a))),
        })
    }

    fn month(&self, day: Date) -> Option<Month> {
        let number = usize::try_from(day.month() - 1).ok()?;
        self.months.get(number).copied()
    }
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    parse: Option<Parsed>,
}

#[derive(Deserialize)]
struct Parsed {
    title: String,
    #[serde(default)]
    sections: Vec<Section>,
    #[serde(default)]
    properties: HashMap<String, Value>,
    #[serde(default)]
    headhtml: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Section {
    index: String,
    line: String,
}

#[derive(Deserialize)]
struct At {
    lat: f64,
    lon: f64,
}

/// `page` is the article to ask for, `town` the name a table is to carry and
/// `at` where the town is. None where the page is not certainly of this town or
/// has no table that can be used.
pub(crate) async fn of(
    known: &Known,
    page: &str,
    town: &str,
    at: (f64, f64),
) -> Result<Option<Usual>, Failed> {
    let now = known.now();
    let spot = (format!("{:.2}", at.0), format!("{:.2}", at.1));
    let key = kept::key(&("climate/1", page, town, spot));
    if let Some((held, true)) = known.kept.get::<Option<Usual>>(&key, now) {
        return Ok(held);
    }
    let usual = ask(known, page, town, at).await?;
    let life = if usual.is_some() {
        TABLE_KEPT
    } else {
        NONE_KEPT
    };
    known.kept.put(&key, &usual, now + life);
    Ok(usual)
}

async fn ask(
    known: &Known,
    page: &str,
    town: &str,
    at: (f64, f64),
) -> Result<Option<Usual>, Failed> {
    let Some(head) = parse(known, page, &[("prop", "sections|properties|headhtml")]).await? else {
        return Ok(None);
    };
    // A page of a person or of a list of namesakes stands nowhere near.
    let here = position(&head.headhtml)
        .is_some_and(|stands| places::kilometres(at, stands) < SAME_TOWN_KM);
    if !here || head.properties.contains_key("disambiguation") {
        return Ok(None);
    }
    let Some(section) = section(&head.sections) else {
        return Ok(None);
    };
    let what = [
        ("prop", "text"),
        ("section", section),
        ("disablelimitreport", "1"),
        ("disableeditsection", "1"),
    ];
    let Some(body) = parse(known, &head.title, &what).await? else {
        return Ok(None);
    };
    let Some(months) = table(&body.text, town) else {
        return Ok(None);
    };
    let url = net::under(PAGE, &head.title.replace(' ', "_"))?.into();
    Ok(Some(Usual { url, months }))
}

/// None where there is no such page.
async fn parse(known: &Known, page: &str, what: &[(&str, &str)]) -> Result<Option<Parsed>, Failed> {
    let mut query = vec![
        ("action", "parse"),
        ("format", "json"),
        ("formatversion", "2"),
        ("redirects", "1"),
        ("page", page),
    ];
    query.extend_from_slice(what);
    let reply: Option<Reply> = known.net.json(&net::url(API, &query)?).await?;
    Ok(reply.and_then(|reply| reply.parse))
}

/// Where the page says it stands, which its head carries for its scripts.
fn position(head: &str) -> Option<(f64, f64)> {
    const MARK: &str = "\"wgCoordinates\":";
    let rest = &head[head.find(MARK)? + MARK.len()..];
    let at: At = serde_json::Deserializer::from_str(rest)
        .into_iter()
        .next()?
        .ok()?;
    Some((at.lat, at.lon))
}

/// The section the table is likeliest in. Those that a template brings have no
/// number of their own and cannot be asked for.
fn section(sections: &[Section]) -> Option<&str> {
    let named = |word: &str| {
        sections.iter().find(|section| {
            let line = fold(&plain(&section.line));
            line.contains(word) && !line.contains("change") && section.index.parse::<u32>().is_ok()
        })
    };
    named("climate")
        .or_else(|| named("geography"))
        .map(|section| section.index.as_str())
}

/// Of the whole tables, those that carry the town's name go first, and of
/// those one that counts rainy days; else the one that stands highest.
fn table(html: &str, town: &str) -> Option<[Month; 12]> {
    let html = without(&without(html, "style"), "script");
    let town = fold(town);
    let worth = |(title, months): &(String, [Month; 12])| {
        let rain = months.iter().all(|month| month.rain.is_some());
        (fold(title).contains(&town), rain)
    };
    html.split("<table")
        .skip(1)
        .filter_map(|chunk| read(chunk.split("</table>").next()?))
        // The first of equals.
        .min_by_key(|table| Reverse(worth(table)))
        .map(|(_, months)| months)
}

/// One table: what stands above its months, and the months.
fn read(table: &str) -> Option<(String, [Month; 12])> {
    let mut parts = table.split("<tr");
    let mut title = parts.next().map(said).unwrap_or_default();
    let mut rows = parts.map(cells);
    loop {
        let row = rows.next()?;
        if row.len() > 12 && row[1].starts_with("Jan") && row[12].starts_with("Dec") {
            break;
        }
        title.extend(row.iter().flat_map(|cell| [" ", cell]));
    }
    let (mut highs, mut lows) = (None, None);
    let mut rains: Option<(u8, [Option<f32>; 12])> = None;
    for row in rows {
        let Some((label, values)) = row.split_first().filter(|(_, v)| v.len() >= 12) else {
            continue;
        };
        let label = label.to_lowercase();
        let of = |daily: &str, short: &str| {
            !label.contains("record") && (label.contains(daily) || label.contains(short))
        };
        if of("daily maximum", "average high") {
            highs = highs.or_else(|| temperatures(&label, values));
        } else if of("daily minimum", "average low") {
            lows = lows.or_else(|| temperatures(&label, values));
        } else if let Some(rank) = counts_rain(&label)
            && rains.is_none_or(|(held, _)| rank < held)
        {
            let days =
                std::array::from_fn(|i| number(&values[i]).filter(|d| (0.0..=31.0).contains(d)));
            rains = Some((rank, days));
        }
    }
    let (highs, lows) = (highs?, lows?);
    if (0..12).any(|i| lows[i] > highs[i]) {
        return None;
    }
    let months = std::array::from_fn(|i| Month {
        high: highs[i],
        low: lows[i],
        rain: rains
            .and_then(|(_, days)| days[i])
            .map(|days| (days / LENGTHS[i]).min(1.0)),
    });
    Some((title, months))
}

/// How much a row of rainy days is wanted, the least first: days of a
/// millimetre or more, then of any precipitation, then of rain alone.
fn counts_rain(label: &str) -> Option<u8> {
    let rain = label.contains("rainy days") || label.contains("rain days");
    let any = label.contains("precipitation days");
    if !(rain || any) || label.contains("snow") {
        return None;
    }
    let close: String = label.split_whitespace().collect();
    let millimetre = ["≥1mm", "≥1.0mm", "≥0.04in", "≥0.039in"]
        .iter()
        .any(|mark| close.contains(mark));
    Some(if millimetre {
        0
    } else if any {
        1
    } else {
        2
    })
}

/// Twelve temperatures in °C, from a row that says which unit comes first:
/// "°C (°F)" or "°F (°C)".
fn temperatures(label: &str, values: &[String]) -> Option<[f32; 12]> {
    let (celsius, fahrenheit) = (label.find("°c"), label.find("°f"));
    let fahrenheit_first = match (celsius, fahrenheit) {
        (Some(c), Some(f)) => f < c,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (None, None) => return None,
    };
    let mut degrees = [0.0; 12];
    for (slot, value) in degrees.iter_mut().zip(values) {
        let (first, second) = match value.split_once('(') {
            Some((first, second)) => (first, second.split(')').next()),
            None => (value.as_str(), None),
        };
        let read = match second.filter(|_| fahrenheit_first && celsius.is_some()) {
            Some(second) => number(second)?,
            None if fahrenheit_first => (number(first)? - 32.0) / 1.8,
            None => number(first)?,
        };
        *slot = Some(read).filter(|read| (-60.0..=60.0).contains(read))?;
    }
    Some(degrees)
}

fn number(written: &str) -> Option<f32> {
    let written = written.trim().replace('−', "-").replace(',', "");
    if written.eq_ignore_ascii_case("trace") {
        return Some(0.0);
    }
    written
        .parse()
        .ok()
        .filter(|number: &f32| number.is_finite())
}

/// The words of each cell of a row.
fn cells(row: &str) -> Vec<String> {
    row.split("</td>")
        .flat_map(|piece| piece.split("</th>"))
        .filter_map(|piece| {
            let (open, _) = piece.rmatch_indices("<t").find(|(at, _)| {
                let mut rest = piece[at + 2..].chars();
                matches!(rest.next(), Some('d' | 'h'))
                    && rest.next().is_some_and(|c| c == '>' || c.is_whitespace())
            })?;
            let (_, inside) = piece[open..].split_once('>')?;
            Some(said(inside))
        })
        .collect()
}

/// A piece of a page as its words, without the marks of footnotes.
fn said(html: &str) -> String {
    let text = plain(html);
    let mut pieces = text.split('[');
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out.push_str(piece.split_once(']').map_or("", |(_, after)| after));
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The page without these elements and what is in them.
fn without(html: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut pieces = html.split(open.as_str());
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out.push_str(
            piece
                .split_once(close.as_str())
                .map_or("", |(_, after)| after),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIGH: &str = "Mean daily maximum °C (°F)";
    const LOW: &str = "Mean daily minimum °C (°F)";

    fn row(label: &str, values: [&str; 12]) -> String {
        let cells: String = values.iter().map(|v| format!("<td>{v}</td>")).collect();
        format!("<tr><th>{label}</th>{cells}<td>0</td></tr>")
    }

    fn made(title: &str, rows: &[String]) -> String {
        let months: String = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec Year"
            .split(' ')
            .map(|month| format!("<th>{month}</th>"))
            .collect();
        format!(
            "<table><tr><th colspan=\"14\">{title}</th></tr><tr><th>Month</th>{months}</tr>{}</table>",
            rows.concat()
        )
    }

    fn of(title: &str, high: &str, low: &str) -> String {
        made(title, &[row(HIGH, [high; 12]), row(LOW, [low; 12])])
    }

    #[test]
    fn marks_and_signs_are_read_past() {
        let mut days = ["3"; 12];
        (days[0], days[1], days[2]) = ("trace", "", "1,0");
        let html = made(
            "Climate data for Here<sup>[a]</sup>",
            &[
                row("Record high °C (°F)", ["50"; 12]),
                row("Mean maximum °C (°F)", ["40"; 12]),
                row(
                    HIGH,
                    ["<style>td{}</style>−1.5<br />(29.3)<sup>[1]</sup>"; 12],
                ),
                row("Average low °F", ["14"; 12]),
                row("Average snowy days (≥ 1.0 cm)", ["9"; 12]),
                row("Average precipitation days (≥ 0.1 mm)", ["20"; 12]),
                row("Average rainy days (≥&#160;1.0&#160;mm)", days),
            ],
        );
        let months = table(&html, "Here").unwrap();
        assert_eq!((months[0].high, months[0].low), (-1.5, -10.0));
        assert_eq!(months[0].rain, Some(0.0));
        assert_eq!(months[1].rain, None);
        assert_eq!(months[3].rain, Some(0.1));
    }

    #[test]
    fn a_table_that_cannot_be_so_is_none() {
        assert_eq!(table(&of("", "1", "2"), "Here"), None);
        assert_eq!(table(&of("", "61", "2"), "Here"), None);
        assert_eq!(table(&of("", "", "2"), "Here"), None);
        assert_eq!(table(&made("", &[row(HIGH, ["3"; 12])]), "Here"), None);
        assert_eq!(
            table("<p>Mild and wet.</p><table><tr></tr></table>", "Here"),
            None
        );
        assert_eq!(table("<table><tr><th>é<td", "Here"), None);
    }

    #[test]
    fn the_table_that_names_the_town_goes_first() {
        let airport = of("Climate data for the airport", "10", "1");
        let town = of("Climate data for Kraków-Balice", "12", "1");
        let high = |html: &str, town| table(html, town).unwrap()[0].high;
        assert_eq!(high(&format!("{airport}{town}"), "Kraków"), 12.0);
        assert_eq!(high(&format!("{airport}{town}"), "Gdańsk"), 10.0);
        let counted = made(
            "Climate data for Kraków Airport",
            &[
                row(HIGH, ["14"; 12]),
                row(LOW, ["1"; 12]),
                row("Average rainy days", ["9"; 12]),
            ],
        );
        assert_eq!(high(&format!("{town}{counted}"), "Kraków"), 14.0);
        assert_eq!(high(&format!("{airport}{town}{airport}"), "Kraków"), 12.0);
    }
}
