//! The parts a piece of work is made of on the canvas. Whoever does the work
//! says which part, with what in it and what it belongs to, and never how it
//! looks. How something looks, what is known of it elsewhere, sums and what
//! follows from them come from the app, so each of them is as good as the
//! last one, whoever put it up: our agent, one from outside, a person.

mod aloud;
mod asked;
#[cfg(test)]
mod tests;
mod tools;
mod value;
mod want;
mod words;
mod work;
mod worth;
pub use tools::{call, is_block, tools, Told, ToolSpec};
pub(in crate::workspace) use value::says_nothing;
pub use value::{figure, in_order, key, lasts, priced, Number, Value, THEIRS};
pub use want::{about, called, is_sign, ranks, same_model, Clip, Got, Sight, Want};
pub(crate) use words::written;
pub use work::{distance, Amount, Board, Cell, Courses, Held, Kit, Line, Place, Row};
pub(in crate::workspace) use worth::short;
pub use worth::{begin, Planned};
pub(in crate::workspace) use worth::{month_meant, spelled, Calls};

use super::answer::{Citation, Op};
use super::formula::{self, ONE};
use super::*;
use std::cell::RefCell;
use zephium_core::thing::Kind;
use zephium_core::work::context::truncate;

/// One block, by the name its maker gave it. Put up again under that name it
/// takes the place of what stood there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The block, or the thing in it, that this one says more of.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
    #[serde(flatten)]
    pub what: What,
}

impl Made {
    /// The map the app puts beside a part with places in it.
    pub(in crate::workspace) fn map_of(id: &str) -> Self {
        Self {
            id: "map_of_the_days".into(),
            title: String::new(),
            of: id.to_owned(),
            what: What::Map(Map {
                shows: vec![id.to_owned()],
                items: vec![],
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "block", rename_all = "snake_case")]
pub enum What {
    Thing(Box<One>),
    Set(Set),
    Costs(Set),
    Compare(Compare),
    Choose(Choose),
    Chart(Chart),
    Control(Control),
    Map(Map),
    Weather(Ask),
    Journey(Journey),
    Days(Days),
    Works(Works),
    FindOut(FindOut),
    Steps(Steps),
    Letter(Letter),
    Films(Show),
    Pictures(Show),
    Curve(Curve),
    Table(Table),
    Due(Due),
}

impl What {
    /// The function that puts it up.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Thing(_) => "thing",
            Self::Set(_) => "set",
            Self::Costs(_) => "costs",
            Self::Compare(_) => "compare",
            Self::Choose(_) => "choose",
            Self::Chart(_) => "chart",
            Self::Control(_) => "control",
            Self::Map(_) => "map",
            Self::Weather(_) => "weather",
            Self::Journey(_) => "journey",
            Self::Days(_) => "days",
            Self::Works(_) => "works",
            Self::FindOut(_) => "find_out",
            Self::Steps(_) => "steps",
            Self::Letter(_) => "letter",
            Self::Films(_) => "films",
            Self::Pictures(_) => "pictures",
            Self::Curve(_) => "curve",
            Self::Table(_) => "table",
            Self::Due(_) => "due",
        }
    }
}

/// A thing in a block. What is not said of it, the app looks for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    /// What it is here for: "Graphics card".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// Why this one, in one line.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// The page it was seen on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub price: Value,
    /// How many of it.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub count: Value,
    /// What those who had it say, as the page writes it: "9.1", "4.6 (812)".
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub rating: Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub near: String,
    #[serde(with = "pairs", skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, Value)>,
    /// Others that could stand in its place.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Item>,
    /// Which of them does: 0 is this one.
    #[serde(skip_serializing_if = "is_first")]
    pub now: usize,
}

fn is_first(n: &usize) -> bool {
    *n == 0
}

/// Kept in the order they were said, which a map would lose.
mod pairs {
    use super::*;
    use serde::ser::SerializeMap as _;

    pub fn serialize<S: serde::Serializer>(
        all: &[(String, Value)],
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(all.len()))?;
        for (name, value) in all {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Vec<(String, Value)>, D::Error> {
        struct All;
        impl<'de> serde::de::Visitor<'de> for All {
            type Value = Vec<(String, Value)>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("facts are {\"Battery\": \"30 h\"}")
            }
            fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
                Ok(vec![])
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut out = vec![];
                while let Some(one) = map.next_entry()? {
                    out.push(one);
                }
                Ok(out)
            }
        }
        d.deserialize_any(All)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct One {
    pub item: Item,
}

/// Things that make one whole, or amounts that add up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Set {
    pub items: Vec<Item>,
    /// What they have for it.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub limit: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
}

/// Something one has to see. The app finds what shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    pub about: String,
}

/// Something that has to hold for the whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    pub says: String,
    pub holds: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Better {
    More,
    Less,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measure {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub better: Option<Better>,
    /// Worked out for each of them, where no page says it.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub value: Value,
    /// The one that is better in it, where that is no figure.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub best: String,
}

/// The days somebody is at the places that are held against each other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Then {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
}

impl Then {
    /// The month it is in, where it is one.
    fn month(&self) -> Option<&'static str> {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let of = |day: &str| -> Option<usize> { day.get(5..7)?.parse().ok() };
        let from = of(&self.from)?;
        let same = self.to.is_empty() || of(&self.to) == Some(from);
        let month = from.checked_sub(1).filter(|_| same)?;
        MONTHS.get(month).copied()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compare {
    pub items: Vec<Item>,
    pub by: Vec<Measure>,
    /// The one to take, or "least Price", "most Battery" where that follows
    /// from what a person sets.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub take: String,
    /// What a price is for: "a night".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub per: String,
    #[serde(flatten)]
    pub then: Then,
    /// Where they have to get to from each of them, as they call it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reach: String,
    /// They stand on the canvas from before, so nobody has to see them again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub known: bool,
    /// The one they took themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<usize>,
}

/// Several of a kind that one looks at to settle on one: where to sleep,
/// where to eat, which phone. The one that is taken counts in the sums.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choose {
    pub items: Vec<Item>,
    /// What a price is for: "a night".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub per: String,
    #[serde(flatten)]
    pub then: Then,
    /// Where they have to get to from each of them, as they call it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reach: String,
    #[serde(skip_serializing_if = "is_first")]
    pub taken: usize,
}

impl Compare {
    /// Which one to take is worked out from what they set.
    pub(in crate::workspace) fn follows(&self) -> bool {
        let take = self.take.trim();
        ["most ", "least "]
            .iter()
            .any(|order| take.starts_with(order))
    }
}

impl Choose {
    /// Of two, one is not looked at first and the other after it: they are
    /// held against each other, by all that is said of either.
    fn of_two(self) -> Compare {
        let mut by: Vec<Measure> = vec![];
        let names = self.items.iter().flat_map(|item| &item.facts);
        // Of what one pays less is better. Of anything else it depends.
        let is_paid = |name: &str| {
            self.items.iter().all(|item| {
                let mut facts = item.facts.iter().filter(|(had, _)| key(had) == key(name));
                let is_money =
                    |value: &Value| value.words().split_whitespace().any(money::currency);
                facts.next().is_some_and(|(_, value)| is_money(value))
            })
        };
        for (name, _) in names {
            if !by.iter().any(|had| key(&had.name) == key(name)) {
                by.push(Measure {
                    name: name.clone(),
                    better: is_paid(name).then_some(Better::Less),
                    ..Measure::default()
                });
            }
        }
        let mut own = |name: &str, better, is_told: &dyn Fn(&Item) -> bool| {
            if self.items.iter().any(is_told) {
                by.push(Measure {
                    name: name.into(),
                    better: Some(better),
                    ..Measure::default()
                });
            }
        };
        own("Rating", Better::More, &|item| !item.rating.is_empty());
        own("Price", Better::Less, &|item| {
            !item.price.is_empty() || item.kind == Some(Kind::Ware)
        });
        Compare {
            take: self.items.first().map(Item::called).unwrap_or_default(),
            items: self.items,
            by,
            per: self.per,
            then: self.then,
            reach: self.reach,
            ..Compare::default()
        }
    }
}

/// Where things are: those of other blocks, and some of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Map {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub name: String,
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub rows: Vec<Bar>,
    /// What they have to reach or stay under.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub line: Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub line_says: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub better: Option<Better>,
}

/// How amounts go from step to step. Each step is worked out from the one
/// before, or a page gives them all.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curve {
    pub lines: Vec<Course>,
    /// How many steps there are after the first.
    pub upto: u16,
    /// What one of them is called: "Month".
    pub step: String,
    /// What each is called, where they are no numbers: "2020".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Course {
    pub name: String,
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub start: Value,
    /// What it is a step later, with `was` for what it was and `at` for the
    /// number of the step.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub each: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

/// Many of a kind with the same few things said of each, to find one in or
/// to put in another order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub name: String,
    pub cells: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

/// Something a person can move. All of its numbers are in millionths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub says: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(with = "decimal")]
    pub min: i64,
    #[serde(with = "decimal")]
    pub max: i64,
    #[serde(with = "decimal")]
    pub step: i64,
    #[serde(with = "decimal")]
    pub value: i64,
    /// Instead of a range: each of them counts as its place, from 0.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// A number as it is written, kept exact.
mod decimal {
    use super::*;

    pub fn serialize<S: serde::Serializer>(n: &i64, s: S) -> std::result::Result<S::Ok, S::Error> {
        if *n % ONE as i64 == 0 {
            s.serialize_i64(*n / ONE as i64)
        } else {
            s.serialize_f64(*n as f64 / ONE as f64)
        }
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<i64, D::Error> {
        let n = f64::deserialize(d)?;
        let kept = n.is_finite() && n.abs() < 1e12;
        let n = kept.then(|| (n * ONE as f64).round() as i64);
        n.ok_or_else(|| serde::de::Error::custom("that number is too large"))
    }
}

/// A place and the days one is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub place: String,
    pub from: String,
    pub to: String,
    /// What it means for them, in one line.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Leg {
    pub day: String,
    pub leaves: Value,
    pub from: String,
    pub lands: Value,
    pub to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub takes: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stops: String,
}

/// One ticket.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trip {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub by: String,
    pub price: Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
    pub legs: Vec<Leg>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Journey {
    pub ways: Vec<Trip>,
    #[serde(skip_serializing_if = "is_first")]
    pub taken: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stop {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub price: Value,
    /// When one gets in on that day.
    #[serde(skip_serializing_if = "Value::is_empty")]
    pub open: Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub near: String,
    /// It is a place or a thing of its own that can be shown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub seen: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// "2027-03-12", where it has one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub stops: Vec<Stop>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Days {
    /// Where they are. The weather of these days comes with it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    pub days: Vec<Day>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub what: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub more: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moment {
    /// A part, or "from > to" for what goes between two.
    pub at: String,
    pub says: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub holds: String,
}

/// How something works.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Works {
    pub parts: Vec<Node>,
    pub ways: Vec<Way>,
    /// One real case, followed from the first to the last.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub example: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Moment>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub says: String,
    /// The question or the end it leads to.
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Question {
    pub id: String,
    pub asks: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub how: String,
    pub answers: Vec<Reply>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct End {
    pub id: String,
    pub says: String,
    pub does: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

/// One question after the other, until one knows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FindOut {
    pub questions: Vec<Question>,
    pub ends: Vec<End>,
    /// What they said so far.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<usize>,
}

/// When something is due, and what follows if nothing comes: days that all
/// count from one. That one they set themselves where they never said it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Due {
    /// What happens on the day they count from: "You moved out".
    pub says: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub on: String,
    /// Nobody said that day, so it can be set.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// It is still to come.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ahead: bool,
    pub then: Vec<Falls>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Falls {
    pub months: u16,
    pub days: u16,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

const FIRST_DAY: jiff::civil::Date = jiff::civil::date(1970, 1, 1);

impl Due {
    /// How far the day can be set, behind today and ahead of it.
    pub fn range(&self, today: jiff::civil::Date) -> [i64; 2] {
        let now = Self::number(today);
        match self.ahead {
            true => [now - 31, now + 184],
            false => [now - 184, now + 31],
        }
    }

    /// A day as the number it is set by.
    pub fn number(day: jiff::civil::Date) -> i64 {
        let since = FIRST_DAY.until(day).unwrap_or_default();
        since.get_days().into()
    }

    pub fn first(&self) -> Option<jiff::civil::Date> {
        self.on.parse().ok()
    }

    fn set(&mut self, to: i64) -> Option<()> {
        let to = i32::try_from(to).ok().filter(|_| self.open)?;
        let day = FIRST_DAY.checked_add(jiff::Span::new().try_days(to).ok()?);
        self.on = day.ok()?.to_string();
        Some(())
    }

    /// The day something falls on.
    pub fn day(&self, falls: &Falls) -> Option<jiff::civil::Date> {
        let after = jiff::Span::new().try_months(falls.months).ok()?;
        let month = self.first()?.checked_add(after).ok()?;
        month
            .checked_add(jiff::Span::new().try_days(falls.days).ok()?)
            .ok()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Letter {
    /// How they asked for a text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asked: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subject: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub does: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub how: String,
    /// What they type, word for word.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Citation>,
}

/// How to do something.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Steps {
    pub steps: Vec<Step>,
    /// How many of them are done.
    #[serde(skip_serializing_if = "is_first")]
    pub done: usize,
}

/// What a person changes in a block by hand. Everything that hangs on it
/// follows at once, and nobody has to be asked for that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    /// In millionths, or a day by its number.
    Set(i64),
    Swap {
        item: usize,
        now: usize,
    },
    Take(usize),
    /// They said this to the question that stands there.
    Say(usize),
    /// Back to the question they answered as this one.
    Back(usize),
}

impl Item {
    /// What stands there now.
    pub fn is(&self) -> &Self {
        self.now
            .checked_sub(1)
            .and_then(|n| self.others.get(n))
            .unwrap_or(self)
    }

    pub fn called(&self) -> String {
        match self.id.is_empty() {
            true => key(&self.name),
            false => key(&self.id),
        }
    }

    /// This one and all that could stand in its place.
    pub fn all(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.others)
    }

    pub(in crate::workspace) fn all_mut(&mut self, each: &mut dyn FnMut(&mut Self)) {
        each(self);
        self.others.iter_mut().for_each(each);
    }

    pub fn wants(&self) -> Want {
        Want::Thing {
            name: self.name.clone(),
            kind: self.kind.unwrap_or_default(),
            near: self.near.clone(),
        }
    }
}

impl Stop {
    /// As a thing, which is what one looks for to show it.
    pub fn item(&self, place: &str) -> Item {
        let near = match self.near.is_empty() {
            true => place,
            false => &self.near,
        };
        Item {
            name: self.name.clone(),
            kind: Some(Kind::Place),
            near: near.to_owned(),
            page: self.page,
            ..Item::default()
        }
    }
}

impl Made {
    /// The place they have to get to from each of these. One with a figure in
    /// it is an address, and that is told to nobody.
    pub fn reach(&self) -> Option<Item> {
        let (What::Choose(Choose { reach, items, .. })
        | What::Compare(Compare { reach, items, .. })) = &self.what
        else {
            return None;
        };
        let is_place = !reach.is_empty() && !reach.bytes().any(|b| b.is_ascii_digit());
        is_place.then(|| Item {
            name: reach.clone(),
            kind: Some(Kind::Place),
            near: items
                .first()
                .map(|item| item.near.clone())
                .unwrap_or_default(),
            ..Item::default()
        })
    }

    pub fn items(&self) -> &[Item] {
        match &self.what {
            What::Thing(one) => std::slice::from_ref(&one.item),
            What::Set(set) | What::Costs(set) => &set.items,
            What::Compare(compare) => &compare.items,
            What::Choose(choose) => &choose.items,
            What::Map(map) => &map.items,
            _ => &[],
        }
    }

    pub(in crate::workspace) fn items_mut(&mut self) -> &mut [Item] {
        match &mut self.what {
            What::Thing(one) => std::slice::from_mut(&mut one.item),
            What::Set(set) | What::Costs(set) => &mut set.items,
            What::Compare(compare) => &mut compare.items,
            What::Choose(choose) => &mut choose.items,
            What::Map(map) => &mut map.items,
            _ => &mut [],
        }
    }

    /// Every value in it.
    fn values(&self) -> Vec<&Value> {
        let mut out = vec![];
        for item in self.items().iter().flat_map(Item::all) {
            out.extend([&item.price, &item.count]);
            out.extend(item.facts.iter().map(|(_, value)| value));
        }
        match &self.what {
            What::Set(set) | What::Costs(set) => out.push(&set.limit),
            What::Compare(compare) => out.extend(compare.by.iter().map(|m| &m.value)),
            What::Chart(chart) => {
                out.push(&chart.line);
                out.extend(chart.rows.iter().map(|r| &r.value));
            }
            What::Curve(curve) => {
                let lines = curve.lines.iter();
                out.extend(lines.flat_map(|l| [&l.start, &l.each].into_iter().chain(&l.points)));
            }
            What::Table(table) => out.extend(table.rows.iter().flat_map(|row| &row.cells)),
            What::Journey(journey) => out.extend(journey.ways.iter().map(|w| &w.price)),
            What::Days(days) => {
                let stops = days.days.iter().flat_map(|d| &d.stops);
                out.extend(stops.map(|s| &s.price));
            }
            _ => {}
        }
        out
    }

    /// Every sum and condition in it.
    fn sums(&self) -> Vec<&str> {
        let values = self.values().into_iter().filter_map(|value| match value {
            Value::Sum { sum, .. } => Some(sum.as_str()),
            Value::Said { .. } => None,
        });
        let mut out: Vec<_> = values.collect();
        if let What::Set(set) | What::Costs(set) = &self.what {
            out.extend(set.checks.iter().map(|c| c.holds.as_str()));
        }
        out
    }

    /// Whether something in it is worked out from this.
    pub fn hangs_on(&self, id: &str) -> bool {
        let named = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        self.sums().iter().any(|sum| {
            let mut names = sum.split(|c| !named(c));
            names.any(|name| name.split('.').next().is_some_and(|name| key(name) == id))
        })
    }

    /// Changes what a person changed. `None` where nothing of it is there.
    pub fn turn(&mut self, turn: &Turn) -> Option<()> {
        match (&mut self.what, turn) {
            (What::Control(control), Turn::Set(to)) => control.set(*to),
            (What::Due(due), Turn::Set(to)) => due.set(*to)?,
            (What::Set(_) | What::Costs(_), Turn::Swap { item, now }) => {
                let item = self.items_mut().get_mut(*item)?;
                (*now <= item.others.len()).then(|| item.now = *now)?;
            }
            (What::Compare(compare), Turn::Take(at)) => {
                (*at < compare.items.len()).then(|| compare.taken = Some(*at))?;
            }
            (What::Choose(choose), Turn::Take(at)) => {
                (*at < choose.items.len()).then(|| choose.taken = *at)?;
            }
            (What::Journey(journey), Turn::Take(at)) => {
                (*at < journey.ways.len()).then(|| journey.taken = *at)?;
            }
            (What::FindOut(find), Turn::Say(at)) => {
                let question = find.stands().0?;
                (*at < question.answers.len()).then(|| find.said.push(*at))?;
            }
            (What::FindOut(find), Turn::Back(at)) => find.said.truncate(*at),
            // The step they press is where they are.
            (What::Steps(steps), Turn::Take(at)) => {
                (*at <= steps.steps.len()).then(|| steps.done = *at)?;
            }
            _ => return None,
        }
        Some(())
    }
}

impl Control {
    fn set(&mut self, to: i64) {
        let (min, max) = (self.min, self.max.max(self.min));
        let to = to.clamp(min, max);
        let step = self.step.max(1);
        self.value = (min + (to - min + step / 2) / step * step).min(max);
    }
}

impl FindOut {
    /// The question that stands there now, or the end one came to, and what
    /// was said on the way.
    pub fn stands(&self) -> (Option<&Question>, Option<&End>, Vec<(&Question, &Reply)>) {
        let mut at = self.questions.first();
        let mut way = vec![];
        for said in &self.said {
            let Some((question, reply)) = at.and_then(|q| Some((q, q.answers.get(*said)?))) else {
                break;
            };
            way.push((question, reply));
            at = self.questions.iter().find(|q| q.id == reply.to);
            if at.is_none() {
                let end = self.ends.iter().find(|e| e.id == reply.to);
                return (None, end, way);
            }
        }
        (at, None, way)
    }
}

/// What was read so far and what the person said, to hold a block against,
/// and what has to be told to whoever puts it up.
pub struct Evidence<'a> {
    pub sources: &'a [Source],
    pub words: &'a str,
    notes: RefCell<Vec<String>>,
}

impl<'a> Evidence<'a> {
    pub fn new(sources: &'a [Source], words: &'a str) -> Self {
        Self {
            sources,
            words,
            notes: RefCell::default(),
        }
    }

    fn page(&self, n: Citation) -> Option<&Source> {
        self.sources.get(usize::from(n).checked_sub(1)?)
    }

    /// The page that a place or a thing has of itself, if it was found.
    fn own(&self, name: &str) -> Option<Citation> {
        Citation::try_from(own_site(self.sources, name)? + 1).ok()
    }

    fn note(&self, note: String) {
        let mut notes = self.notes.borrow_mut();
        if notes.len() < 12 && !notes.contains(&note) {
            notes.push(note);
        }
    }

    pub fn notes(self) -> Vec<String> {
        self.notes.into_inner()
    }
}

/// Which of these pages a place or a thing has of itself: the one whose
/// address is called like it.
pub(in crate::workspace) fn own_site(sources: &[Source], name: &str) -> Option<usize> {
    /// A shorter one is called like a town, or like anything.
    const LEAST: usize = 6;
    // What it is may stand before what it is called, as in "Restaurant Green
    // Door". One word alone at the end may be the town.
    let words: Vec<_> = name.split_whitespace().collect();
    let ends =
        (1..words.len().saturating_sub(1)).map(|from| worth::spelled(&words[from..].concat()));
    let ends: Vec<_> = ends.collect();
    let name = worth::spelled(name);
    let is_own = |source: &Source| {
        let (url, _) = source.page.as_ref()?;
        let host = url::Url::parse(url).ok()?.host_str()?.to_owned();
        let called = host.split('.').rev().skip(1).map(worth::spelled);
        let called = called.max_by_key(String::len)?;
        let (short, long) = match called.len() < name.len() {
            true => (called.as_str(), name.as_str()),
            false => (name.as_str(), called.as_str()),
        };
        let starts = short.len() * 2 >= long.len() && long.starts_with(short);
        (short.len() >= LEAST && (starts || ends.contains(&called))).then_some(())
    };
    sources.iter().position(|source| is_own(source).is_some())
}
