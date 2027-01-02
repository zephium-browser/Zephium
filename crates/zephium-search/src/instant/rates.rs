use super::InstantAnswer;
use jiff::{civil::Date, tz::TimeZone, Timestamp, Unit};
use std::collections::BTreeMap;

/// What is to be asked for a price in a money that somebody who pays with
/// `home` does not use: "$700" is "700 usd in pln". Nothing where it is theirs,
/// where it is more than one, or where it is not sure which money is meant.
pub fn foreign(price: &str, home: &str) -> Option<String> {
    const DOLLARS: [&str; 7] = ["cad", "aud", "nzd", "sgd", "hkd", "mxn", "brl"];
    let home = home.to_lowercase();
    let is_part =
        |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}');
    let price = price.trim().to_lowercase();
    let begins = price.find(|c: char| c.is_ascii_digit())?;
    let after = price[begins..].find(|c: char| !is_part(c));
    let (before, rest) = price.split_at(begins);
    let (number, after) = rest.split_at(after.unwrap_or(rest.len()));
    let money = match (before.trim(), after.trim()) {
        (sign, "") | ("", sign) => sign,
        _ => return None,
    };
    let money = match money {
        // Where a dollar is their own, it may be that one.
        "$" if DOLLARS.contains(&&*home) => return None,
        "$" | "us$" => "usd",
        money => code(money),
    };
    let number = number.trim().trim_end_matches(['.', ',']);
    let cents = number.rfind(['.', ',']).filter(|at| number.len() - at <= 3);
    let whole = &number[..cents.unwrap_or(number.len())];
    let digits = |part: &str| -> String { part.chars().filter(char::is_ascii_digit).collect() };
    let number = match cents {
        Some(at) => format!("{}.{}", digits(whole), digits(&number[at..])),
        None => digits(whole),
    };
    currencies(money, &home).then(|| format!("{number} {money} in {home}"))
}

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

#[test]
fn only_one_price_in_another_money_is_asked_for() {
    let asks = |price| foreign(price, "PLN");
    assert_eq!(asks("$700").as_deref(), Some("700 usd in pln"));
    assert_eq!(asks("$1,299.99").as_deref(), Some("1299.99 usd in pln"));
    assert_eq!(asks("1.299,00 €").as_deref(), Some("1299.00 eur in pln"));
    assert_eq!(asks("£1,099").as_deref(), Some("1099 gbp in pln"));
    for own in ["2 999 zł", "$700 to $900", "from $700", "free", "700"] {
        assert_eq!(asks(own), None, "{own}");
    }
    assert_eq!(foreign("$700", "CAD"), None);
}
