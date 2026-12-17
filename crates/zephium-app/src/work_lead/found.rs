//! What a browser part's pages found, as the part's picks. A part that ends
//! without an object of its own still shows the records its pages gave, so a
//! request whose pages gave records never ends on a reply alone.
use serde_json::{json, Map, Value};
use zephium_core::work::{
    artifact::{WorkArtifactDataV1, WorkCellValue, WorkEvidenceLink},
    objects::limit,
    runtime::{WorkExecutionFact, WorkStepKindV1, WorkStepStatus},
    WorkPartId,
};

use super::call::clip;

/// Items a part's own picks hold: enough to choose between, small on its row.
const MAX_ITEMS: usize = 6;

/// One record a page gave, with the evidence its values rest on.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Row {
    pub name: String,
    pub subtitle: Option<String>,
    pub url: Option<String>,
    pub images: Vec<String>,
    pub price: Option<String>,
    pub rating: Option<String>,
    pub facts: Vec<(String, String)>,
    pub source: Option<WorkEvidenceLink>,
    /// The page the record was read on.
    pub page: String,
}

/// How surely a column holds the price to show, lower first: a nightly
/// rate, then a price, then a total or a bare amount. None for no price.
pub(super) fn price_rank(name: &str) -> Option<u8> {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["night", "per_day", "daily"]) {
        Some(0)
    } else if has(&["price", "cost", "fare", "rate", "cena", "preis", "prix"]) && !has(&["rating"])
    {
        Some(1)
    } else if has(&["total", "amount", "eur", "usd", "pln", "gbp"]) {
        Some(2)
    } else {
        None
    }
}

/// What kind of things the picks hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Facet {
    Product,
    Stay,
    Flight,
    Place,
}
impl Facet {
    fn wire(self) -> &'static str {
        match self {
            Self::Product => "product",
            Self::Stay => "stay",
            Self::Flight => "flight",
            Self::Place => "place",
        }
    }
    fn noun(self) -> &'static str {
        match self {
            Self::Product => "Offers",
            Self::Stay => "Stays",
            Self::Flight => "Flights",
            Self::Place => "Results",
        }
    }
}

/// The records the part's pages gave, in the order the pages showed them.
pub(crate) fn rows(execution: &WorkExecutionFact, part: WorkPartId) -> Vec<Row> {
    let mut out = Vec::new();
    for step in execution.steps.iter().filter(|s| {
        s.part == Some(part)
            && s.status == WorkStepStatus::Succeeded
            && matches!(s.kind, WorkStepKindV1::Read { .. })
    }) {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        for artifact in step
            .artifacts
            .iter()
            .filter_map(|id| execution.artifacts.iter().find(|a| a.id == *id))
        {
            let WorkArtifactDataV1::ComparisonMatrix {
                subjects,
                criteria,
                cells,
                ..
            } = &artifact.data
            else {
                continue;
            };
            for (subject, row) in subjects.iter().zip(cells) {
                let mut found = Row {
                    name: subject.name.trim().to_owned(),
                    subtitle: subject.descriptor.clone(),
                    url: subject.homepage.clone(),
                    images: subject.image_candidates.clone(),
                    page: url.clone(),
                    ..Row::default()
                };
                let mut prices: Vec<(u8, String, String)> = Vec::new();
                for (criterion, cell) in criteria.iter().zip(row) {
                    let value = match &cell.value {
                        WorkCellValue::Text { text } => text.trim().to_owned(),
                        WorkCellValue::Measurement { value } => value.clone(),
                        WorkCellValue::Money {
                            amount, currency, ..
                        } => format!("{amount} {currency}"),
                        WorkCellValue::Rating { value } => value.to_string(),
                        WorkCellValue::Presence { present } => {
                            if *present { "yes" } else { "no" }.into()
                        }
                        WorkCellValue::Unknown => continue,
                    };
                    if value.is_empty() {
                        continue;
                    }
                    if found.source.is_none() {
                        found.source = cell
                            .evidence
                            .first()
                            .and_then(|i| artifact.evidence.get(usize::from(*i)))
                            .cloned();
                    }
                    let name = criterion.name.to_ascii_lowercase();
                    let is = |words: &[&str]| words.iter().any(|w| name.contains(w));
                    if let Some(rank) = price_rank(&name) {
                        prices.push((rank, criterion.name.clone(), value));
                    } else if is(&["rating", "stars", "score", "review", "ocena"])
                        && found.rating.is_none()
                    {
                        found.rating = Some(value);
                    } else if is(&["url", "link"]) {
                        if found.url.is_none() && value.starts_with("https://") {
                            found.url = Some(value);
                        }
                    } else if is(&["image", "photo", "picture", "img"]) {
                        if value.starts_with("https://") && !found.images.contains(&value) {
                            found.images.push(value);
                        }
                    } else {
                        found.facts.push((criterion.name.clone(), value));
                    }
                }
                // A nightly price leads a stay; any other price is a fact
                // beside it.
                prices.sort_by_key(|(rank, ..)| *rank);
                let mut prices = prices.into_iter();
                found.price = prices.next().map(|(_, _, value)| value);
                for (_, name, value) in prices.rev() {
                    found.facts.insert(0, (name, value));
                }
                if found.source.is_none() {
                    found.source = artifact.evidence.first().cloned();
                }
                if !found.name.is_empty() {
                    out.push(found);
                }
            }
        }
    }
    out
}

/// What the picks hold, from what the part was asked to search.
pub(crate) fn facet(
    search: Option<&super::recipes::SiteSearch>,
    words: &str,
    rows: &[Row],
) -> Facet {
    if let Some(search) = search {
        if search.from.is_some() && search.to.is_some() {
            return Facet::Flight;
        }
        if search.place.is_some() && search.checkin.is_some() {
            return Facet::Stay;
        }
        if search.query.is_some() {
            return Facet::Product;
        }
    }
    let words = words.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if has(&["flight", "fare", "airline"]) {
        Facet::Flight
    } else if has(&[
        "hotel",
        "stay",
        "apartment",
        "airbnb",
        "booking.com",
        "room",
        "hostel",
        "home",
    ]) {
        Facet::Stay
    } else if rows.iter().any(|row| row.price.is_some()) {
        Facet::Product
    } else {
        Facet::Place
    }
}

/// Words that ask for the lowest price first.
pub(crate) fn wants_cheapest(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "cheap",
        "lowest price",
        "best price",
        "least expensive",
        "najtań",
        "najtan",
        "günstig",
        "billigst",
        "le moins cher",
        "más barato",
    ]
    .iter()
    .any(|word| text.contains(word))
}

/// The picks a part's records make: the records that name the searched thing
/// (for a store search), at most six, the cheapest first when the request
/// asks for it, each pointing at the evidence its values came from. `None`
/// when no record stands.
pub(crate) fn picks(
    rows: &[Row],
    facet: Facet,
    query: Option<&str>,
    cheapest: bool,
    mut cite: impl FnMut(&WorkEvidenceLink, &str) -> String,
) -> Option<(Value, Vec<String>)> {
    let wanted = query.map(tokens).unwrap_or_default();
    let mut kept: Vec<&Row> = Vec::new();
    for row in rows {
        if facet == Facet::Product && !names_it(&row.name, row.url.as_deref(), &wanted) {
            continue;
        }
        let duplicate = kept.iter().any(|known| {
            known.name.eq_ignore_ascii_case(&row.name)
                && (known.price == row.price
                    || (known.url.is_some() && known.url == row.url && !root(row.url.as_deref())))
        });
        if !duplicate {
            kept.push(row);
        }
    }
    // One address on records of different things belongs to none of them
    // for sure: they stand without a link rather than with a wrong one.
    let shared: Vec<String> = kept
        .iter()
        .filter_map(|row| row.url.clone())
        .filter(|url| {
            kept.iter()
                .filter(|row| row.url.as_ref() == Some(url))
                .count()
                > 1
        })
        .collect();
    if cheapest {
        let shared = currency_of(&kept);
        kept.sort_by(|a, b| {
            let amount = |row: &Row| {
                row.price
                    .as_deref()
                    .map(price)
                    .filter(|(_, currency)| shared.is_none() || *currency == shared)
                    .and_then(|(amount, _)| amount)
                    .and_then(|a| a.parse::<f64>().ok())
            };
            match (amount(a), amount(b)) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
        });
    }
    // Records with nothing to choose by (no price, rating or picture) are
    // facts about one thing, not picks: the lead shapes them.
    if facet == Facet::Place
        && !kept
            .iter()
            .any(|row| row.price.is_some() || row.rating.is_some() || !row.images.is_empty())
    {
        return None;
    }
    kept.truncate(MAX_ITEMS);
    if kept.is_empty() {
        return None;
    }
    let mut sources: Vec<String> = Vec::new();
    let items: Vec<Value> = kept
        .iter()
        .map(|row| {
            let mut item = Map::new();
            item.insert("name".into(), json!(short(&row.name, limit::PICK_NAME)));
            if let Some(subtitle) = row
                .subtitle
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&row.name))
            {
                item.insert(
                    "subtitle".into(),
                    json!(short(subtitle, limit::PICK_SUBTITLE)),
                );
            }
            if let Some(url) = row
                .url
                .as_deref()
                .filter(|url| !root(Some(url)) && !shared.iter().any(|s| s == url))
            {
                item.insert("url".into(), json!(url));
            }
            let images: Vec<&String> = row.images.iter().take(limit::PICK_IMAGES).collect();
            if !images.is_empty() {
                item.insert("image_candidates".into(), json!(images));
            }
            if let Some(display) = row.price.as_deref() {
                let (amount, currency) = price(display);
                let display = if display.chars().count() <= limit::PICK_PRICE {
                    Some(display.to_owned())
                } else {
                    amount.as_ref().map(|a| {
                        format!("{a} {}", currency.unwrap_or_default())
                            .trim()
                            .to_owned()
                    })
                };
                if let Some(display) = display {
                    let mut price = Map::new();
                    price.insert("display".into(), json!(display));
                    if let (Some(amount), Some(currency)) = (amount, currency) {
                        price.insert("amount".into(), json!(amount));
                        price.insert("currency".into(), json!(currency));
                    }
                    item.insert("price".into(), Value::Object(price));
                }
            }
            let mut facts: Vec<Value> = Vec::new();
            match row.rating.as_deref().and_then(rating) {
                Some((value, max)) => {
                    item.insert("rating".into(), json!({"value": value, "max": max}));
                }
                None => {
                    if let Some(said) = &row.rating {
                        facts.push(fact("Rating", said));
                    }
                }
            }
            for (label, value) in &row.facts {
                facts.push(fact(label, value));
            }
            facts.truncate(limit::PICK_FACTS);
            if !facts.is_empty() {
                item.insert("facts".into(), Value::Array(facts));
            }
            if let Some(link) = &row.source {
                let key = cite(link, &row.page);
                if !sources.contains(&key) {
                    sources.push(key.clone());
                }
                item.insert("source".into(), json!(key));
            }
            Value::Object(item)
        })
        .collect();
    Some((json!({"facet": facet.wire(), "items": items}), sources))
}

/// The one site every row was read on, without `www.`; none when they differ.
pub(crate) fn read_host(rows: &[Row]) -> Option<String> {
    let mut hosts = rows.iter().map(|row| {
        url::Url::parse(&row.page).ok().and_then(|url| {
            url.host_str()
                .map(|h| h.trim_start_matches("www.").to_owned())
        })
    });
    let first = hosts.next()??;
    hosts
        .all(|host| host.as_deref() == Some(first.as_str()))
        .then_some(first)
}

/// The picks' title: what they are and where they came from.
pub(crate) fn title(facet: Facet, site: Option<&str>, part: &str) -> String {
    let title = match site {
        Some(site) => format!("{} on {site}", facet.noun()),
        None => part.to_owned(),
    };
    clip(&title, super::objects::MAX_TITLE_CHARS)
}

fn fact(label: &str, value: &str) -> Value {
    let label = label.replace('_', " ");
    let mut chars = label.trim().chars();
    let label = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    json!({
        "label": short(&label, limit::FACT_LABEL),
        "value": short(value, limit::PICK_FACT_VALUE),
        "kind": "text",
    })
}

/// At most `max` characters, cut at a word when one is near, one line.
fn short(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    let cut = match cut.rfind(' ') {
        Some(at) if at * 3 >= cut.len() * 2 => cut[..at].to_owned(),
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', '-', ' ']))
}

/// A site's front page, which says nothing about the record.
fn root(url: Option<&str>) -> bool {
    url.and_then(|url| url::Url::parse(url).ok())
        .is_some_and(|url| url.path().trim_matches('/').is_empty() && url.query().is_none())
}

const SMALL: [&str; 24] = [
    "new", "the", "and", "for", "with", "set", "buy", "best", "cheap", "cheapest", "price",
    "lowest", "nowy", "nowa", "nowe", "neu", "cena", "preis", "used", "sale", "shop", "store",
    "online", "deal",
];

/// The significant words of a search, folded: letters and digits only.
fn tokens(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in query.split_whitespace() {
        let folded: String = word
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        if folded.chars().count() >= 3
            && !SMALL.contains(&folded.as_str())
            && !out.contains(&folded)
        {
            out.push(folded);
        }
    }
    out
}

/// A record names the searched thing when most of the search's words, and
/// any model number in it, are in its name or address.
fn names_it(name: &str, url: Option<&str>, wanted: &[String]) -> bool {
    if wanted.is_empty() {
        return true;
    }
    let folded: String = format!("{name} {}", url.unwrap_or_default())
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let numbers: Vec<&String> = wanted
        .iter()
        .filter(|w| w.chars().filter(char::is_ascii_digit).count() >= 4)
        .collect();
    let hits = wanted
        .iter()
        .filter(|w| folded.contains(w.as_str()))
        .count();
    (numbers.is_empty() || numbers.iter().any(|n| folded.contains(n.as_str())))
        && hits * 2 >= wanted.len()
}

/// The one currency most kept records are priced in.
fn currency_of(rows: &[&Row]) -> Option<&'static str> {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for currency in rows
        .iter()
        .filter_map(|row| row.price.as_deref().map(price).and_then(|(_, c)| c))
    {
        match counts.iter_mut().find(|(known, _)| *known == currency) {
            Some((_, n)) => *n += 1,
            None => counts.push((currency, 1)),
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c)
}

/// A price as a page shows it ("1 219,00 zł", "€339.99", "PLN 1,922.03"):
/// its plain decimal amount and ISO currency, each when it is clear.
pub(crate) fn price(display: &str) -> (Option<String>, Option<&'static str>) {
    let lower = display.to_lowercase();
    let currency = if lower.contains("zł") || lower.contains("pln") {
        Some("PLN")
    } else if lower.contains('€') || lower.contains("eur") {
        Some("EUR")
    } else if lower.contains('£') || lower.contains("gbp") {
        Some("GBP")
    } else if lower.contains("chf") {
        Some("CHF")
    } else if lower.contains("kč") || lower.contains("czk") {
        Some("CZK")
    } else if lower.contains("usd") || lower.contains("us$") || lower.contains('$') {
        Some("USD")
    } else {
        None
    };
    let start = display.find(|c: char| c.is_ascii_digit());
    let Some(start) = start else {
        return (None, currency);
    };
    let raw: String = display[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}'))
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    let raw = raw.trim_end_matches(['.', ',']);
    let decimal_at = match (raw.rfind('.'), raw.rfind(',')) {
        (Some(dot), Some(comma)) => Some(dot.max(comma)),
        (None, Some(comma)) if raw.len() - comma - 1 != 3 => Some(comma),
        (Some(dot), None)
            if raw.len() - dot - 1 != 3
                || raw.matches('.').count() == 1 && currency == Some("USD") =>
        {
            Some(dot)
        }
        _ => None,
    };
    let amount: String = raw
        .char_indices()
        .filter_map(|(at, c)| match c {
            '0'..='9' => Some(c),
            _ if Some(at) == decimal_at => Some('.'),
            _ => None,
        })
        .collect();
    let amount = amount.trim_start_matches('0');
    let amount = if amount.starts_with('.') || amount.is_empty() {
        format!("0{amount}")
    } else {
        amount.to_owned()
    };
    (
        amount
            .parse::<f64>()
            .ok()
            .filter(|v| *v > 0.0)
            .map(|_| amount),
        currency,
    )
}

/// A rating as a page shows it ("4.5 out of 5 stars", "8,7", "4.6/5"): its
/// value and scale, when both are clear.
fn rating(said: &str) -> Option<(String, u8)> {
    let lower = said.to_lowercase();
    let start = lower.find(|c: char| c.is_ascii_digit())?;
    let number: String = lower[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        .collect();
    let number = number.trim_end_matches(['.', ',']).replace(',', ".");
    let value: f64 = number.parse().ok()?;
    let rest = &lower[start + number.len()..];
    // "7,210 ratings" counts ratings; it is not one.
    if rest.trim_start().starts_with("rating")
        || rest.trim_start().starts_with("review")
        || rest.trim_start().starts_with("opini")
        || rest.trim_start().starts_with("bewertung")
    {
        return None;
    }
    let max = if lower.contains("/10") || lower.contains("of 10") {
        10
    } else if lower.contains("/5") || lower.contains("of 5") {
        5
    } else {
        return None;
    };
    (value <= f64::from(max)).then_some((number, max))
}

/// A rating with how many people gave it, as a results card shows it
/// ("4.97 out of 5 average rating, 30 reviews", "4.98 (21)"): a bare decimal
/// under 5 followed by its count reads on a five-point scale.
pub(super) fn rated(said: &str) -> Option<(String, u8, Option<u32>)> {
    let count = |text: &str| -> Option<u32> {
        let digits = |from: &str| -> Option<u32> {
            let number: String = from
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == ',')
                .filter(char::is_ascii_digit)
                .collect();
            number.parse().ok()
        };
        let lower = text.to_lowercase();
        if let Some(at) = lower.find('(') {
            return digits(&lower[at + 1..]);
        }
        let at = lower.find(", ").or_else(|| lower.find(" · "))?;
        let tail = &lower[at..].trim_start_matches([',', ' ', '·']);
        let n = digits(tail)?;
        tail.contains("review").then_some(n)
    };
    if let Some((value, max)) = rating(said) {
        return Some((value, max, count(said)));
    }
    let trimmed = said.trim_start();
    let number: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let value: f64 = number.parse().ok()?;
    let given = count(said)?;
    (number.contains('.') && value <= 5.0).then_some((number, 5, Some(given)))
}

/// Rows a part's own picks start with: four flights, three places, the
/// offers of a store search.
pub(crate) fn listed(facet: Facet) -> usize {
    match facet {
        Facet::Flight => 4,
        Facet::Product => MAX_ITEMS,
        Facet::Stay | Facet::Place => 3,
    }
}

impl Facet {
    pub(crate) fn pick_facet(self) -> zephium_core::work::objects::WorkPickFacetV1 {
        use zephium_core::work::objects::WorkPickFacetV1 as F;
        match self {
            Self::Product => F::Product,
            Self::Stay => F::Stay,
            Self::Flight => F::Flight,
            Self::Place => F::Place,
        }
    }
}

/// One itinerary as a results list prints it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Flight {
    pub depart: String,
    pub arrive: String,
    pub carrier: Option<String>,
    pub duration: Option<String>,
    pub stops: u8,
    pub price: Option<String>,
}

/// An itinerary from what its row says ("6:20 AM – 9:30 AM Wizz Air 3 hr
/// 10 min Nonstop €101 round trip", or the same in separate fields); None
/// when it names no departure and arrival time.
pub(crate) fn flight(said: &[&str]) -> Option<Flight> {
    use std::sync::LazyLock;
    static TIME: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b\d{1,2}:\d{2}(?:\s?[AP]M)?(?:\s?\+\d)?").expect("time")
    });
    static DURATION: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b\d{1,2}\s?(?:hr|h)(?:\s?\d{1,2}\s?(?:min|m))?\b|\b\d{1,3}\s?min\b",
        )
        .expect("duration")
    });
    static STOPS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:non-?stop|direct)\b|\b(\d)\s+stops?\b").expect("stops")
    });
    static PRICE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:(?:[€$£]|PLN|EUR|USD|GBP)\s?\d[\d,.]*|\d[\d,.\s]*\s?(?:zł|PLN|EUR|USD|GBP))(?:\s+(?:round trip|one way))?",
        )
        .expect("price")
    });
    let mut texts: Vec<String> = Vec::new();
    for text in said {
        let text = text
            .replace(['\u{202f}', '\u{a0}'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() && !texts.contains(&text) && !text.starts_with("http") {
            texts.push(text);
        }
    }
    let line = texts.join(" · ");
    let mut times = TIME.find_iter(&line);
    let depart = times.next()?;
    let arrive = times.next()?;
    let duration = DURATION.find(&line);
    let stops = STOPS
        .captures(&line)
        .map(|c| c.get(1).and_then(|n| n.as_str().parse().ok()).unwrap_or(0));
    let price = PRICE.find(&line).map(|m| m.as_str().trim().to_owned());
    let between = duration
        .filter(|d| d.start() > arrive.end())
        .map_or(&line[arrive.end()..], |d| &line[arrive.end()..d.start()]);
    let tidy = |text: &str| {
        text.trim_matches(|c: char| c.is_whitespace() || "·–—-,|→".contains(c))
            .to_owned()
    };
    let carrier = Some(tidy(between))
        .filter(|c| !c.is_empty() && !c.contains(" · ") && !c.chars().any(|c| c.is_ascii_digit()))
        .or_else(|| {
            texts
                .iter()
                .find(|text| {
                    !text.chars().any(|c| c.is_ascii_digit())
                        && !STOPS.is_match(text)
                        && text.chars().count() <= 40
                })
                .map(|text| tidy(text))
        });
    Some(Flight {
        depart: depart.as_str().to_owned(),
        arrive: arrive.as_str().to_owned(),
        carrier,
        duration: duration.map(|d| d.as_str().to_owned()),
        stops: stops.unwrap_or(0),
        price,
    })
}

/// Nights between two `YYYY-MM-DD` dates.
pub(crate) fn nights(checkin: &str, checkout: &str) -> Option<u32> {
    let day = |date: &str| -> Option<i64> {
        let mut parts = date.trim().splitn(3, '-').map(|p| p.parse::<i64>().ok());
        let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
        Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy)
    };
    u32::try_from(day(checkout)? - day(checkin)?)
        .ok()
        .filter(|n| *n > 0)
}

/// A stay's price with the unit the site showed: a total says for how many
/// nights ("€429 total · 10 nights"), and an earlier price stands apart.
/// Returns the price and the earlier one.
pub(crate) fn stay_price(said: &str, nights: Option<u32>) -> (String, Option<String>) {
    let lower = said.to_lowercase();
    let (now, was) = match lower.find("originally").or_else(|| lower.find(" was ")) {
        Some(at) => {
            let was = said[at..]
                .trim_start_matches(|c: char| c.is_alphabetic() || c.is_whitespace())
                .trim();
            (said[..at].trim_end_matches([',', ' ', '(']), Some(was))
        }
        None => (said, None),
    };
    let now = now.trim();
    let shown = match nights {
        Some(n)
            if now.to_lowercase().contains("total") && !now.to_lowercase().contains("night") =>
        {
            format!("{now} · {n} {}", if n == 1 { "night" } else { "nights" })
        }
        _ => now.to_owned(),
    };
    (
        shown,
        was.map(|w| w.trim_end_matches(')').to_owned())
            .filter(|w| w.chars().any(|c| c.is_ascii_digit())),
    )
}

/// Labels a model writes for its own reasoning, not facts a page showed.
pub(crate) fn form_label(label: &str) -> bool {
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "fit" | "basis" | "reason" | "why" | "rationale" | "note" | "notes" | "match"
            )
        })
}

/// A subtitle without the trip's nights and guests, which every stay shares.
pub(crate) fn without_party(subtitle: &str) -> String {
    use std::sync::LazyLock;
    static PARTY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\d+\s+(?:nights?|guests?|adults?|people|persons?)$")
            .expect("party")
    });
    subtitle
        .split(" · ")
        .flat_map(|part| part.split(", "))
        .map(str::trim)
        .filter(|part| !part.is_empty() && !PARTY.is_match(part))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Facts a card keeps whatever was asked, by the kind of thing it is.
const STAY_FACTS: &[&str] = &["workspace", "getting around", "cancellation"];
const FLIGHT_FACTS: &[&str] = &["baggage"];

/// Words a site's search header says of every row, never of one.
fn search_header(value: &str) -> bool {
    use std::sync::LazyLock;
    static HEADER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\bsearch results?\b|\b(?:over|more than)\s+[\d,.]+\+?\s+(?:homes|hotels|places|stays|properties|results|flights)\b",
        )
        .expect("header")
    });
    HEADER.is_match(value)
}

/// A subtitle segment that is the trip's, not the thing's: its dates, its
/// party, or the site it came from.
fn trip_segment(segment: &str, site: Option<&str>) -> bool {
    const MONTHS: &[&str] = &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    const SITES: &[&str] = &[
        "airbnb",
        "booking",
        "booking.com",
        "expedia",
        "vrbo",
        "hotels.com",
        "google",
        "kayak",
        "skyscanner",
    ];
    let lower = segment.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '.')
        .filter(|word| !word.is_empty())
        .collect();
    lower.chars().any(|c| c.is_ascii_digit())
        || words.iter().any(|word| {
            MONTHS
                .iter()
                .any(|month| word.starts_with(month) && word.len() <= 9)
                || matches!(
                    *word,
                    "guest" | "guests" | "adult" | "adults" | "night" | "nights" | "people"
                )
        })
        || SITES.contains(&lower.as_str())
        || site.is_some_and(|site| lower == site)
}

/// The one gate every pick passes at publish, whoever wrote it: a subtitle
/// is the thing's type and area or nothing, a stay's price reads in its
/// total and nights, and at most two facts stand, each a criterion the
/// person named or one the kind always keeps.
pub(crate) fn gate_pick(
    item: &mut zephium_core::work::objects::WorkPickV1,
    asked: &str,
    nights: Option<u32>,
) {
    let flight = item.route.is_some();
    let site = item
        .url
        .as_deref()
        .and_then(crate::work_sites::host_of)
        .map(|host| {
            host.trim_start_matches("www.")
                .split('.')
                .next()
                .unwrap_or_default()
                .to_owned()
        });
    if let Some(subtitle) = item.subtitle.take() {
        let kept: Vec<&str> = subtitle
            .split(" · ")
            .flat_map(|part| part.split(", "))
            .map(str::trim)
            .filter(|part| !part.is_empty() && !trip_segment(part, site.as_deref()))
            .take(2)
            .collect();
        if !kept.is_empty() {
            item.subtitle = Some(kept.join(" · "));
        }
    }
    if !flight {
        if let Some(price) = &mut item.price {
            let (shown, was) = stay_price(&price.display, nights);
            price.display = shown;
            if price.was.is_none() {
                price.was = was;
            }
        }
    }
    // Only stays and flights hold to a fixed list; a product's facts are its own.
    let fixed = flight
        || site.as_deref().is_some_and(|site| {
            matches!(site, "airbnb" | "booking" | "vrbo" | "expedia" | "hotels")
        });
    let asked = asked.to_lowercase();
    let named = |label: &str| {
        if !fixed {
            return true;
        }
        let label = label.trim().to_lowercase();
        let always = if flight { FLIGHT_FACTS } else { STAY_FACTS };
        always.contains(&label.as_str())
            || (!label.is_empty()
                && label
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|word| word.len() > 2)
                    .all(|word| asked.contains(word)))
    };
    let mut seen: Vec<String> = Vec::new();
    item.facts.retain(|fact| {
        let value = fact.value.trim().to_lowercase();
        let keep = named(&fact.label)
            && !form_label(&fact.label)
            && !search_header(&fact.value)
            && !seen.contains(&value);
        if keep {
            seen.push(value);
        }
        keep
    });
    item.facts.truncate(2);
    if let Some(route) = &item.route {
        if route.carrier.is_none() && route.depart.is_some() && times_only(&item.name) {
            item.name = format!("{} → {}", route.from, route.to);
        }
    }
}

/// "3:05 PM → 6:15 PM": a name that is nothing but the flight's times.
fn times_only(name: &str) -> bool {
    let rest: String = name
        .to_lowercase()
        .replace("am", "")
        .replace("pm", "")
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect();
    rest.is_empty() && name.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_pick_passes_one_gate_whoever_wrote_it() {
        use zephium_core::work::objects::{
            WorkFactKindV1, WorkPickFactV1, WorkPickV1, WorkPriceV1, WorkRouteV1,
        };
        let fact = |label: &str, value: &str| WorkPickFactV1 {
            label: label.into(),
            value: value.into(),
            kind: WorkFactKindV1::Text,
        };
        let mut stay: WorkPickV1 = serde_json::from_value(json!({"name": "Garden room"})).unwrap();
        stay.url = Some("https://www.airbnb.com/rooms/1".into());
        stay.subtitle = Some("Airbnb · 10–20 Apr 2030 · one guest".into());
        stay.price = Some(WorkPriceV1 {
            display: "€387 total, originally €510".into(),
            amount: None,
            currency: None,
            was: None,
        });
        stay.facts = vec![
            fact("Dates", "Search results; Over 1,000 homes in Lisbon"),
            fact("Cancellation", "Free cancellation"),
            fact("Condition", "Free cancellation"),
            fact("Rating", "New place to stay"),
            fact("Workspace", "Desk by the window"),
            fact("Getting around", "Metro 3 minutes away"),
        ];
        gate_pick(
            &mut stay,
            "a quiet place to stay in lisbon from 10 to 20 april",
            Some(10),
        );
        assert_eq!(stay.subtitle, None);
        let price = stay.price.as_ref().unwrap();
        assert_eq!(price.display, "€387 total · 10 nights");
        assert_eq!(price.was.as_deref(), Some("€510"));
        let labels: Vec<_> = stay.facts.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["Cancellation", "Workspace"]);

        let mut named: WorkPickV1 = serde_json::from_value(json!({"name": "Loft"})).unwrap();
        named.subtitle = Some("Rental unit · Eixample · 2 guests".into());
        named.facts = vec![
            fact("Pool", "Rooftop pool"),
            fact("Fit", "Close to the beach"),
        ];
        gate_pick(&mut named, "a flat in lisbon with a pool", None);
        assert_eq!(named.subtitle.as_deref(), Some("Rental unit · Eixample"));
        assert_eq!(named.facts.len(), 1);

        let mut flight: WorkPickV1 =
            serde_json::from_value(json!({"name": "3:05 PM → 6:15 PM"})).unwrap();
        flight.route = Some(WorkRouteV1 {
            from: "DUB".into(),
            to: "LIS".into(),
            depart: Some("3:05 PM".into()),
            arrive: Some("6:15 PM".into()),
            duration: None,
            stops: 0,
            carrier: None,
            carrier_host: None,
        });
        flight.facts = vec![fact("Baggage", "Cabin bag only"), fact("Seat", "Any")];
        gate_pick(&mut flight, "flights from dublin to lisbon", None);
        assert_eq!(flight.name, "DUB → LIS");
        assert_eq!(flight.facts.len(), 1);
    }

    use super::*;

    #[test]
    fn an_itinerary_reads_from_one_line_or_its_fields() {
        let line = "6:20\u{202f}AM – 9:30\u{202f}AM Wizz Air 3 hr 10 min Nonstop €101 round trip";
        assert_eq!(
            flight(&[line, line, "https://about.google/?hl=en-US"]),
            Some(Flight {
                depart: "6:20 AM".into(),
                arrive: "9:30 AM".into(),
                carrier: Some("Wizz Air".into()),
                duration: Some("3 hr 10 min".into()),
                stops: 0,
                price: Some("€101 round trip".into()),
            })
        );
        let fields = flight(&["LOT", "10:45 – 21:28+1", "1 stop", "12h 35m", "PLN 2,140"]).unwrap();
        assert_eq!(fields.carrier.as_deref(), Some("LOT"));
        assert_eq!(fields.arrive, "21:28+1");
        assert_eq!(fields.stops, 1);
        assert_eq!(fields.duration.as_deref(), Some("12h 35m"));
        assert_eq!(fields.price.as_deref(), Some("PLN 2,140"));
        assert_eq!(flight(&["Best", "Cheapest"]), None);
    }

    #[test]
    fn a_stay_price_keeps_its_unit_and_the_party_leaves_the_subtitle() {
        assert_eq!(nights("2030-04-10", "2030-04-20"), Some(10));
        assert_eq!(nights("2030-04-30", "2030-05-01"), Some(1));
        assert_eq!(nights("2030-04-20", "2030-04-10"), None);
        assert_eq!(
            stay_price("€429 total, originally €550", Some(10)),
            ("€429 total · 10 nights".into(), Some("€550".into()))
        );
        assert_eq!(
            stay_price("€61 / night", Some(10)),
            ("€61 / night".into(), None)
        );
        assert_eq!(stay_price("€1,029", Some(10)), ("€1,029".into(), None));
        assert_eq!(
            without_party("Room in Lisbon · 10 nights, 1 guest"),
            "Room in Lisbon"
        );
        assert!(form_label("Price basis") && form_label("Fit reason") && form_label("fit"));
        assert!(!form_label("Workspace") && !form_label("Getting around"));
    }

    #[test]
    fn a_rating_keeps_how_many_gave_it() {
        assert_eq!(
            rated("4.97 out of 5 average rating, 30 reviews"),
            Some(("4.97".into(), 5, Some(30)))
        );
        assert_eq!(
            rated("4.98 (21 reviews)"),
            Some(("4.98".into(), 5, Some(21)))
        );
        assert_eq!(rated("4.6/5"), Some(("4.6".into(), 5, None)));
        assert_eq!(rated("4.9 (1,284)"), Some(("4.9".into(), 5, Some(1284))));
        assert_eq!(rated("New"), None);
        assert_eq!(rated("12 (3)"), None);
    }

    fn row(name: &str, price: Option<&str>, url: &str) -> Row {
        Row {
            name: name.into(),
            price: price.map(str::to_owned),
            url: Some(url.into()),
            page: "https://example.com/s?k=x".into(),
            ..Row::default()
        }
    }

    #[test]
    fn a_group_is_named_for_the_site_its_rows_were_read_on() {
        let on = |page: &str| Row {
            page: page.into(),
            ..row(
                "Hills Hotel Lisboa",
                None,
                "https://www.booking.com/hotel/pt/hills.html",
            )
        };
        let rows = [
            on("https://www.booking.com/searchresults.html?ss=Lisbon"),
            on("https://booking.com/searchresults.html?ss=Lisbon&offset=25"),
        ];
        assert_eq!(read_host(&rows).as_deref(), Some("booking.com"));
        let mixed = [rows[0].clone(), on("https://www.airbnb.com/s/Lisbon/homes")];
        assert_eq!(read_host(&mixed), None);
        assert_eq!(read_host(&[]), None);
        let name = crate::work_sites::service_name("booking.com");
        assert!(!name.to_lowercase().contains("airbnb"));
        assert_eq!(
            title(Facet::Stay, Some(&name), "Lisbon hotels"),
            format!("Stays on {name}")
        );
    }

    #[test]
    fn prices_read_as_pages_print_them() {
        assert_eq!(price("1 219,00 zł"), (Some("1219.00".into()), Some("PLN")));
        assert_eq!(price("€339.99"), (Some("339.99".into()), Some("EUR")));
        assert_eq!(price("PLN 1,922.03"), (Some("1922.03".into()), Some("PLN")));
        assert_eq!(price("1.299 €"), (Some("1299".into()), Some("EUR")));
        assert_eq!(price("$1,240 total"), (Some("1240".into()), Some("USD")));
        assert_eq!(price("$89.50 / night"), (Some("89.50".into()), Some("USD")));
        assert_eq!(price("Price on request"), (None, None));
    }

    #[test]
    fn ratings_keep_their_scale_and_counts_are_not_ratings() {
        assert_eq!(rating("4.5 out of 5 stars"), Some(("4.5".into(), 5)));
        assert_eq!(rating("Scored 8,7"), None);
        assert_eq!(rating("4.6/5"), Some(("4.6".into(), 5)));
        assert_eq!(rating("7,210 ratings"), None);
    }

    #[test]
    fn a_store_search_keeps_the_records_that_name_the_thing_cheapest_first() {
        let rows = vec![
            row(
                "LEGO Technic 42115 Lamborghini Sián FKP 37, Model Kit for Adults, Collector's Item",
                Some("PLN 2,101.49"),
                "https://www.amazon.de/dp/B08G4LJY4Q",
            ),
            row("LEGO Technic 42143 Ferrari Daytona SP3", Some("PLN 1,499.00"), "https://www.amazon.de/dp/B0B"),
            row("Technic Lamborghini Sián 42115", Some("1 922,03 zł"), "https://www.amazon.de/dp/B0C"),
            row("Technic Lamborghini Sián 42115", Some("1 922,03 zł"), "https://www.amazon.de/dp/B0C"),
        ];
        let mut cited = 0;
        let (data, _) = picks(
            &rows,
            Facet::Product,
            Some("LEGO Technic 42115 Lamborghini Sián new"),
            true,
            |_, _| {
                cited += 1;
                format!("s{cited}")
            },
        )
        .unwrap();
        let items = data["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{data}");
        assert_eq!(items[0]["price"]["amount"], "1922.03");
        assert_eq!(items[0]["price"]["currency"], "PLN");
        assert!(items[1]["name"].as_str().unwrap().chars().count() <= limit::PICK_NAME);
        assert_eq!(data["facet"], "product");
    }

    #[test]
    fn stays_show_their_nightly_price_and_no_link_shared_by_different_homes() {
        let home = |name: &str, total: &str, nightly: &str| Row {
            name: name.into(),
            url: Some("https://www.airbnb.com/rooms/2002?adults=2".into()),
            price: Some(nightly.into()),
            facts: vec![("stay_total_eur".into(), total.into())],
            page: "https://www.airbnb.com/s/Lisbon/homes".into(),
            ..Row::default()
        };
        let rows = vec![
            home("Green Apartment", "€220 total", "€73.33 per night"),
            home("Studio with bathtub", "€235 total", "€78.33 per night"),
        ];
        let (data, _) = picks(&rows, Facet::Stay, None, false, |_, _| "s1".into()).unwrap();
        let items = data["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{data}");
        assert!(items.iter().all(|item| item.get("url").is_none()), "{data}");
        assert_eq!(items[0]["price"]["display"], "€73.33 per night");
        assert_eq!(price_rank("stay_total_eur"), Some(2));
        assert_eq!(price_rank("nightly_eur"), Some(0));
        assert_eq!(price_rank("guest_rating"), None);
    }

    #[test]
    fn a_front_page_link_is_no_records_link() {
        let rows = vec![row(
            "Hotel Lisboa",
            Some("€120"),
            "https://www.booking.com/",
        )];
        let (data, _) = picks(&rows, Facet::Stay, None, false, |_, _| "s1".into()).unwrap();
        assert!(data["items"][0].get("url").is_none(), "{data}");
        assert!(wants_cheapest("Find the cheapest new LEGO set"));
        assert!(!wants_cheapest("Find a hotel in Lisbon"));
        assert_eq!(facet(None, "Find a hotel in Lisbon", &rows), Facet::Stay);
    }

    #[test]
    fn facts_about_one_thing_are_not_picks() {
        let facts = vec![
            row(
                "PR #24",
                None,
                "https://forge.example.com/sample/desktop/pull/24",
            ),
            row(
                "PR author and date",
                None,
                "https://forge.example.com/sample/desktop/pull/24",
            ),
        ];
        assert!(picks(&facts, Facet::Place, None, false, |_, _| "s1".into()).is_none());
        let mut pictured = facts.clone();
        pictured[0].images = vec!["https://i.ytimg.com/vi/a/hqdefault.jpg".into()];
        assert!(picks(&pictured, Facet::Place, None, false, |_, _| "s1".into()).is_some());
    }
}
