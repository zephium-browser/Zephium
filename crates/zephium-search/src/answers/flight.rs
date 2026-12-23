use super::{items, text, Url, Value};
use base64::Engine as _;
use jiff::civil::Date;

/// Who flies between two towns on the days the engine looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flights {
    pub all: Vec<Flight>,
    pub there: Option<Date>,
    pub back: Option<Date>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flight {
    pub airline: String,
    /// "Non-stop".
    pub stops: Option<String>,
    /// How long the shortest takes.
    pub time: Option<String>,
    /// What the cheapest costs.
    pub price: String,
    pub logo: Option<Url>,
    pub url: Url,
}

fn own(raw: &str, host: &str, path: &str) -> Option<Url> {
    let url = Url::parse(raw).ok().filter(|_| raw.len() <= 2048)?;
    let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty();
    let is_own = plain && url.host_str() == Some(host) && url.path().starts_with(path);
    is_own.then_some(url)
}

/// The address holds the days, each written as it is in a letter.
fn days(url: &Url) -> Vec<Date> {
    let raw = url.query_pairs().find(|(key, _)| key == "tfs");
    let raw = raw.map(|(_, raw)| raw.trim_end_matches('=').to_owned());
    let read = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let bytes = raw
        .and_then(|raw| read.decode(raw).ok())
        .unwrap_or_default();
    let day = |at: &[u8]| std::str::from_utf8(at).ok()?.parse::<Date>().ok();
    let mut days: Vec<Date> = bytes
        .windows(10)
        .filter(|at| at[4] == b'-' && at[7] == b'-')
        .filter_map(day)
        .collect();
    days.dedup();
    days
}

pub(super) fn read(row: &Value) -> Option<Flights> {
    let all = items(row, "all", 6, |one| {
        let line = text(one, "line", 160)?;
        let (airline, stops) = match line.split_once(" · ") {
            Some((airline, stops)) => (airline, Some(stops.to_owned())),
            None => (&*line, None),
        };
        let price = text(one, "price", 48)?;
        let from = price.find(|c: char| c.is_ascii_digit() || "$€£¥₹₩".contains(c))?;
        let logo = one.get("logo").and_then(Value::as_str);
        Some(Flight {
            airline: airline.to_owned(),
            stops,
            time: text(one, "time", 24).map(|time| time.trim_end_matches('+').to_owned()),
            price: price[from..].trim().to_owned(),
            logo: logo.and_then(|raw| own(raw, "www.gstatic.com", "/flights/airline_logos/")),
            url: own(
                one.get("url")?.as_str()?,
                "www.google.com",
                "/travel/flights",
            )?,
        })
    });
    let days = days(&all.first()?.url);
    Some(Flights {
        there: days.first().copied(),
        back: days.get(1).copied(),
        all,
    })
}
