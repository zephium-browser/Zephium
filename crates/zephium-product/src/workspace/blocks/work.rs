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

/// Lines over the same steps, each amount with how it is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Courses {
    pub names: Vec<String>,
    pub lines: Vec<Vec<(f64, String)>>,
    /// The step from which the first two are the other way round.
    pub meets: Option<usize>,
}

impl Courses {
    /// Where each line begins and ends, and where the first two meet.
    pub fn told(&self, curve: &Curve) -> Vec<String> {
        let line = |(line, points): (&Course, &Vec<(f64, String)>)| {
            let ends = [points.first(), points.last()].map(|e| e.map_or("", |(_, said)| said));
            format!("{}: {} to {}", line.name, ends[0], ends[1])
        };
        let mut out: Vec<_> = curve.lines.iter().zip(&self.lines).map(line).collect();
        let meets = self.meets.and_then(|at| self.names.get(at));
        out.extend(meets.map(|at| format!("from {at} on it is the other way round")));
        out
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

/// Something on a map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub item: Item,
    pub at: Option<(f64, f64)>,
    pub comes: bool,
    /// How many stops come before it, for one that has its place in the days.
    pub number: Option<usize>,
    /// The block it stands in, and as which of its things.
    pub block: String,
    pub nth: usize,
    pub taken: bool,
}

/// How far apart two places are, in kilometres, near enough for a map.
fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    let north = (a.0 - b.0) * 111.;
    let east = (a.1 - b.1) * 111. * ((a.0 + b.0) / 2.).to_radians().cos();
    north.hypot(east)
}

/// As far as one says it: "850 m", "3.4 km", "46 km".
pub fn distance(far: f64) -> String {
    match far {
        far if far < 0.95 => format!("{:.0} m", (far * 20.).round() * 50.),
        far if far < 10. => format!("{far:.1} km"),
        far => format!("{far:.0} km"),
    }
}

/// One far away from all the others is another one of that name.
fn without_strays(all: &mut [Place]) {
    let known: Vec<_> = all.iter().filter_map(|p| p.at).collect();
    if known.len() < 4 {
        return;
    }
    let middle = |of: fn(&(f64, f64)) -> f64| {
        let mut all: Vec<_> = known.iter().map(of).collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    let middle = (middle(|p| p.0), middle(|p| p.1));
    let mut far: Vec<_> = known.iter().map(|p| apart(*p, middle)).collect();
    far.sort_by(f64::total_cmp);
    let most = (far[far.len() / 2] * 12.).max(40.);
    for place in all {
        place.at = place.at.filter(|at| apart(*at, middle) <= most);
    }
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

    /// Where pictures of it are that were looked for by its name.
    pub fn seen(&self, item: &Item) -> &'a [String] {
        let of = |is: &dyn Fn(&str) -> bool| {
            self.got.iter().find_map(|(want, got)| match (want, got) {
                (Want::Picture { name }, Got::Seen(all)) if is(name) => Some(&**all),
                _ => None,
            })
        };
        // One that is called a little otherwise now still looks the same.
        let all = of(&|name| *name == item.name);
        let all = all.or_else(|| of(&|name| want::same_model(name, &item.name)));
        all.unwrap_or_default()
    }

    /// What a curve comes to at each of its steps. Nothing where one of them
    /// cannot be worked out.
    pub fn course(&self, made: &Made) -> Option<Courses> {
        match &made.what {
            What::Curve(curve) => self.course_of(curve, made).ok(),
            _ => None,
        }
    }

    fn course_of(&self, curve: &Curve, made: &Made) -> std::result::Result<Courses, String> {
        let mut lines = vec![];
        for line in &curve.lines {
            let none = |of: &str| format!("{}: {of} is no amount", line.name);
            let number = |value: &Value| match value {
                Value::Said { text, .. } => value::figure(text).ok_or_else(|| none(text)),
                Value::Sum { sum, unit } => self.sum(sum, unit, Some(made), None, 0),
            };
            let mut points: Vec<Number> = vec![];
            if line.points.is_empty() {
                let mut was = number(&line.start)?;
                points.push(was.clone());
                let Value::Sum { sum, unit } = &line.each else {
                    return Err(none("each"));
                };
                for at in 1..=i128::from(curve.upto) {
                    let of = |name: &str| match name {
                        "was" => Some(was.clone()),
                        "at" => Some(Number {
                            is: at * ONE,
                            unit: String::new(),
                        }),
                        _ => self.name(name, Some(made), None, 1),
                    };
                    let mut next = self.in_any_money(sum, &of)?;
                    next.unit = match unit.is_empty() {
                        true if next.unit.is_empty() => was.unit.clone(),
                        true => next.unit,
                        false => unit.clone(),
                    };
                    points.push(next.clone());
                    was = next;
                }
            } else {
                points = { line.points.iter() }
                    .map(number)
                    .collect::<std::result::Result<_, _>>()?;
            }
            lines.push(points);
        }
        let all: Vec<Option<Number>> = lines.iter().flatten().cloned().map(Some).collect();
        let mut all: Vec<_> = self.in_one(all).into_iter().flatten().collect();
        let unit = all.iter().map(|n| n.unit.clone()).find(|u| !u.is_empty());
        let unit = unit.unwrap_or_default();
        for number in &mut all {
            if number.unit.is_empty() {
                number.unit.clone_from(&unit);
            }
            if number.unit != unit {
                let why = format!(
                    "its lines count {unit} and {}, which is not the same",
                    number.unit
                );
                return Err(why);
            }
        }
        let mut all = all.into_iter();
        let lines: Vec<Vec<Number>> = { lines.iter() }
            .map(|line| all.by_ref().take(line.len()).collect())
            .collect();
        let steps = lines.iter().map(Vec::len).min().unwrap_or_default();
        // Where the first two change places is what they came for.
        let under = |at: usize| Some(lines.first()?[at].is.cmp(&lines.get(1)?[at].is));
        let begins = (0..steps).find(|at| under(*at).is_some_and(std::cmp::Ordering::is_ne));
        let meets = begins.and_then(|from| {
            (from + 1..steps).find(|at| under(*at).is_some_and(|now| Some(now) != under(from)))
        });
        let called = |at: usize| match curve.names.get(at) {
            Some(name) => name.clone(),
            None => format!("{} {at}", curve.step).trim().to_owned(),
        };
        Ok(Courses {
            names: (0..steps).map(called).collect(),
            lines: { lines.iter() }
                .map(|line| {
                    let of = |n: &Number| (n.is as f64 / ONE as f64, n.written(self.language));
                    line.iter().take(steps).map(of).collect()
                })
                .collect(),
            meets,
        })
    }

    /// The films or pictures that were found for it. Nothing where they may
    /// still come.
    pub fn shown(&self, made: &Made) -> Option<&'a [Clip]> {
        let (What::Films(show) | What::Pictures(show)) = &made.what else {
            return None;
        };
        let want = show.want(&made.what);
        let got = self.got.iter().find(|(had, _)| *had == want);
        match got.map(|(_, got)| got) {
            Some(Got::Shown(all)) => Some(all),
            Some(_) => Some(&[]),
            None if self.works => None,
            None => Some(&[]),
        }
    }

    /// Whether how it looks may still come: from those who know of it, or
    /// after them by its name.
    pub fn seen_comes(&self, item: &Item) -> bool {
        let known =
            |(want, _): &(Want, Got)| matches!(want, Want::Picture { name } if *name == item.name);
        let shown = self.thing(item).is_some_and(|t| !t.pictures.is_empty());
        self.works && !shown && !self.got.iter().any(known)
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

    /// An amount in the money they pay with. `None` where it is in that
    /// already, or where nobody knows what one of it is worth.
    fn exchanged(&self, number: &Number) -> Option<Number> {
        self.got.iter().find_map(|(want, got)| match (want, got) {
            (Want::Money { of }, Got::Worth { one, unit }) if *of == number.unit => Some(Number {
                is: (number.is as f64 * one) as i128,
                unit: unit.clone(),
            }),
            _ => None,
        })
    }

    /// The same amounts as they are for somebody who pays with another money,
    /// as round as a rate of today allows: "about 32 zł a month".
    pub fn theirs(&self, cell: &Cell) -> Option<String> {
        self.in_theirs(cell.text()?)
    }

    pub fn in_theirs(&self, text: &str) -> Option<String> {
        let (mut out, mut last) = (String::new(), 0);
        for (at, number) in asked::spots(text) {
            let mut number = self.exchanged(&number)?;
            let size = (number.is.abs() / ONE).max(1).ilog10();
            let step = ONE * 10i128.pow(size.saturating_sub(2));
            number.is = (number.is + step / 2) / step * step;
            let between = &text[last..at.start];
            let about = last == 0 && !between.trim_end().ends_with("about");
            out.extend([between, if about { "about " } else { "" }]);
            out += &number.written(self.language);
            last = at.end;
        }
        (last > 0).then(|| out + &text[last..])
    }

    /// Amounts in one money, so that they can be held against each other:
    /// theirs, where they are in several.
    fn in_one(&self, all: Vec<Option<Number>>) -> Vec<Option<Number>> {
        let mut units = all.iter().flatten().map(|n| &n.unit);
        let first = units.next();
        if units.all(|unit| Some(unit) == first) {
            return all;
        }
        let one = |n: Number| self.exchanged(&n).unwrap_or(n);
        all.into_iter().map(|n| n.map(one)).collect()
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
        let of = |name: &str| self.name(name, within, item, deep + 1);
        let mut number = self.in_any_money(sum, &of)?;
        if !unit.is_empty() {
            unit.clone_into(&mut number.unit);
        }
        Ok(number)
    }

    /// What is in two kinds of money is worked out in theirs.
    fn in_any_money(&self, sum: &str, of: &dyn Fn(&str) -> Option<Number>) -> Said {
        work_out(sum, of).or_else(|why| {
            let one = |name: &str| of(name).map(|n| self.exchanged(&n).unwrap_or(n));
            work_out(sum, &one).map_err(|_| why)
        })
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

    /// The one of several that is to be taken, if it has to be paid for and
    /// nothing says what it costs.
    pub(in crate::workspace) fn unpriced(
        &self,
        made: &'a Made,
        taken: Option<usize>,
    ) -> Option<&'a Item> {
        let item = match &made.what {
            What::Choose(choose) => choose.items.get(choose.taken)?,
            What::Compare(compare) => compare.items.get(taken?)?,
            _ => return None,
        };
        let has = |item: &Item| {
            let told = item.is().facts.iter().any(|(name, _)| key(name) == "price");
            told || self.price(item.is()) != Cell::None
        };
        let is_sold = item.is().kind == Some(Kind::Ware) || made.items().iter().any(has);
        (is_sold && !has(item)).then(|| item.is())
    }

    /// Reasons that do not hold beside what stands next to them: one is taken
    /// for what it costs, and another one costs less. The other ones are held
    /// against the one that is to be taken.
    pub(in crate::workspace) fn loose_reasons(&self, made: &'a Made) -> Vec<(&'a Item, &'a Item)> {
        let (items, first) = match &made.what {
            What::Choose(choose) => (&choose.items, choose.taken),
            What::Compare(compare) => match self.taken(made) {
                Some(taken) => (&compare.items, taken),
                None => return vec![],
            },
            _ => return vec![],
        };
        let costs = |item: &Item| self.costs(item, Some(made), 0);
        let under = |one: &Item, other: &Item| {
            let two = self.in_one(vec![costs(one), costs(other)]);
            match &two[..] {
                [Some(one), Some(other)] => other.unit == one.unit && other.is < one.is,
                _ => false,
            }
        };
        let loose = items.iter().enumerate().filter_map(|(at, item)| {
            let other = match at == first {
                true => items.iter().find(|other| under(item, other))?,
                false => items.get(first).filter(|first| under(item, first))?,
            };
            let claims = worth::is_for_money(&item.is().why);
            claims.then(|| (item.is(), other.is()))
        });
        loose.collect()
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
                (What::Choose(choose), what) => {
                    let item = choose.items.get(choose.taken)?;
                    self.of(item, if what.is_empty() { "price" } else { what }, deep)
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
        let costs = self.in_one(costs.collect());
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
        let costs = set.items.iter().map(|i| self.costs(i, Some(made), 0));
        let of = |cost: Option<Number>| {
            let cost = cost.map_or(0, |n| n.is);
            cost as f32 / (total.is.max(1)) as f32
        };
        kit.shares = self.in_one(costs.collect()).into_iter().map(of).collect();
        let limit = self.number(&set.limit, Some(made), None, 0);
        let total = match &limit {
            Some(limit) if limit.is_money() && limit.unit != total.unit => {
                self.exchanged(&total).unwrap_or(total)
            }
            _ => total,
        };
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

    /// Everything that is shown on a map, with where it is known to be. What
    /// the days are made of comes in their order.
    pub fn places(&self, made: &Made) -> Vec<Place> {
        let What::Map(map) = &made.what else {
            return vec![];
        };
        let place = |item: &Item, block: &str, nth: usize| Place {
            at: self.thing(item).and_then(|t| t.at),
            comes: self.comes(&item.wants()),
            item: item.clone(),
            number: None,
            block: block.to_owned(),
            nth,
            taken: false,
        };
        let mut out: Vec<Place> = vec![];
        for id in &map.shows {
            let Some(made) = self.block(id) else {
                continue;
            };
            if let What::Days(days) = &made.what {
                let all = days.days.iter().flat_map(|d| &d.stops).enumerate();
                for (nth, stop) in all.filter(|(_, s)| s.seen) {
                    out.push(Place {
                        number: Some(0),
                        ..place(&stop.item(&days.place), id, nth)
                    });
                }
            }
            for (nth, item) in made.items().iter().enumerate() {
                out.push(Place {
                    taken: matches!(&made.what, What::Choose(c) if c.taken == nth),
                    ..place(item.is(), id, nth)
                });
            }
        }
        let own = map.items.iter().enumerate();
        out.extend(own.map(|(nth, item)| place(item, &made.id, nth)));
        without_strays(&mut out);
        // One that nobody knows the place of leaves no gap in the numbers.
        let pinned = out.iter_mut().filter(|p| p.number.is_some());
        let (pinned, bare): (Vec<_>, Vec<_>) = pinned.partition(|p| p.at.is_some() || p.comes);
        (0..).zip(pinned).for_each(|(n, p)| p.number = Some(n));
        bare.into_iter().for_each(|p| p.number = None);
        out
    }

    /// How far one of several is from where they have to get to, as the bird
    /// flies.
    pub fn away(&self, made: &Made, item: &Item) -> Option<(String, f64)> {
        let to = made.reach()?;
        let at = |item: &Item| self.thing(item)?.at;
        let far = apart(at(&to)?, at(item)?);
        let name = format!("To {}", to.name);
        // Another place of that name is no answer.
        (far < 500.).then_some((name, far))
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

    /// What the days one is there are like at each of these places: how warm,
    /// and how often it rains.
    pub fn sky(&self, items: &[Item], then: &Then) -> Vec<Row> {
        let wants: Vec<_> = items.iter().filter_map(|item| then.weather(item)).collect();
        if wants.len() < items.len() || wants.is_empty() {
            return vec![];
        }
        let known = |want: &Want| {
            let found = self.got.iter().find(|(had, _)| had == want);
            found.and_then(|(_, got)| match got {
                Got::Weather(weather) if !weather.days.is_empty() => Some(&**weather),
                _ => None,
            })
        };
        let all: Vec<_> = wants.iter().map(known).collect();
        let coming = wants.iter().any(|want| self.comes(want));
        if !coming && all.iter().any(Option::is_none) {
            return vec![];
        }
        let mean = |of: &dyn Fn(&zephium_core::thing::Day) -> Option<f32>, weather: &Weather| {
            let days: Vec<f32> = weather.days.iter().filter_map(of).collect();
            (!days.is_empty()).then(|| days.iter().sum::<f32>() / days.len() as f32)
        };
        let row = |name: &str, told: &dyn Fn(&Weather) -> Option<(String, f32)>| {
            let cells: Vec<_> = all.iter().map(|w| w.and_then(told)).collect();
            let least = cells
                .iter()
                .flatten()
                .map(|(_, n)| *n)
                .fold(f32::MAX, f32::min);
            let differ = cells.iter().flatten().any(|(_, n)| *n > least);
            let cells = cells.into_iter().map(|cell| match cell {
                Some((text, n)) => Held {
                    value: Cell::is(text),
                    part: None,
                    best: differ && n <= least,
                },
                None => Held {
                    value: if coming { Cell::Coming } else { Cell::None },
                    ..Held::default()
                },
            });
            Row {
                name: name.into(),
                cells: cells.collect(),
            }
        };
        let usual = all.iter().flatten().any(|weather| weather.usual);
        // What is pleasant for most, from which either way is worse.
        const MILD: f32 = 23.;
        let named = match (usual, then.month()) {
            (true, Some(month)) => format!("Usually in {month}"),
            (true, None) => "Usually then".to_owned(),
            (false, _) => "Weather then".to_owned(),
        };
        let warm = row(&named, &|w| {
            let (low, high) = (mean(&|d| Some(d.low), w)?, mean(&|d| Some(d.high), w)?);
            let text = format!("{low:.0}–{high:.0} °C");
            Some((text, (high.round() - MILD).abs()))
        });
        let rain = row("Rain", &|w| {
            let rain = (mean(&|d| d.rain, w)? * 10.).round();
            let text = match rain as u8 {
                0 => "hardly any".to_owned(),
                10 => "every day".to_owned(),
                n => format!("{n} days in 10"),
            };
            Some((text, rain))
        });
        let is_told = |row: &Row| row.cells.iter().any(|c| c.value != Cell::None);
        [warm, rain].into_iter().filter(is_told).collect()
    }

    /// The same of one of them.
    pub fn sky_of(&self, items: &[Item], then: &Then, at: usize) -> Vec<(String, Cell)> {
        let rows = self.sky(items, then).into_iter();
        let of = |row: Row| Some((row.name, row.cells.into_iter().nth(at)?.value));
        rows.filter_map(of).collect()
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
            let numbers = self.in_one(numbers.collect()).into_iter();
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
                } else if called == "rating" && !item.rating.is_empty() {
                    self.value(&item.rating, None, Some(item))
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
                    None => !measure.best.is_empty() && item.called() == key(&measure.best),
                };
                let is_said = value.text().is_some();
                Held {
                    value,
                    part: number.filter(|_| drawn).map(|n| n as f32 / most as f32),
                    best: best && is_said && (most > least || measure.better.is_none()),
                }
            });
            Row {
                name: measure.name.clone(),
                cells: cells.collect(),
            }
        };
        let mut out = self.sky(&compare.items, &compare.then);
        let away = compare.items.iter().map(|item| self.away(made, item));
        if let Some(away) = away.collect::<Option<Vec<_>>>() {
            let least = away.iter().map(|(_, far)| *far).fold(f64::MAX, f64::min);
            let cell = |(_, far): &(String, f64)| Held {
                value: Cell::is(distance(*far)),
                part: None,
                best: *far <= least,
            };
            out.extend(away.first().map(|(name, _)| Row {
                name: name.clone(),
                cells: away.iter().map(cell).collect(),
            }));
        }
        // What a page says of the same is no second row of it.
        let is_sky = |row: &Row| {
            let is_heat = |cell: &Held| cell.value.text().is_some_and(|said| said.contains('°'));
            !out.is_empty() && row.cells.iter().all(is_heat)
        };
        let is_price = |name: &str| key(name) == "price";
        let has_price = compare.items.iter().any(|i| self.price(i) != Cell::None);
        // What one costs is always seen, whether it was asked for or not.
        let price = Measure {
            name: "Price".into(),
            better: Some(Better::Less),
            ..Measure::default()
        };
        let asked = compare.by.iter().any(|m| is_price(&m.name));
        let price = (has_price && !asked).then_some(&price);
        // What repeats the price under another name is no row beside it.
        let figures = |text: &str| asked::amounts(text).map(|n| n.is).collect::<Vec<_>>();
        let is_cost = |measure: &&Measure| {
            let called = key(&measure.name);
            let told = compare.items.iter().filter_map(|item| {
                let (_, said) = item.facts.iter().find(|(name, _)| key(name) == called)?;
                Some((figures(said.words()), figures(self.price(item).text()?)))
            });
            let told: Vec<_> = told.collect();
            let same = told
                .iter()
                .all(|(said, price)| !said.is_empty() && said == price);
            price.is_some() && measure.value.is_empty() && !told.is_empty() && same
        };
        let by = compare.by.iter().filter(|m| !is_cost(m)).chain(price);
        let rows: Vec<_> = by.map(row).filter(|r| !is_sky(r)).collect();
        out.extend(rows);
        // Between two, a row only one of them answers settles nothing, but for
        // what it costs.
        let whole =
            |row: &Row| is_price(&row.name) || row.cells.iter().all(|c| c.value != Cell::None);
        if !self.works && compare.items.len() == 2 && out.iter().filter(|r| whole(r)).count() > 1 {
            out.retain(whole);
        }
        // Nor does one they all answer alike, but what each costs is asked
        // for, and what is worked out may differ again in a moment.
        let stays = |row: &Row| {
            let called = key(&row.name);
            let worked = compare
                .by
                .iter()
                .any(|m| !m.value.is_empty() && m.name == row.name);
            worked || matches!(called.as_str(), "price" | "rating")
        };
        let alike = |row: &Row| {
            let mut said = row.cells.iter().map(|c| c.value.text().map(key));
            let first = said.next().flatten();
            first.is_some() && said.all(|other| other == first) && !stays(row)
        };
        if !self.works && out.iter().filter(|r| !alike(r)).count() > 1 {
            out.retain(|row| !alike(row));
        }
        out
    }

    pub fn amounts(&self, made: &Made) -> (Vec<Amount>, Option<Line>) {
        let What::Chart(chart) = &made.what else {
            return (vec![], None);
        };
        let number = |value: &Value| self.number(value, Some(made), None, 0);
        let numbers = self.in_one(chart.rows.iter().map(|r| number(&r.value)).collect());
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

    /// What all of it comes to, for whoever put it up.
    pub fn sum_of(&self, made: &Made) -> Option<String> {
        if let What::Curve(curve) = &made.what {
            return Some(self.course(made)?.told(curve).join("; "));
        }
        let kit = self.kit(made);
        let total = kit.total.text()?.to_owned();
        let left = kit.left.map(|(left, over)| match over {
            true => format!(", {left} over what they have"),
            false => format!(", {left} left"),
        });
        Some(format!("{total}{}", left.unwrap_or_default()))
    }

    /// The blocks as they were put up and what they come to now, for whoever
    /// goes on from them.
    pub fn plain(&self) -> impl Iterator<Item = String> + '_ {
        self.made.iter().filter_map(|made| {
            let mut told = serde_json::to_value(made).ok()?;
            if let Some(sum) = self.sum_of(made) {
                told["comes_to"] = sum.into();
            }
            Some(told.to_string())
        })
    }

    /// Every value that stands in the blocks, to hold words about them
    /// against.
    pub fn says(&self) -> String {
        let mut out: Vec<String> = vec![];
        let mut add = |cell: Cell| out.extend(cell.text().map(str::to_owned));
        for made in self.made {
            for item in made.items().iter().flat_map(Item::all) {
                add(self.price(item));
                add(self.amount_of(made, item));
                add(self.value(&item.rating, None, Some(item)));
                add(self.value(&item.count, Some(made), Some(item)));
                for (_, value) in &item.facts {
                    add(self.value(value, Some(made), Some(item)));
                }
            }
            let kit = self.kit(made);
            add(kit.total);
            if let Some((left, _)) = kit.left {
                add(Cell::is(left));
            }
            for row in self.rows(made) {
                row.cells.into_iter().for_each(|cell| add(cell.value));
            }
            let (amounts, line) = self.amounts(made);
            amounts.into_iter().for_each(|a| add(a.value));
            if let Some(line) = line {
                add(Cell::is(line.says));
            }
            match &made.what {
                What::Control(control) => add(Cell::is(self.setting(control))),
                What::Journey(journey) => journey.ways.iter().for_each(|w| {
                    add(self.value(&w.price, Some(made), None));
                }),
                _ => {}
            }
        }
        // What is said of a thing is said in the blocks as well.
        out.extend(
            self.made
                .iter()
                .filter_map(|m| serde_json::to_string(m).ok()),
        );
        out.join("\n")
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
            What::Choose(choose) => {
                let free = |item: &&Item| self.price(item) == Cell::None;
                let all = || choose.items.iter().map(Item::is);
                let sold = all().any(|item| item.kind == Some(Kind::Ware) || !free(&item));
                if let Some(item) = all().next().filter(|item| sold && free(item)) {
                    out.push(format!(
                        "{}: what it costs is missing, and it is the one you would take. Read it where it is sold today, or put one first that has its price",
                        item.name
                    ));
                }
            }
            What::Chart(chart) => {
                ask("line", &chart.line, None);
                for row in &chart.rows {
                    ask(&row.name, &row.value, None);
                }
            }
            What::Table(table) => {
                for row in &table.rows {
                    row.cells.iter().for_each(|cell| ask(&row.name, cell, None));
                }
            }
            What::Curve(curve) => out.extend(self.course_of(curve, made).err()),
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
