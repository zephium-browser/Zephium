use crate::*;
use serde::{Deserialize, Serialize};
use zephium_engine::workflow::{Anchor, Region};

/// Decimal strings keep source precision. A money sign is never converted to an assumed currency.
#[derive(Clone, PartialEq, Eq)]
pub enum Value {
    Number(String),
    Money { unit: String, amount: String },
    Count { amount: u64, noun: String },
    Date(Date),
    Text(String),
    List(Vec<String>),
    Table(Vec<Vec<String>>),
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Kind {
    Number,
    Money(String),
    Count(String),
    Date,
    Text,
    List,
    Table(usize),
    Button,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub anchor: Anchor,
    pub kind: Kind,
}
impl Target {
    pub fn place(self, url: &str, quote: String) -> Result<PagePlace, Error> {
        let at = PagePlace {
            url: address(url)?,
            selector: serde_json::to_string(&self)
                .map_err(|_| Error::Refused(Reason::InvalidTarget))?,
            quote,
        };
        Self::read(&at)?;
        Ok(at)
    }
    pub fn read(at: &PagePlace) -> Result<Self, Error> {
        if !at.valid() || address(&at.url)? != at.url {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        let target: Self = serde_json::from_str(&at.selector)
            .map_err(|_| Error::Refused(Reason::InvalidTarget))?;
        let a = &target.anchor;
        if !bounded(&a.tag, 64)
            || !bounded(&a.path, 512)
            || a.frames.len() > 4
            || a.evidence.as_ref().is_some_and(|ev| ev.top > 100)
            || (a.evidence.is_none() && [&a.id, &a.label, &a.heading].iter().all(|s| s.is_empty()))
            || [&a.id, &a.label, &a.heading].iter().any(|s| !text(s, 480))
            || (target.kind == Kind::Button && (!a.frames.is_empty() || !bounded(&at.quote, 480)))
        {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        Ok(target)
    }
}

fn decimal(s: &str) -> bool {
    let (whole, frac) = s
        .strip_prefix('-')
        .unwrap_or(s)
        .split_once('.')
        .map_or((s.strip_prefix('-').unwrap_or(s), None), |(a, b)| {
            (a, Some(b))
        });
    !whole.is_empty()
        && whole.len() <= 18
        && (whole == "0" || !whole.starts_with('0'))
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| (1..=6).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()))
}

impl Value {
    pub(crate) fn validate_place(
        &self,
        url: &str,
        at: &PagePlace,
        got: &Anchor,
    ) -> Result<(), Error> {
        let target = Target::read(at)?;
        let wanted = &target.anchor;

        if at.url != address(url)? || target.kind != self.kind() {
            return Err(Reason::ValueChanged.into());
        }
        if wanted.frames != got.frames
            || wanted.tag != got.tag
            || !wanted.id.is_empty() && wanted.id != got.id
            || !wanted.label.is_empty() && wanted.label != got.label
            || !wanted.heading.is_empty()
                && wanted.heading != got.heading
                && wanted.evidence.as_ref().is_none_or(|ev| ev.item.is_empty())
            || wanted
                .evidence
                .as_ref()
                .is_some_and(|ev| got.evidence.as_ref() != Some(ev))
        {
            return Err(Reason::Changed.into());
        }
        Ok(())
    }

    pub(crate) fn parse(tag: &str, s: &str, rows: &[Vec<String>]) -> Option<Self> {
        if !bounded(s, 8192) || s.trim() != s || rows.len() > 100 {
            return None;
        }
        if !rows.is_empty() || matches!(tag, "ul" | "ol" | "table") {
            let n = rows.first()?.len();
            if !(1..=32).contains(&n)
                || rows.iter().any(|r| {
                    !(1..=32).contains(&r.len())
                        || r.iter().any(|v| !text(v, 2048))
                        || r.iter().all(|v| v.trim().is_empty())
                })
            {
                return None;
            }
            return if tag == "table" || n > 1 {
                Some(Self::Table(rows.to_vec()))
            } else if rows.iter().all(|r| r.len() == 1) {
                Some(Self::List(rows.iter().flatten().cloned().collect()))
            } else {
                None
            };
        }

        if let Ok(d) = s.parse::<Date>() {
            return Some(Self::Date(d));
        }
        if decimal(s) {
            return Some(Self::Number(s.into()));
        }
        for unit in [
            "$", "€", "£", "¥", "₹", "USD", "EUR", "GBP", "PLN", "zł", "CAD", "AUD", "JPY",
        ] {
            if let Some(amount) = s.strip_prefix(unit).or_else(|| s.strip_suffix(unit)) {
                let amount = amount.trim();
                let normalized = amount.replace(',', ".");
                let fraction = normalized.split_once('.').map_or(0, |(_, v)| v.len());
                return (decimal(&normalized) && fraction <= 2).then(|| Self::Money {
                    unit: unit.into(),
                    amount: normalized,
                });
            }
        }
        if let Some((n, noun)) = s.split_once(' ')
            && let Ok(amount) = n.parse::<u64>()
            && noun.chars().all(char::is_alphabetic)
        {
            return Some(Self::Count {
                amount,
                noun: noun.into(),
            });
        }
        Some(Self::Text(s.into()))
    }

    fn kind(&self) -> Kind {
        match self {
            Self::Number(_) => Kind::Number,
            Self::Money { unit, .. } => Kind::Money(unit.clone()),
            Self::Count { noun, .. } => Kind::Count(noun.clone()),
            Self::Date(_) => Kind::Date,
            Self::Text(_) => Kind::Text,
            Self::List(_) => Kind::List,
            Self::Table(rows) => Kind::Table(rows[0].len()),
        }
    }

    pub(crate) fn observation(&self, condition: &Condition, display: &str) -> Option<Observation> {
        Some(match condition {
            Condition::Appeared => Observation::Present,
            Condition::TextEquals(_) => Observation::Text(display.into()),
            Condition::Below(_) => Observation::Number(match self {
                Self::Count { amount, .. } => i64::try_from(*amount).ok()?,
                Self::Number(n) | Self::Money { amount: n, .. } => {
                    // For a strict integer threshold floor(x) < limit iff x < limit.
                    let (whole, part) = n.split_once('.').unwrap_or((n, ""));
                    let v = whole.parse::<i64>().ok()?;
                    v.checked_sub(i64::from(
                        n.starts_with('-') && part.bytes().any(|b| b != b'0'),
                    ))?
                }
                _ => return None,
            }),
        })
    }

    pub fn change(collection: &Collection, piece: &Piece) -> Option<f32> {
        let number = |v: Self| match v {
            Self::Number(n) | Self::Money { amount: n, .. } => n.parse::<f64>().ok(),
            Self::Count { amount, .. } => Some(amount as f64),
            _ => None,
        };
        let old = number(Self::stored(
            collection,
            &Piece {
                value: piece.previous.clone()?,
                ..piece.clone()
            },
        )?)?;
        let new = number(Self::stored(collection, piece)?)?;
        let pct = ((new - old) / old.abs() * 100.) as f32;
        pct.is_finite().then_some(pct)
    }

    pub fn stored(collection: &Collection, piece: &Piece) -> Option<Self> {
        if piece.id != collection.id {
            return None;
        }
        let target = Target::read(&collection.at).ok()?;
        let rows = match target.kind {
            Kind::Table(_) | Kind::List => serde_json::from_str(&piece.value).ok()?,
            _ => Vec::new(),
        };
        let value = Self::parse(&target.anchor.tag, &piece.value, &rows)?;
        (value.kind() == target.kind).then_some(value)
    }
}

#[derive(Clone)]
pub struct Grab {
    /// Actual selected element and number of levels climbed from the pointer.
    pub tag: String,
    pub parents: u8,
    pub follow: Follow,
    pub(crate) profile: ProfileId,
    pub at: PagePlace,
    pub value: Value,
    pub display: String,
    pub png: Vec<u8>,
    pub captured_ms: i64,
}

impl Grab {
    pub(crate) fn new(
        profile: ProfileId,
        url: &str,
        r: Region,
        png: Vec<u8>,
        expected: Option<&PagePlace>,
    ) -> Result<Self, Error> {
        let value = Value::parse(&r.anchor.tag, &r.text, &r.rows).ok_or(Reason::ValueChanged)?;
        let tag = r.anchor.tag.clone();
        let follow = match r.anchor.evidence.as_ref().map_or(0, |ev| ev.top) {
            0 if !r.rows.is_empty() => Follow::Auto,
            0 => Follow::Item,
            n => Follow::Top(n),
        };
        let display = if r.rows.is_empty() {
            r.text
        } else {
            serde_json::to_string(&r.rows).map_err(|_| Error::Refused(Reason::InvalidTarget))?
        };
        if !bounded(&display, 8192) {
            return Err(Reason::TooLarge.into());
        }
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Reason::CaptureFailed.into());
        }
        if png.len() > 8 * 1024 * 1024 {
            return Err(Reason::PictureLimit.into());
        }
        let at = if let Some(at) = expected {
            value.validate_place(url, at, &r.anchor)?;
            at.clone()
        } else {
            let quote = if r.anchor.label.is_empty() {
                r.anchor.heading.clone()
            } else {
                r.anchor.label.clone()
            };
            Target {
                anchor: r.anchor,
                kind: value.kind(),
            }
            .place(url, quote)?
        };
        Ok(Self {
            tag,
            parents: r.parents,
            follow,
            profile,
            at,
            value,
            display,
            png,
            captured_ms: jiff::Timestamp::now().as_millisecond(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unlabelled_row_can_move_but_cannot_be_substituted() {
        let profile = ProfileId::generate();
        let url = "https://site.example/list?q=open&utm_source=campaign";
        let region = |path: &str, item: &str, price: &str| {
            let wire = serde_json::json!({
                "anchor":{"frames":[],"tag":"span","id":"","label":"","heading":"","path":path,
                    "evidence":{"attr":"","role":"","landmark":"main:","column":"","item":item,
                    "link":"","words":"currency","context":"","top":0}},
                "text":price,"rows":[],"token":1,"parents":1,"masks":[],
                "tile":{"row":0,"col":0,"rows":1,"cols":1},
                "rect":{"x":0,"y":0,"width":20,"height":10,"viewport":800,"scroll_x":0,"scroll_y":0}
            });
            serde_json::from_value(wire).unwrap()
        };
        let png = || b"\x89PNG\r\n\x1a\n".to_vec();
        let first = Grab::new(
            profile,
            url,
            region("li.0/span.1", "pears", "$10"),
            png(),
            None,
        )
        .unwrap();
        assert_eq!(first.at.url, "https://site.example/list?q=open");
        assert_eq!(first.parents, 1);
        let refresh = |item| {
            Grab::new(
                profile,
                url,
                region("li.2/span.1", item, "$12"),
                png(),
                Some(&first.at),
            )
        };
        assert_eq!(refresh("pears").unwrap().display, "$12");
        assert!(matches!(
            refresh("plums"),
            Err(Error::Refused(Reason::Changed))
        ));
    }

    #[test]
    fn watches_refuse_ambiguous_numbers_and_do_not_round_prices_across_the_threshold() {
        for raw in ["$1,299", "$1.234,20", "$--4", "$NaN", "$", "$12 total"] {
            assert!(Value::parse("span", raw, &[]).is_none());
        }
        let price = Value::parse("span", "$899.99", &[]).unwrap();
        assert_eq!(
            price.observation(&Condition::Below(900), "$899.99"),
            Some(Observation::Number(899))
        );
        assert!(price.kind() != Value::parse("span", "€899.99", &[]).unwrap().kind());
        assert!(Value::parse("ul", "items", &[]).is_none());
        assert!(Value::parse("table", "prices", &[vec![String::new()]]).is_none());
        assert!(matches!(
            Value::parse("time", "2028-02-29", &[]),
            Some(Value::Date(_))
        ));
        assert!(matches!(
            Value::parse("span", "5 comments", &[]),
            Some(Value::Count { amount: 5, .. })
        ));
    }
}
