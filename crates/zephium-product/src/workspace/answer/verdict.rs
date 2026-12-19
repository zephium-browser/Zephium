//! A comparison of calculated options has one deciding row. The pick and
//! the lead consume the same exact values, including during local preview.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Choice {
    None,
    Recommend,
    Least,
    Most,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Design {
    pub choice: Choice,
    pub options: Vec<String>,
    pub controls: Vec<String>,
    pub language: String,
}

impl Design {
    pub(crate) fn valid(&self) -> bool {
        (self.options.is_empty() || (2..=11).contains(&self.options.len()))
            && self.options.iter().all(|o| safe(o, 64))
            && self.controls.len() <= 3
            && self.controls.iter().all(|c| safe(c, 100))
            && safe(&self.language, 16)
    }

    pub(crate) fn ranked(&self) -> bool {
        matches!(self.choice, Choice::Least | Choice::Most)
    }
}

const TEMPLATE: &str = "use exactly title \"{winner} · {amount}\" and text \"{runner} · {other} · Δ {difference}\". The table fills these. No cases, values or other text.";

impl Answer {
    /// A ranked lead is published atomically with the table. Nothing from
    /// the writer can name a winner while the numbers are still missing.
    pub(crate) fn accepts(&self, block: &Block) -> Result<bool> {
        let Some(plan) = &self.design else {
            return Ok(true);
        };
        match &block.part {
            Part::Text {
                title,
                text,
                cases,
                values,
                ..
            } if plan.ranked() => {
                if title != "{winner} · {amount}"
                    || text != "{runner} · {other} · Δ {difference}"
                    || !cases.is_empty()
                    || !values.is_empty()
                {
                    return Err(why(TEMPLATE.into()));
                }
                return Ok(false);
            }
            Part::Control { .. } if !(1..=plan.controls.len()).contains(&usize::from(block.id)) => {
                return Err(why(
                    "publish only the planned controls, ids starting at 1".into()
                ));
            }
            Part::Control { .. } => {}
            // A collision with an existing control is handled by place().
            _ if usize::from(block.id) <= plan.controls.len()
                && !self.blocks.iter().any(|b| b.id == block.id) =>
            {
                return Err(why("those ids are reserved for the planned controls".into()));
            }
            _ => {}
        }
        Ok(true)
    }

    pub(crate) fn missing_parts(&self) -> Option<String> {
        let d = self.design.as_ref()?;
        let idle = self.idle_controls();
        let mut missing = vec![];
        for (i, label) in d.controls.iter().enumerate() {
            let id = (i + 1) as u16;
            if idle.contains(&id)
                || !self
                    .blocks
                    .iter()
                    .any(|b| b.id == id && matches!(b.part, Part::Control { .. }))
            {
                missing.push(format!("control {id} ({label}) used as c{id} in a formula"));
            }
        }
        if d.choice != Choice::None
            && !self
                .blocks
                .iter()
                .any(|b| matches!(b.part, Part::Table { pick: Some(_), .. }))
        {
            missing.push(
                if d.ranked() {
                    "a table ending in a calculated result for each option in the same unit"
                } else {
                    "an options table with a pick formula following the controls"
                }
                .into(),
            );
        }
        (!missing.is_empty()).then(|| format!("publish {}", missing.join(" and ")))
    }

    pub(crate) fn refresh(
        &mut self,
        sources: &[Source],
        request: &str,
    ) -> Result<BTreeMap<u16, Output>> {
        let mut lead = None;
        let mut outputs = self.evaluate(sources, request, &mut lead)?;
        if let Some(part) = lead {
            let id = self
                .blocks
                .iter()
                .find(|b| matches!(b.part, Part::Text { .. }))
                .map(|b| b.id)
                .or_else(|| (100..=164).find(|id| !outputs.contains_key(id)))
                .ok_or(Error::Capacity)?;
            self.put(Block { id, part })?;
            outputs.insert(id, Output::Static);
            require(encoded(self)?.len() <= 64 * 1024)?;
        }
        Ok(outputs)
    }
}

pub(super) fn rank(
    columns: &[String],
    row: &[Cell],
    values: &[(usize, i128)],
    most: bool,
    language: &str,
    cells: &mut [String],
) -> Result<(Option<usize>, Part)> {
    let bad =
        || why("end with one calculated result in the same unit for each distinct option".into());
    if values.len() < 2 || values.len() + 1 != columns.len() || values[0].0 != 1 {
        return Err(bad());
    }
    let mut ranked = values.to_vec();
    ranked.sort_by(|(_, a), (_, b)| if most { b.cmp(a) } else { a.cmp(b) });
    let [(first, best), (second, next), ..] = ranked[..] else {
        return Err(bad());
    };
    let mut sources = Vec::new();
    let mut common = None;
    for &(i, _) in values {
        let name = columns[i].trim();
        if name.is_empty()
            || columns[1..i]
                .iter()
                .any(|c| c.trim().eq_ignore_ascii_case(name))
        {
            return Err(bad());
        }
        let Cell::Calculated(ops) = &row[i] else {
            return Err(bad());
        };
        let unit = match ops.last() {
            Some(Op::Unit(u)) => u.trim(),
            _ => "",
        };
        if common.replace(unit).is_some_and(|u| u != unit) {
            return Err(bad());
        }
        for op in ops {
            if let Op::Money { source, .. } | Op::Value { source, .. } = op
                && !sources.contains(source)
                && sources.len() < 16
            {
                sources.push(*source);
            }
        }
    }
    let unit = common.ok_or_else(bad)?;
    let gap = best
        .checked_sub(next)
        .and_then(i128::checked_abs)
        .ok_or(Error::Invalid)?;
    if sources.is_empty() {
        return Err(why(
            "cite a measured number with sN in the deciding row".into()
        ));
    }
    let show = |n| formula::precise(n, unit, language, gap < ONE / 100).ok_or(Error::Invalid);
    for &(i, n) in values {
        cells[i] = show(n)?;
    }
    let winner = &columns[first];
    let runner = &columns[second];
    let (title, text) = if best == next {
        (format!("{winner} = {runner}"), cells[first].clone())
    } else {
        let title = format!("{winner} · {}", cells[first]);
        let difference = show(gap)?;
        let other = &cells[second];
        let text = match language {
            "en" => {
                let relation = if most { "more" } else { "less" };
                format!("{difference} {relation} than {runner} ({other}).")
            }
            _ => format!("{runner} · {other} · Δ {difference}"),
        };
        (title, text)
    };
    require(safe(&title, 160) && safe(&text, 4096))?;
    Ok((
        (best != next).then_some(first),
        Part::Text {
            title,
            text,
            sources,
            cases: vec![],
            values: vec![],
        },
    ))
}
