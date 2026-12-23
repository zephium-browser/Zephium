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
    /// Where it is sold, unless that is the engine itself.
    pub site: Option<String>,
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

/// Where the engine keeps the marks of airlines.
const MARKS: &str = "/flights/airline_logos/";

/// A mark the engine draws from its own server, or one that lay in its page.
fn mark(raw: &str) -> Option<Url> {
    let drawn = format!("data:{};base64,", zephium_core::icon::RGBA32_MIME);
    if let Some(pixels) = raw.strip_prefix(&drawn).filter(|_| raw.len() <= 8192) {
        return Url::parse(&(drawn + &on_white(pixels)?)).ok();
    }
    let at = |host| own(raw, host, MARKS);
    let mut url = at("www.gstatic.com").or_else(|| at("ssl.gstatic.com"))?;
    // Those made for a dark page have a ground of their own, and are seen on
    // a light one as well.
    let file = url.path().strip_prefix(MARKS)?.strip_prefix("70px/");
    if let Some(file) = file.filter(|file| !file.contains('/')) {
        let path = format!("{MARKS}70px/dark/{file}");
        url.set_path(&path);
    }
    Some(url)
}

/// The mark as it is painted on an aircraft, which is seen on any ground.
fn on_white(pixels: &str) -> Option<String> {
    let plain = base64::engine::general_purpose::STANDARD;
    let mut pixels = plain.decode(pixels).ok()?;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let there = u32::from(pixel[3]);
        for part in pixel.iter_mut() {
            let over = u32::from(*part) * there + 255 * (255 - there);
            *part = u8::try_from(over / 255).unwrap_or(u8::MAX);
        }
        pixel[3] = u8::MAX;
    }
    Some(plain.encode(pixels))
}

/// The engine's address of an airline's own page, which only leads there.
const AIRLINE: &str = "/travel/clk/";

/// Whether `url` is of the engine and only leads on to another site.
pub fn leads_on(url: &Url) -> bool {
    crate::is_result_redirect(url) || own(url.as_str(), "www.google.com", AIRLINE).is_some()
}

/// The address holds the days, each written as it is in a letter.
fn days(url: &Url) -> Vec<Date> {
    let raw = url
        .query_pairs()
        .find(|(key, _)| matches!(&**key, "tfs" | "w"));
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
        let (first, stops) = match line.split_once(" · ") {
            Some((first, stops)) => (first, Some(stops.to_owned())),
            None => (&*line, None),
        };
        // The airline stands over that line, or begins it.
        let (airline, time) = match text(one, "airline", 96) {
            Some(airline) => (airline, Some(first.to_owned())),
            None => (first.to_owned(), text(one, "time", 24)),
        };
        let price = text(one, "price", 48)?;
        let from = price.find(|c: char| c.is_ascii_digit() || "$€£¥₹₩".contains(c))?;
        let logo = one.get("logo").and_then(Value::as_str);
        Some(Flight {
            airline,
            site: text(one, "site", 96),
            stops,
            time: time.map(|time| time.trim_end_matches('+').to_owned()),
            price: price[from..].trim().to_owned(),
            logo: logo.and_then(mark),
            url: ["/travel/flights", AIRLINE]
                .iter()
                .find_map(|path| own(one.get("url")?.as_str()?, "www.google.com", path))?,
        })
    });
    let days = days(&all.first()?.url);
    Some(Flights {
        there: days.first().copied(),
        back: days.get(1).copied(),
        all,
    })
}
