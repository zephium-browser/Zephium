//! Compile a proposed schedule into ordinary, editable answer parts. The
//! writer supplies line items only. Totals always use the rows on screen.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Schedule {
    title: String,
    first: Fact,
    heading: String,
    days: bool,
    steps: Vec<Fact>,
    controls: Vec<Setting>,
    currency: String,
    limit: u16,
    costs: Vec<Cost>,
    labels: Labels,
}

#[derive(Deserialize)]
struct Setting {
    label: String,
    unit: String,
    min: i64,
    max: i64,
    value: i64,
}

#[derive(Deserialize)]
struct Cost {
    label: String,
    formula: String,
}

#[derive(Deserialize)]
struct Labels {
    item: String,
    cost: String,
    total: String,
    partial: String,
    unknown: String,
    remaining: String,
}

impl Schedule {
    pub(crate) fn build(
        self,
        design: &Design,
        sources: &[Source],
        request: &str,
    ) -> Result<Answer> {
        require(design.choice == Choice::Plan)?;
        if self.controls.len() != design.controls.len()
            || usize::from(self.limit) > self.controls.len()
        {
            return Err(why(
                "Supply the planned numeric controls in order and the index of the limit.".into(),
            ));
        }
        let mut answer = Answer {
            design: Some(design.clone()),
            ..Default::default()
        };
        for (i, mut c) in self.controls.into_iter().enumerate() {
            let id = (i + 1) as u16;
            if c.min < 0
                || c.min >= c.max
                || c.max > 1_000_000_000
                || !(c.min..=c.max).contains(&c.value)
            {
                return Err(why(format!(
                    "Give control {id} a nonnegative range around its value."
                )));
            }
            if id == self.limit {
                c.unit.clone_from(&self.currency);
            } else if c.unit == self.currency && !c.unit.is_empty() {
                return Err(why("Give the spending limit the same currency code as the costs and set limit to its control number.".into()));
            }
            answer.put(Block {
                id,
                part: Part::Control {
                    label: c.label,
                    unit: c.unit,
                    input: Input::Number {
                        min: c.min,
                        max: c.max,
                    },
                    value: c.value,
                    decimals: 0,
                },
            })?;
        }
        let mut lead = Part::Text {
            title: self.title,
            text: self.first.text,
            sources: vec![self.first.source],
            cases: vec![],
            values: vec![],
        };
        let mut plan = Part::Plan {
            title: self.heading,
            days: self.days,
            items: self.steps,
            tasks: false,
        };
        for part in [&mut lead, &mut plan] {
            fit(part);
            prune(part, sources)?;
            one_way(part, &design.language);
            unsupported(part, sources, request)?;
        }
        if !matches!(&plan,Part::Plan{items,..} if (2..=24).contains(&items.len())) {
            return Err(why("Give two or more steps supported by the pages.".into()));
        }
        answer.put(Block { id: 4, part: lead })?;
        if !self.costs.is_empty() || self.limit != 0 {
            if !(1..=12).contains(&self.costs.len()) || !safe(&self.currency, 12) {
                return Err(why(
                    "Supply one currency code and one to twelve line items.".into(),
                ));
            }
            let mut rows = vec![];
            let mut total = vec![];
            let mut partial = false;
            let labels = self.labels;
            let partial_label = match design.language.split(['-', '_']).next() {
                Some("en") => "Partial total".into(),
                Some("de") => "Teilsumme".into(),
                Some("fr") => "Total partiel".into(),
                Some("es") => "Total parcial".into(),
                _ => labels.partial,
            };
            let calculated = |mut ops: Formula| {
                ops.push(Op::Unit(self.currency.clone()));
                Cell::Calculated(ops)
            };
            for cost in self.costs {
                let ops = if cost.formula.trim().is_empty() {
                    vec![]
                } else {
                    formula::parse(&cost.formula).map_err(why)?
                };
                require(ops.len() < MAX_OPS)?;
                let priced = ops
                    .iter()
                    .any(|op| matches!(op, Op::Money { .. } | Op::Value { .. }));
                let value = if !priced || missing(&ops, sources).is_some() {
                    partial = true;
                    Cell::Label(labels.unknown.clone())
                } else {
                    if self.limit != 0 && ops.contains(&Op::Control(self.limit)) {
                        return Err(why("The spending limit cannot set a price.".into()));
                    }
                    let add = !total.is_empty();
                    total.extend(ops.iter().cloned());
                    if add {
                        total.push(Op::Add);
                    }
                    calculated(ops)
                };
                rows.push(vec![Cell::Label(cost.label), value]);
            }
            if total.is_empty() {
                return Err(why("No cost matched a page. Copy an exact price with sN and leave only unavailable prices blank.".into()));
            }
            if total.len() + 3 > MAX_OPS {
                return Err(why("Simplify the line items so the total fits.".into()));
            }
            let line_items = rows.len();
            if partial
                && (!safe(&labels.unknown, 64)
                    || !safe(&partial_label, 64)
                    || partial_label == labels.total)
            {
                return Err(why(
                    "Use distinct labels for the partial total and missing prices.".into(),
                ));
            }
            rows.push(vec![
                Cell::Label(if partial { partial_label } else { labels.total }),
                calculated(total.clone()),
            ]);
            if self.limit != 0 {
                total.insert(0, Op::Control(self.limit));
                total.push(Op::Sub);
                rows.push(vec![
                    Cell::Label(labels.remaining.clone()),
                    calculated(total.clone()),
                ]);
                // Where the only rate for a quantity is missing, show
                // what can still be spent per unit without pricing it.
                if partial {
                    for block in answer.blocks() {
                        if let Part::Control {
                            label,
                            input: Input::Number { min: 1.., .. },
                            ..
                        } = &block.part
                            && !total.contains(&Op::Control(block.id))
                        {
                            let mut share = total.clone();
                            share.extend([Op::Control(block.id), Op::Div]);
                            let heading = format!("{} / {label}", labels.remaining);
                            if safe(&heading, 64) && share.len() < MAX_OPS {
                                rows.push(vec![Cell::Label(heading), calculated(share)]);
                            }
                        }
                    }
                }
            }
            let mut table = Part::Table {
                title: String::new(),
                columns: vec![labels.item, labels.cost],
                rows,
                pick: None,
                units: vec![],
            };
            fit(&mut table);
            unsupported(&table, sources, request)?;
            answer.check_results(&table, sources, request, line_items)?;
            answer.put(Block { id: 5, part: table })?;
        }
        answer.put(Block { id: 6, part: plan })?;
        if let Some(reason) = answer.missing_parts() {
            return Err(why(reason));
        }
        answer.tried(sources, request)?;
        Ok(answer)
    }
}
