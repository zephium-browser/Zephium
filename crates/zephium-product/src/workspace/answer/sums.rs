//! Admission checks for newly written results. Keep replay and local edits
//! independent of the original evidence checks and the writer's defaults.
use super::*;

mod scope;
mod units;

impl Answer {
    pub(crate) fn check_sums(&self, part: &Part, sources: &[Source], request: &str) -> Result<()> {
        self.check_results(part, sources, request, usize::MAX)
    }

    // Generated budget totals inherit their units and evidence from the
    // individual lines. Check influence again across the entire sum.
    pub(super) fn check_results(
        &self,
        part: &Part,
        sources: &[Source],
        request: &str,
        line_items: usize,
    ) -> Result<()> {
        let control = |id| {
            self.blocks
                .iter()
                .find_map(|b| match &b.part {
                    Part::Control {
                        value,
                        decimals,
                        unit,
                        label,
                        ..
                    } if b.id == id => Some((
                        i128::from(*value) * ONE / 10_i128.pow(u32::from(*decimals)),
                        unit.as_str(),
                        label.as_str(),
                    )),
                    _ => None,
                })
                .ok_or_else(|| why(format!("control {id} is not published")))
        };
        let check = |ops: &Formula, unit: &str, label: &str, derived: bool| {
            require((1..=MAX_OPS).contains(&ops.len()))?;
            let mut numbers = Vec::with_capacity(ops.len());
            let mut names = Vec::with_capacity(ops.len());
            let mut measures = Vec::with_capacity(ops.len());
            for op in ops {
                let (n, measure, name) = match op {
                    Op::Money { source, text } => {
                        if !derived {
                            scope::check(sources, *source, text, label, request)?;
                        }
                        let page = &sources
                            .get(usize::from(*source).wrapping_sub(1))
                            .ok_or(Error::Invalid)?
                            .text;
                        let measure = units::quoted(page, text);
                        (
                            formula::amount(text)
                                .ok_or_else(|| why(format!("copy one amount for {text}")))?,
                            measure,
                            format!("s{source}({text})"),
                        )
                    }
                    Op::Value { source, number } => {
                        if !derived {
                            scope::check(sources, *source, &number.to_string(), label, request)?;
                        }
                        (
                            i128::from(*number) * ONE,
                            "",
                            format!("s{source}({number})"),
                        )
                    }
                    Op::Control(id) => {
                        let (n, unit, name) = control(*id)?;
                        (n, unit, format!("c{id} ({name})"))
                    }
                    Op::Constant(n) => (i128::from(*n) * ONE, "", String::new()),
                    Op::Millionths(n) => (i128::from(*n), "", String::new()),
                    Op::Field(_) | Op::Least | Op::Most => return Err(Error::Invalid),
                    _ => (0, "", String::new()),
                };
                numbers.push(n);
                names.push(name);
                measures.push(measure);
            }
            influence(ops, &numbers, &names)?;
            if derived {
                Ok(())
            } else {
                units::check(ops, &measures, unit)
            }
        };
        let amount = |a: &Amount, label: &str| check(&a.value, &a.unit, label, false);
        match part {
            Part::Table { rows, units, .. } => {
                if let Some(design) = self.design.as_ref().filter(|d| d.ranked()) {
                    let usage = design.usage(request);
                    let mut found = false;
                    for i in 1..=design.controls.len() as u16 {
                        let (value, unit, label) = control(i)?;
                        found |= usage.as_ref().is_some_and(|(n, _)| *n == value);
                        if units::price_rate(unit) && !numbers(request).any(|n| n == value) {
                            let cited = rows.iter().flatten().any(|cell| {
                                let Cell::Observed(f) = cell else {
                                    return false;
                                };
                                let cents = f.text.to_lowercase().contains("cent")
                                    || f.text.contains("ct/");
                                formula::amount(&f.text)
                                    .is_some_and(|n| n == value || (cents && n == value * 100))
                            });
                            if !cited {
                                return Err(why(format!("Show the default for {label} as a cited observed price, with any date or eligibility in its row label.")));
                            }
                        }
                    }
                    if !found && let Some((_, label)) = usage {
                        return Err(why(format!(
                            "Use the requested {label} as an adjustable quantity."
                        )));
                    }
                }
                for (index, row) in rows.iter().enumerate() {
                    let label = match row.first() {
                        Some(Cell::Label(t)) => t.as_str(),
                        _ => "",
                    };
                    for (i, c) in row.iter().enumerate() {
                        match c {
                            Cell::Calculated(ops) => {
                                let unit = match ops.last() {
                                    Some(Op::Unit(u)) => u.as_str(),
                                    _ => units.get(i).map_or("", String::as_str),
                                };
                                check(ops, unit, label, index >= line_items)?;
                            }
                            Cell::Observed(f) => {
                                scope::check(sources, f.source, &f.text, label, request)?
                            }
                            _ => {}
                        }
                    }
                }
            }
            Part::Text {
                title,
                text,
                values,
                ..
            } => {
                for a in values {
                    amount(a, &format!("{title} {text}"))?;
                }
            }
            Part::Figures { items } => {
                for f in items {
                    if let Some(a) = &f.amount {
                        amount(a, &f.label)?;
                    }
                    if let Some(fact) = &f.fact {
                        scope::check(sources, fact.source, &fact.text, &f.label, request)?;
                    }
                }
            }
            Part::Chart { points, unit, .. } => {
                for p in points {
                    check(&p.value, unit, &p.label.text, false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn influence(ops: &Formula, values: &[i128], names: &[String]) -> Result<()> {
    let base = Context::calculate(ops, |i, _| Ok(values[i]))?;
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() || ops[..i].contains(&ops[i]) {
            continue;
        }
        // Change all occurrences of the same input together, including a
        // raw divisor copied from it (price * count / literal_price).
        let n = values[i];
        let moves = [1, -1, 7, -7].iter().any(|sign| {
            let delta = (n.abs() / 1000).max(100) * sign;
            Context::calculate(ops, |j, op| {
                let divisor = matches!(op, Op::Constant(_) | Op::Millionths(_))
                    && matches!(ops.get(j + 1), Some(Op::Div))
                    && values[j] == n
                    && n != ONE;
                let same = op == &ops[i]
                    || matches!((op,&ops[i]),
                    (Op::Money{source:a,..},Op::Money{source:b,..}) if a==b && values[j]==n
                      && units::same(&ops[i],op));
                Ok(values[j] + if same || divisor { delta } else { 0 })
            })
            .is_ok_and(|v| v != base)
        });
        if !moves {
            return Err(why(format!(
                "Moving {name} changes nothing. Remove its cancellation or correct the formula."
            )));
        }
    }
    Ok(())
}
