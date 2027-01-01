//! An ordered, revisable document. A formula is a short postfix program over
//! exact decimals, without jumps, recursion or calls.
mod by;
mod days;
mod each;
mod hands;
mod known;
pub(crate) mod layout;
mod measures;
mod world;
pub use days::{Cost, Costs, Day, Stop};
use hands::Hands;
pub use hands::{Hand, Spot};
pub use known::{Basis, Known, Place};
pub use layout::{Layout, Shows, Stands, Thing};
pub use measures::{By, Drawn};
pub use world::{Appointment, Clock};
mod parts;
pub use parts::Chapter;
mod sold;
mod sums;
mod taken;
mod verdict;
mod waits;
pub(crate) mod written;
use super::comparison::{around, as_written, contains_value, ends_a_range, tells};
use super::formula::{self, ONE};
pub use taken::taken;
pub use waits::{Passed, Wait};
pub use written::{plainly, spoken, Bar, Item, Named, Row, Section, Span, Style, Words};

use super::blocks::{Board, Got, Made, Planned, Want, What};
use super::*;

use std::collections::{BTreeMap, HashSet};
pub(crate) use verdict::{Choice, Design};
use zephium_core::work::{artifact::*, comparison::*, context::truncate};

pub type Citation = u16;
/// Blocks from here on are the written page; the ones before were worked
/// out by a tool.
pub(super) const WRITTEN: u16 = 100;
pub use zephium_search::formula::{Formula, Op, MAX_OPS};
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Number {
        #[serde(deserialize_with = "whole_number")]
        min: i64,
        #[serde(deserialize_with = "whole_number")]
        max: i64,
    },
    Choice(Vec<String>),
    Range {
        #[serde(deserialize_with = "whole_number")]
        min: i64,
        #[serde(deserialize_with = "whole_number")]
        max: i64,
        #[serde(deserialize_with = "whole_number")]
        step: i64,
    },
}

fn whole_number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    let n = f64::deserialize(d)?;
    if n.fract() == 0. && n.abs() < 1e15 {
        return Ok(n as i64);
    }
    Err(serde::de::Error::custom(
        "a control counts in whole numbers; use a smaller unit, such as ct instead of EUR",
    ))
}

impl Input {
    /// The setting nearest to what was asked for.
    fn nearest(&self, n: i64) -> i64 {
        match self {
            Self::Range { min, max, step } if *step > 0 && min <= max => {
                let steps = (n.clamp(*min, *max).abs_diff(*min) + step.unsigned_abs() / 2)
                    / step.unsigned_abs();
                let most = max.abs_diff(*min) / step.unsigned_abs();
                min + steps.min(most) as i64 * step
            }
            _ => n,
        }
    }
    fn accepts(&self, n: i64) -> bool {
        match self {
            Self::Number { min, max } => (*min..=*max).contains(&n),
            Self::Choice(labels) => {
                (2..=32).contains(&labels.len())
                    && (0..labels.len() as i64).contains(&n)
                    && labels.iter().all(|l| safe(l, 80))
            }
            Self::Range { min, max, step } => {
                *step > 0
                    && (*min..=*max).contains(&n)
                    && n.abs_diff(*min).is_multiple_of(*step as u64)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    pub source: Citation,
    pub text: String,
}

/// Words with the number of their source, however they were wrapped. Words
/// without one are looked for in all sources; a number on its own is words.
fn fact(value: &serde_json::Value, from: Option<Citation>) -> Option<Fact> {
    use serde_json::Value;
    let cited = |v: &Value| {
        let one = v.as_array().and_then(|l| l.first()).unwrap_or(v);
        one.as_u64()
            .or_else(|| {
                one.as_str()?
                    .trim()
                    .trim_start_matches(['s', 'S'])
                    .parse()
                    .ok()
            })
            .and_then(|n| Citation::try_from(n).ok())
    };
    match value {
        Value::String(text) => Some(Fact {
            source: from.unwrap_or(0),
            text: text.clone(),
        }),
        Value::Number(n) => Some(Fact {
            source: from.unwrap_or(0),
            text: n.to_string(),
        }),
        Value::Object(map) => {
            let from = map
                .get("source")
                .or_else(|| map.get("sources"))
                .and_then(cited)
                .or(from);
            ["text", "observed", "fact", "label"]
                .iter()
                .find_map(|k| map.get(*k))
                .and_then(|v| fact(v, from))
        }
        _ => None,
    }
}

impl<'de> Deserialize<'de> for Fact {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        fact(&value, None)
            .ok_or_else(|| said::<D>("a fact is {\"text\":\"...\",\"source\":n}", &value))
    }
}

/// What was asked for, and how what came instead begins.
fn said<'de, D: serde::Deserializer<'de>>(shape: &str, value: &serde_json::Value) -> D::Error {
    let given = truncate(&value.to_string(), 100).0;
    serde::de::Error::custom(format!("{shape}, not {given}"))
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cell {
    Observed(Fact),
    Calculated(Formula),
    /// A row heading: what the row compares, not a fact.
    Label(String),
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        use serde_json::Value;
        let value = Value::deserialize(d)?;
        let shape = "a table cell is {\"label\":\"...\"}, {\"observed\":{\"text\":\"...\",\"source\":n}} or {\"calculated\":\"formula\"}";
        let has = |k: &str| value.get(k).filter(|v| !v.is_null());
        if let Some(formula) = has("calculated") {
            let formula = formula.get("value").unwrap_or(formula).clone();
            let unit = value.get("unit").and_then(|u| u.as_str()).unwrap_or("");
            return self::formula(formula)
                .map(|mut ops| {
                    if safe(unit, 24) {
                        ops.push(Op::Unit(unit.to_owned()));
                    }
                    Self::Calculated(ops)
                })
                .map_err(serde::de::Error::custom);
        }
        let cited = has("source").is_some() || has("sources").is_some();
        match &value {
            Value::Null => Ok(Self::Label(String::new())),
            _ if cited || has("observed").is_some() || has("fact").is_some() => {
                { fact(&value, None).map(Self::Observed) }.ok_or_else(|| said::<D>(shape, &value))
            }
            Value::String(_) | Value::Number(_) | Value::Object(_) => fact(&value, None)
                .map(|f| Self::Label(f.text))
                .ok_or_else(|| said::<D>(shape, &value)),
            _ => Err(said::<D>(shape, &value)),
        }
    }
}

/// A formula as written, as a list of steps, or a plain number.
fn formula<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Formula, D::Error> {
    use serde::de::Error as _;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Given {
        Number(serde_json::Number),
        Written(String),
        Ops(Formula),
        /// One amount of a page, given as the fact it is.
        Amount(Fact),
    }
    match Given::deserialize(d) {
        Ok(Given::Number(n)) => formula::parse(&n.to_string()).map_err(D::Error::custom),
        Ok(Given::Written(text)) => formula::parse(&text).map_err(D::Error::custom),
        Ok(Given::Ops(ops)) => Ok(ops),
        Ok(Given::Amount(f)) if f.source > 0 => Ok(vec![Op::Money {
            source: f.source,
            text: f.text,
        }]),
        _ => Err(D::Error::custom(
            "a formula is text such as \"s4(\\\"$349.99\\\") * c2\"",
        )),
    }
}

/// A formula, a plain number, or none (null).
fn some_formula<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Formula>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    if value.is_null() {
        return Ok(None);
    }
    match value.as_str() {
        Some("least") => return Ok(Some(vec![Op::Least])),
        Some("most") => return Ok(Some(vec![Op::Most])),
        _ => {}
    }
    formula(value).map(Some).map_err(serde::de::Error::custom)
}

/// Citations as a list, or a single one.
fn one_or_many<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Citation>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Cited {
        One(Citation),
        Many(Vec<Citation>),
    }
    Ok(match Cited::deserialize(d)? {
        Cited::One(n) => vec![n],
        Cited::Many(list) => list,
    })
}

/// A lead that follows the controls: the first case whose condition holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case {
    #[serde(deserialize_with = "formula")]
    pub when: Formula,
    #[serde(default)]
    pub title: String,
    pub text: String,
}

/// A calculated number, as a figure or inside text as {1}, {2}.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amount {
    #[serde(deserialize_with = "formula")]
    pub value: Formula,
    #[serde(default)]
    pub unit: String,
}

/// A key number: observed on a page, or calculated.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figure {
    pub label: String,
    #[serde(default)]
    pub fact: Option<Fact>,
    #[serde(default)]
    pub amount: Option<Amount>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub source: Option<Citation>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub label: Fact,
    #[serde(deserialize_with = "formula")]
    pub value: Formula,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionRow {
    pub name: Fact,
    pub eligible: Formula,
    pub score: Formula,
}

/// A short quotation from each option's own page. Priority is a judgment,
/// never a measurement. A budget filters observed amounts in cents.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub name: Fact,
    pub detail: String,
    pub priority: Option<usize>,
    pub price: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Part {
    Time {
        at: String,
        from: String,
        to: String,
        source: Citation,
    },
    Conversion {
        #[serde(deserialize_with = "world::numeric")]
        value: String,
        from: String,
        to: String,
        source: Citation,
    },
    Product {
        name: String,
        price: Option<String>,
        #[serde(default)]
        detail: String,
        source: Citation,
    },
    Stay {
        name: String,
        place: String,
        price: Option<String>,
        rating: Option<String>,
        source: Citation,
    },
    Flight {
        carrier: String,
        from: String,
        to: String,
        depart: String,
        arrive: String,
        price: Option<String>,
        source: Citation,
    },
    Place {
        name: String,
        address: Option<String>,
        source: Citation,
    },
    DayPlan {
        date: String,
        events: Vec<Appointment>,
    },
    MessageDraft {
        #[serde(default)]
        to: String,
        #[serde(default)]
        subject: String,
        body: String,
        source: Citation,
    },
    Text {
        #[serde(default)]
        title: String,
        text: String,
        #[serde(default, deserialize_with = "one_or_many")]
        sources: Vec<Citation>,
        #[serde(default)]
        cases: Vec<Case>,
        #[serde(default)]
        values: Vec<Amount>,
    },
    Figures {
        items: Vec<Figure>,
    },
    Table {
        #[serde(default)]
        title: String,
        columns: Vec<String>,
        rows: Vec<Vec<Cell>>,
        /// The chosen column, from 1; 0 chooses none.
        #[serde(default, deserialize_with = "some_formula")]
        pick: Option<Formula>,
        /// The unit of each column's calculated cells.
        #[serde(default)]
        units: Vec<String>,
    },
    Chart {
        #[serde(default)]
        title: String,
        unit: String,
        points: Vec<Point>,
    },
    Diagram {
        title: String,
        nodes: Vec<Node>,
        edges: Vec<Edge>,
    },
    Image {
        source: Citation,
        alt: String,
    },
    Excerpt {
        quote: Fact,
    },
    Shortlist {
        control: u16,
        options: Vec<Pick>,
        #[serde(default)]
        strict_under: bool,
    },
    Comparison {
        fields: Vec<String>,
        options: Vec<OptionRow>,
    },
    Plan {
        #[serde(default)]
        title: String,
        #[serde(default)]
        days: bool,
        items: Vec<Fact>,
        /// The items are things to do, offered as tasks.
        #[serde(default)]
        tasks: bool,
    },
    Control {
        label: String,
        #[serde(default)]
        unit: String,
        /// Stored settings are integer ticks, including bounds and step.
        #[serde(default)]
        decimals: u8,
        input: Input,
        #[serde(deserialize_with = "whole_number")]
        value: i64,
    },
    /// A piece of the page the lead wrote.
    Written {
        section: Section,
    },
}

impl Part {
    /// What a part of this kind must hold, for a refusal.
    fn shape(&self) -> &'static str {
        match self {
            Self::Time{..}=>"use local YYYY-MM-DDTHH:MM and two IANA zones",
            Self::Conversion{..}=>"use an input number and compatible units",
            Self::MessageDraft{..}=>"give a short recipient, subject and message body",
            Self::DayPlan{..}=>"use a date and ordered non-overlapping events with sources",
            Self::Product{..}|Self::Stay{..}|Self::Flight{..}|Self::Place{..}=>"copy the exact listing details from one numbered page",
            Self::Text { .. } => "text needs a title under 160 characters, text under 4096, existing sources, and every {n} in the words backed by values",
            Self::Figures { .. } => "figures needs 1 to 6 items, each a label with a fact under 24 characters or an amount",
            Self::Table { .. } => "table needs 1 to 12 columns, 1 to 64 rows each as long as columns, cells as {\"label\"}, {\"observed\"} or {\"calculated\"}, and pick below the column count",
            Self::Chart { .. } => "chart needs a unit and 1 to 128 points, each a fact label and a formula",
            Self::Diagram { .. } => "diagram needs 2 to 16 nodes with unique short ids and labels under 48 characters, and edges between existing ids",
            Self::Image { .. } => "image needs a source that is a picture and alt text",
            Self::Excerpt { .. } => "excerpt needs a quote copied word for word",
            Self::Shortlist { .. } | Self::Comparison { .. } => "use a table instead",
            Self::Plan { .. } => "plan needs 1 to 64 items, each a fact copied word for word",
            Self::Control { .. } => "control needs a label under 100 characters and a value its input accepts",
            Self::Written { .. } => "a written piece names only pages that were read",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: u16,
    pub part: Part,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) design: Option<Design>,
    #[serde(default)]
    written_for: BTreeMap<u16, i64>,
    /// Conditions and basis that still apply after moving a control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    basis: Option<(String, Vec<Citation>)>,
    blocks: Vec<Block>,
    /// What the person changed by hand.
    #[serde(default, skip_serializing_if = "Hands::is_empty")]
    hands: Hands,
    /// What it is made of on the canvas, and what was found out for that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    made: Vec<Made>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    got: Vec<(Want, Got)>,
    /// Parts that were announced and are not there yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    planned: Vec<Planned>,
    /// All that was announced, in that order, after what stood there before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<Planned>,
    /// What nobody found of the way that stands there as theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) open: Option<ways::StillOpen>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Ranked {
    pub name: Fact,
    pub values: Vec<Fact>,
    pub eligible: bool,
    pub score: i64,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ControlFormat {
    unit: String,
    decimals: u8,
    language: String,
}

impl ControlFormat {
    pub fn display(&self, ticks: i64, legacy_unit: &str) -> String {
        let unit = if self.unit.is_empty() {
            legacy_unit
        } else {
            &self.unit
        };
        formula::setting(ticks, self.decimals, unit, &self.language)
    }
}

/// Projections use the same positions and citations as their source block.
/// The recommendation refers to a row in the sorted comparison.
#[derive(Clone, PartialEq, Eq)]
pub enum Output {
    Time {
        origin: Clock,
        destination: Clock,
        day_change: i32,
    },
    Conversion(String),
    Static,
    Control(i64, ControlFormat),
    /// The case shown (0 the text itself) and the numbers it quotes.
    Lead {
        case: usize,
        values: Vec<i64>,
    },
    Figures(Vec<Option<i64>>),
    Table(Vec<Vec<String>>, Option<usize>),
    Chart(Vec<i64>),
    /// Bar values in millionths when rounding would lose precision.
    PreciseChart(Vec<i128>),
    Comparison {
        rows: Vec<Ranked>,
        recommended: Option<Citation>,
    },
}

pub(super) const PAUSED: &str = "I couldn’t verify the answer from these pages. You can try again.";

impl Answer {
    pub(super) fn clear_pause(&mut self) {
        self.blocks
            .retain(|b| !matches!(&b.part,Part::Text {text,..} if b.id==100 && text==PAUSED));
    }

    pub(super) fn language(&self) -> &str {
        self.design.as_ref().map_or("en", |d| &d.language)
    }

    pub fn written_for(&self) -> &BTreeMap<u16, i64> {
        &self.written_for
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The parts it is made of on the canvas.
    pub fn made(&self) -> &[Made] {
        &self.made
    }

    /// The first comparison in it, as much of it as a list of results shows.
    pub(super) fn came(
        &self,
        outputs: Option<&BTreeMap<u16, Output>>,
    ) -> Option<zephium_core::product::Came> {
        use zephium_core::product::Came;
        let text = |value: &blocks::Value| match value {
            blocks::Value::Said { text, .. } => text.clone(),
            blocks::Value::Sum { .. } => String::new(),
        };
        // What stands under each of them, without the ones nobody filled in.
        let things = |items: &[blocks::Item], by: Vec<String>| {
            let of = |item: &blocks::Item, name: &str| match name {
                "Price" => text(&item.price),
                name => {
                    let mut facts = item.facts.iter();
                    facts
                        .find(|(fact, _)| fact == name)
                        .map(|(_, value)| text(value))
                        .unwrap_or_default()
                }
            };
            let mut by = by;
            by.retain(|name| items.iter().any(|item| !of(item, name).is_empty()));
            let row = |item: &blocks::Item| {
                let cells = by.iter().map(|name| of(item, name));
                std::iter::once(item.name.clone()).chain(cells).collect()
            };
            let rows = items.iter().map(row).collect();
            Came::table(
                std::iter::once(String::new()).chain(by.clone()).collect(),
                rows,
            )
        };
        let price_first = |items: &[blocks::Item]| {
            let facts = items.iter().flat_map(|item| &item.facts);
            let mut by = vec!["Price".to_owned()];
            for (name, _) in facts {
                if !by.contains(name) {
                    by.push(name.clone());
                }
            }
            by
        };
        let made = self.made.iter().find_map(|made| match &made.what {
            What::Compare(all) => {
                let by = all.by.iter().map(|by| by.name.clone());
                things(&all.items, by.collect())
            }
            What::Choose(all) => things(&all.items, price_first(&all.items)),
            What::Set(all) | What::Costs(all) => things(&all.items, price_first(&all.items)),
            _ => None,
        });
        made.or_else(|| {
            self.blocks.iter().find_map(|block| match &block.part {
                Part::Table { columns, .. } => match outputs?.get(&block.id)? {
                    Output::Table(rows, _) => Came::table(columns.clone(), rows.clone()),
                    _ => None,
                },
                Part::Written {
                    section: Section::Grid { columns, rows, .. },
                } => {
                    let row = |row: &written::Row| row.cells.iter().map(|c| spoken(c)).collect();
                    Came::table(columns.clone(), rows.iter().map(row).collect())
                }
                _ => None,
            })
        })
    }

    /// What the app found out for them.
    pub fn got(&self) -> &[(Want, Got)] {
        &self.got
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.made.is_empty()
    }

    /// Whether there is anything of it to see: what was announced stands
    /// there by its name before any of it has come.
    pub fn is_seen(&self) -> bool {
        !self.is_empty() || !self.planned.is_empty()
    }

    /// Whether something stands there that is more than a control.
    pub(super) fn shows(&self) -> bool {
        let shown = |b: &Block| !matches!(b.part, Part::Control { .. });
        let made = |m: &Made| !matches!(m.what, What::Control(_));
        self.blocks.iter().any(shown) || self.made.iter().any(made)
    }

    /// Puts a part up, in the place of the one of that name.
    pub(super) fn put_up(&mut self, made: Made) -> Result<()> {
        const MOST: usize = 16;
        if let Some(old) = self.made.iter_mut().find(|m| m.id == made.id) {
            *old = made;
            return Ok(());
        }
        require(self.made.len() < MOST)?;
        // It may stand there under another name than it was announced.
        let block = made.what.name();
        let same = |p: &Planned| p.id == made.id;
        let at = self.planned.iter().position(same);
        let at = at.or_else(|| self.planned.iter().position(|p| p.block == block));
        if let Some(was) = at.map(|at| self.planned.remove(at))
            && let Some(one) = self.order.iter_mut().find(|p| p.id == was.id)
        {
            one.id.clone_from(&made.id);
        }
        // What they came for stands first, however late it is there.
        let rank = |id: &str| self.order.iter().position(|p| p.id == id);
        let after = |m: &Made| rank(&made.id).is_some_and(|own| rank(&m.id) > Some(own));
        let at = self.made.iter().position(after);
        self.made.insert(at.unwrap_or(self.made.len()), made);
        Ok(())
    }

    /// Takes a part away. What said more of it stands by itself from then on.
    pub(super) fn take_down(&mut self, id: &str) -> bool {
        let many = self.made.len();
        self.made.retain(|m| m.id != id);
        for made in &mut self.made {
            if made.of.split('.').next() == Some(id) {
                made.of.clear();
            }
        }
        self.made.len() < many
    }

    pub(super) fn plan(&mut self, planned: Vec<Planned>) {
        let there = |p: &Planned| self.made.iter().any(|m| m.id == p.id);
        self.planned = planned.into_iter().filter(|p| !there(p)).collect();
        let stands = self.made.iter().map(|made| {
            let was = self.order.iter().find(|p| p.id == made.id);
            was.cloned().unwrap_or_else(|| Planned {
                id: made.id.clone(),
                ..Planned::default()
            })
        });
        self.order = stands.chain(self.planned.iter().cloned()).collect();
    }

    /// In which order all of it stands.
    pub fn order(&self) -> &[Planned] {
        &self.order
    }

    /// What is still open of it, as the app says it under the words.
    pub fn still_open(&self) -> Option<String> {
        self.open.as_ref().map(ways::StillOpen::line)
    }

    /// What was announced as `id` stands in `other`.
    pub(super) fn expect_no(&mut self, id: &str, other: &str) {
        self.planned
            .retain(|p| p.id == other || p.id != blocks::key(id) && p.block != "weather");
    }

    /// What was announced and is still to come.
    pub fn planned(&self) -> &[Planned] {
        &self.planned
    }

    /// Takes out what can be moved and moves nothing.
    pub(super) fn drop_loose_controls(&mut self) {
        let loose = |m: &Made| {
            matches!(m.what, blocks::What::Control(_))
                && !self.made.iter().any(|other| other.hangs_on(&m.id))
        };
        let loose: Vec<_> = self.made.iter().filter(|m| loose(m)).collect();
        let loose: Vec<_> = loose.into_iter().map(|m| m.id.clone()).collect();
        if loose.len() < self.made.len() {
            self.made.retain(|m| !loose.contains(&m.id));
        }
    }

    /// Settles on another of those there are to choose from.
    pub(super) fn take(&mut self, id: &str, at: usize) {
        if let Some(made) = self.made.iter_mut().find(|made| made.id == id) {
            made.turn(&blocks::Turn::Take(at));
        }
    }

    /// The parts as they stood at some time before.
    pub(super) fn put_back(&mut self, made: Vec<Made>) {
        self.made = made;
    }

    /// What stood there before it was put up once more, and is not said now, is
    /// still so: what was told of each, and whoever could be taken with a price.
    pub(super) fn add_from(&mut self, had: &[Made], sources: &[Source]) {
        const ROWS: usize = 5;
        const ITEMS: usize = 4;
        let is_named = |name: &str| sources.iter().any(|source| source.says_name(name));
        for made in &mut self.made {
            let Some(had) = had.iter().find(|had| had.id == made.id) else {
                continue;
            };
            let calls = blocks::Calls::of(made.items(), had.items());
            for had in had.items() {
                let facts = had.facts.iter().map(|(fact, said)| (calls.now(fact), said));
                let facts: Vec<_> = facts.map(|(fact, said)| (fact, said.clone())).collect();
                let mut items = made.items_mut().iter_mut();
                if let Some(item) = items.find(|item| item.name == had.name) {
                    for (fact, said) in facts {
                        let is_it = |(had, _): &(String, _)| blocks::key(had) == blocks::key(&fact);
                        if !item.facts.iter().any(is_it) {
                            item.facts.push((fact, said));
                        }
                    }
                    continue;
                }
                let items = match &mut made.what {
                    What::Compare(compare) => &mut compare.items,
                    What::Choose(choose) => &mut choose.items,
                    _ => continue,
                };
                if items.len() < ITEMS && !had.price.is_empty() && is_named(&had.name) {
                    let facts = facts.into_iter().collect();
                    items.push(blocks::Item {
                        facts,
                        ..had.clone()
                    });
                }
            }
            if let (What::Compare(now), What::Compare(had)) = (&mut made.what, &had.what) {
                for measure in &had.by {
                    let key = blocks::key(&calls.now(&measure.name));
                    let is_there = now.by.iter().any(|by| blocks::key(&by.name) == key);
                    if !is_there && now.by.len() < ROWS {
                        now.by.push(measure.clone());
                    }
                }
            }
        }
    }

    /// Takes a line away that tells nothing of this one: "Harbour Hotel: Quiet".
    pub(super) fn drop_line(&mut self, line: &str) {
        let Some((name, called)) = line.rsplit_once(": ") else {
            return;
        };
        let items = self.made.iter_mut().flat_map(|made| made.items_mut());
        for item in items.filter(|item| item.name == name.trim()) {
            let is_it = |fact: &str| blocks::key(fact) == blocks::key(called);
            item.facts.retain(|(fact, _)| !is_it(fact));
        }
    }

    /// A reason that does not hold is none.
    pub(super) fn unsay(&mut self, block: &str, name: &str) {
        let made = self.made.iter_mut().filter(|made| made.id == block);
        for item in made.flat_map(Made::items_mut) {
            item.all_mut(&mut |item| {
                if item.name == name {
                    item.why.clear();
                }
            });
        }
    }

    pub(super) fn take_in(&mut self, want: Want, got: Got) {
        const MOST: usize = 96;
        let has_room = self.got.len() < MOST;
        match self.got.iter_mut().find(|(had, _)| *had == want) {
            // Somebody else may know it after all.
            Some((_, had @ Got::Nothing)) => *had = got,
            None if has_room => self.got.push((want, got)),
            _ => {}
        }
    }

    pub(super) fn board(&self, works: bool) -> Board<'_> {
        Board {
            made: &self.made,
            got: &self.got,
            language: self.language(),
            works,
        }
    }

    /// What the lead wrote, in its order, after the parts it worked out.
    /// Returns the first block that changed.
    pub(super) fn write(&mut self, parts: Vec<Part>) -> Result<Option<u16>> {
        let (before, shown): (Vec<_>, Vec<_>) = std::mem::take(&mut self.blocks)
            .into_iter()
            .partition(|b| b.id >= WRITTEN);
        let written: Vec<_> = parts
            .into_iter()
            .zip(WRITTEN..)
            .map(|(part, id)| Block { id, part })
            .collect();
        let changed = written
            .iter()
            .enumerate()
            .find(|(i, b)| before.get(*i) != Some(b))
            .map(|(_, b)| b.id)
            .or_else(|| (before.len() > written.len()).then(|| written.last().map(|b| b.id))?);
        let is = |i: usize, what: fn(&Section) -> bool| matches!(written.get(i), Some(Block { part: Part::Written { section }, .. }) if what(section));
        // What was worked out stands under the opening that speaks of it.
        let opening = if is(0, |s| matches!(s, Section::Title { .. })) {
            1 + usize::from(is(1, |s| matches!(s, Section::Text { .. })))
        } else {
            0
        };
        self.blocks = written;
        self.blocks.splice(opening..opening, shown);
        require(self.blocks.len() <= 64)?;
        Ok(changed)
    }

    /// Takes out controls that change nothing; nothing else reads them.
    pub(super) fn drop_idle_controls(&mut self) -> bool {
        let idle = self.idle_controls();
        self.blocks.retain(|b| !idle.contains(&b.id));
        for id in &idle {
            self.written_for.remove(id);
        }
        !idle.is_empty()
    }

    /// Controls no formula reads: moving them would change nothing.
    pub(super) fn idle_controls(&self) -> Vec<u16> {
        let mut used = HashSet::new();
        let mut read = |ops: &Formula| {
            used.extend(ops.iter().filter_map(|op| match op {
                Op::Control(id) => Some(*id),
                _ => None,
            }))
        };
        for b in &self.blocks {
            match &b.part {
                Part::Text { cases, values, .. } => {
                    cases.iter().for_each(|c| read(&c.when));
                    values.iter().for_each(|v| read(&v.value));
                }
                Part::Figures { items } => items
                    .iter()
                    .filter_map(|f| f.amount.as_ref())
                    .for_each(|a| read(&a.value)),
                Part::Table { rows, pick, .. } => {
                    for cell in rows.iter().flatten() {
                        if let Cell::Calculated(ops) = cell {
                            read(ops);
                        }
                    }
                    pick.iter().for_each(&mut read);
                }
                Part::Chart { points, .. } => points.iter().for_each(|p| read(&p.value)),
                Part::Shortlist { control, .. } => read(&vec![Op::Control(*control)]),
                _ => {}
            }
        }
        self.blocks
            .iter()
            .filter(|b| matches!(b.part, Part::Control { .. }) && !used.contains(&b.id))
            .map(|b| b.id)
            .collect()
    }

    pub(super) fn put(&mut self, block: Block) -> Result<()> {
        require(block.id != 0)?;
        if matches!(block.part, Part::Text { .. })
            && self
                .blocks
                .iter()
                .find(|b| matches!(b.part, Part::Text { .. }))
                .is_none_or(|b| b.id == block.id)
        {
            self.written_for.clear();
            for b in &self.blocks {
                if let Part::Control { value, .. } = b.part {
                    self.written_for.insert(b.id, value);
                }
            }
        }
        if let Part::Control { value, .. } = block.part {
            self.written_for.entry(block.id).or_insert(value);
        }
        if let Some(old) = self.blocks.iter_mut().find(|b| b.id == block.id) {
            if std::mem::discriminant(&old.part) != std::mem::discriminant(&block.part) {
                return Err(why(format!(
                    "block {} is already another kind of part; give this one a new id",
                    block.id
                )));
            }
            *old = block;
        } else {
            require(self.blocks.len() < 64)?;
            if matches!(block.part, Part::Text { .. })
                && !self
                    .blocks
                    .iter()
                    .any(|b| matches!(b.part, Part::Text { .. }))
                && let Some(at) = self.blocks.iter().position(|b| {
                    matches!(
                        b.part,
                        Part::Product { .. }
                            | Part::Stay { .. }
                            | Part::DayPlan { .. }
                            | Part::Chart { .. }
                    )
                })
            {
                self.blocks.insert(at, block);
            } else {
                self.blocks.push(block);
            }
        }
        Ok(())
    }

    /// The id a block goes under. One already used for another kind of part
    /// is taken as a slip and gets its own; `None` when a text only repeats
    /// another. Controls keep theirs, since formulas name it.
    pub(super) fn place(&self, block: &Block) -> Option<u16> {
        let kind = |b: &Block| std::mem::discriminant(&b.part);
        let old = self.blocks.iter().find(|b| b.id == block.id);
        let clash = old.is_some_and(|b| kind(b) != kind(block))
            && !matches!(block.part, Part::Control { .. });
        if (old.is_none() || clash) && self.blocks.iter().any(|b| repeats(&b.part, &block.part)) {
            return None;
        }
        if clash {
            let used = self.blocks.iter().map(|b| b.id).max().unwrap_or(0);
            return used.max(100).checked_add(1);
        }
        Some(block.id)
    }

    /// Settings a person would try on each control: its ends and its middle.
    fn settings(input: &Input) -> Vec<i64> {
        match input {
            Input::Choice(labels) => (0..labels.len().min(8) as i64).collect(),
            Input::Number { min, max } => vec![*min, *max],
            Input::Range { min, max, step } => {
                let step = (*step).max(1);
                let steps = (max - min) / step;
                vec![*min, min + steps / 2 * step, min + steps * step]
            }
        }
    }

    /// What fails or never moves when the person tries the controls.
    pub(super) fn tried(&self, sources: &[Source], request: &str) -> Result<()> {
        let now = self.render(sources, request)?;
        for b in &self.blocks {
            let Part::Control { label, input, .. } = &b.part else {
                continue;
            };
            let mut moves = false;
            for n in Self::settings(input) {
                let mut next = self.clone();
                next.set(b.id, n)?;
                take_why();
                match next.refresh(sources, request) {
                    Ok(then) => {
                        moves |= then
                            .iter()
                            .any(|(id, out)| *id != b.id && now.get(id) != Some(out));
                    }
                    Err(Error::Invalid) => {
                        // Only a broken pick is the formula's fault for
                        // certain; nothing can be divided by none.
                        if let Some(reason) = take_why().filter(|r| r.contains("is not a column")) {
                            return Err(why(format!("with {label} at {n}, {reason}")));
                        }
                        moves = true;
                    }
                    Err(e) => return Err(e),
                }
            }
            if !moves {
                return Err(why(format!(
                    "moving {label} changes nothing; give control {} a range around the numbers it is compared with, or use it in the total",
                    b.id
                )));
            }
        }
        Ok(())
    }

    /// Keeps a table's pick only where there is a choice between options,
    /// and makes one that was written as a number follow the controls.
    /// Returns what the lead has to know.
    pub(super) fn choice(&self, part: &mut Part) -> Result<Option<String>> {
        let Part::Table {
            columns,
            rows,
            pick,
            ..
        } = part
        else {
            return Ok(None);
        };
        let decided = self.design.as_ref().map(|d| d.choice);
        if matches!(decided, Some(Choice::None | Choice::Plan)) {
            *pick = None;
            return Ok(None);
        }
        let calculated = |row: &Vec<Cell>| {
            columns.len() >= 3
                && row.len() == columns.len()
                && row.iter().skip(1).all(|c| matches!(c, Cell::Calculated(_)))
        };
        if let Some(plan) = self.design.as_ref().filter(|d| d.ranked()) {
            if !plan.options.is_empty() && columns.get(1..) != Some(&plan.options[..]) {
                return Err(why(format!(
                    "use only the planned option columns in order: {:?}",
                    plan.options
                )));
            }
            let Some(totals) = rows.last().filter(|r| calculated(r)) else {
                return Err(why(
                    "end the table with the deciding row, a calculated cell per option".into(),
                ));
            };
            let cited = |op: &Op| matches!(op, Op::Money { .. } | Op::Value { .. });
            if totals
                .iter()
                .skip(1)
                .any(|c| matches!(c, Cell::Calculated(ops) if !ops.iter().any(cited)))
            {
                return Err(why(
                    "cite each option’s own deciding input with sN in its formula".into(),
                ));
            }
            for id in 1..=plan.controls.len() as u16 {
                if !totals
                    .iter()
                    .any(|c| matches!(c, Cell::Calculated(ops) if ops.contains(&Op::Control(id))))
                {
                    return Err(why(format!("use c{id} in the deciding row")));
                }
            }
            *pick = Some(vec![if decided == Some(Choice::Least) {
                Op::Least
            } else {
                Op::Most
            }]);
            return Ok(None);
        }
        if matches!(pick.as_deref(), Some([Op::Least | Op::Most])) {
            require(rows.last().is_some_and(calculated))?;
        } else if rows.iter().any(calculated) && pick.is_some() {
            return Err(why("Use least or most for a calculated comparison".into()));
        }
        Ok(None)
    }

    pub(super) fn set(&mut self, id: u16, n: i64) -> Result<()> {
        let Some(Block {
            part: Part::Control { input, value, .. },
            ..
        }) = self.blocks.iter_mut().find(|b| b.id == id)
        else {
            return Err(Error::Invalid);
        };
        let n = input.nearest(n);
        require(input.accepts(n))?;
        self.written_for.entry(id).or_insert(*value);
        *value = n;
        Ok(())
    }

    pub(super) fn render(
        &self,
        sources: &[Source],
        request: &str,
    ) -> Result<BTreeMap<u16, Output>> {
        let mut lead = None;
        let mut values = self.evaluate(sources, request, &mut lead)?;
        self.settle(&mut values, sources, request);
        if let Some(part) = lead {
            require(
                self.blocks
                    .iter()
                    .find(|b| matches!(b.part, Part::Text { .. }))
                    .is_some_and(|b| b.part == part),
            )?;
        }
        Ok(values)
    }

    /// The one the figures pick out, where the head takes another: a figure
    /// that decided nothing marks none of them, also after a setting moves.
    fn settle(&self, values: &mut BTreeMap<u16, Output>, sources: &[Source], request: &str) {
        let Some(head) = self.blocks.iter().find_map(|b| match &b.part {
            Part::Written {
                section: Section::Title { text },
            } => Some(text),
            _ => None,
        }) else {
            return;
        };
        let picks = |out: &Output| {
            matches!(
                out,
                Output::Table(_, Some(_))
                    | Output::Comparison {
                        recommended: Some(_),
                        ..
                    }
            )
        };
        if !values.values().any(picks) {
            return;
        }
        // As it was when the head was written.
        let mut before = self.clone();
        for block in &mut before.blocks {
            if let Part::Control { value, .. } = &mut block.part {
                *value = self.written_for.get(&block.id).map_or(*value, |old| *old);
            }
        }
        let then = match before == *self {
            true => None,
            false => before.evaluate(sources, request, &mut None).ok(),
        };
        for block in &self.blocks {
            let Some(now) = values.get_mut(&block.id) else {
                continue;
            };
            let was = then.as_ref().and_then(|then| then.get(&block.id));
            let (names, pick): (Vec<&str>, _) = match (&block.part, was.unwrap_or(now)) {
                (Part::Table { columns, .. }, Output::Table(_, Some(pick))) => {
                    (columns.iter().map(String::as_str).collect(), *pick)
                }
                (_, Output::Comparison { rows, recommended }) => {
                    let Some(pick) = rows
                        .iter()
                        .position(|row| Some(row.name.source) == *recommended)
                    else {
                        continue;
                    };
                    (rows.iter().map(|r| r.name.text.as_str()).collect(), pick)
                }
                _ => continue,
            };
            if layout::agrees(head, names, pick) {
                continue;
            }
            match now {
                Output::Table(_, pick) => *pick = None,
                Output::Comparison { recommended, .. } => *recommended = None,
                _ => {}
            }
        }
    }

    fn evaluate(
        &self,
        sources: &[Source],
        request: &str,
        lead: &mut Option<Part>,
    ) -> Result<BTreeMap<u16, Output>> {
        require(self.design.as_ref().is_none_or(Design::valid))?;
        require(self.blocks.len() <= 64 && encoded(self)?.len() <= 64 * 1024)?;
        let mut values = BTreeMap::new();
        let request = &*self.their_words(request);
        let mut ctx = Context {
            request,
            sources,
            controls: BTreeMap::new(),
            left: 8192,
        };
        for block in &self.blocks {
            require(block.id != 0)?;
            if let Part::Control {
                input,
                label,
                value,
                unit,
                decimals,
            } = &block.part
            {
                require(safe(label, 100) && input.accepts(*value))?;
                require(
                    maybe(unit, 24)
                        && *decimals <= 6
                        && (*decimals == 0 || !matches!(input, Input::Choice(_))),
                )?;
                ctx.controls.insert(block.id, (input, *value, *decimals));
            }
        }
        for block in &self.blocks {
            let value = ctx
                .project(&block.part, request, self.design.as_ref(), lead)
                .map_err(|e| match e {
                    Error::Invalid => {
                        why_or(|| format!("block {}: {}", block.id, block.part.shape()))
                    }
                    e => e,
                })?;
            require(values.insert(block.id, value).is_none())?;
        }
        if let Some((basis, cited)) = &self.basis {
            let Some(Part::Text { text, sources, .. }) = lead else {
                return Err(Error::Invalid);
            };
            require(maybe(basis, 2048) && cited.len() <= 16)?;
            for id in cited {
                ctx.source(*id)?;
                if sources.len() < 16 && !sources.contains(id) {
                    sources.push(*id)
                }
            }
            if !basis.is_empty() {
                *text = format!("{basis} {text}");
            }
        }
        Ok(values)
    }
}

struct Context<'a> {
    request: &'a str,
    sources: &'a [Source],
    controls: BTreeMap<u16, (&'a Input, i64, u8)>,
    left: usize,
}

impl<'a> Context<'a> {
    fn source(&self, id: Citation) -> Result<&'a Source> {
        self.sources
            .get(usize::from(id).wrapping_sub(1))
            .filter(|s| !matches!(s.kind, CardKind::Search(_)) || s.page.is_some())
            .ok_or(Error::Invalid)
    }
    fn check(&self, f: &Fact, exact: bool) -> Result<()> {
        let s = self
            .source(f.source)
            .map_err(|_| why(format!("there is no source {}", f.source)))?;
        require(safe(&f.text, 2048))?;
        if exact && !contains_value(&s.text, &f.text) {
            let words = truncate(&f.text, 80).0;
            let elsewhere = (1..=self.sources.len())
                .filter(|n| contains_value(&self.sources[n - 1].text, &f.text))
                .map(|n| n.to_string())
                .collect::<Vec<_>>();
            return Err(why(if elsewhere.is_empty() {
                format!(
                    "no source contains \"{words}\" word for word; copy shorter words exactly as written, or leave the fact out"
                )
            } else {
                format!(
                    "source {} does not contain \"{words}\"; source {} does",
                    f.source,
                    elsewhere.join(", ")
                )
            }));
        }
        Ok(())
    }

    /// The exact value, in millionths.
    fn eval(&mut self, expr: &Formula, row: Option<&WorkCandidateV1>) -> Result<i128> {
        use Op::*;
        require((1..=MAX_OPS).contains(&expr.len()))?;
        // A coefficient by itself is not evidence for a displayed value.
        let input = |op: &Op| {
            let value = match op {
                Constant(n) => i128::from(*n) * ONE,
                Millionths(n) => i128::from(*n),
                _ => return false,
            };
            input_number(self.request, self.sources, value)
        };
        require(
            row.is_some()
                || (self.sources.iter().all(|s| s.page.is_none()) && expr.iter().any(input))
                || expr
                    .iter()
                    .any(|op| matches!(op, Value { .. } | Money { .. } | Control(_))),
        )?;
        self.left = self.left.checked_sub(expr.len()).ok_or(Error::Capacity)?;
        zephium_search::formula::calculate(
            expr,
            || Error::Invalid,
            |_, op| {
                Ok(match op {
                    Constant(n) => i128::from(*n) * ONE,
                    Millionths(n) => i128::from(*n),
                    Control(id) => {
                        let (_, ticks, decimals) = self
                            .controls
                            .get(id)
                            .ok_or_else(|| why(format!("control {id} is not published")))?;
                        i128::from(*ticks) * ONE / 10_i128.pow(u32::from(*decimals))
                    }
                    Money { source: 0, text } => {
                        require(safe(text, 128) && contains_value(self.request, text))?;
                        formula::amount(text).ok_or(Error::Invalid)?
                    }
                    Value { source, number } => {
                        self.check(
                            &Fact {
                                source: *source,
                                text: number.to_string(),
                            },
                            true,
                        )?;
                        i128::from(*number) * ONE
                    }
                    Money { source, text }
                        if self
                            .source(*source)
                            .is_ok_and(|s| ends_a_range(&s.text, text)) =>
                    {
                        formula::amount(text).ok_or(Error::Invalid)?
                    }
                    Money { source, text } => {
                        self.check(
                            &Fact {
                                source: *source,
                                text: text.clone(),
                            },
                            true,
                        )?;
                        formula::amount(text).ok_or_else(|| {
                            why(format!("{text} is not one amount; copy a single number"))
                        })?
                    }
                    Least | Most => return Err(Error::Invalid),
                    Field(label) => {
                        let v = row
                            .and_then(|r| r.values.iter().find(|v| v.field == *label))
                            .ok_or(Error::Invalid)?;
                        comparison::quantity(label, &v.value)
                            .and_then(|(n, _)| n.parse::<i64>().ok())
                            .map(|n| i128::from(n) * ONE)
                            .ok_or(Error::Invalid)?
                    }
                    _ => return Err(Error::Invalid),
                })
            },
        )
    }

    /// The value rounded to whole units, as figures and bars show it.
    fn count(&mut self, expr: &Formula) -> Result<i64> {
        formula::whole(self.eval(expr, None)?).ok_or(Error::Invalid)
    }

    fn project(
        &mut self,
        part: &Part,
        request: &str,
        design: Option<&Design>,
        lead: &mut Option<Part>,
    ) -> Result<Output> {
        match part {
            Part::Control {
                value,
                unit,
                decimals,
                ..
            } => {
                return Ok(Output::Control(
                    *value,
                    ControlFormat {
                        unit: unit.clone(),
                        decimals: *decimals,
                        language: design.map_or("en", |d| &d.language).into(),
                    },
                ))
            }
            Part::Text {
                title,
                text,
                sources,
                cases,
                values,
            } => {
                if sources.len() > 16 {
                    return Err(why(
                        "text needs \"sources\": the numbers of 1 to 16 pages it rests on".into(),
                    ));
                }
                require(
                    maybe(title, 160) && safe(text, 4096) && cases.len() <= 8 && values.len() <= 8,
                )?;
                for id in sources {
                    if self.source(*id).is_err() {
                        return Err(why(format!("text cites source {id}, which was not read")));
                    }
                }
                if cases.is_empty() && values.is_empty() {
                    return Ok(Output::Static);
                }
                let placeholders = |words: &str| {
                    (1..=9).all(|n| !words.contains(&format!("{{{n}}}")) || n <= values.len())
                };
                if !placeholders(title) || !placeholders(text) {
                    return Err(why("a placeholder has no value".into()));
                }
                let mut case = 0;
                for (i, c) in cases.iter().enumerate() {
                    require(
                        maybe(&c.title, 160)
                            && safe(&c.text, 4096)
                            && placeholders(&c.title)
                            && placeholders(&c.text),
                    )?;
                    if self.eval(&c.when, None)? != 0 && case == 0 {
                        case = i + 1;
                    }
                }
                let mut numbers = Vec::new();
                for v in values {
                    require(maybe(&v.unit, 24))?;
                    numbers.push(self.count(&v.value)?);
                }
                return Ok(Output::Lead {
                    case,
                    values: numbers,
                });
            }
            Part::Figures { items } => {
                require((1..=6).contains(&items.len()))?;
                let mut out = Vec::new();
                for f in items {
                    require(safe(&f.label, 64))?;
                    out.push(match (&f.fact, &f.amount) {
                        (Some(fact), None) => {
                            require(fact.text.len() <= 24)?;
                            self.check(fact, true)?;
                            None
                        }
                        (None, Some(a)) => {
                            require(maybe(&a.unit, 24))?;
                            Some(self.count(&a.value)?)
                        }
                        _ => return Err(why("a figure needs a fact or an amount".into())),
                    });
                }
                return Ok(Output::Figures(out));
            }
            Part::Diagram {
                title,
                nodes,
                edges,
            } => {
                require(maybe(title, 80) && (2..=16).contains(&nodes.len()) && edges.len() <= 32)?;
                for (i, n) in nodes.iter().enumerate() {
                    require(
                        safe(&n.id, 32)
                            && safe(&n.label, 48)
                            && maybe(&n.note, 96)
                            && !nodes[..i].iter().any(|m| m.id == n.id),
                    )?;
                    if let Some(id) = n.source {
                        self.source(id)?;
                    }
                }
                for e in edges {
                    require(
                        maybe(&e.label, 32)
                            && e.from != e.to
                            && nodes.iter().any(|n| n.id == e.from)
                            && nodes.iter().any(|n| n.id == e.to),
                    )
                    .map_err(|_| why("an edge names a missing node".into()))?;
                }
            }
            Part::Image { source, alt } => {
                require(matches!(self.source(*source)?.kind, CardKind::Image(_)) && safe(alt, 512))?
            }
            Part::Excerpt { quote } => {
                // A quote is from a page read, open or not; never a result list.
                let src = self.source(quote.source)?;
                require(matches!(src.kind, CardKind::Page(_)) || src.page.is_some())?;
                self.check(quote, true)?;
            }
            Part::Plan { items, title, .. } => {
                require(maybe(title, 80) && (1..=64).contains(&items.len()))?;
                for item in items {
                    if item.source == 0 {
                        require(safe(&item.text, 2048))?;
                    } else {
                        self.check(item, false)?;
                    }
                }
            }
            Part::Table {
                title,
                columns,
                rows,
                pick,
                units,
            } => {
                require(
                    maybe(title, 80)
                        && (1..=12).contains(&columns.len())
                        && columns.iter().all(|c| maybe(c, 64))
                        && (1..=64).contains(&rows.len())
                        && units.len() <= columns.len()
                        && units.iter().all(|u| maybe(u, 24)),
                )?;
                let mut out = Vec::new();
                let mut totals = Vec::new();
                let language = design.map_or("en", |d| d.language.as_str());
                let ranked = matches!(pick.as_deref(), Some([Op::Least | Op::Most]));
                for (r, row) in rows.iter().enumerate() {
                    if row.len() != columns.len() {
                        return Err(why(format!(
                            "a row has {} cells for {} columns",
                            row.len(),
                            columns.len()
                        )));
                    }
                    let mut cells = Vec::new();
                    for (i, cell) in row.iter().enumerate() {
                        cells.push(match cell {
                            Cell::Observed(f) => {
                                if !self.source(f.source).is_ok_and(|s| tells(&s.text, &f.text)) {
                                    self.check(f, true)?;
                                }
                                f.text.clone()
                            }
                            Cell::Calculated(expr) => {
                                let value = self.eval(expr, None)?;
                                if ranked && r + 1 == rows.len() {
                                    totals.push((i, value));
                                }
                                match expr.last() {
                                    Some(Op::Unit(unit))
                                        if design.is_some_and(|d| d.choice == Choice::Plan) =>
                                    {
                                        formula::precise(value, unit, language, false)
                                    }
                                    Some(Op::Unit(unit)) => formula::written(value, unit, language),
                                    _ => formula::shown(
                                        value,
                                        units.get(i).map_or("", String::as_str),
                                    ),
                                }
                                .ok_or(Error::Invalid)?
                            }
                            Cell::Label(text) => {
                                require(safe(text, 64))?;
                                text.clone()
                            }
                        });
                    }
                    out.push(cells);
                }
                if ranked {
                    if lead.is_some() {
                        return Err(why(
                            "keep one deciding table, replace it under its original id".into(),
                        ));
                    }
                    let most = matches!(pick.as_deref(), Some([Op::Most]));
                    require(design.is_none_or(|d| (d.choice == Choice::Most) == most))?;
                    let (pick, part) = verdict::rank(
                        columns,
                        &rows[rows.len() - 1],
                        &totals,
                        most,
                        language,
                        &mut out[rows.len() - 1],
                    )?;
                    if design.is_some() {
                        *lead = Some(part);
                    }
                    return Ok(Output::Table(out, pick));
                }
                let pick = match pick {
                    Some(expr) => {
                        // A choice nothing on the canvas changes is a number.
                        let n = match expr[..] {
                            [Op::Constant(n)] => n,
                            _ => self.count(expr)?,
                        };
                        let n = usize::try_from(n)
                            .ok()
                            .filter(|n| *n < columns.len())
                            .ok_or_else(|| why(format!("pick {n} is not a column")))?;
                        (n > 0).then_some(n)
                    }
                    None => None,
                };
                return Ok(Output::Table(out, pick));
            }
            Part::Chart {
                unit,
                points,
                title,
            } => {
                require(maybe(title, 80) && maybe(unit, 64) && (1..=128).contains(&points.len()))?;
                let mut out = Vec::new();
                for p in points {
                    if p.label.source == 0 {
                        require(
                            safe(&p.label.text, 128)
                                && contains_value(
                                    &request.to_lowercase(),
                                    &p.label.text.to_lowercase(),
                                ),
                        )?;
                    } else {
                        self.check(&p.label, true)?;
                    }
                    out.push(self.eval(&p.value, None)?);
                }
                if out.iter().any(|n| n % ONE != 0) {
                    return Ok(Output::PreciseChart(out));
                }
                return Ok(Output::Chart(
                    out.into_iter()
                        .map(|n| formula::whole(n).ok_or(Error::Invalid))
                        .collect::<Result<_>>()?,
                ));
            }
            Part::Shortlist {
                control,
                options,
                strict_under,
            } => return self.shortlist(*control, options, *strict_under),
            Part::Written { section } => section.check(self.sources, request)?,
            Part::Comparison { fields, options } => return self.compare(request, fields, options),
            _ => return self.world(part),
        }
        Ok(Output::Static)
    }

    fn shortlist(&self, id: u16, options: &[Pick], strict: bool) -> Result<Output> {
        require((2..=8).contains(&options.len()))?;
        let &(input, setting, decimals) = self.controls.get(&id).ok_or(Error::Invalid)?;
        let mut rows = Vec::new();
        let mut pages = Vec::new();
        for option in options {
            let name = &option.name;
            let source = self.source(name.source)?;
            let (url, _) = source.page.as_ref().ok_or(Error::Invalid)?;
            require(
                !pages.contains(&url)
                    && safe(&name.text, 100)
                    && safe(&option.detail, 100)
                    && source.text.contains(&option.detail)
                    && !rows.iter().any(|r: &Ranked| {
                        r.name.source == name.source || r.name.text.eq_ignore_ascii_case(&name.text)
                    }),
            )?;
            pages.push(url);
            self.check(name, true)?;
            let fact = |text: &String| Fact {
                source: name.source,
                text: text.clone(),
            };
            let mut values = vec![fact(&option.detail)];
            let (eligible, score) = match (input, option.priority, &option.price) {
                (Input::Choice(labels), Some(index), None) => {
                    require(!strict && index < labels.len())?;
                    (true, i64::from(index as i64 == setting))
                }
                (Input::Range { min, .. } | Input::Number { min, .. }, None, Some(price))
                    if *min >= 0 =>
                {
                    let cents = i128::from(usd_cents(price).ok_or(Error::Invalid)?)
                        * 10_i128.pow(u32::from(decimals));
                    let limit = i128::from(setting) * 100;
                    let amount = fact(price);
                    self.check(&amount, true)?;
                    require(listed_price(&source.text, &name.text, price))?;
                    values.push(amount);
                    (
                        if strict {
                            cents < limit
                        } else {
                            cents <= limit
                        },
                        0,
                    )
                }
                _ => return Err(Error::Invalid),
            };
            rows.push(Ranked {
                name: name.clone(),
                values,
                eligible,
                score,
            });
        }
        if let Input::Choice(labels) = input {
            require((0..labels.len()).all(|i| options.iter().any(|o| o.priority == Some(i))))?;
        }
        rows.sort_by_key(|r| std::cmp::Reverse((r.eligible, r.score)));
        let recommended = rows.first().filter(|r| r.eligible).map(|r| r.name.source);
        Ok(Output::Comparison { rows, recommended })
    }

    fn compare(
        &mut self,
        request: &str,
        fields: &[String],
        options: &[OptionRow],
    ) -> Result<Output> {
        require((2..=8).contains(&options.len()))?;
        let mut task = comparison::Comparison::new(
            request,
            fields,
            options.iter().map(|o| o.name.text.as_str()).collect(),
        )
        .map_err(|_| Error::Invalid)?;
        require(
            task.fields.len() == fields.len()
                && task.fields.iter().all(|field| fields.contains(field)),
        )?;
        let mut rows = Vec::new();
        let mut units = BTreeMap::new();
        for option in options {
            let name = &option.name;
            let source = self.source(name.source)?;
            let page = source.preview()?;
            let WorkEvidenceSourceV1::PublicPage { url, .. } = &page.source else {
                return Err(Error::Invalid);
            };
            require(
                comparison::identifies(&name.text, &page)
                    && !rows.iter().any(|r: &Ranked| r.name.source == name.source),
            )?;
            let mut values = Vec::new();
            for field in fields {
                let value =
                    comparison::page_value(&name.text, field, &page).ok_or(Error::Invalid)?;
                if let Some((_, unit)) = comparison::quantity(field, &value) {
                    require(
                        units
                            .insert(field, unit.clone())
                            .is_none_or(|old| old == unit),
                    )?;
                }
                values.push(WorkComparisonValueV1 {
                    field: field.clone(),
                    value,
                    source: page.link.clone(),
                });
            }
            let candidate = WorkCandidateV1 {
                id: String::new(),
                name: name.text.clone(),
                url: url.clone(),
                source: page.link,
                values,
            };
            let eligible = self.eval(&option.eligible, Some(&candidate))? != 0;
            let score = formula::whole(self.eval(&option.score, Some(&candidate))?)
                .ok_or(Error::Invalid)?;
            rows.push(Ranked {
                name: name.clone(),
                eligible,
                score,
                values: candidate
                    .values
                    .iter()
                    .map(|v| Fact {
                        source: name.source,
                        text: v.value.clone(),
                    })
                    .collect(),
            });
            task.add(candidate).map_err(|_| Error::Invalid)?;
        }
        rows.sort_by_key(|r| std::cmp::Reverse((r.eligible, r.score)));
        let first = rows.first().filter(|r| r.eligible);
        let winner = task
            .candidates
            .iter()
            .find(|c| first.is_some_and(|r| r.name.text == c.name));
        let recommended = comparison::supported_choice(&task, winner.map(|c| c.id.as_str()))
            .and(first)
            .map(|r| r.name.source);
        Ok(Output::Comparison { rows, recommended })
    }
}

// Require the price near the named item. A substring of a foreign price,
// a discount or a recurring payment is not a purchase price.
fn listed_price(text: &str, name: &str, price: &str) -> bool {
    text.match_indices(price).any(|(at, _)| {
        let before = &text[..at];
        let after = &text[at + price.len()..];
        if before.ends_with(char::is_alphanumeric)
            || !money::prices(&text[at..])
                .next()
                .is_some_and(|(raw, _, _)| raw == price && text[at..].starts_with(raw))
        {
            return false;
        }
        let near = &text[text.ceil_char_boundary(at.saturating_sub(512))
            ..text.floor_char_boundary((at + price.len() + 128).min(text.len()))];
        if !near.contains(name) {
            return false;
        }
        purchase_price(before, after)
    })
}

fn purchase_price(before: &str, after: &str) -> bool {
    let prefix = before.trim_end();
    let prefix =
        prefix[prefix.ceil_char_boundary(prefix.len().saturating_sub(24))..].to_ascii_lowercase();
    let suffix = after.trim_start();
    let suffix = suffix[..suffix.floor_char_boundary(suffix.len().min(24))].to_ascii_lowercase();
    !["save", "was", "payments of", "discount", "shipping"]
        .iter()
        .any(|word| prefix.ends_with(word))
        && !["/", "per ", "a month", "monthly", "off", "shipping"]
            .iter()
            .any(|word| suffix.starts_with(word))
}

/// Amounts of money written in running text, with what stands beside a number
/// taken as its currency too.
fn amounts(text: &str) -> Vec<(String, i128)> {
    let text = formula::joined(text);
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '–' | '—' | '|' | '(' | ')' | ';' | '"'))
        .filter(|word| !word.is_empty())
        .collect();
    let mut out = Vec::new();
    for (i, word) in words.iter().enumerate() {
        if !word.bytes().any(|b| b.is_ascii_digit()) || word.contains('{') {
            continue;
        }
        let beside = |at: Option<usize>| {
            let word = at.and_then(|at| words.get(at));
            word.is_some_and(|w| !w.contains(|c: char| c.is_ascii_digit()) && money::currency(w))
        };
        // "1699,00zł" has it right behind the figure.
        let own = word.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
        if money::currency(word)
            || money::currency(own)
            || beside(i.checked_sub(1))
            || beside(i.checked_add(1))
        {
            for part in word.split(['-', '/']) {
                if let Some(n) = formula::amount(part) {
                    out.push((word.trim_matches(['.', ',', ':']).to_owned(), n));
                }
            }
        }
    }
    out
}

/// An amount the words state that no source and not the person gave, and
/// that is not worked out where the person can see it.
pub(super) fn unsourced_amount<'a>(
    words: &str,
    sources: impl IntoIterator<Item = &'a Source>,
    request: &str,
) -> Option<String> {
    let stated = amounts(&money::tidy(words, false));
    if stated.is_empty() {
        return None;
    }
    let known: Vec<i128> = sources
        .into_iter()
        .flat_map(|s| {
            amounts(&s.text)
                .into_iter()
                .map(|(_, n)| n)
                .chain(money::prices(&s.text).map(|(_, _, n)| n))
        })
        .chain(numbers(request))
        .collect();
    stated
        .into_iter()
        .find(|(_, n)| {
            !known
                .iter()
                .any(|k| k == n || n % ONE == 0 && (k - n).abs() <= ONE / 2)
        })
        .map(|(word, _)| word)
}

pub(super) fn numbers(text: &str) -> impl Iterator<Item = i128> + '_ {
    text.split_whitespace().filter_map(formula::amount)
}

// Only answer cards brought along by this run count as prior input.
// A web rate or price still needs its own explicit quote.
fn input_number(request: &str, sources: &[Source], value: i128) -> bool {
    let given = |text: &str| {
        text.split_whitespace().any(|word| {
            formula::amount(word).is_some_and(|n| {
                n == value
                    || (word.contains('%')
                        && n % 100 == 0
                        && [n / 100, ONE + n / 100, ONE - n / 100].contains(&value))
            })
        })
    };
    given(request)
        || sources
            .iter()
            .any(|s| matches!(s.kind, CardKind::Answer(_)) && s.page.is_none() && given(&s.text))
}

/// A number typed into a calculation instead of copied from a page. Counts
/// and unit changes are the lead's own; prices, rates and measures are not.
fn typed_number(ops: &Formula, request: &str, sources: &[Source]) -> Option<String> {
    const CHANGES: [i64; 8] = [120, 180, 240, 360, 365, 1000, 8760, 10_000];
    const PARTS: [i64; 7] = [
        10_000, 100_000, 250_000, 500_000, 750_000, 1_500_000, 2_500_000,
    ];
    ops.iter().find_map(|op| match op {
        Op::Constant(n)
            if n.unsigned_abs() > 100
                && !CHANGES.contains(&n.saturating_abs())
                && !input_number(request, sources, i128::from(*n) * ONE) =>
        {
            Some(n.to_string())
        }
        Op::Millionths(n)
            if !PARTS.contains(n) && !input_number(request, sources, i128::from(*n)) =>
        {
            Some((*n as f64 / 1e6).to_string())
        }
        _ => None,
    })
}

/// What a part claims that nothing read supports, as words the lead can act
/// on. Checked when a part is published, never when a kept one is opened.
pub(super) fn unsupported(part: &Part, sources: &[Source], request: &str) -> Result<()> {
    if let Part::Table {
        units,
        pick: Some(_),
        rows,
        ..
    } = part
        && rows
            .iter()
            .flatten()
            .any(|c| matches!(c, Cell::Calculated(_)))
        && units.iter().skip(2).any(|u| *u != units[1])
    {
        return Err(why(
            "the options would read in different units; give each calculated cell its own \"unit\""
                .into(),
        ));
    }
    let sums: Vec<&Formula> = match part {
        Part::Text { values, .. } => values.iter().map(|v| &v.value).collect(),
        Part::Figures { items } => items
            .iter()
            .filter_map(|f| f.amount.as_ref())
            .map(|a| &a.value)
            .collect(),
        Part::Table { rows, .. } => rows
            .iter()
            .flatten()
            .filter_map(|c| match c {
                Cell::Calculated(ops) => Some(ops),
                _ => None,
            })
            .collect(),
        Part::Chart { points, .. } => points.iter().map(|p| &p.value).collect(),
        _ => vec![],
    };
    if let Some(n) = sums
        .into_iter()
        .find_map(|f| typed_number(f, request, sources))
    {
        return Err(why(format!(
            "{n} was typed into a calculation; copy it from the page that says it, as sN(\"...\")"
        )));
    }
    if let Part::Text {
        title,
        text,
        cases,
        sources: cited,
        ..
    } = part
    {
        let said = [title, text]
            .into_iter()
            .chain(cases.iter().flat_map(|c| [&c.title, &c.text]));
        for words in said {
            if let Some(amount) = unsourced_amount(
                words,
                cited
                    .iter()
                    .filter_map(|n| sources.get(usize::from(*n).wrapping_sub(1))),
                request,
            ) {
                return Err(why(format!(
                    "no page says {amount}; show a worked out total as {{1}} with values, or leave it out"
                )));
            }
        }
    }
    Ok(())
}

fn name_apart(rows: &mut [Vec<Cell>]) {
    let name = |row: &Vec<Cell>| match row.first() {
        Some(Cell::Label(t)) => Some(t.trim().to_lowercase()),
        _ => None,
    };
    let note = |row: &Vec<Cell>| {
        row.iter().skip(1).rev().find_map(|c| match c {
            Cell::Label(t) if !nothing(t) => Some(t.clone()),
            _ => None,
        })
    };
    let names: Vec<_> = rows.iter().map(name).collect();
    let notes: Vec<_> = rows.iter().map(note).collect();
    for i in 0..rows.len() {
        let same = |j: &usize| *j != i && names[*j].is_some() && names[*j] == names[i];
        let mut others = (0..rows.len()).filter(same).peekable();
        if others.peek().is_none() || others.any(|j| notes[j] == notes[i]) {
            continue;
        }
        if let (Some(note), Some(Cell::Label(t))) = (&notes[i], rows[i].first_mut()) {
            let short = note.split([',', ';', '(']).next().unwrap_or(note).trim();
            let mut first = short.chars();
            let short: String = first
                .next()
                .into_iter()
                .flat_map(char::to_lowercase)
                .chain(first)
                .collect();
            if t.len() + short.len() <= 60 {
                *t = format!("{}, {short}", t.trim());
            }
        }
    }
}

/// Cuts words that are too long after a whole one.
fn short(words: &mut String, most: usize) {
    if words.len() > most {
        let mut cut = truncate(words, most - 3).0;
        if let Some(space) = cut.rfind(' ').filter(|n| *n > most / 2) {
            cut.truncate(space);
        }
        *words = cut
            .trim_end_matches([' ', ',', ';', ':', '-', '('])
            .to_owned()
            + "…";
    }
}

/// Shortens what is only a little too long and squares a table's rows, so
/// that its shape is never why a supported part is missing.
pub(super) fn fit(part: &mut Part) {
    match part {
        Part::Text { title, values, .. } => {
            short(title, 160);
            values.iter_mut().for_each(|v| short(&mut v.unit, 24));
        }
        Part::Table {
            title,
            columns,
            rows,
            units,
            pick,
        } => {
            short(title, 80);
            let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
            // Row headings without a heading of their own.
            if columns.len() + 1 == wide {
                columns.insert(0, String::new());
            }
            columns.iter_mut().for_each(|c| short(c, 64));
            let n = columns.len();
            // A row of one cell is a heading in between, not a comparison.
            rows.retain(|r| r.len() > 1 || n == 1);
            for row in rows.iter_mut() {
                row.truncate(n);
                row.resize(n, Cell::Label("—".into()));
                for cell in row.iter_mut() {
                    if let Cell::Observed(f) = cell
                        && let Some(short) = clause(&f.text)
                    {
                        f.text = short;
                    }
                    if let Cell::Label(text) = cell {
                        short(text, 64);
                        if text.trim().is_empty() {
                            *text = "—".into();
                        }
                    }
                }
            }
            name_apart(rows);
            units.truncate(n);
            units.iter_mut().for_each(|u| short(u, 24));
            if let Some([Op::Constant(0)]) = pick.as_deref() {
                *pick = None;
            }
            // Each worked out cell says what it counts.
            if rows.iter().flatten().any(
                |c| matches!(c, Cell::Calculated(ops) if matches!(ops.last(), Some(Op::Unit(_)))),
            ) {
                units.clear();
            }
        }
        Part::Figures { items } => {
            items.truncate(6);
            for f in items {
                short(&mut f.label, 64);
                if let Some(a) = &mut f.amount {
                    short(&mut a.unit, 24);
                }
                // The page's words say more than a number made from them.
                if f.fact.is_some() {
                    f.amount = None;
                }
            }
        }
        Part::Chart { title, unit, .. } => {
            short(title, 80);
            short(unit, 64);
        }
        Part::Diagram {
            title,
            nodes,
            edges,
        } => {
            short(title, 80);
            for n in nodes.iter_mut() {
                short(&mut n.label, 48);
                short(&mut n.note, 96);
            }
            edges.iter_mut().for_each(|e| short(&mut e.label, 32));
            edges.retain(|e| {
                e.from != e.to
                    && [&e.from, &e.to]
                        .iter()
                        .all(|id| nodes.iter().any(|n| n.id == **id))
            });
        }
        Part::Plan {
            title, items, days, ..
        } => {
            short(title, 80);
            // The day stands beside its text already.
            for (i, item) in items.iter_mut().enumerate().filter(|_| *days) {
                let day = format!("Day {}", i + 1);
                if let Some(rest) = item.text.strip_prefix(&day) {
                    let rest = rest.trim_start_matches([':', '.', ',', '-', '–', '—', ' ']);
                    if rest.len() + day.len() < item.text.len() && !rest.is_empty() {
                        item.text = rest.to_owned();
                    }
                }
            }
        }
        Part::Control { label, .. } => short(label, 100),
        _ => {}
    }
}

/// Recover the actual spelling of a milestone. Only a grouped whole
/// number and the same unit can match across regional punctuation.
pub(super) fn milestone(page: &str, label: &str) -> Option<String> {
    let (n, unit) = label.split_at(label.find(char::is_alphabetic)?);
    let n = n.trim();
    if !unit.chars().all(char::is_alphabetic) {
        return None;
    }
    let (whole, tail) = n.split_once(['.', ',', ' ', ' ', ' '])?;
    if !(1..=3).contains(&whole.len())
        || whole.starts_with('0')
        || tail.len() != 3
        || !whole
            .bytes()
            .chain(tail.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    for (at, rest) in page.match_indices(whole) {
        if page[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | ',')) {
            continue;
        }
        let after = &page[at + rest.len()..];
        let Some(left) = after
            .strip_prefix([',', '.', ' ', ' ', ' '])
            .unwrap_or(after)
            .strip_prefix(tail)
        else {
            continue;
        };
        let suffix = left.trim_start();
        let units: &[&str] = match unit {
            "km" => &["km", "kilometers", "kilometres", "Kilometer"],
            _ => std::slice::from_ref(&unit),
        };
        if let Some(spelling) = units.iter().find(|u| {
            suffix
                .strip_prefix(**u)
                .is_some_and(|s| !s.starts_with(char::is_alphanumeric))
        }) {
            return Some(page[at..page.len() - suffix.len() + spelling.len()].to_owned());
        }
    }
    None
}

/// A chart can use a shorter name when the person and the cited page
/// both use it. Keep the measurement on its original page.
pub(super) fn chart_labels(part: &mut Part, sources: &[Source], request: &str) {
    let Part::Chart { points, .. } = part else {
        return;
    };
    for point in points {
        let label = &mut point.label;
        let Some(source) = sources.get(usize::from(label.source).wrapping_sub(1)) else {
            continue;
        };
        if !safe(&label.text, 128) || contains_value(&source.text, &label.text) {
            continue;
        }
        if let Some(real) = milestone(&source.text, &label.text) {
            label.text = real;
            continue;
        }
        let mut name = label.text.as_str();
        while let Some((_, suffix)) = name.split_once(' ') {
            if suffix.chars().any(char::is_alphabetic)
                && suffix.chars().count() >= 3
                && contains_value(request, suffix)
                && contains_value(&source.text, suffix)
            {
                label.text = suffix.to_owned();
                break;
            }
            name = suffix;
        }
    }
}

/// Takes out what the sources do not say, so one unsupported fact costs
/// only itself: an item or point is left out, a cell shows a dash, and a row
/// that is mostly dashes goes. Returns what was taken out, for the lead.
pub(super) fn prune(part: &mut Part, sources: &[Source], request: &str) -> Result<Vec<String>> {
    // A result list says where to look; what it says is cited only when no
    // page could be read.
    let list = |s: &Source| {
        s.page.is_none() && matches!(s.kind, CardKind::Search(_) | CardKind::Answer(_))
    };
    let pages = sources.iter().any(|s| !list(s));
    let holds = |n: Citation, words: &str| {
        sources
            .get(usize::from(n).wrapping_sub(1))
            .is_some_and(|s| {
                !(pages && list(s)) && safe(words, 2048) && contains_value(&s.text, words)
            })
    };
    let told = |n: Citation, words: &str| {
        sources
            .get(usize::from(n).wrapping_sub(1))
            .is_some_and(|s| !(pages && list(s)) && safe(words, 2048) && tells(&s.text, words))
    };
    let said = |f: &Fact| holds(f.source, &f.text) || told(f.source, &f.text);
    // Words copied from one read page but numbered as another are cited to
    // the page that says them, and written as that page writes them. Numbers
    // are not: the same price on another page may be another thing's.
    let cite = |f: &mut Fact| {
        if holds(f.source, &f.text) {
            return;
        }
        let pinned = f.text.contains(char::is_numeric)
            && sources
                .get(usize::from(f.source).wrapping_sub(1))
                .is_some_and(|s| !list(s));
        if !pinned && let Some(at) = (1..=sources.len()).find(|&i| holds(i as Citation, &f.text)) {
            f.source = at as Citation;
            return;
        }
        let order = std::iter::once(usize::from(f.source))
            .chain(1..=if pinned { 0 } else { sources.len() });
        for at in order {
            if let Some(s) = sources.get(at.wrapping_sub(1))
                && !(pages && list(s))
                && let Some(words) = as_written(&s.text, &f.text)
            {
                *f = Fact {
                    source: at as Citation,
                    text: words,
                };
                return;
            }
        }
    };
    match part {
        Part::Table { rows, .. } => {
            for row in rows.iter_mut() {
                let worked_out = row.iter().any(|c| matches!(c, Cell::Calculated(_)));
                for (i, cell) in row.iter_mut().enumerate() {
                    // What stands beside an option is a fact, also when it
                    // was written without its page. Beside a worked out
                    // amount it may be a word on how it was worked out.
                    if i > 0
                        && let Cell::Label(words) = &*cell
                        && !nothing(words)
                        && !worked_out
                        && (!sources.is_empty() || !contains_value(request, words))
                    {
                        *cell = Cell::Observed(Fact {
                            source: 0,
                            text: words.clone(),
                        });
                    }
                    if let Cell::Observed(f) = cell {
                        if sources.is_empty() && f.source == 0 && contains_value(request, &f.text) {
                            *cell = Cell::Label(std::mem::take(&mut f.text));
                            continue;
                        }
                        // A single quoted observation may arrive in the same
                        // notation as a formula. It still needs its own page.
                        if f.text.starts_with('s')
                            && let Ok(ops) = formula::parse(&f.text)
                            && let [Op::Money { source, text }] = ops.as_slice()
                            && (f.source == 0 || f.source == *source)
                        {
                            f.source = *source;
                            f.text.clone_from(text);
                        }
                        cite(f);
                        // Said in other words: cited to a page that says it.
                        if !said(f)
                            && !f.text.contains(char::is_numeric)
                            && let Some(at) =
                                (1..=sources.len()).find(|i| told(*i as Citation, &f.text))
                        {
                            f.source = at as Citation;
                        }
                    }
                }
            }
        }
        Part::Figures { items } => {
            for f in items.iter_mut().filter_map(|f| f.fact.as_mut()) {
                cite(f);
                // A figure shows the number; the words belong in the table.
                if f.text.len() > 24 {
                    let mut kept = String::new();
                    for word in f.text.split_whitespace() {
                        if kept.len() + word.len() + 1 > 20 {
                            break;
                        }
                        if !kept.is_empty() {
                            kept.push(' ');
                        }
                        kept.push_str(word);
                    }
                    // "€80 to €200 per" has lost its night.
                    for end in [
                        " per", " a", " an", " for", " to", " and", " /", " in", " from",
                    ] {
                        if let Some(whole) = kept.strip_suffix(end) {
                            kept.truncate(whole.len());
                        }
                    }
                    if kept.bytes().any(|b| b.is_ascii_digit()) && holds(f.source, &kept) {
                        f.text = kept;
                    }
                }
            }
        }
        Part::Chart { points, .. } => {
            for p in points {
                let source = p.label.source;
                if source == 0 {
                    continue;
                }
                let text = match p.value.as_slice() {
                    [Op::Constant(n)] => n.to_string(),
                    [Op::Millionths(n)] => formula::exact(i128::from(*n)).ok_or(Error::Invalid)?,
                    _ => continue,
                };
                if holds(source, &text) {
                    p.value = vec![Op::Money { source, text }];
                }
            }
        }
        Part::Excerpt { quote } => cite(quote),
        Part::Text { sources: cited, .. } => cited.retain(|n| {
            sources
                .get(usize::from(*n).wrapping_sub(1))
                .is_some_and(|s| !(pages && list(s)))
        }),
        _ => {}
    }
    let fact = |f: &Fact| holds(f.source, &f.text);
    let formula = |ops: &Formula| missing(ops, sources).is_none();
    let mut out = Vec::new();
    let mut note = |what: &str| {
        if out.len() < 6 {
            out.push(truncate(what, 60).0);
        }
    };
    match part {
        Part::Table { rows, pick, .. } => {
            let before = rows.len();
            rows.retain_mut(|row| {
                // A sum nobody can work out takes its row with it; a dash
                // would hide that it is missing.
                if row
                    .iter()
                    .any(|c| matches!(c, Cell::Calculated(ops) if !formula(ops)))
                {
                    return false;
                }
                let (mut cells, mut blank) = (0, 0);
                let fault = matches!(row.first(), Some(Cell::Label(t)) if faults(t));
                for (i, cell) in row.iter_mut().enumerate() {
                    // A row heading is the lead's own word, not a claim.
                    let heading = i == 0 && matches!(cell, Cell::Observed(_));
                    let bad = match &*cell {
                        Cell::Observed(f) if fault && rating(&f.text) => Some(String::new()),
                        Cell::Observed(f) if nothing(&f.text) => Some(String::new()),
                        Cell::Observed(f) if !said(f) => Some(f.text.clone()),
                        Cell::Label(words) if i > 0 && nothing(words) => Some(String::new()),
                        _ => None,
                    };
                    if !heading && !(i == 0 && matches!(cell, Cell::Label(_))) {
                        cells += 1;
                        blank += usize::from(bad.is_some());
                    }
                    if let Some(words) = bad {
                        if heading {
                            *cell = Cell::Label(words);
                        } else {
                            if !words.is_empty() {
                                note(&words);
                            }
                            *cell = Cell::Label("—".into());
                        }
                    }
                }
                // A row that says nothing about most options decides nothing.
                cells == 0 || blank * 2 < cells
            });
            // A sentence that stands under every option tells none apart.
            let alike = |row: &Vec<Cell>| {
                let mut options = row.iter().skip(1).map(|c| match c {
                    Cell::Observed(f) => Some(f.text.as_str()),
                    _ => None,
                });
                let first = options.next().flatten();
                first.is_some_and(|f| f.split_whitespace().count() > 4)
                    && row.len() > 2
                    && options.all(|o| o == first)
            };
            if rows.iter().filter(|r| !alike(r)).count() >= 2 {
                rows.retain(|r| !alike(r));
            }
            if pick.as_ref().is_some_and(|p| !formula(p)) {
                *pick = None;
                note("the pick");
            }
            if rows.is_empty() || (before > 2 && rows.len() < 2) {
                return Err(why(format!(
                    "most cells are not in their sources ({}); copy 1 to 6 words exactly as the page writes them",
                    out.join("; ")
                )));
            }
        }
        Part::Figures { items } => items.retain(|f| {
            let number = |f: &Fact| f.text.bytes().any(|b| b.is_ascii_digit());
            let ok = f
                .fact
                .as_ref()
                .is_none_or(|f| fact(f) && number(f) && f.text.len() <= 24)
                && f.amount.as_ref().is_none_or(|a| formula(&a.value));
            if !ok {
                note(&f.label);
            }
            ok
        }),
        Part::Chart { points, .. } => {
            if points.len() < 2 {
                return Err(why(
                    "Supply two supported points or explain the gap in one sentence.".into(),
                ));
            }
            for p in points {
                if p.label.source != 0 && !fact(&p.label) {
                    return Err(why(format!(
                        "Copy the chart label '{}' exactly from source {} or use a label from the question with source 0.",
                        truncate(&p.label.text, 60).0, p.label.source
                    )));
                }
                if let Some(reason) = missing(&p.value, sources) {
                    return Err(why(format!("{reason}. Copy the chart number exactly or explain the gap in one sentence.")));
                }
            }
        }
        Part::Plan { items, .. } => items.retain_mut(|f| {
            let ok = fact(f) || said_of(f, sources);
            if !ok {
                note(&f.text);
            }
            ok
        }),
        Part::Text { cases, .. } => cases.retain(|c| formula(&c.when)),
        Part::Excerpt { quote } if !fact(quote) => {
            return Err(why(format!(
                "excerpt left out: no source {} says \"{}\"",
                quote.source,
                truncate(&quote.text, 60).0
            )));
        }
        Part::Diagram { nodes, .. } => {
            for n in nodes {
                if n.source
                    .is_some_and(|c| usize::from(c).wrapping_sub(1) >= sources.len())
                {
                    n.source = None;
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

/// The first amount of a sum that the page it names does not give.
fn missing(ops: &Formula, sources: &[Source]) -> Option<String> {
    let list = |s: &Source| {
        s.page.is_none() && matches!(s.kind, CardKind::Search(_) | CardKind::Answer(_))
    };
    let pages = sources.iter().any(|s| !list(s));
    ops.iter().find_map(|op| {
        let (source, text) = match op {
            Op::Value { source, number } => (*source, number.to_string()),
            Op::Money { source, text } => (*source, text.clone()),
            _ => return None,
        };
        if source == 0 {
            return None;
        }
        let page = sources
            .get(usize::from(source).wrapping_sub(1))
            .filter(|s| !(pages && list(s)));
        let held = page.is_some_and(|s| {
            safe(&text, 2048)
                && (contains_value(&s.text, &text)
                    || (matches!(op, Op::Money { .. }) && ends_a_range(&s.text, &text)))
        });
        (!held).then(|| {
            let text = truncate(&text, 60).0;
            match page.and_then(|s| around(&s.text, &text)) {
                Some(near) => {
                    format!("source {source} does not say \"{text}\", it says \"{near}\"")
                }
                None => format!("source {source} does not say \"{text}\""),
            }
        })
    })
}

pub(super) fn plain(part: &Part, output: &Output, language: &str) -> Option<String> {
    let lines = match (part, output) {
        (
            Part::Time { from, to, .. },
            Output::Time {
                origin,
                destination,
                ..
            },
        ) => format!(
            "{from} {} {} → {to} {} {}",
            origin.local, origin.offset, destination.local, destination.offset
        ),
        (
            Part::Conversion {
                value, from, to, ..
            },
            Output::Conversion(n),
        ) => format!("{value} {from} = {n} {to}"),
        (
            Part::Product { .. }
            | Part::Flight { .. }
            | Part::Stay { .. }
            | Part::Place { .. }
            | Part::DayPlan { .. }
            | Part::MessageDraft { .. },
            _,
        ) => serde_json::to_string(part).ok()?,
        (
            Part::Text {
                title,
                text,
                cases,
                values,
                ..
            },
            out,
        ) => {
            let (case, worth) = match out {
                Output::Lead { case, values } => (*case, values.as_slice()),
                _ => (0, &[][..]),
            };
            let (title, text) = match case.checked_sub(1).and_then(|n| cases.get(n)) {
                Some(c) => (&c.title, &c.text),
                None => (title, text),
            };
            let mut said = format!("{title}\n{text}");
            for (i, (amount, n)) in values.iter().zip(worth).enumerate() {
                let words = formula::written(i128::from(*n) * ONE, &amount.unit, language)?;
                said = said.replace(&format!("{{{}}}", i + 1), &words);
            }
            said
        }
        (Part::Figures { items }, Output::Figures(worth)) => items
            .iter()
            .zip(worth)
            .filter_map(|(f, n)| {
                let words = match (&f.fact, &f.amount, n) {
                    (Some(fact), ..) => fact.text.clone(),
                    (None, Some(a), Some(n)) => {
                        formula::written(i128::from(*n) * ONE, &a.unit, language)?
                    }
                    _ => return None,
                };
                Some(format!("{}: {words}", f.label))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        (
            Part::Chart {
                points,
                title,
                unit,
            },
            Output::Chart(values),
        ) => {
            let mut rows = vec![title.clone()];
            rows.extend(
                points
                    .iter()
                    .zip(values)
                    .map(|(p, n)| format!("{}: {n} {unit}", p.label.text)),
            );
            rows.join("\n")
        }
        (
            Part::Chart {
                points,
                title,
                unit,
            },
            Output::PreciseChart(values),
        ) => {
            let mut rows = vec![title.clone()];
            for (p, n) in points.iter().zip(values) {
                rows.push(format!(
                    "{}: {}",
                    p.label.text,
                    formula::precise(*n, unit, language, true)?
                ));
            }
            rows.join("\n")
        }
        (Part::Control { label, input, .. }, Output::Control(n, format)) => {
            let set = match input {
                Input::Choice(list) => list.get(usize::try_from(*n).ok()?)?.clone(),
                _ => format.display(*n, ""),
            };
            format!("Set by the person: {label}: {set}")
        }
        (Part::Table { title, columns, .. }, Output::Table(rows, pick)) => {
            let mut out = vec![title.clone(), columns.join(" | ")];
            out.extend(rows.iter().map(|r| r.join(" | ")));
            if let Some(name) = pick.and_then(|n| columns.get(n)) {
                out.push(format!("Recommended: {name}"));
            }
            out.join("\n")
        }
        (Part::Written { section }, _) => section.plain(),
        (Part::Plan { title, items, .. }, _) => {
            let items = items.iter().map(|f| f.text.as_str());
            std::iter::once(title.as_str())
                .chain(items)
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return None,
    };
    Some(lines.trim().to_owned()).filter(|l| !l.is_empty())
}

/// Whether another block already covers this table or text.
fn repeats(a: &Part, b: &Part) -> bool {
    if let (
        Part::Table {
            columns: left,
            rows: x,
            ..
        },
        Part::Table {
            columns: right,
            rows: y,
            ..
        },
    ) = (a, b)
    {
        let headings = |rows: &[Vec<Cell>]| {
            rows.iter()
                .filter_map(|row| match row.first()? {
                    Cell::Label(label) => Some(label.to_lowercase()),
                    _ => None,
                })
                .collect::<HashSet<_>>()
        };
        let (x, y) = (headings(x), headings(y));
        return left == right && (x.is_subset(&y) || y.is_subset(&x));
    }
    let stems = |p: &Part| -> Option<HashSet<String>> {
        let Part::Text { title, text, .. } = p else {
            return None;
        };
        Some(
            format!("{title} {text}")
                .to_lowercase()
                .split(|c: char| !(c.is_alphanumeric() || c == '.'))
                .filter(|w| w.chars().count() > 3)
                .map(|w| w.chars().take(5).collect())
                .collect(),
        )
    };
    let (Some(a), Some(b)) = (stems(a), stems(b)) else {
        return false;
    };
    let shared = a.intersection(&b).count();
    shared >= 8 && shared * 100 >= a.len().min(b.len()) * 42
}

/// The first part of a long cell that stands on its own: "draws it directly
/// on the GPU" of "draws it directly on the GPU, without ...". What turns
/// the meaning is never cut off.
fn clause(words: &str) -> Option<String> {
    const TURNS: [&str; 13] = [
        "but", "not", "no", "however", "except", "only", "unless", "if", "although", "though",
        "when", "until", "than",
    ];
    let count = |s: &str| s.split_whitespace().count();
    if count(words) <= 7 {
        return None;
    }
    words
        .match_indices([',', ';', '('])
        .rev()
        .map(|(at, _)| words.split_at(at))
        .filter(|(head, _)| (2..=7).contains(&count(head)))
        .find(|(_, tail)| {
            !tail
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| TURNS.contains(&w))
        })
        .map(|(head, _)| head.trim().to_owned())
}

/// A row of what speaks against each option.
fn faults(heading: &str) -> bool {
    let heading = heading.to_lowercase();
    [
        "downside",
        "drawback",
        "weakness",
        "weak point",
        "dislike",
        "complaint",
    ]
    .iter()
    .any(|w| heading.contains(w))
}

/// A score says how good a thing is, not what is wrong with it.
fn rating(words: &str) -> bool {
    let words = words.to_lowercase();
    words.bytes().any(|b| b.is_ascii_digit())
        && ["out of 5", "out of 10", "/5", "/10", "star", "rating"]
            .iter()
            .any(|w| words.contains(w))
}

/// Cells that are sentences where a few words belong.
fn nothing(words: &str) -> bool {
    let words = words.trim().to_lowercase();
    // "No specific flaw found", "None reported".
    let first = words.split(' ').next().unwrap_or("");
    if words.len() <= 48
        && matches!(first, "no" | "none" | "nothing")
        && [
            "found",
            "reported",
            "mentioned",
            "listed",
            "named",
            "shown",
            "stated",
            "given",
        ]
        .iter()
        .any(|w| words.trim_end_matches('.').ends_with(w))
    {
        return true;
    }
    // "Not shown", "Price not verified": the lead saying it found nothing.
    if words.len() <= 48 {
        let mut said = words
            .split([' ', ',', ';', '.'])
            .skip_while(|w| *w != "not");
        if said.next().is_some()
            && said.next().is_some_and(|w| {
                matches!(
                    w,
                    "shown"
                        | "stated"
                        | "listed"
                        | "specified"
                        | "confirmed"
                        | "found"
                        | "given"
                        | "provided"
                        | "available"
                        | "established"
                        | "detailed"
                        | "reported"
                        | "mentioned"
                        | "verified"
                        | "disclosed"
                        | "covered"
                )
            })
        {
            return true;
        }
    }
    matches!(
        words.as_str(),
        "—" | "-"
            | "–"
            | "?"
            | "n/a"
            | "unknown"
            | "not stated"
            | "not listed"
            | "not specified"
            | "not confirmed"
            | "unconfirmed"
            | "not found"
    )
}

/// A step in the lead's own words is supported when the names and numbers in
/// it stand on a page that was read; it is cited to the page that has most.
fn said_of(item: &mut Fact, sources: &[Source]) -> bool {
    let marks: Vec<String> = item
        .text
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | ',')))
        .map(|w| w.trim_matches(['.', ',']))
        .enumerate()
        .filter(|(i, w)| {
            w.bytes().any(|b| b.is_ascii_digit())
                || (w.chars().count() > 3 && *i > 0 && w.starts_with(char::is_uppercase))
        })
        .map(|(_, w)| w.to_owned())
        .collect();
    if marks.is_empty() {
        return usize::from(item.source)
            .checked_sub(1)
            .is_some_and(|i| i < sources.len());
    }
    let found = |s: &Source| {
        marks
            .iter()
            .filter(|w| as_written(&s.text, w).is_some())
            .count()
    };
    let best = sources
        .iter()
        .enumerate()
        .filter(|(_, s)| s.page.is_some() || !matches!(s.kind, CardKind::Search(_)))
        .map(|(i, s)| {
            let named = usize::from(item.source) == i + 1;
            (found(s), named, std::cmp::Reverse(i))
        })
        .max();
    match best {
        Some((n, _, std::cmp::Reverse(i))) if n * 2 >= marks.len() && n > 0 => {
            item.source = i as Citation + 1;
            true
        }
        _ => false,
    }
}

/// Words that may be left out, and are safe when given.
fn maybe(s: &str, limit: usize) -> bool {
    s.is_empty() || safe(s, limit)
}

fn usd_cents(price: &str) -> Option<i64> {
    let amount = price
        .strip_prefix("US$")
        .or_else(|| price.strip_prefix('$'))
        .or_else(|| price.strip_prefix("USD "))
        .or_else(|| price.strip_suffix(" USD"))?;
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, "00"));
    if whole.is_empty()
        || whole.len() > 9
        || fraction.len() != 2
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let cents = whole.parse::<i64>().ok()? * 100 + fraction.parse::<i64>().ok()?;
    (cents > 0).then_some(cents)
}

#[cfg(test)]
mod tests {
    #[test]
    fn budget_uses_the_same_checked_calculator_for_preview_and_save() {
        use super::*;
        let input = Input::Number { min: 0, max: 3000 };
        let mut ctx = Context {
            request: "",
            sources: &[],
            controls: BTreeMap::from([(2, (&input, 2400, 0))]),
            left: 64,
        };
        let fits = vec![Op::Constant(2199), Op::Control(2), Op::Le];
        assert_ne!(ctx.eval(&fits, None).unwrap(), 0);
        ctx.controls.insert(2, (&input, 1800, 0));
        assert_eq!(ctx.eval(&fits, None), Ok(0));
        assert_eq!(
            ctx.eval(&vec![Op::Control(2), Op::Constant(1499), Op::Sub], None),
            Ok(301 * ONE)
        );
        assert!(ctx.eval(&vec![Op::Control(2), Op::Add], None).is_err());
    }
    #[test]
    fn saved_parts_read_back_and_loose_shapes_are_read_strictly() {
        use super::{Op, Part};
        let table: Part = serde_json::from_value(serde_json::json!({
            "kind": "table", "columns": ["", "A"], "rows": [[{"label": "Price"}, {"label": "—"}]]
        }))
        .unwrap();
        let saved = serde_json::to_value(&table).unwrap();
        assert!(serde_json::from_value::<Part>(saved).unwrap() == table);
        let chart: Part = serde_json::from_value(serde_json::json!({
            "kind": "chart", "unit": "USD", "points": [{"label": "WH-1000XM5", "value": 349}]
        }))
        .unwrap();
        let Part::Chart { points, .. } = &chart else {
            panic!("not a chart")
        };
        assert_eq!(points[0].label.source, 0);
        assert!(points[0].value == vec![Op::Constant(349)]);
        assert!(serde_json::from_value::<Part>(serde_json::json!({
            "kind": "chart", "unit": "USD", "points": [{"label": "A", "value": ["units"]}]
        }))
        .is_err());
        let written: Part = serde_json::from_value(serde_json::json!({
            "kind": "table", "columns": ["", "A"], "rows": [[{"label": "Total"}, {"calculated": "s1(\"€95\") * 2 * c2"}]], "pick": "if(c2 <= 2, 1, 0)"
        }))
        .unwrap();
        let saved = serde_json::to_value(&written).unwrap();
        assert!(serde_json::from_value::<Part>(saved).unwrap() == written);
    }
}
