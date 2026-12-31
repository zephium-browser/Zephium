//! What the blocks come to: sums, what is left, what holds and which one
//! follows. It is worked out here whenever something is looked at or moved,
//! never by a model.

use super::value::work_out;
use super::*;
use zephium_core::thing::{Thing, Weather};

/// All blocks of one piece of work, with what is known of the things in them.
#[derive(Clone, Copy)]
pub struct Board<'a> {
    pub made: &'a [Made],
    pub got: &'a [(Want, Got)],
    pub language: &'a str,
    /// More may still come.
    pub works: bool,
}

/// What stands in a place that waits for something.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cell {
    #[default]
    None,
    Coming,
    Is {
        text: String,
        page: Option<Citation>,
        guess: bool,
    },
}

impl Cell {
    fn is(text: String) -> Self {
        Self::Is {
            text,
            page: None,
            guess: false,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Is { text, .. } => Some(text),
            _ => None,
        }
    }
}

/// One value beside others of its kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub value: Cell,
    /// How much of the most there is.
    pub part: Option<f32>,
    pub best: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub cells: Vec<Held>,
}

/// What a set of things comes to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kit {
    pub total: Cell,
    /// What is left of what they have, or missing, and whether it is.
    pub left: Option<(String, bool)>,
    /// How many of them nobody gives a price for.
    pub unpriced: usize,
    /// How much of the sum each is.
    pub shares: Vec<f32>,
    pub checks: Vec<(String, Option<bool>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Amount {
    pub name: String,
    pub value: Cell,
    pub part: f32,
    pub passes: bool,
}

/// What amounts are held against.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f32,
    pub says: String,
}

/// Names may lead to sums over other names, but not for ever.
const DEEP: usize = 8;

type Said = std::result::Result<Number, String>;

impl<'a> Board<'a> {
    pub fn block(&self, id: &str) -> Option<&'a Made> {
        self.made.iter().find(|m| m.id == id)
    }

    pub fn thing(&self, item: &Item) -> Option<&'a Thing> {
        let want = item.wants();
        self.got.iter().find_map(|(w, got)| match got {
            Got::Thing(thing) if *w == want => Some(&**thing),
            _ => None,
        })
    }

    /// Whether something is still on its way.
    pub fn comes(&self, want: &Want) -> bool {
        self.works && !self.got.iter().any(|(w, _)| w == want)
    }

    pub fn weather(&self, place: &str, day: &str) -> Option<&'a Weather> {
        self.got.iter().find_map(|(want, got)| match (want, got) {
            (Want::Weather { place: of, .. }, Got::Weather(weather))
                if of == place && weather.days.iter().any(|d| d.date == day) =>
            {
                Some(&**weather)
            }
            _ => None,
        })
    }

    /// What it costs: as a page says it, or where none was named, as a shop
    /// that is known to have it.
    pub fn price(&self, item: &Item) -> Cell {
        match self.value(&item.price, None, Some(item)) {
            Cell::None => match self.thing(item) {
                Some(thing) if !thing.price.is_empty() => Cell::is(thing.price.clone()),
                None if self.comes(&item.wants()) && item.kind == Some(Kind::Ware) => Cell::Coming,
                _ => Cell::None,
            },
            cell => cell,
        }
    }

    pub fn value(&self, value: &Value, within: Option<&Made>, item: Option<&Item>) -> Cell {
        match value {
            Value::Said { text, .. } if text.is_empty() => Cell::None,
            Value::Said { text, page, guess } => Cell::Is {
                text: text.clone(),
                page: *page,
                guess: *guess,
            },
            Value::Sum { sum, unit } => match self.sum(sum, unit, within, item, 0) {
                Ok(number) => Cell::is(number.written(self.language)),
                Err(_) if self.works => Cell::Coming,
                Err(_) => Cell::None,
            },
        }
    }

    fn sum(
        &self,
        sum: &str,
        unit: &str,
        within: Option<&Made>,
        item: Option<&Item>,
        deep: usize,
    ) -> Said {
        if deep > DEEP {
            return Err("these sums go round in a circle".into());
        }
        let mut number = work_out(sum, &|name| self.name(name, within, item, deep + 1))?;
        if !unit.is_empty() {
            unit.clone_into(&mut number.unit);
        }
        Ok(number)
    }

    fn number(
        &self,
        value: &Value,
        within: Option<&Made>,
        item: Option<&Item>,
        deep: usize,
    ) -> Option<Number> {
        match value {
            Value::Said { text, .. } => value::figure(text),
            Value::Sum { sum, unit } => self.sum(sum, unit, within, item, deep).ok(),
        }
    }

    /// What one costs, all of it: as many of it as there are.
    fn costs(&self, item: &Item, within: Option<&Made>, deep: usize) -> Option<Number> {
        let is = item.is();
        let mut price = match is.price.is_empty() {
            true => value::priced(&self.thing(is)?.price)?,
            false => self.number(&is.price, within, Some(is), deep)?,
        };
        if !item.count.is_empty() {
            let count = self.number(&item.count, within, Some(is), deep)?;
            price.is = price.is.checked_mul(count.is)? / ONE;
        }
        Some(price)
    }

    /// What one comes to in its block, all of it.
    pub fn amount_of(&self, made: &Made, item: &Item) -> Cell {
        match self.costs(item, Some(made), 0) {
            Some(cost) => Cell::Is {
                text: cost.written(self.language),
                page: None,
                guess: matches!(item.is().price, Value::Said { guess: true, .. }),
            },
            None if self.price(item.is()) == Cell::Coming => Cell::Coming,
            None => Cell::None,
        }
    }

    fn of(&self, item: &Item, what: &str, deep: usize) -> Option<Number> {
        let is = item.is();
        if what == "price" {
            return self.costs(item, None, deep);
        }
        if what == "count" {
            return self.number(&item.count, None, Some(is), deep);
        }
        if let Some((_, value)) = is.facts.iter().find(|(name, _)| key(name) == what) {
            return self.number(value, None, Some(is), deep);
        }
        let known = self.thing(is)?;
        let (_, value) = known.facts.iter().find(|(name, _)| key(name) == what)?;
        value::figure(value)
    }

    /// What a name in a sum is.
    fn name(
        &self,
        name: &str,
        within: Option<&Made>,
        item: Option<&Item>,
        deep: usize,
    ) -> Option<Number> {
        if deep > DEEP {
            return None;
        }
        let (head, tail) = name.split_once('.').unwrap_or((name, ""));
        if head == "item" {
            return self.of(item?, tail, deep);
        }
        if tail.is_empty() {
            if head == "total"
                && let Some(made) = within
            {
                return self.total(made, deep).map(|(total, _)| total);
            }
            if let Some(item) = item
                && let Some(number) = self.of(item, head, deep)
            {
                return Some(number);
            }
        }
        if let Some(made) = self.block(head) {
            return match (&made.what, tail) {
                (What::Control(control), _) => Some(Number {
                    is: i128::from(control.value),
                    unit: control.counts().to_owned(),
                }),
                (What::Set(_) | What::Costs(_), "" | "total" | "price") => {
                    self.total(made, deep).map(|(total, _)| total)
                }
                (What::Journey(journey), "" | "price") => {
                    let way = journey.ways.get(journey.taken)?;
                    self.number(&way.price, Some(made), None, deep)
                }
                (What::Compare(_), "" | "price") => {
                    let at = self.taken(made)?;
                    self.costs(made.items().get(at)?, Some(made), deep)
                }
                (What::Compare(_), what) => {
                    self.of(made.items().get(self.taken(made)?)?, what, deep)
                }
                (What::Thing(one), what) => self.of(&one.item, what, deep),
                _ => None,
            };
        }
        let first = within.into_iter().chain(self.made);
        let mut items = first.flat_map(|made| made.items());
        let item = items.find(|item| item.called() == head)?;
        self.of(item, if tail.is_empty() { "price" } else { tail }, deep)
    }

    fn total(&self, made: &Made, deep: usize) -> Option<(Number, usize)> {
        let costs = made
            .items()
            .iter()
            .map(|i| self.costs(i, Some(made), deep + 1));
        let costs: Vec<_> = costs.collect();
        let unpriced = costs.iter().filter(|c| c.is_none()).count();
        let mut sum: Option<Number> = None;
        for cost in costs.into_iter().flatten() {
            match &mut sum {
                None => sum = Some(cost),
                Some(sum) if sum.unit == cost.unit => sum.is = sum.is.checked_add(cost.is)?,
                // Two kinds of money have no sum.
                Some(_) => return None,
            }
        }
        Some((sum?, unpriced))
    }

    pub fn kit(&self, made: &Made) -> Kit {
        let (What::Set(set) | What::Costs(set)) = &made.what else {
            return Kit::default();
        };
        let mut kit = Kit {
            checks: { set.checks.iter() }
                .map(|check| {
                    let holds = self.sum(&check.holds, "", Some(made), None, 0);
                    (check.says.clone(), holds.ok().map(|n| n.is != 0))
                })
                .collect(),
            ..Kit::default()
        };
        let Some((total, unpriced)) = self.total(made, 0) else {
            let coming = set.items.iter().any(|i| self.price(i.is()) == Cell::Coming);
            kit.total = if coming { Cell::Coming } else { Cell::None };
            return kit;
        };
        kit.unpriced = unpriced;
        kit.total = Cell::is(total.written(self.language));
        let of = |item: &Item| {
            let cost = self.costs(item, Some(made), 0).map_or(0, |n| n.is);
            cost as f32 / (total.is.max(1)) as f32
        };
        kit.shares = set.items.iter().map(of).collect();
        let limit = self.number(&set.limit, Some(made), None, 0);
        let limit = limit.filter(|limit| limit.unit == total.unit || !limit.is_money());
        kit.left = limit.map(|limit| {
            let left = Number {
                is: (limit.is - total.is).abs(),
                unit: total.unit.clone(),
            };
            (left.written(self.language), total.is > limit.is)
        });
        kit
    }

    /// Which of several is the one to take, as it stands now.
    pub fn taken(&self, made: &Made) -> Option<usize> {
        let What::Compare(compare) = &made.what else {
            return None;
        };
        if compare.taken.is_some() {
            return compare.taken;
        }
        let take = compare.take.trim();
        let (order, by) = take.split_once(' ').unwrap_or(("", ""));
        let most = match order {
            "most" => true,
            "least" => false,
            _ => {
                let called = key(take);
                let is = |i: &Item| i.called() == called || key(&i.name) == called;
                return compare.items.iter().position(is);
            }
        };
        let measure = compare.by.iter().find(|m| key(&m.name) == key(by))?;
        let values = compare.items.iter().enumerate();
        let values =
            values.filter_map(|(i, item)| Some((i, self.measured(measure, item, made)?.is)));
        let best = values.reduce(|a, b| {
            if (b.1 > a.1) == most && b.1 != a.1 {
                b
            } else {
                a
            }
        });
        best.map(|(i, _)| i)
    }

    fn measured(&self, measure: &Measure, item: &Item, made: &Made) -> Option<Number> {
        match measure.value.is_empty() {
            false => self.number(&measure.value, Some(made), Some(item), 0),
            true => self.of(item, &key(&measure.name), 0),
        }
    }

    pub fn rows(&self, made: &Made) -> Vec<Row> {
        let What::Compare(compare) = &made.what else {
            return vec![];
        };
        let row = |measure: &Measure| {
            let called = key(&measure.name);
            let numbers = compare
                .items
                .iter()
                .map(|i| self.measured(measure, i, made));
            let numbers: Vec<_> = numbers.map(|n| n.map(|n| n.is)).collect();
            let all: Vec<_> = numbers.iter().flatten().copied().collect();
            let most = all.iter().copied().max().unwrap_or(0);
            let least = all.iter().copied().min().unwrap_or(0);
            // A bar says something only where there is more than one length.
            let drawn = measure.better.is_some() && all.len() > 1 && most > least && most > 0;
            let cells = compare.items.iter().zip(&numbers).map(|(item, number)| {
                let value = if !measure.value.is_empty() {
                    self.value(&measure.value, Some(made), Some(item))
                } else if called == "price" {
                    self.price(item)
                } else {
                    let said = item.facts.iter().find(|(name, _)| key(name) == called);
                    let known = || {
                        let facts = &self.thing(item)?.facts;
                        let (_, value) = facts.iter().find(|(name, _)| key(name) == called)?;
                        Some(Cell::is(value.clone()))
                    };
                    match said {
                        Some((_, value)) => self.value(value, Some(made), Some(item)),
                        None => known().unwrap_or_default(),
                    }
                };
                let best = match measure.better {
                    Some(Better::More) => *number == Some(most),
                    Some(Better::Less) => *number == Some(least),
                    None => false,
                };
                Held {
                    value,
                    part: number.filter(|_| drawn).map(|n| n as f32 / most as f32),
                    best: best && most > least,
                }
            });
            Row {
                name: measure.name.clone(),
                cells: cells.collect(),
            }
        };
        compare.by.iter().map(row).collect()
    }

    pub fn amounts(&self, made: &Made) -> (Vec<Amount>, Option<Line>) {
        let What::Chart(chart) = &made.what else {
            return (vec![], None);
        };
        let number = |value: &Value| self.number(value, Some(made), None, 0);
        let numbers: Vec<_> = chart.rows.iter().map(|r| number(&r.value)).collect();
        let line = number(&chart.line);
        let most = numbers.iter().chain([&line]).flatten().map(|n| n.is).max();
        let most = most.unwrap_or(0).max(1) as f32;
        let passes = |n: i128| match (&line, chart.better) {
            (None, _) => true,
            (Some(line), Some(Better::Less)) => n <= line.is,
            (Some(line), _) => n >= line.is,
        };
        let rows = chart.rows.iter().zip(&numbers).map(|(row, number)| Amount {
            name: row.name.clone(),
            value: self.value(&row.value, Some(made), None),
            part: number.as_ref().map_or(0., |n| n.is as f32 / most),
            passes: number.as_ref().is_some_and(|n| passes(n.is)),
        });
        let line = line.as_ref().map(|line| Line {
            at: line.is as f32 / most,
            says: match chart.line_says.as_str() {
                "" => line.written(self.language),
                says => format!("{says} {}", line.written(self.language)),
            },
        });
        (rows.collect(), line)
    }

    /// What a control stands at, as one reads it.
    pub fn setting(&self, control: &Control) -> String {
        if let Some(choice) = control.choices.get((control.value / ONE as i64) as usize) {
            return choice.clone();
        }
        let ticks = control.value;
        if money::currency(&control.unit) || ticks % ONE as i64 != 0 {
            let is = i128::from(ticks);
            let unit = control.unit.clone();
            return Number { is, unit }.written(self.language);
        }
        formula::setting(ticks / ONE as i64, 0, &control.unit, self.language)
    }

    /// Sums and conditions in a block that nothing answers, for whoever put
    /// it up.
    pub fn unanswered(&self, made: &Made) -> Vec<String> {
        let mut out = vec![];
        let mut ask = |of: &str, value: &Value, item: Option<&Item>| {
            if let Value::Sum { sum, unit } = value
                && let Err(why) = self.sum(sum, unit, Some(made), item, 0)
            {
                out.push(format!("{of}: {why}"));
            }
        };
        for item in made.items().iter().flat_map(|i| i.all()) {
            ask(&item.name, &item.price, Some(item));
            ask(&item.name, &item.count, Some(item));
            for (name, value) in &item.facts {
                ask(&format!("{}, {name}", item.name), value, Some(item));
            }
        }
        match &made.what {
            What::Set(set) | What::Costs(set) => {
                for check in &set.checks {
                    let sum = Value::Sum {
                        sum: check.holds.clone(),
                        unit: String::new(),
                    };
                    ask(&check.says, &sum, None);
                }
            }
            What::Compare(compare) => {
                for measure in &compare.by {
                    ask(&measure.name, &measure.value, compare.items.first());
                }
                if self.taken(made).is_none() {
                    out.push(format!("take: nothing here is called {}", compare.take));
                }
            }
            What::Chart(chart) => {
                ask("line", &chart.line, None);
                for row in &chart.rows {
                    ask(&row.name, &row.value, None);
                }
            }
            _ => {}
        }
        out
    }
}

impl Control {
    /// What its number counts in a sum. People and nights only count how
    /// often something is taken, so an amount of money stays one.
    fn counts(&self) -> &str {
        match money::currency(&self.unit) {
            true => value::same_money(&self.unit),
            false => "",
        }
    }
}
