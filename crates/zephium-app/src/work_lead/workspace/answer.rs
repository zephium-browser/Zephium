//! An ordered, revisable document. A formula is a short postfix program over
//! integers (use minor currency units), without jumps, recursion or calls.
use super::super::{comparison, task, value_sources::contains_value};
use super::*;
use std::collections::{BTreeMap, HashSet};
use zephium_core::work::{artifact::*, comparison::*, context::truncate};

pub type Citation = u16;
pub type Formula = Vec<Op>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Constant(i64),
    Control(u16),
    Value {
        source: Citation,
        number: i64,
    },
    /// An amount written on the page, such as "$349.99" or "€1.200",
    /// counted in whole units, rounded up.
    Money {
        source: Citation,
        text: String,
    },
    Field(String),
    Add,
    Sub,
    Mul,
    Div,
    Le,
    Eq,
    If,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Number { min: i64, max: i64 },
    Choice(Vec<String>),
    Range { min: i64, max: i64, step: i64 },
}

impl Input {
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

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    pub source: Citation,
    pub text: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cell {
    Observed(Fact),
    Calculated(#[serde(deserialize_with = "formula")] Formula),
    /// A row heading: what the row compares, not a fact.
    Label(#[serde(deserialize_with = "words")] String),
}

/// Words, given plainly or as {"text": ...}.
fn words<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Given {
        Words(String),
        Text { text: String },
    }
    Ok(match Given::deserialize(d)? {
        Given::Words(w) | Given::Text { text: w } => w,
    })
}

fn facts_or_words<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Fact>, D::Error> {
    #[derive(Deserialize)]
    struct One(#[serde(deserialize_with = "fact_or_words")] Fact);
    Ok(Vec::<One>::deserialize(d)?
        .into_iter()
        .map(|o| o.0)
        .collect())
}

/// A fact, or bare words to be found in the run's sources.
fn fact_or_words<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Fact, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Given {
        Words(String),
        Fact(Fact),
    }
    Ok(match Given::deserialize(d)? {
        Given::Words(text) => Fact { source: 0, text },
        Given::Fact(f) => f,
    })
}

/// A formula, or a plain number standing for one.
fn formula<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Formula, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Given {
        Number(i64),
        Ops(Formula),
    }
    match Given::deserialize(d) {
        Ok(Given::Number(n)) => Ok(vec![Op::Constant(n)]),
        Ok(Given::Ops(ops)) => Ok(ops),
        Err(_) => Err(serde::de::Error::custom(
            "a formula is a list of {\"constant\":n}, {\"control\":id}, {\"value\":{..}}, {\"money\":{..}} and \"add\", \"sub\", \"mul\", \"div\", \"le\", \"eq\", \"if\"; nothing else",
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
    #[serde(deserialize_with = "fact_or_words")]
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
    Text {
        #[serde(default)]
        title: String,
        text: String,
        #[serde(deserialize_with = "one_or_many")]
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
        #[serde(deserialize_with = "facts_or_words")]
        items: Vec<Fact>,
        /// The items are things to do, offered as tasks.
        #[serde(default)]
        tasks: bool,
    },
    Control {
        label: String,
        input: Input,
        value: i64,
    },
}

impl Part {
    /// What a part of this kind must hold, for a refusal.
    fn shape(&self) -> &'static str {
        match self {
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
    #[serde(default)]
    written_for: BTreeMap<u16, i64>,
    blocks: Vec<Block>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Ranked {
    pub name: Fact,
    pub values: Vec<Fact>,
    pub eligible: bool,
    pub score: i64,
}

/// Projections use the same positions and citations as their source block.
/// The recommendation refers to a row in the sorted comparison.
#[derive(Clone, PartialEq, Eq)]
pub enum Output {
    Static,
    Control(i64),
    /// The case shown (0 the text itself) and the numbers it quotes.
    Lead {
        case: usize,
        values: Vec<i64>,
    },
    Figures(Vec<Option<i64>>),
    Table(Vec<Vec<String>>, Option<usize>),
    Chart(Vec<i64>),
    Comparison {
        rows: Vec<Ranked>,
        recommended: Option<Citation>,
    },
}

impl Answer {
    pub fn written_for(&self) -> &BTreeMap<u16, i64> {
        &self.written_for
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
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
            self.blocks.push(block);
        }
        Ok(())
    }

    pub(super) fn set(&mut self, id: u16, n: i64) -> Result<()> {
        let Some(Block {
            part: Part::Control { input, value, .. },
            ..
        }) = self.blocks.iter_mut().find(|b| b.id == id)
        else {
            return Err(Error::Invalid);
        };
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
        require(self.blocks.len() <= 64 && encoded(self)?.len() <= 64 * 1024)?;
        let mut values = BTreeMap::new();
        let mut ctx = Context {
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
            } = &block.part
            {
                require(safe(label, 100) && input.accepts(*value))?;
                ctx.controls.insert(block.id, (input, *value));
            }
        }
        for block in &self.blocks {
            let value = ctx.project(&block.part, request).map_err(|e| match e {
                Error::Invalid => why_or(|| format!("block {}: {}", block.id, block.part.shape())),
                e => e,
            })?;
            require(values.insert(block.id, value).is_none())?;
        }
        Ok(values)
    }
}

struct Context<'a> {
    sources: &'a [Source],
    controls: BTreeMap<u16, (&'a Input, i64)>,
    left: usize,
}

impl<'a> Context<'a> {
    fn source(&self, id: Citation) -> Result<&'a Source> {
        self.sources
            .get(usize::from(id).wrapping_sub(1))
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

    fn eval(&mut self, expr: &Formula, row: Option<&WorkCandidateV1>) -> Result<i64> {
        use Op::*;
        require((1..=48).contains(&expr.len()))?;
        // A coefficient by itself is not evidence for a displayed value.
        require(
            row.is_some()
                || expr
                    .iter()
                    .any(|op| matches!(op, Value { .. } | Money { .. } | Control(_))),
        )?;
        self.left = self.left.checked_sub(expr.len()).ok_or(Error::Capacity)?;
        let mut stack = Vec::<i64>::with_capacity(expr.len());
        let pop = |s: &mut Vec<i64>| s.pop().ok_or(Error::Invalid);
        for op in expr {
            let n = match op {
                Constant(n) => *n,
                Control(id) => {
                    self.controls
                        .get(id)
                        .ok_or_else(|| why(format!("control {id} is not published")))?
                        .1
                }
                Value { source, number } => {
                    self.check(
                        &Fact {
                            source: *source,
                            text: number.to_string(),
                        },
                        true,
                    )?;
                    *number
                }
                Money { source, text } => {
                    self.check(
                        &Fact {
                            source: *source,
                            text: text.clone(),
                        },
                        true,
                    )?;
                    money(text).ok_or_else(|| why(format!("{text} is not an amount")))?
                }
                Field(label) => {
                    let v = row
                        .and_then(|r| r.values.iter().find(|v| v.field == *label))
                        .ok_or(Error::Invalid)?;
                    comparison::quantity(label, &v.value)
                        .and_then(|(n, _)| n.parse().ok())
                        .ok_or(Error::Invalid)?
                }
                If => {
                    let no = pop(&mut stack)?;
                    let yes = pop(&mut stack)?;
                    if pop(&mut stack)? != 0 {
                        yes
                    } else {
                        no
                    }
                }
                Add | Sub | Mul | Div | Le | Eq => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    match op {
                        Add => a.checked_add(b),
                        Sub => a.checked_sub(b),
                        Mul => a.checked_mul(b),
                        Div => a.checked_div(b),
                        Le => Some(i64::from(a <= b)),
                        Eq => Some(i64::from(a == b)),
                        _ => None,
                    }
                    .ok_or(Error::Invalid)?
                }
            };
            stack.push(n);
        }
        require(stack.len() == 1)?;
        pop(&mut stack)
    }

    fn project(&mut self, part: &Part, request: &str) -> Result<Output> {
        match part {
            Part::Control { value, .. } => return Ok(Output::Control(*value)),
            Part::Text {
                title,
                text,
                sources,
                cases,
                values,
            } => {
                if sources.is_empty() || sources.len() > 16 {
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
                let placeholders = |words: &str| {
                    (1..=9).all(|n| !words.contains(&format!("{{{n}}}")) || n <= values.len())
                };
                if !placeholders(title) || !placeholders(text) {
                    return Err(why("a placeholder has no value".into()));
                }
                if cases.is_empty() && values.is_empty() {
                    return Ok(Output::Static);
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
                    numbers.push(self.eval(&v.value, None)?);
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
                            Some(self.eval(&a.value, None)?)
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
                    self.check(item, false)?;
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
                for row in rows {
                    if row.len() != columns.len() {
                        return Err(why(format!(
                            "a row has {} cells for {} columns",
                            row.len(),
                            columns.len()
                        )));
                    }
                    let mut cells = Vec::new();
                    for cell in row {
                        cells.push(match cell {
                            Cell::Observed(f) => {
                                self.check(f, true)?;
                                f.text.clone()
                            }
                            Cell::Calculated(expr) => self.eval(expr, None)?.to_string(),
                            Cell::Label(text) => {
                                require(safe(text, 64))?;
                                text.clone()
                            }
                        });
                    }
                    out.push(cells);
                }
                let pick = match pick {
                    Some(expr) => {
                        let n = self.eval(expr, None)?;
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
                    self.check(&p.label, true)?;
                    out.push(self.eval(&p.value, None)?);
                }
                return Ok(Output::Chart(out));
            }
            Part::Shortlist {
                control,
                options,
                strict_under,
            } => return self.shortlist(*control, options, *strict_under),
            Part::Comparison { fields, options } => return self.compare(request, fields, options),
        }
        Ok(Output::Static)
    }

    fn shortlist(&self, id: u16, options: &[Pick], strict: bool) -> Result<Output> {
        require((2..=8).contains(&options.len()))?;
        let &(input, setting) = self.controls.get(&id).ok_or(Error::Invalid)?;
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
                    let cents = usd_cents(price).ok_or(Error::Invalid)?;
                    let limit = setting.checked_mul(100).ok_or(Error::Invalid)?;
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
        let mut task = task::Task::new(request, LIMITS, true);
        task.plan(task::Plan {
            fields: fields.to_vec(),
            candidates: options.iter().map(|o| o.name.text.clone()).collect(),
            required_sites: vec![],
        })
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
            let score = self.eval(&option.score, Some(&candidate))?;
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
            || after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | ','))
        {
            return false;
        }
        let near = &text[text.ceil_char_boundary(at.saturating_sub(512))
            ..text.floor_char_boundary((at + price.len() + 128).min(text.len()))];
        if !near.contains(name) {
            return false;
        }
        let prefix = before.trim_end();
        let prefix = prefix[prefix.ceil_char_boundary(prefix.len().saturating_sub(24))..]
            .to_ascii_lowercase();
        let suffix = after.trim_start();
        let suffix =
            suffix[..suffix.floor_char_boundary(suffix.len().min(24))].to_ascii_lowercase();
        !["save", "was", "payments of", "discount", "shipping"]
            .iter()
            .any(|word| prefix.ends_with(word))
            && !["/", "per ", "a month", "monthly", "off", "shipping"]
                .iter()
                .any(|word| suffix.starts_with(word))
    })
}

/// Takes out what the sources do not say, so one unsupported fact costs
/// only itself: a cell shows a dash, an item or point is left out. Returns
/// what was taken out, for the lead to correct.
pub(super) fn prune(part: &mut Part, sources: &[Source]) -> Result<Vec<String>> {
    let holds = |n: Citation, words: &str| {
        sources
            .get(usize::from(n).wrapping_sub(1))
            .is_some_and(|s| safe(words, 2048) && contains_value(&s.text, words))
    };
    // Words copied from one read page but numbered as another are cited to
    // the page that says them. Numbers are not: the same price on another
    // page may be another thing's.
    let cite = |f: &mut Fact| {
        if !holds(f.source, &f.text)
            && let Some(at) = (1..=sources.len()).find(|&i| holds(i as Citation, &f.text))
        {
            f.source = at as Citation;
        }
    };
    match part {
        Part::Table { rows, .. } => {
            for cell in rows.iter_mut().flatten() {
                if let Cell::Observed(f) = cell {
                    cite(f);
                }
            }
        }
        Part::Figures { items } => items
            .iter_mut()
            .filter_map(|f| f.fact.as_mut())
            .for_each(cite),
        Part::Chart { points, .. } => points.iter_mut().for_each(|p| cite(&mut p.label)),
        Part::Plan { items, .. } => items.iter_mut().for_each(cite),
        Part::Excerpt { quote } => cite(quote),
        _ => {}
    }
    let fact = |f: &Fact| holds(f.source, &f.text);
    let formula = |ops: &Formula| {
        ops.iter().all(|op| match op {
            Op::Value { source, number } => holds(*source, &number.to_string()),
            Op::Money { source, text } => holds(*source, text),
            _ => true,
        })
    };
    let mut out = Vec::new();
    let mut note = |what: &str| {
        if out.len() < 6 {
            out.push(truncate(what, 60).0);
        }
    };
    match part {
        Part::Table { rows, pick, .. } => {
            let mut cells = 0;
            let mut blank = 0;
            for row in rows.iter_mut() {
                for (i, cell) in row.iter_mut().enumerate() {
                    // A row heading is the lead's own word, not a claim.
                    let heading = i == 0 && matches!(cell, Cell::Observed(_));
                    let bad = match &*cell {
                        Cell::Observed(f) if !fact(f) => Some(f.text.clone()),
                        Cell::Calculated(ops) if !formula(ops) => Some("a calculation".into()),
                        _ => None,
                    };
                    if !heading && !matches!(cell, Cell::Label(_)) {
                        cells += 1;
                        blank += usize::from(bad.is_some());
                    }
                    if let Some(words) = bad {
                        if heading {
                            *cell = Cell::Label(words);
                        } else {
                            note(&words);
                            *cell = Cell::Label("—".into());
                        }
                    }
                }
            }
            if pick.as_ref().is_some_and(|p| !formula(p)) {
                *pick = None;
                note("the pick");
            }
            if blank * 2 > cells {
                return Err(why(format!(
                    "{blank} of {cells} cells are not in their sources ({}); read the pages that hold them, then copy exact words",
                    out.join("; ")
                )));
            }
        }
        Part::Figures { items } => items.retain(|f| {
            let ok = f.fact.as_ref().is_none_or(fact)
                && f.amount.as_ref().is_none_or(|a| formula(&a.value));
            if !ok {
                note(&f.label);
            }
            ok
        }),
        Part::Chart { points, .. } => points.retain(|p| {
            let ok = fact(&p.label) && formula(&p.value);
            if !ok {
                note(&p.label.text);
            }
            ok
        }),
        Part::Plan { items, .. } => items.retain(|f| {
            let ok = fact(f);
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

/// Words that may be left out, and are safe when given.
fn maybe(s: &str, limit: usize) -> bool {
    s.is_empty() || safe(s, limit)
}

/// An amount as a page writes it, in whole units rounded up: "$349.99"
/// is 350, "€1.200" and "1,200 EUR" are 1200.
pub(super) fn money(text: &str) -> Option<i64> {
    // One number only: "2 nights for €160" is not an amount.
    let mut runs = text
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter(|run| run.bytes().any(|b| b.is_ascii_digit()));
    let digits = runs.next()?.trim_matches(['.', ',']).to_string();
    if runs.next().is_some() {
        return None;
    }
    let (digits, fraction) = match digits.rfind(['.', ',']) {
        Some(at) if digits.len() - at - 1 <= 2 => (&digits[..at], &digits[at + 1..]),
        _ => (digits.as_str(), ""),
    };
    let whole: String = digits.chars().filter(char::is_ascii_digit).collect();
    if whole.is_empty()
        || whole.len() > 12
        || text.chars().filter(char::is_ascii_digit).count() > 14
    {
        return None;
    }
    let whole = whole.parse::<i64>().ok()?;
    let up = fraction.bytes().any(|b| b != b'0');
    whole.checked_add(i64::from(up))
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
    use super::money;

    #[test]
    fn amounts_round_up_and_refuse_two_numbers() {
        assert_eq!(money("$349.99"), Some(350));
        assert_eq!(money("€1.200"), Some(1200));
        assert_eq!(money("1,200 EUR"), Some(1200));
        assert_eq!(money("$1,234.00"), Some(1234));
        assert_eq!(money("from €45."), Some(45));
        assert_eq!(money("2 nights for €160"), None);
        assert_eq!(money("free"), None);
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
    }
}
