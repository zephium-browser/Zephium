//! What something costs, read from the words of a result or a page.

use crate::words::{self, host, label, tokens};
use crate::Money;
use url::Url;

/// Shops people know by name. Others are known by a price on the page.
const SHOPS: [&str; 34] = [
    "amazon",
    "walmart",
    "bestbuy",
    "target",
    "ebay",
    "newegg",
    "crutchfield",
    "bhphotovideo",
    "costco",
    "microcenter",
    "adorama",
    "etsy",
    "aliexpress",
    "mediamarkt",
    "saturn",
    "currys",
    "argos",
    "otto",
    "zalando",
    "ikea",
    "homedepot",
    "lowes",
    "wayfair",
    "macys",
    "nordstrom",
    "rei",
    "jbhifi",
    "fnac",
    "coolblue",
    "bol",
    "alza",
    "allegro",
    "rozetka",
    "kaufland",
];

/// A page that only lists other pages.
fn is_listing(url: &Url) -> bool {
    let first = url
        .path_segments()
        .and_then(|mut s| s.next())
        .unwrap_or_default();
    matches!(
        first,
        "topics" | "tag" | "tags" | "search" | "category" | "s"
    ) || url.path().ends_with("/s")
        || url
            .query_pairs()
            .any(|(k, _)| matches!(&*k, "q" | "k" | "keywords"))
        || host(url).starts_with("maps.")
}

/// Whether the page at `url` sells one thing.
fn sells(url: &Url) -> bool {
    let path: Vec<&str> = url.path_segments().into_iter().flatten().collect();
    let one = path.iter().any(|s| {
        matches!(
            *s,
            "product" | "products" | "p" | "dp" | "buy" | "itm" | "ip" | "item" | "pdp"
        ) || s.starts_with("buy-")
            || s.starts_with("p_")
    });
    let talks = path
        .iter()
        .any(|s| matches!(*s, "reviews" | "blog" | "news" | "article"));
    // What only students and schools pay is not what it costs.
    let special = path
        .iter()
        .any(|s| s.ends_with("-edu") || *s == "education");
    one && !talks && !special && !is_listing(url)
}

/// What money a sign stands for at a shop with this address.
fn currency(sign: char, url: &Url) -> Option<&'static str> {
    let host = host(url);
    Some(match sign {
        '€' => "EUR",
        '£' => "GBP",
        // Others also write it, and then it is not known which is meant.
        '$' if [".com", ".us", ".net", ".org", ".coffee"]
            .iter()
            .any(|e| host.ends_with(e)) =>
        {
            "USD"
        }
        _ => return None,
    })
}

/// "$150 off" and "$157.37 a month" are not what it costs.
const NOT_WHOLE: [&str; 7] = [
    "off",
    "/mo",
    "a month",
    "per month",
    "price cut",
    "budget",
    "discount",
];

/// The first price in `text`, and where it stands.
fn amount(text: &str, url: &Url) -> Option<(usize, usize, Money)> {
    text.char_indices().find_map(|(at, c)| {
        let currency = currency(c, url)?;
        let rest = &text[at + c.len_utf8()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
            .unwrap_or(rest.len());
        let number = rest[..end].trim_end_matches(['.', ',']);
        let after = rest[number.len()..].trim_start().to_lowercase();
        let amount = number.replace(',', "");
        let whole = amount.split('.').next()?;
        let said = !whole.is_empty()
            && whole.len() <= 7
            && amount.matches('.').count() <= 1
            && !NOT_WHOLE.iter().any(|w| after.starts_with(w))
            // "$100 to $300" is a range, not a price.
            && !["to $", "- $", "-$", "– $"].iter().any(|w| after.starts_with(w));
        said.then(|| {
            let money = Money {
                amount,
                currency: currency.to_owned(),
            };
            (at, at + c.len_utf8() + number.len(), money)
        })
    })
}

/// Words that show a line is a sentence about buying, not a name.
const NOT_NAMES: [&str; 33] = [
    "what", "how", "why", "expect", "used", "to", "or", "the", "is", "are", "was", "lists", "for",
    "you", "we", "our", "just", "price", "save", "deal", "starting", "best", "under", "picks",
    "starts", "costs", "shipping", "now", "than", "over", "between", "cheaper", "original",
];

/// A thing and its price, as guides and shops list them: "Best overall:
/// Breville Bambino ($299.95)", "Slim Espresso Machine $249.95 (26)".
pub(crate) fn named(line: &str, url: &Url) -> Option<(Option<String>, String, Money)> {
    let line = words::tidy(line);
    let (note, rest) = match line.split_once(": ") {
        Some((note, rest)) if amount(rest, url).is_some_and(|(at, ..)| at >= 5) => {
            (Some(note.trim()).filter(|n| n.chars().count() <= 40), rest)
        }
        _ => (None, line.as_str()),
    };
    let (at, _, money) = amount(rest, url)?;
    let mut name = rest[..at].trim();
    loop {
        let shorter = name.trim_end_matches(['(', ':', '-', '–', '—', ',', ' ', '~']);
        let shorter = ["around", "from", "about", "approx."]
            .iter()
            .find_map(|w| {
                let cut = shorter.len().checked_sub(w.len())?;
                let end = shorter.get(cut..)?;
                end.eq_ignore_ascii_case(w).then(|| &shorter[..cut])
            })
            .unwrap_or(shorter);
        if shorter.len() == name.len() {
            break;
        }
        name = shorter;
    }
    // "1. " in front of it.
    let name = name
        .split_once(". ")
        .filter(|(n, _)| n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(_, rest)| rest);
    let name = name
        .split(" (")
        .next()
        .unwrap_or(name)
        .trim()
        .replace(['™', '®'], "");
    let words = tokens(&name);
    let fits = (2..=10).contains(&words.len())
        && (5..=70).contains(&name.chars().count())
        && name.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && !name.contains(". ")
        && name
            .split(' ')
            .filter(|w| w.starts_with(char::is_uppercase))
            .count()
            >= 2
        && !words.iter().any(|w| NOT_NAMES.contains(&w.as_str()));
    fits.then(|| (note.map(str::to_owned), name, money))
}

/// What a shop's own words in a result say it costs.
pub(crate) fn shop_price(item: &crate::Item) -> Option<Money> {
    let shop = SHOPS.contains(&label(&item.url)) || sells(&item.url);
    let said = item.text.as_deref().filter(|_| shop)?;
    Some(amount(said, &item.url)?.2)
}

/// Words that come right before what something costs.
const COSTS: [&str; 16] = [
    "from",
    "price",
    "only",
    "now",
    "just",
    "for",
    "at",
    "dès",
    "partir de",
    "prix",
    "ab",
    "preis",
    "desde",
    "precio",
    "od",
    "cena",
];

/// The price a result's words say, the way they write it: "$799" of "from
/// $799 or $33.29/mo". A range, a fee or a part of it is not what it costs.
pub(crate) fn told(text: &str) -> Option<String> {
    use std::sync::LazyLock;
    static PRICE: LazyLock<regex::Regex> = LazyLock::new(|| {
        let number = r"[1-9][0-9]{0,2}(?:[ .,\u{a0}\u{202f}]?[0-9]{3})*(?:[.,][0-9]{2})?";
        let sign = r"(?:€|£|zł|₴|kr|Kč)";
        regex::Regex::new(&format!(
            r"(?:[$€£]\u{{a0}}?{number}|{number}[ \u{{a0}}\u{{202f}}]?{sign})"
        ))
        .expect("a pattern")
    });
    let said = PRICE.find_iter(text).find(|m| {
        let before = text[..m.start()].trim_end().to_lowercase();
        let after = text[m.end()..].trim_start().to_lowercase();
        let range = |c: char| matches!(c, '-' | '–' | '—' | '+');
        let said = COSTS
            .iter()
            .any(|w| before.trim_end_matches(':').ends_with(w));
        (said || before.chars().count() <= 16)
            && !before.ends_with(range)
            && !after.starts_with(range)
            && !after.starts_with("to ")
            && !NOT_WHOLE.iter().any(|w| after.starts_with(w))
    })?;
    let said = said.as_str();
    Some(said.strip_suffix(".00").unwrap_or(said).to_owned())
}

/// "338.00 USD" as it is written on a price tag.
pub fn price(money: &Money) -> String {
    let (whole, part) = money.amount.split_once('.').unwrap_or((&money.amount, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) && c.is_ascii_digit() {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let part = match part.trim_end_matches('0') {
        "" => String::new(),
        one if one.len() == 1 => format!(".{one}0"),
        more => format!(".{}", &more[..2.min(more.len())]),
    };
    let sign = match money.currency.as_str() {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "INR" => "₹",
        "UAH" => "₴",
        other => return format!("{grouped}{part} {other}"),
    };
    format!("{sign}{grouped}{part}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_what_it_costs() {
        let shop = Url::parse("https://shop.example.com/a").unwrap();
        let other = Url::parse("https://shop.example.ca/a").unwrap();
        let said = |t: &str| amount(t, &shop).map(|(.., m)| m.amount);
        assert_eq!(
            said("Apple $1,209.00 or pay $157.37 a month"),
            Some("1209.00".into())
        );
        assert_eq!(said("$150 off, now $1,449."), Some("1449".into()));
        assert_eq!(said("only $35 a month"), None);
        assert!(amount("$20", &other).is_none());

        let line = |t: &str| named(t, &shop).map(|(_, name, m)| (name, m.amount));
        assert_eq!(
            line("Most features under $300: GEVI 20 Bar with OPV, ECMN0 ($285.99)"),
            Some(("GEVI 20 Bar with OPV, ECMN0".into(), "285.99".into()))
        );
        assert_eq!(line("Breville lists the Bambino at $299.95"), None);

        for (text, price) in [
            ("Buy from $799 or $33.29/mo.", Some("$799")),
            ("$23.06 per month. Retail price: $829.99", Some("$829.99")),
            ("$1,449.00, free delivery", Some("$1,449")),
            ("Dès 1 199,00 € avec reprise", Some("1 199,00 €")),
            ("Od 3999 zł w sklepie", Some("3999 zł")),
            ("Only $5/month, now $0 down", None),
            ("Order it today. A one-time fee of $40 may apply.", None),
            ("Price $0 – $1,700+ All prices up to $200", None),
            ("Chapter 12, page 40", None),
        ] {
            assert_eq!(told(text).as_deref(), price, "{text}");
        }
    }
}
