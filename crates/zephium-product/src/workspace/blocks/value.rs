//! What a block says of something: words, a figure as a page writes it, or a
//! sum over what other blocks say.

use super::*;
use crate::workspace::{comparison, money};
use serde_json::Value as Json;
use zephium_search::formula::parse_named;

/// The person's own words, where a page is meant.
pub const THEIRS: Citation = 0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Sum {
        sum: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        unit: String,
    },
    Said {
        text: String,
        /// Where it stands word for word.
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<Citation>,
        /// Nobody who was asked says it. It is as good as whoever put it up
        /// knows.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        guess: bool,
    },
}

impl Default for Value {
    fn default() -> Self {
        Self::said("")
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let json = Json::deserialize(d)?;
        Self::read(&json).ok_or_else(|| {
            let given = truncate(&json.to_string(), 100).0;
            serde::de::Error::custom(format!(
                "a value is \"30 h\", {{\"text\":\"30 h\",\"page\":2}} or a sum \"= card.price * 2\", not {given}"
            ))
        })
    }
}

impl Value {
    pub fn said(text: &str) -> Self {
        Self::Said {
            text: text.to_owned(),
            page: None,
            guess: false,
        }
    }

    /// What somebody said it is. A sum says nothing of itself.
    pub(super) fn words(&self) -> &str {
        match self {
            Self::Said { text, .. } => text.trim(),
            Self::Sum { .. } => "",
        }
    }

    /// Takes out where it says that nobody said anything of it. Whether it did.
    pub(super) fn tell_only_what_is_known(&mut self) -> bool {
        let Self::Said { text, .. } = self else {
            return false;
        };
        match known_part(text) {
            Some(known) if known == *text => false,
            known => {
                *text = known.unwrap_or_default();
                true
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Said { text, .. } if text.trim().is_empty())
    }

    fn read(json: &Json) -> Option<Self> {
        let sum = |text: &str, unit: &str| {
            let text = text.trim().trim_start_matches('=').trim();
            // "= km * 6.2 / 100 in l": what it comes to, where that can not
            // be told from what goes in.
            let (text, own) = match text.rsplit_once(" in ") {
                Some((text, own)) if unit.is_empty() => (text.trim(), own.trim()),
                _ => (text, unit),
            };
            Self::Sum {
                sum: text.to_owned(),
                unit: own.to_owned(),
            }
        };
        match json {
            Json::Null => Some(Self::default()),
            Json::Number(n) => Some(Self::said(&n.to_string())),
            Json::Bool(yes) => Some(Self::said(if *yes { "yes" } else { "no" })),
            Json::String(text) if text.trim_start().starts_with('=') => Some(sum(text, "")),
            Json::String(text) => Some(Self::said(text.trim())),
            Json::Object(map) => {
                let word = |k: &str| map.get(k).and_then(Json::as_str).unwrap_or("");
                if let Some(text) = map.get("sum").and_then(Json::as_str) {
                    return Some(sum(text, word("unit")));
                }
                let page = map.get("page").and_then(Json::as_u64);
                let text = map.get("text").or_else(|| map.get("value"))?;
                match Self::read(text)? {
                    Self::Said { text, .. } => Some(Self::Said {
                        text,
                        page: page.and_then(|n| n.try_into().ok()),
                        guess: map.get("guess") == Some(&Json::Bool(true)),
                    }),
                    sum => Some(sum),
                }
            }
            Json::Array(_) => None,
        }
    }

    /// A price that came as a mere figure is in the money its page has beside
    /// that figure, or else in the one the others are in.
    pub(super) fn in_money(
        &mut self,
        from: Option<Citation>,
        usual: Option<&str>,
        seen: &Evidence,
    ) {
        let Self::Said { text, page, .. } = self else {
            return;
        };
        let bare = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '~');
        let is = formula::amount(text).filter(|_| text.chars().all(bare));
        let Some(is) = is else {
            return;
        };
        let source = page.or(from).and_then(|n| seen.page(n));
        let beside = source.and_then(|s| asked::amounts(&s.text).find(|a| a.is == is));
        let unit = beside.map(|a| a.unit).or(usual.map(str::to_owned));
        if let Some(unit) = unit {
            *text = format!("{} {unit}", text.trim());
        }
    }

    /// Looks for it in what was read, first where it is said to stand. What
    /// is not found of a price is taken out: a price is never guessed.
    /// Whatever else has a figure in it stays as a guess.
    /// Money that is only set aside may be guessed.
    pub(super) fn found(
        &mut self,
        name: &str,
        from: Option<Citation>,
        seen: &Evidence,
        aside: bool,
    ) {
        let Self::Said { text, page, guess } = self else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let figures = text.bytes().any(|b| b.is_ascii_digit());
        let money = priced(text);
        let asks = |page: &str| {
            let is = money.as_ref();
            is.is_some_and(|is| asked::amounts(page).any(|a| a == *is))
        };
        let says = |n: Citation| match n {
            THEIRS => comparison::contains_value(seen.words, text) || asks(seen.words),
            n => seen.page(n).is_some_and(|s| {
                let words = &s.text;
                comparison::contains_value(words, text)
                    || comparison::tells(words, text)
                    || asks(words)
            }),
        };
        let first = page.or(from).filter(|n| says(*n));
        let found = first.or_else(|| {
            let pages = 1..=seen.sources.len() as Citation;
            figures.then(|| pages.chain([THEIRS]).find(|n| says(*n)))?
        });
        *page = found;
        *guess = false;
        if found.is_some() || !figures {
            return;
        }
        if money.is_some() && !aside {
            seen.note(format!(
                "{name}: no page you read says {text}, so it is left out"
            ));
            text.clear();
        } else {
            seen.note(format!(
                "{name}: no page you read says {text}, so it is shown as a guess"
            ));
            *guess = true;
        }
    }

    /// Whose word it is: that of the place itself, where it says so too.
    pub(super) fn rests_on(&mut self, own: Citation, seen: &Evidence) {
        let Self::Said { text, page, .. } = self else {
            return;
        };
        let says = |s: &Source| {
            comparison::contains_value(&s.text, text) || comparison::tells(&s.text, text)
        };
        let moves = page.is_some_and(|page| page != THEIRS && page != own);
        if moves && seen.page(own).is_some_and(says) {
            *page = Some(own);
        }
    }

    /// The same for what only the page of the thing itself can say, as what
    /// others think of it. Without that it is taken out.
    pub(super) fn on_page(&mut self, name: &str, from: Option<Citation>, seen: &Evidence) {
        let Self::Said { text, page, guess } = self else {
            return *self = Self::default();
        };
        let on = page.or(from).filter(|n| {
            let source = seen.page(*n);
            source.is_some_and(|s| comparison::contains_value(&s.text, text))
        });
        if on.is_none() && !text.is_empty() {
            seen.note(format!(
                "{name}: its page doesn't say {text}, so it is left out"
            ));
            text.clear();
        }
        (*page, *guess) = (on, false);
    }
}

/// A figure and what it counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number {
    pub is: i128,
    pub unit: String,
}

impl Number {
    pub fn plain(is: i128) -> Self {
        Self {
            is,
            unit: String::new(),
        }
    }

    pub fn is_money(&self) -> bool {
        money::currency(&self.unit)
    }

    /// As a person would write it.
    pub fn written(&self, language: &str) -> String {
        // Whole amounts without cents, and no more decimals than one reads.
        let step = match self.is.abs() / ONE {
            0..10 => ONE / 100,
            10..100 if self.is_money() => ONE / 100,
            10..100 => ONE / 10,
            _ => ONE,
        };
        let half = if self.is < 0 { -step / 2 } else { step / 2 };
        let near = (self.is + half) / step * step;
        let unit = match self.unit.as_str() {
            "€" => "EUR",
            "$" => "USD",
            "£" => "GBP",
            unit => unit,
        };
        formula::precise(near, unit, language, true).unwrap_or_default()
    }
}

/// An amount of money in words that hold just one.
pub fn priced(text: &str) -> Option<Number> {
    let is = formula::amount(text)?;
    let unit = asked::amounts(text).next()?.unit;
    Some(Number { is, unit })
}

/// One way to write each money, so that amounts can be added.
pub(super) fn same_money(unit: &str) -> &str {
    const SAME: [(&str, &[&str]); 7] = [
        ("€", &["eur", "euro", "euros", "€"]),
        ("$", &["usd", "dollars", "us$", "$"]),
        ("£", &["gbp", "pounds", "£"]),
        ("zł", &["pln", "zł"]),
        ("Kč", &["czk", "kč"]),
        ("kr", &["sek", "nok", "dkk", "kr"]),
        ("Ft", &["huf", "ft"]),
    ];
    let low = unit.to_lowercase();
    let same = SAME.iter().find(|(_, all)| all.contains(&low.as_str()));
    same.map_or(unit, |(one, _)| one)
}

/// The one figure in some words, and what it counts: "304 mm", "18 h".
pub fn figure(text: &str) -> Option<Number> {
    if let Some(money) = priced(text) {
        return Some(money);
    }
    let is = formula::amount(text)?;
    let unit = text.trim_start_matches(|c: char| !c.is_ascii_digit());
    let unit = unit.trim_start_matches(|c: char| {
        c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}')
    });
    let unit = truncate(unit.trim(), 24).0;
    Some(Number { is, unit })
}

/// How long something takes, in seconds: "2 h 31 min", "45 min", "3 days".
pub fn lasts(text: &str) -> Option<i128> {
    const UNITS: [(&[&str], i128); 4] = [
        (&["d", "day", "days", "dni", "dzień", "tag", "tage"], 86_400),
        (&["h", "hr", "hrs", "hour", "hours", "godz", "std"], 3600),
        (&["min", "mins", "minute", "minutes", "minut"], 60),
        (&["s", "sec", "second", "seconds", "sek"], 1),
    ];
    let mut all = pieces(text).into_iter().peekable();
    let (mut out, mut any) = (0, false);
    while let Some(piece) = all.next() {
        let (Piece::Number(number), Some(Piece::Word(unit))) = (piece, all.next()) else {
            return None;
        };
        let (_, one) = UNITS.iter().find(|(words, _)| words.contains(&&*unit))?;
        (out, any) = (number.checked_mul(*one)?.checked_add(out)?, true);
    }
    any.then_some(out)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number(i128),
    Word(String),
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut out = vec![];
    let mut rest = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    while let Some(first) = rest.chars().next() {
        let of = |c: char| c.is_alphanumeric() && c.is_ascii_digit() == first.is_ascii_digit();
        let end = rest.find(|c| !of(c)).unwrap_or(rest.len());
        let (piece, left) = rest.split_at(end);
        out.push(match piece.parse() {
            Ok(number) => Piece::Number(number),
            Err(_) => Piece::Word(piece.to_lowercase()),
        });
        rest = left.trim_start_matches(|c: char| !c.is_alphanumeric());
    }
    out
}

/// Which of two comes first where they stand under each other: amounts and
/// times by how much they are and before words, words as in a book, and
/// numbers within them as numbers.
pub fn in_order(a: &str, b: &str) -> std::cmp::Ordering {
    let much = |text: &str| lasts(text).map(|s| s * ONE).or(figure(text).map(|n| n.is));
    let key = |text: &str| {
        let much = much(text);
        (much.is_none(), much, pieces(text))
    };
    key(a).cmp(&key(b))
}

/// What a formula would call it: "Battery life" is `battery_life`.
pub fn key(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_owned()
}

/// Works out a formula over names.
pub(super) fn work_out(
    text: &str,
    of: &dyn Fn(&str) -> Option<Number>,
) -> std::result::Result<Number, String> {
    let ops = parse_named(text)?;
    let mut units: Vec<Option<String>> = vec![];
    let mut inputs = vec![0; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        let mut pop = || units.pop().flatten();
        let unit = match op {
            Op::Field(name) => {
                let number = of(name).ok_or_else(|| format!("nothing says what {name} is"))?;
                inputs[i] = number.is;
                Some(number.unit).filter(|u| !u.is_empty())
            }
            Op::Constant(n) => {
                inputs[i] = i128::from(*n) * ONE;
                None
            }
            Op::Millionths(n) => {
                inputs[i] = i128::from(*n);
                None
            }
            Op::Money { text, .. } => {
                let number = figure(text).ok_or_else(|| format!("{text} is not one amount"))?;
                inputs[i] = number.is;
                Some(number.unit).filter(|u| !u.is_empty())
            }
            Op::Div => {
                let (below, above) = (pop(), pop());
                above.filter(|a| below.as_ref() != Some(a))
            }
            Op::Add | Op::Sub | Op::Mul => {
                let (b, a) = (pop(), pop());
                let both = a.as_ref().zip(b.as_ref());
                if *op != Op::Mul
                    && let Some((a, b)) = both.filter(|(a, b)| a != b)
                    && (money::currency(a) || money::currency(b))
                {
                    return Err(format!("{a} and {b} are not the same money"));
                }
                // An hourly wage times hours is money.
                let money = |u: &Option<String>| u.as_deref().is_some_and(money::currency);
                if money(&b) {
                    b
                } else {
                    a.or(b)
                }
            }
            Op::If => {
                let (no, yes) = (pop(), pop());
                pop();
                yes.or(no)
            }
            Op::Le | Op::Eq => {
                pop();
                pop();
                None
            }
            Op::Unit(_) => continue,
            Op::Control(_) | Op::Value { .. } | Op::Least | Op::Most => {
                return Err("call things by their names in a sum".into())
            }
        };
        units.push(unit);
    }
    let is = zephium_search::formula::calculate(
        &ops,
        || format!("\"{}\" can not be worked out", truncate(text, 80).0),
        |i, _| Ok(inputs[i]),
    )?;
    Ok(Number {
        is,
        unit: units.pop().flatten().unwrap_or_default(),
    })
}

/// What words say, without the parts of them that say that nothing is known:
/// "Praised by day; at night not tested". `None` where that is all.
pub(super) fn known_part(text: &str) -> Option<String> {
    let whole = text.trim();
    if !says_nothing(whole) {
        return (!whole.is_empty()).then(|| whole.to_owned());
    }
    let parts = whole.split("; ").filter(|part| !says_nothing(part));
    let left = parts.collect::<Vec<_>>().join("; ");
    (!left.is_empty()).then_some(left)
}

pub(in crate::workspace) fn says_nothing(text: &str) -> bool {
    const WHOLE: [&str; 16] = [
        "unknown",
        "unresolved",
        "unpublished",
        "unconfirmed",
        "unclear",
        "unspecified",
        "no data",
        "no information",
        "no details",
        "n/a",
        "brak danych",
        "brak informacji",
        "nieznan",
        "keine angabe",
        "unbekannt",
        "sin datos",
    ];
    const NOT: [&str; 7] = ["not", "never", "nie", "nicht", "non", "no", "pas"];
    const KNOWN: [&str; 33] = [
        "assess",
        "tested",
        "stated",
        "evaluat",
        "isolat",
        "specif",
        "mention",
        "known",
        "listed",
        "disclos",
        "publish",
        "confirm",
        "establish",
        "measured",
        "rated",
        "reviewed",
        "told",
        "given",
        "covered",
        "podan",
        "określ",
        "znan",
        "sprawdz",
        "bekannt",
        "angegeben",
        "getestet",
        "geprüft",
        "précis",
        "indiqu",
        "testé",
        "indicad",
        "especific",
        "probad",
    ];
    // The work handed back to whoever asked for it.
    const BACK: [&str; 15] = [
        "to investigate",
        "worth investigating",
        "to look into",
        "worth a look",
        "worth looking",
        "worth checking",
        "to research",
        "to explore",
        "to consider",
        "worth considering",
        "do sprawdzenia",
        "do rozważenia",
        "warto sprawdzić",
        "zu prüfen",
        "à étudier",
    ];
    let text = text.to_lowercase();
    if BACK.iter().any(|said| text.contains(said)) {
        return true;
    }
    // "No comparable fare found".
    let is_none = ["no ", "none ", "keine ", "brak "]
        .iter()
        .any(|no| text.starts_with(no));
    if is_none && text.trim_end_matches('.').ends_with(" found") {
        return true;
    }
    if WHOLE.iter().any(|said| text.contains(said)) {
        return true;
    }
    let words = text.split_whitespace();
    let words: Vec<&str> = words
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    let is_not = |w: &str| NOT.contains(&w) || w.ends_with("n't") || w.ends_with("n’t");
    words.iter().enumerate().any(|(i, word)| {
        // "No known faults" does say something.
        let next = words[i + 1..].iter().take(3);
        let mut next = next.filter(|w| *word != "no" || !w.starts_with("known"));
        is_not(word) && next.any(|w| KNOWN.iter().any(|known| w.starts_with(known)))
    })
}

#[test]
fn what_nobody_knows_is_not_told() {
    let known = |text: &str| known_part(text);
    for nothing in [
        "Not tested in the cited review",
        "not separately tested",
        "Unknown",
        "wasn't tested",
        "nie podano",
        "No comparable Warsaw fare found",
        "Nicht angegeben",
        "Alternative to investigate for simpler operation",
        "",
    ] {
        assert_eq!(known(nothing), None, "{nothing}");
    }
    let half = "Casual photos praised; indoors not isolated";
    assert_eq!(known(half).as_deref(), Some("Casual photos praised"));
    for told in [
        "not available in Poland",
        "No known faults",
        "sharp by day, weak at night",
        "not waterproof",
    ] {
        assert_eq!(known(told).as_deref(), Some(told));
    }
}
