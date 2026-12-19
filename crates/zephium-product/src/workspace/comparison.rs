//! Validate the requested fields and the evidence for each ranked option.
use super::money::{english, measured, tidy};
use serde_json::{json, Value};
use zephium_core::work::{artifact::*, comparison::*};

pub(super) struct Comparison {
    pub fields: Vec<String>,
    pub candidates: Vec<WorkCandidateV1>,
    required_sites: Vec<String>,
}

fn asks_for_differences(request: &str) -> bool {
    let text = request.replace(['\u{2019}', '\u{2018}'], "'");
    let lower = text.to_lowercase();
    let words = lower
        .split(|c: char| !c.is_alphanumeric())
        .collect::<Vec<_>>();
    let choice = words.iter().any(|w| {
        matches!(
            *w,
            "recommend"
                | "choose"
                | "best"
                | "pick"
                | "buy"
                | "should"
                | "which"
                | "better"
                | "cheapest"
                | "worth"
                | "poleć"
                | "wybierz"
        )
    });
    let asks = [
        "what changed",
        "what has changed",
        "what's changed",
        "what is new",
        "what's new",
        "what is different",
        "what's different",
        "what differs",
        "changes in",
        "changes between",
        "changed in",
        "changed between",
        "changed since",
        "new in",
    ]
    .iter()
    .any(|p| lower.contains(p))
        || words
            .iter()
            .any(|w| matches!(*w, "differ" | "differs" | "difference" | "differences"));
    asks && !choice
}
impl Comparison {
    pub fn new(request: &str, requested: &[String], names: Vec<&str>) -> Result<Self, ()> {
        if asks_for_differences(request)
            || requested.is_empty()
            || requested.len() > 8
            || names.len() > 8
        {
            return Err(());
        }
        let lower = request.to_lowercase();
        let mut fields: Vec<_> = [
            "price",
            "capacity",
            "interface",
            "rating",
            "picture",
            "vram",
            "bandwidth",
        ]
        .into_iter()
        .filter(|f| lower.contains(f))
        .map(str::to_owned)
        .collect();
        let mut named_sites = crate::sites::named_services(request);
        named_sites.retain(|s| zephium_core::work::artifact::public_host(s));
        named_sites.truncate(8);
        let required_sites = named_sites
            .iter()
            .filter(|site| {
                let name = site.split('.').next().unwrap_or(site);
                ["on ", "from ", "at ", "na "]
                    .iter()
                    .any(|prefix| lower.contains(&format!("{prefix}{name}")))
            })
            .cloned()
            .collect();
        for f in requested {
            let field = field_label(f);
            if !line(&field, zephium_core::work::objects::limit::COLUMN_LABEL) {
                return Err(());
            }
            if !fields.contains(&field) {
                fields.push(field);
            }
        }
        if fields.len() > 8
            || names
                .iter()
                .enumerate()
                .any(|(i, c)| !line(c, 72) || names[..i].iter().any(|n| n.eq_ignore_ascii_case(c)))
        {
            return Err(());
        }

        Ok(Self {
            fields,
            candidates: vec![],
            required_sites,
        })
    }
    pub fn add(&mut self, mut candidate: WorkCandidateV1) -> Result<(), ()> {
        candidate.id = format!("c{}", self.candidates.len() + 1);
        if let Some(site) = crate::sites::site_of(&candidate.url) {
            self.required_sites.retain(|s| s != &site);
        }
        self.candidates.push(candidate);
        WorkComparisonV1 {
            required: self.fields.clone(),
            candidates: self.candidates.clone(),
            recommended: None,
        }
        .validate()
        .map_err(|_| ())
    }
    fn scope_covered(&self) -> bool {
        self.required_sites.is_empty()
    }
}
fn contains(text: &str, value: &str) -> bool {
    let text = text.to_lowercase();
    let value = value.to_lowercase();
    !value.is_empty()
        && text.match_indices(&value).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + value.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

fn price_currency(label: &str) -> Option<&'static str> {
    [
        "USD", "EUR", "GBP", "PLN", "CZK", "CHF", "AUD", "CAD", "NZD", "JPY",
    ]
    .into_iter()
    .find(|currency| {
        label
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| w.eq_ignore_ascii_case(currency))
    })
}

pub(super) fn field_label(field: &str) -> String {
    let words = field
        .trim()
        .replace(['_', '-', '(', ')'], " ")
        .to_lowercase();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.as_str() {
        "pricing" | "cost" => "price".into(),
        "extension support" | "extensions support" => "extensions".into(),
        _ if price_currency(&words).is_some()
            && words
                .split_whitespace()
                .any(|w| matches!(w, "price" | "cost")) =>
        {
            "price".into()
        }
        _ => words,
    }
}

pub(super) fn priced_cell(label: &str, value: &str) -> String {
    match price_currency(label) {
        Some(currency)
            if value
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v >= 0.0) =>
        {
            format!("{value} {currency}")
        }
        _ => value.to_owned(),
    }
}

fn labeled_value<'a>(segment: &'a str, field: &str) -> Option<&'a str> {
    let (label, value) = segment.trim().split_once(':')?;
    let value = value.trim();
    (field_label(label) == field_label(field) && line(value, 120)).then_some(value)
}

pub(super) fn page_value(
    name: &str,
    field: &str,
    preview: &WorkEvidencePreviewV1,
) -> Option<String> {
    for record in preview.text.split(" ;; ") {
        let segments = || record.split(['|', ';', '\n']).map(str::trim);
        let subject = segments()
            .find_map(|s| labeled_value(s, "product").or_else(|| labeled_value(s, "option")));
        if subject.is_some_and(|s| !s.eq_ignore_ascii_case(name)) {
            continue;
        }
        let plan = segments().find_map(|s| labeled_value(s, "plan"));
        for segment in segments() {
            if let Some(value) = labeled_value(segment, field) {
                if preview.truncated && preview.text.ends_with(value) {
                    continue;
                }
                let value = if field == "price" {
                    priced_cell(segment.split_once(':')?.0, value)
                } else {
                    value.to_owned()
                };
                let display = match plan {
                    Some(plan) if field == "price" => format!("{plan}: {value}"),
                    _ => value,
                };
                if line(&display, 120) {
                    return Some(display);
                }
            }
            if field == "price" {
                for sentence in segment.split(". ") {
                    let sentence = sentence.trim_end_matches(['.', '!', '?']).trim();
                    if preview.truncated && preview.text.ends_with(sentence) {
                        continue;
                    }
                    if let Some(value) = prose_price(name, sentence) {
                        return Some(value);
                    }
                }
            }
        }
    }
    None
}

fn prose_price(name: &str, sentence: &str) -> Option<String> {
    let lower = sentence.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let start = lower.match_indices(&name).find_map(|(i, _)| {
        let before = lower[..i].chars().next_back();
        let after = lower[i + name.len()..].chars().next();
        (!before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric))
            .then_some(i)
    })?;
    let rest = &lower[start + name.len()..];
    let price = [
        " costs ",
        " starts at ",
        " is priced at ",
        " is available for ",
        " is ",
        " for ",
        ": ",
        ", ",
        " (",
    ]
    .into_iter()
    .filter_map(|verb| rest.split_once(verb).map(|(plan, _)| (plan, verb)))
    .find_map(|(plan, verb)| {
        let at = start + name.len() + plan.len() + verb.len();
        let value = sentence[at..].trim().trim_end_matches(')');
        if !price_token(
            value,
            matches!(verb, " costs " | " is priced at " | " starts at "),
        ) {
            return None;
        }
        let qualifier = plan.trim();
        if qualifier.is_empty() && start == 0 {
            return Some(value.to_owned());
        }
        // Keep the full statement when words intervene: a saving or an
        // optional add-on cannot serve as the product's verified price.
        line(sentence, 120).then(|| sentence.to_owned())
    })?;
    line(&price, 120).then_some(price)
}

fn price_token(value: &str, allows_bare: bool) -> bool {
    let amount = value.split('/').next().unwrap_or(value);
    let mut words = amount.split_whitespace();
    let Some(token) = words.next() else {
        return false;
    };
    let next = words.next().unwrap_or_default();
    verified_price(&format!("{token} {next}")).is_some()
        || verified_price(token).is_some()
        || ((token.starts_with('$')
            || (allows_bare
                && (next.is_empty() || matches!(next, "per" | "monthly" | "annually"))))
            && token
                .trim_start_matches('$')
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v >= 0.0))
}

pub(super) fn identifies(name: &str, page: &WorkEvidencePreviewV1) -> bool {
    let WorkEvidenceSourceV1::PublicPage { title, .. } = &page.source else {
        return false;
    };
    contains(title, name)
        || page
            .text
            .split(" ;; ")
            .flat_map(|row| row.split(" | "))
            .filter_map(|s| labeled_value(s, "product").or_else(|| labeled_value(s, "option")))
            .any(|shown| shown.eq_ignore_ascii_case(name))
        || prose_price(name, &page.text).is_some()
}
pub(super) fn currency_missing(value: &str) -> bool {
    let price = value.split_once(": ").map_or(value, |(_, p)| p);
    let amount = price
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default();
    amount.trim_start_matches('$').parse::<f64>().is_ok() && price_currency(price).is_none()
}

fn shown_value(value: &WorkComparisonValueV1) -> String {
    if value.field == "price" && !verified_field(value) {
        let note = if currency_missing(&value.value) {
            "currency unconfirmed"
        } else {
            "unconfirmed"
        };
        format!("{} ({note})", value.value)
    } else {
        value.value.clone()
    }
}

pub(super) fn quantity(field: &str, text: &str) -> Option<(String, String)> {
    if field == "price" {
        let (amount, currency) = verified_price(text)?;
        return Some((amount, currency));
    }
    if field == "rating" {
        let rating = structured_rating(text)?;
        return Some((
            rating["value"].as_str()?.into(),
            format!("/{}", rating["max"]),
        ));
    }
    let (value, unit) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let value = match value.split_once(',') {
        Some((whole, fraction)) if fraction.len() <= 2 => format!("{whole}.{fraction}"),
        Some(_) => return None,
        None => value.to_owned(),
    };
    (value.parse::<f64>().ok()?.is_finite()
        && unit.chars().count() <= zephium_core::work::objects::limit::PLOT_UNIT
        && !unit.contains(char::is_whitespace))
    .then(|| (value, unit.to_owned()))
}

fn verified_price(text: &str) -> Option<(String, String)> {
    if let Some((amount, currency)) = text.split_once(' ')
        && currency.len() == 3
        && currency.bytes().all(|b| b.is_ascii_uppercase())
        && amount
            .parse::<f64>()
            .is_ok_and(|n| n.is_finite() && n >= 0.)
    {
        return Some((amount.into(), currency.into()));
    }
    let currency_marks = [
        "us$", "usd", "eur", "gbp", "pln", "czk", "chf", "€", "£", "zł", "kč",
    ];
    let lower = text.to_lowercase();
    let mark = currency_marks
        .iter()
        .find(|mark| lower.starts_with(**mark) || lower.ends_with(**mark))?;
    let amount = lower
        .strip_prefix(mark)
        .or_else(|| lower.strip_suffix(mark))?
        .trim();
    if !amount
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '.'))
    {
        return None;
    }
    if amount.is_empty() || !amount.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    if amount.parse::<f64>() == Ok(0.0) {
        let (_, currency) = price(text);
        return Some(("0".into(), currency?.into()));
    }
    let (amount, currency) = price(text);
    Some((amount?, currency?.into()))
}

pub(super) fn verified_field(value: &WorkComparisonValueV1) -> bool {
    if value.value.starts_with("Listed values: ") {
        return false;
    }
    if matches!(
        value.value.to_ascii_lowercase().as_str(),
        "unknown"
            | "uncertain"
            | "unconfirmed"
            | "not confirmed"
            | "not listed"
            | "not specified"
            | "n/a"
    ) {
        return false;
    }
    match value.field.as_str() {
        "price" => {
            let price = value
                .value
                .split_once(": ")
                .map_or(value.value.as_str(), |(_, p)| p);
            let mut words = price.split_whitespace();
            let token = words
                .next()
                .unwrap_or_default()
                .split('/')
                .next()
                .unwrap_or_default();
            let next = words.next().unwrap_or_default();
            price.eq_ignore_ascii_case("free")
                || verified_price(price).is_some()
                || verified_price(token).is_some()
                || verified_price(&format!("{token} {next}")).is_some()
        }
        "rating" => structured_rating(&value.value).is_some(),
        _ => true,
    }
}

fn deciding_fields(task: &Comparison) -> Vec<&String> {
    task.fields
        .iter()
        .filter(|f| !matches!(f.as_str(), "link" | "picture" | "image" | "photo"))
        .collect()
}

pub(super) fn supported_choice<'a>(
    task: &'a Comparison,
    winner: Option<&str>,
) -> Option<(&'a WorkCandidateV1, String)> {
    let deciding = deciding_fields(task);
    let covered = |c: &WorkCandidateV1| {
        !deciding.is_empty()
            && task
                .fields
                .iter()
                .all(|f| c.values.iter().any(|v| &v.field == f && verified_field(v)))
    };
    winner
        .and_then(|id| task.candidates.iter().find(|c| c.id == id && covered(c)))
        .filter(|_| task.scope_covered())
        .and_then(|candidate| {
            let alternative = task
                .candidates
                .iter()
                .filter(|c| c.id != candidate.id && covered(c));
            for other in alternative {
                for field in &deciding {
                    let value = candidate.values.iter().find(|v| &v.field == *field)?;
                    let comparison = other.values.iter().find(|v| &v.field == *field)?;
                    if !value.value.eq_ignore_ascii_case(&comparison.value) {
                        return Some((
                            candidate,
                            format!(
                                "I recommend {}. For {}, {} lists {} and {} lists {}.",
                                candidate.name,
                                field_label(field),
                                candidate.name,
                                shown_value(value),
                                other.name,
                                shown_value(comparison)
                            ),
                        ));
                    }
                }
            }
            None
        })
}

fn structured_rating(value: &str) -> Option<Value> {
    let (score, rest) = value.split_once('/')?;
    let (scale, count) = rest.split_once(" (")?;
    let max = scale.parse::<u8>().ok()?;
    let count = count.strip_suffix(')')?.parse::<u32>().ok()?;
    (count > 0
        && matches!(max, 5 | 10)
        && (0.0..=f64::from(max)).contains(&score.parse::<f64>().ok()?))
    .then(|| json!({"value":score,"max":max,"count":count}))
}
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
/// Typographic quotes and dashes read the same as typed ones, and emphasis
/// or code marks are not words.
fn plainly(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !matches!(c, '*' | '`'))
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{2033}' => '"',
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            c => c,
        })
        .collect()
}

/// Where whole words of `value` stand in `text`, both already plain.
fn stands_at(text: &str, value: &str) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    // A point or comma joins digits only: "5" is not in "5.5" or "1,200",
    // while words may end a sentence.
    let joins = |edge: Option<char>, mark: Option<char>, beyond: Option<char>| match mark {
        Some('.' | ',') => digit(edge) && digit(beyond),
        Some(c) => word(c) && edge.is_some_and(word),
        None => false,
    };
    let first = value.chars().next()?;
    let last = value.chars().next_back();
    text.match_indices(value).map(|(at, _)| at).find(|&at| {
        let mut before = text[..at].chars().rev();
        let mut after = text[at + value.len()..].chars();
        let (b0, b1) = (before.next(), before.next());
        let (a0, a1) = (after.next(), after.next());
        !(joins(Some(first), b0, b1) || joins(last, a0, a1))
    })
}

pub(super) fn contains_value(text: &str, value: &str) -> bool {
    stands_at(&plainly(text), &plainly(value)).is_some()
        // Store labels sometimes run into a price. Match only a complete
        // currency token, never a prefix or the digits of a different sum.
        || (is_money(value) && super::money::prices(text).any(|(raw, _, _)| raw == value))
        || (is_money(value) && {
            let (text, value) = (tidy(text, false), tidy(value, false));
            stands_at(&plainly(&text), &plainly(&value)).is_some() || ends_a_range(&text, &value)
        })
        || (value.bytes().any(|b| b.is_ascii_digit()) && {
            let (text, value) = (as_measured(text), as_measured(value));
            stands_at(&plainly(&text), &plainly(&value)).is_some()
        })
}

/// Money and measures written the one way, to compare a page with an answer.
fn as_measured(text: &str) -> String {
    measured(&tidy(text, false))
}

fn is_money(words: &str) -> bool {
    words.contains(['€', '$', '£'])
}

/// The words around a number on a page, to show how it is written there.
pub(super) fn around(text: &str, amount: &str) -> Option<String> {
    let text = plainly(text);
    let number = amount
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .find(|n| n.bytes().any(|b| b.is_ascii_digit()))?;
    let at = stands_at(&text, number)?;
    let left: Vec<char> = text[..at].chars().rev().take(24).collect();
    let right = text[at..].chars().take(number.len() + 24);
    Some(left.into_iter().rev().chain(right).collect())
}

/// Whether one end of a range is written there: "60 €" of "60 to 140 €",
/// "€55" of "€55-80". Both ends share the one unit the page gives.
pub(super) fn ends_a_range(text: &str, amount: &str) -> bool {
    let amount = plainly(amount);
    let digits = |s: &str| s.bytes().any(|b| b.is_ascii_digit());
    let Some(start) = amount.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let end = amount
        .rfind(|c: char| c.is_ascii_digit())
        .map_or(0, |n| n + 1);
    let (before, number, after) = (
        amount[..start].trim(),
        &amount[start..end],
        amount[end..].trim(),
    );
    let unit = if before.is_empty() { after } else { before };
    if unit.is_empty() || (!before.is_empty() && !after.is_empty()) {
        return false;
    }
    let text = plainly(text);
    let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '.' | ',')));
    text.match_indices(number).any(|(at, _)| {
        let (left, right) = (&text[..at], &text[at + number.len()..]);
        // The number itself, not a part of a longer one.
        let whole = |c: Option<char>, beyond: Option<char>| match c {
            Some('.' | ',') => !beyond.is_some_and(|b| b.is_ascii_digit()),
            c => !c.is_some_and(char::is_alphanumeric),
        };
        let (mut l, mut r) = (left.chars().rev(), right.chars());
        if !whole(l.next(), l.next()) || !whole(r.next(), r.next()) {
            return false;
        }
        let joint = [" to ", " - ", "-", " bis ", " and ", " und "];
        // The range goes on to the right, or began to the left.
        let onward = joint
            .iter()
            .find_map(|j| right.strip_prefix(j))
            .is_some_and(|rest| {
                let rest = rest.trim_start_matches(unit).trim_start();
                let n = rest
                    .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
                    .unwrap_or(rest.len());
                let tail = rest[n..].trim_start();
                digits(&rest[..n])
                    && (left.trim_end().ends_with(unit)
                        || tail.strip_prefix(unit).is_some_and(|t| {
                            edge(t.chars().next()) || unit.chars().all(|c| !c.is_alphanumeric())
                        }))
            });
        let since = joint
            .iter()
            .find_map(|j| left.strip_suffix(j))
            .is_some_and(|rest| {
                let rest = rest.trim_end().trim_end_matches(unit).trim_end();
                let head =
                    rest.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
                digits(&rest[head.len()..])
                    && (head.trim_end().ends_with(unit) || right.trim_start().starts_with(unit))
            });
        onward || since
    })
}

/// The words as the page writes them, when only their capitals differ.
pub(super) fn as_written(text: &str, value: &str) -> Option<String> {
    let text = plainly(text);
    let value = plainly(value);
    // ASCII case keeps every position.
    let at = stands_at(&text.to_ascii_lowercase(), &value.to_ascii_lowercase())?;
    Some(text[at..at + value.len()].to_owned())
}

/// Whether a short phrase says what the page says in other words: every
/// number and price in it stands there exactly, and most of what it speaks
/// of is spoken of there.
pub(super) fn tells(text: &str, phrase: &str) -> bool {
    let phrase = plainly(phrase);
    if phrase.len() > 64 || phrase.contains(['|', '<', '>', '{', '}', '=']) {
        return false;
    }
    // Money is looked for as the page writes it and as the answer does.
    let mut text = plainly(text);
    let numbers = phrase.bytes().any(|b| b.is_ascii_digit());
    // A page in another language shares the numbers, not the words.
    let foreign = numbers && !english(&text) && phrase.split_whitespace().count() <= 7;
    if numbers {
        let money = plainly(&as_measured(&text));
        text.push(' ');
        text.push_str(&money);
    }
    let low = text.to_lowercase();
    let (mut words, mut known) = (0, 0);
    for word in phrase.split([' ', '/', '(', ')', ';', ':']) {
        let word = word.trim_matches(|c: char| matches!(c, ',' | '.' | '"' | '!' | '?' | '~'));
        if word.bytes().any(|b| b.is_ascii_digit()) {
            if stands_at(&text, word).is_none() && !(is_money(word) && ends_a_range(&text, word)) {
                return false;
            }
            (words, known) = (words + 1, known + 1);
        } else if word.chars().count() > 3 {
            words += 1;
            // The stem is enough: make, making; folds, folded.
            let keep = (word.chars().count() - 1).min(5);
            let stem: String = word.to_lowercase().chars().take(keep).collect();
            known += usize::from(low.contains(&stem));
        }
    }
    words > 0 && (known * 3 >= words * 2 || foreign)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_phrase_keeps_its_numbers_exact_and_its_subject_on_the_page() {
        let page = "You are responsible for making custom controls accessible. From $349.99.";
        assert!(tells(page, "You make controls accessible yourself"));
        assert!(tells(page, "Custom controls from $349.99"));
        assert!(!tells(page, "Custom controls from $349"));
        assert!(!tells(page, "Excellent battery life"));
        assert!(!tells(page, "Yes"));
        assert!(!tells(page, "custom -->|controls| accessible"));
    }
    #[test]
    fn either_end_of_a_range_is_an_amount_the_page_gives() {
        let page = "Rooms are 60 to 140 € per night, private ones €55-80, and 1,160 to 2,140 EUR a month. \
                    Trams run 9-21. It weighs 250 g.";
        for amount in [
            "60 €",
            "€60",
            "140 €",
            "€55",
            "€80",
            "1,160 EUR",
            "2,140 EUR",
        ] {
            assert!(ends_a_range(page, amount), "{amount}");
        }
        for amount in [
            "160 EUR", "40 €", "€9", "€21", "250 €", "60 kg", "$60", "100 €", "60",
        ] {
            assert!(!ends_a_range(page, amount), "{amount}");
        }
    }
    #[test]
    fn exact_boundaries_preserve_case_numbers_and_unicode() {
        assert!(contains_value("Price: 129,99 zł / sztuka", "129,99 zł"));
        assert!(contains_value("Żółć 東京", "Żółć 東京"));
        assert!(contains_value("It runs on Linux. Then", "runs on Linux"));
        assert!(contains_value("It costs 5, or less", "costs 5"));
        assert!(contains_value("an *HTML* page’s view", "HTML page's view"));
        for (text, value) in [
            ("118", "18"),
            ("1,200 EUR", "200 EUR"),
            ("6.5 m", "5 m"),
            ("January", "Jan"),
            ("RFC Title", "RFC title"),
        ] {
            assert!(!contains_value(text, value));
        }
        assert_eq!(
            as_written("The Quiet One  costs", "the quiet one").as_deref(),
            Some("The Quiet One")
        );
        assert_eq!(as_written("January", "jan"), None);
    }
}
