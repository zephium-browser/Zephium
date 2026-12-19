//! A comparison of calculated options has one deciding row. The pick and
//! the lead consume the same exact values, including during local preview.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Choice {
    None,
    Recommend,
    Plan,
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

    pub(crate) fn controls_for(&mut self, request: &str) -> Result<()> {
        if self.choice == Choice::Recommend
            && self.controls.is_empty()
            && let Some(limit) = request
                .split_whitespace()
                .find(|w| w.contains(['€', '$', '£']) && formula::amount(w).is_some())
        {
            self.controls.push(limit.to_owned());
        }
        // A single, dimensioned quantity outside the option names is usage.
        // Repeated specifications belong to the options, not the person.
        if self.ranked()
            && let Some((_, quantity)) = self.usage(request)
            && self.controls.is_empty()
        {
            self.controls.push(quantity);
        }
        if self.controls.iter().any(|label| !safe(label, 100)) {
            return Err(why("Use short labels for quantities.".into()));
        }
        Ok(())
    }

    pub(super) fn usage(&self, request: &str) -> Option<(i128, String)> {
        let words = request.split_whitespace().collect::<Vec<_>>();
        let mut quantities = words.windows(2).filter_map(|pair| {
            let unit = pair[1].trim_end_matches(|c: char| !c.is_alphabetic());
            if !matches!(
                unit.to_ascii_lowercase().as_str(),
                "km" | "mi"
                    | "miles"
                    | "kwh"
                    | "litres"
                    | "liters"
                    | "gallons"
                    | "hours"
                    | "rides"
                    | "trips"
            ) {
                return None;
            }
            let n = formula::amount(pair[0])?;
            let label = format!("{} {unit}", pair[0]);
            (n > 0 && !self.options.iter().any(|o| o.contains(&label))).then_some((n, label))
        });
        let quantity = quantities.next()?;
        quantities.next().is_none().then_some(quantity)
    }

    pub(crate) fn ranked(&self) -> bool {
        matches!(self.choice, Choice::Least | Choice::Most)
    }
}

mod language;

impl Answer {
    pub(crate) fn has_verdict(&self) -> bool {
        self.design.as_ref().is_some_and(Design::ranked)
            && self
                .blocks
                .iter()
                .any(|b| matches!(b.part, Part::Table { pick: Some(_), .. }))
    }

    pub(crate) fn insufficient(&self) -> bool {
        self.design.as_ref().is_some_and(|d| d.ranked() || d.choice == Choice::None) && !self.has_verdict()
            && self.blocks.iter().any(|b| matches!(&b.part, Part::Text { text, .. } if text == language::unknown(self.language())))
    }

    pub(crate) fn abstain(&self, sources: Vec<Citation>) -> Result<Block> {
        require(
            self.design
                .as_ref()
                .is_some_and(|d| d.ranked() || d.choice == Choice::None)
                && self
                    .blocks
                    .iter()
                    .all(|b| matches!(b.part, Part::Control { .. })),
        )?;
        Ok(Block {
            id: 100,
            part: Part::Text {
                title: String::new(),
                text: language::unknown(self.language()).into(),
                sources,
                cases: vec![],
                values: vec![],
            },
        })
    }

    pub(crate) fn check_context(&self, block: &Block) -> Result<()> {
        if let Part::Text {
            title,
            text,
            cases,
            values,
            ..
        } = &block.part
        {
            let words = format!("{title} {text}").to_lowercase();
            let names = self.blocks.iter().find_map(|b| match &b.part {
                Part::Table { columns, .. } => columns.get(1..),
                _ => None,
            });
            let lead = self
                .blocks
                .iter()
                .find(|b| matches!(b.part, Part::Text { .. }));
            if !self.has_verdict()
                || lead.is_none_or(|b| b.id == block.id)
                || !cases.is_empty()
                || !values.is_empty()
                || words.contains(char::is_numeric)
                || words.contains(['{', '}', '$', '€', '£', '¥', '%'])
                || names.is_some_and(|options| {
                    options.iter().any(|name| {
                        let name = name.to_lowercase();
                        words.match_indices(&name).any(|(at, _)| {
                            !words[..at].ends_with(char::is_alphanumeric)
                                && !words[at + name.len()..].starts_with(char::is_alphanumeric)
                        })
                    })
                })
            {
                return Err(why("Use only qualitative context. Remove digits, currency symbols and every column name, even from the title. Refer to the method and assumptions instead.".into()));
            }
        }
        Ok(())
    }

    /// A ranked lead is published atomically with the table. Nothing from
    /// the writer can name a winner while the numbers are still missing.
    pub(crate) fn accepts(&self, block: &Block) -> Result<bool> {
        let Some(plan) = &self.design else {
            return Ok(true);
        };
        if plan.choice == Choice::Plan || self.insufficient() {
            return Err(why(
                "Use schedule for the complete plan, or stop after insufficient.".into(),
            ));
        }
        match &block.part {
            Part::Text { .. } if plan.ranked() => {
                return Err(why("The verdict is calculated. Omit text.".into()))
            }
            Part::Table { .. }
                if plan.ranked()
                    && self.has_verdict()
                    && !self
                        .blocks
                        .iter()
                        .any(|b| b.id == block.id && matches!(b.part, Part::Table { .. })) =>
            {
                return Err(why(
                    "replace the deciding table under its original id".into()
                ))
            }
            Part::Control { .. } => {
                if !(1..=plan.controls.len()).contains(&usize::from(block.id)) {
                    return Err(why(
                        "publish only the planned controls, ids starting at 1".into()
                    ));
                }
            }
            _ if plan.ranked() && !matches!(block.part, Part::Table { .. }) => {
                return Err(why(
                    "only the deciding table, controls and explanation belong here".into(),
                ))
            }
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
        if self.insufficient() {
            return None;
        }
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
        if d.choice == Choice::Plan {
            if !self
                .blocks
                .iter()
                .any(|b| matches!(b.part, Part::Plan { .. }))
                || !self
                    .blocks
                    .iter()
                    .any(|b| matches!(b.part, Part::Text { .. }))
            {
                missing.push("the schedule with costs and first decision".into());
            }
        } else if d.choice != Choice::None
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

    /// Shopping has a calculated column too. Publish the choice with its
    /// evidence before a writer can supply (or fail to supply) commentary.
    fn recommendation(&self, outputs: &BTreeMap<u16, Output>) -> Option<Part> {
        if self.design.as_ref()?.choice != Choice::Recommend {
            return None;
        }
        let (table, selected) = self.blocks.iter().find_map(|block| {
            let Part::Table { pick: Some(_), .. } = &block.part else {
                return None;
            };
            let Output::Table(_, selected) = outputs.get(&block.id)? else {
                return None;
            };
            Some((&block.part, *selected))
        })?;
        let Part::Table {
            title,
            columns,
            rows,
            ..
        } = table
        else {
            return None;
        };
        let mut sources = Vec::new();
        let mut details = Vec::new();
        for row in rows {
            for (i, cell) in row.iter().enumerate().skip(1) {
                let Cell::Observed(fact) = cell else { continue };
                if selected.is_some_and(|n| n != i) {
                    continue;
                }
                if !sources.contains(&fact.source) && sources.len() < 16 {
                    sources.push(fact.source);
                }
                if selected.is_some() && details.len() < 3 && !details.contains(&fact.text.as_str())
                {
                    details.push(fact.text.as_str());
                }
            }
        }
        if sources.is_empty() {
            return None;
        }
        let (title, text) = match selected {
            Some(i) => (columns.get(i)?.clone(), details.join(" · ")),
            None => (title.clone(), language::no_match(self.language()).into()),
        };
        Some(Part::Text {
            title,
            text,
            sources,
            cases: vec![],
            values: vec![],
        })
    }

    pub(crate) fn refresh(
        &mut self,
        sources: &[Source],
        request: &str,
    ) -> Result<BTreeMap<u16, Output>> {
        let mut lead = None;
        let mut outputs = self.evaluate(sources, request, &mut lead)?;
        if let Some(part) = lead.or_else(|| self.recommendation(&outputs)) {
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
        (
            ranked
                .iter()
                .take_while(|(_, n)| *n == best)
                .map(|(i, _)| columns[*i].as_str())
                .collect::<Vec<_>>()
                .join(" = "),
            language::tie(language, &cells[first]),
        )
    } else {
        let title = format!("{winner} · {}", cells[first]);
        let difference = show(gap)?;
        let other = &cells[second];
        let text = language::gap(language, most, &difference, runner, other);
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
