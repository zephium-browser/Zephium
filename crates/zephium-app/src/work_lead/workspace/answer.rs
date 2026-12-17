//! An ordered, revisable document. A formula is a short postfix program over
//! integers (use minor currency units), without jumps, recursion or calls.
use super::super::{comparison, task, value_sources::contains_value};
use super::*;
use std::collections::BTreeMap;
use zephium_core::work::{artifact::*, comparison::*};

pub type Citation = u16;
pub type Formula = Vec<Op>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Constant(i64),
    Control(u16),
    Value { source: Citation, number: i64 },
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
    Calculated(Formula),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub label: Fact,
    pub value: Formula,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionRow {
    pub name: Fact,
    pub eligible: Formula,
    pub score: Formula,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Part {
    Text {
        text: String,
        sources: Vec<Citation>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<Cell>>,
    },
    Chart {
        unit: String,
        points: Vec<Point>,
    },
    Image {
        source: Citation,
        alt: String,
    },
    Excerpt {
        quote: Fact,
    },
    Comparison {
        fields: Vec<String>,
        options: Vec<OptionRow>,
    },
    Plan {
        days: bool,
        items: Vec<Fact>,
    },
    Control {
        label: String,
        input: Input,
        value: i64,
    },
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
    Table(Vec<Vec<String>>),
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
            require(std::mem::discriminant(&old.part) == std::mem::discriminant(&block.part))?;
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
                ctx.controls.insert(block.id, *value);
            }
        }
        for block in &self.blocks {
            let value = ctx.project(&block.part, request)?;
            require(values.insert(block.id, value).is_none())?;
        }
        Ok(values)
    }
}

struct Context<'a> {
    sources: &'a [Source],
    controls: BTreeMap<u16, i64>,
    left: usize,
}

impl<'a> Context<'a> {
    fn source(&self, id: Citation) -> Result<&'a Source> {
        self.sources
            .get(usize::from(id).wrapping_sub(1))
            .ok_or(Error::Invalid)
    }
    fn check(&self, f: &Fact, exact: bool) -> Result<()> {
        let s = self.source(f.source)?;
        require(safe(&f.text, 2048) && (!exact || contains_value(&s.text, &f.text)))
    }

    fn eval(&mut self, expr: &Formula, row: Option<&WorkCandidateV1>) -> Result<i64> {
        use Op::*;
        require((1..=48).contains(&expr.len()))?;
        // A coefficient by itself is not evidence for a displayed value.
        require(
            row.is_some()
                || expr
                    .iter()
                    .any(|op| matches!(op, Value { .. } | Control(_))),
        )?;
        self.left = self.left.checked_sub(expr.len()).ok_or(Error::Capacity)?;
        let mut stack = Vec::<i64>::with_capacity(expr.len());
        let pop = |s: &mut Vec<i64>| s.pop().ok_or(Error::Invalid);
        for op in expr {
            let n = match op {
                Constant(n) => *n,
                Control(id) => *self.controls.get(id).ok_or(Error::Invalid)?,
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
            Part::Text { text, sources } => {
                require(safe(text, 4096) && (1..=16).contains(&sources.len()))?;
                for id in sources {
                    self.source(*id)?;
                }
            }
            Part::Image { source, alt } => {
                require(matches!(self.source(*source)?.kind, CardKind::Image(_)) && safe(alt, 512))?
            }
            Part::Excerpt { quote } => {
                let src = self.source(quote.source)?;
                require(
                    matches!(src.kind, CardKind::Page(_))
                        && safe(&quote.text, 2048)
                        && src.text.contains(&quote.text),
                )?;
            }
            Part::Plan { items, .. } => {
                require((1..=64).contains(&items.len()))?;
                for item in items {
                    self.check(item, false)?;
                }
            }
            Part::Table { columns, rows } => {
                require(
                    (1..=12).contains(&columns.len())
                        && columns.iter().all(|c| safe(c, 64))
                        && (1..=64).contains(&rows.len()),
                )?;
                let mut out = Vec::new();
                for row in rows {
                    require(row.len() == columns.len())?;
                    let mut cells = Vec::new();
                    for cell in row {
                        cells.push(match cell {
                            Cell::Observed(f) => {
                                self.check(f, true)?;
                                f.text.clone()
                            }
                            Cell::Calculated(expr) => self.eval(expr, None)?.to_string(),
                        });
                    }
                    out.push(cells);
                }
                return Ok(Output::Table(out));
            }
            Part::Chart { unit, points } => {
                require(safe(unit, 64) && (1..=128).contains(&points.len()))?;
                let mut out = Vec::new();
                for p in points {
                    self.check(&p.label, true)?;
                    out.push(self.eval(&p.value, None)?);
                }
                return Ok(Output::Chart(out));
            }
            Part::Comparison { fields, options } => return self.compare(request, fields, options),
        }
        Ok(Output::Static)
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
