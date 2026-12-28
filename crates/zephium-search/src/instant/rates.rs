use super::InstantAnswer;
use jiff::{civil::Date, tz::TimeZone, Timestamp, Unit};
use std::collections::BTreeMap;

pub struct Rates {
    date: Date,
    quotes: BTreeMap<String, f64>,
}

#[derive(serde::Deserialize)]
struct Quote {
    date: String,
    base: String,
    quote: String,
    rate: f64,
}

pub(super) fn code(s: &str) -> &str {
    match s {
        "€" | "euro" | "euros" => "eur",
        "£" | "pounds sterling" => "gbp",
        "zł" | "złotych" | "zloty" => "pln",
        _ => s,
    }
}

pub(super) fn currencies(a: &str, b: &str) -> bool {
    let valid = |s: &str| {
        matches!(
            code(s),
            "eur"
                | "usd"
                | "gbp"
                | "pln"
                | "jpy"
                | "cad"
                | "chf"
                | "cny"
                | "aud"
                | "brl"
                | "inr"
                | "krw"
                | "nok"
                | "sek"
                | "dkk"
                | "czk"
                | "huf"
                | "ron"
                | "try"
                | "mxn"
                | "nzd"
                | "sgd"
                | "hkd"
                | "zar"
                | "ils"
                | "thb"
                | "idr"
                | "myr"
                | "php"
                | "isk"
        )
    };
    valid(a) && valid(b) && code(a) != code(b)
}
impl Rates {
    pub const LIMIT: usize = 16 * 1024;
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.len() > Self::LIMIT {
            return None;
        }
        let rows: Vec<Quote> = serde_json::from_slice(body).ok()?;
        let date = rows.first()?.date.parse().ok()?;
        let mut quotes = BTreeMap::from([("EUR".into(), 1.)]);
        for q in rows {
            if q.base != "EUR"
                || q.date.parse::<Date>().ok()? != date
                || q.quote.len() != 3
                || !q.quote.bytes().all(|b| b.is_ascii_uppercase())
                || !(0.000001..=1e7).contains(&q.rate)
                || quotes.insert(q.quote, q.rate).is_some()
            {
                return None;
            }
        }
        Some(Self { date, quotes })
    }
    pub(super) fn exchange(
        &self,
        value: &str,
        from: &str,
        to: &str,
        now: Timestamp,
    ) -> Option<InstantAnswer> {
        let today = now.to_zoned(TimeZone::UTC).date();
        if !currencies(from, to)
            || !(0..=5).contains(&self.date.until((Unit::Day, today)).ok()?.get_days())
        {
            return None;
        }
        let target = code(to).to_ascii_uppercase();
        let amount = value.parse::<f64>().ok()?
            / self.quotes.get(&code(from).to_ascii_uppercase())?
            * self.quotes.get(&target)?;
        if amount.abs() > 1e12 || (amount != 0. && amount.abs() < 0.005) {
            return None;
        }
        Some(InstantAnswer::Currency {
            number: format!("{amount:.2}"),
            code: target,
            as_of: self.date,
        })
    }
}
