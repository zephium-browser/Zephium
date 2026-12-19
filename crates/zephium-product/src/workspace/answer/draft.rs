//! Compile one proposed answer. Only checked parts enter the durable document.
mod picks;
use super::*;
pub(in crate::workspace) use picks::shopping;
use serde_json::{json, Value};

fn words(v: &Value) -> &str {
    v.as_str().unwrap_or("").trim()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn id(v: &Value) -> Option<u16> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .or_else(|| words(v).trim_start_matches(['s', 'S', 'c']).parse().ok())
}

struct Draft<'a> {
    sources: &'a [Source],
    request: &'a str,
    cites: Vec<Citation>,
    answer: Answer,
    verified: Vec<u16>,
    fixed: BTreeMap<u16, Op>,
    issues: Vec<String>,
}

fn digits(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .map(|w| w.trim_matches(['.', ',']))
        .filter(|w| !w.is_empty())
}

impl<'a> Draft<'a> {
    fn page(&self, n: Citation) -> Option<&'a str> {
        let s = self.sources.get(usize::from(n).checked_sub(1)?)?;
        (s.page.is_some() && !matches!(s.kind, CardKind::Image(_))).then_some(&s.text)
    }

    fn cite(&mut self, n: Citation) {
        if self.cites.len() < 16 && !self.cites.contains(&n) && self.page(n).is_some() {
            self.cites.push(n)
        }
    }

    fn prose(&self, text: &str, limit: usize, ids: &[Citation]) -> bool {
        if !safe(text, limit)
            || text.contains(['{', '}'])
            || text.contains("://")
            || text.contains("www.")
        {
            return false;
        }
        digits(text).enumerate().all(|(i, d)| {
            let Some(n) = formula::amount(d) else {
                return false;
            };
            i < 64
                && std::iter::once(self.request)
                    .chain(ids.iter().filter_map(|n| self.page(*n)))
                    .any(|page| digits(page).any(|s| s == d || formula::amount(s) == Some(n)))
        })
    }

    fn label(&self, v: &Value, default: &str) -> String {
        let text = words(v);
        if !self.prose(text, 512, &self.cites) {
            return default.into();
        }
        if text.len() <= 64 {
            return text.into();
        }
        let head = &text[..text.floor_char_boundary(61)];
        format!(
            "{}…",
            head.rsplit_once(' ').map_or(head, |(phrase, _)| phrase)
        )
    }

    fn text(&self, title: String, text: String) -> Part {
        Part::Text {
            title,
            text,
            sources: self.cites.clone(),
            cases: vec![],
            values: vec![],
        }
    }

    fn put(&mut self, id: u16, part: Part) -> bool {
        let mut next = self.answer.clone();
        if next.put(Block { id, part }).is_ok() && next.render(self.sources, self.request).is_ok() {
            self.answer = next;
            return true;
        }
        false
    }

    fn control(&mut self, n: u16, c: &Value) -> Option<()> {
        let value = c["value"].as_f64()?;
        let decimals = c["decimals"].as_u64().unwrap_or_else(|| {
            value
                .to_string()
                .split_once('.')
                .map_or(0, |(_, s)| s.len() as u64)
        });
        if decimals > 6 || !(0.0..=1e9).contains(&value) {
            return None;
        }
        let min = c["min"]
            .as_f64()
            .unwrap_or(if value >= 1. && decimals == 0 { 1. } else { 0. });
        let max = c["max"].as_f64().unwrap_or((value * 4.).ceil().max(10.));
        if min == value && value == max {
            // A locked price is evidence, not a dial. Keep the citation
            // directly in each calculation that used it.
            let ops = self.checked(words(&c["evidence"]), "")?;
            if let [op @ Op::Money { .. }] = ops.as_slice()
                && self.context().eval(&ops, None).ok()? == (value * ONE as f64).round() as i128
            {
                self.fixed.insert(n, op.clone());
                return Some(());
            }
            return None;
        }
        if min < 0. || min >= max || max > 1e9 {
            return None;
        }
        let unit = words(&c["unit"]);
        if unit.contains("://") || unit.contains(char::is_numeric) {
            return None;
        }
        let evidence = words(&c["evidence"]);
        let provided = digits(self.request)
            .any(|s| formula::amount(s) == Some((value * ONE as f64).round() as i128));
        if !provided
            && !evidence.is_empty()
            && (sums::units::price_rate(unit)
                || evidence
                    .split_once('(')
                    .is_some_and(|(_, quote)| digits(quote).next().is_some()))
        {
            let ops = self.checked(evidence, "")?;
            let default = self.context().eval(&ops, None).ok()?;
            let expected = (value * ONE as f64).round() as i128;
            if default != expected
                && !(default == expected * 100 && evidence.to_lowercase().contains("cent"))
            {
                return None;
            }
            self.verified.push(n);
        } else if !provided && sums::units::price_rate(unit) {
            let quote = value.to_string();
            let source = self
                .cites
                .iter()
                .copied()
                .find(|n| self.page(*n).is_some_and(|s| nearest(s, &quote).is_some()))?;
            self.cite(source);
            self.verified.push(n);
        }
        let mut part = json!({"kind":"control","label":self.label(&c["label"],""),"unit":unit,
            "value":value,"decimals":decimals,"input":{"number":{"min":min,"max":max}}});
        if !model::scale_control(&mut part, true) {
            return None;
        }
        self.put(n, serde_json::from_value(part).ok()?)
            .then_some(())
    }

    fn context(&self) -> Context<'_> {
        let controls = self
            .answer
            .blocks
            .iter()
            .filter_map(|b| match &b.part {
                Part::Control {
                    input,
                    value,
                    decimals,
                    ..
                } => Some((b.id, (input, *value, *decimals))),
                _ => None,
            })
            .collect();
        Context {
            controls,
            sources: self.sources,
            left: 8192,
        }
    }

    fn checked(&mut self, expr: &str, unit: &str) -> Option<Formula> {
        if !safe(expr, 1024)
            || !maybe(unit, 24)
            || unit.contains("://")
            || unit.contains(char::is_numeric)
        {
            return None;
        }
        let mut ops = formula::parse(expr).ok()?;
        if ops.iter().any(|op| {
            !matches!(
                op,
                Op::Constant(_)
                    | Op::Millionths(_)
                    | Op::Money { .. }
                    | Op::Control(_)
                    | Op::Add
                    | Op::Sub
                    | Op::Mul
                    | Op::Div
            )
        }) {
            return None;
        }
        if ops.len() >= MAX_OPS || typed_number(&ops, self.request).is_some() {
            return None;
        }
        let mut evidence = false;
        for op in &mut ops {
            if let Op::Control(id) = op
                && let Some(fixed) = self.fixed.get(id)
            {
                *op = fixed.clone();
            }
            if let Op::Money { source, text } = op {
                *text = nearest(self.page(*source)?, text)?;
                self.cite(*source);
                evidence = true;
            }
        }
        if !evidence
            && !ops
                .iter()
                .any(|op| matches!(op,Op::Control(n) if self.verified.contains(n)))
        {
            return None;
        }
        self.answer
            .check_formula(&ops, unit, self.sources, None)
            .ok()?;
        self.context().eval(&ops, None).ok()?;
        if !unit.is_empty() {
            ops.push(Op::Unit(unit.into()));
        }
        Some(ops)
    }

    fn cell(&mut self, item: &Value, unit: &str, limit: u16) -> Cell {
        let expr = words(&item["formula"]);
        if let Some(ops) = self
            .checked(expr, unit)
            .filter(|ops| !ops.contains(&Op::Control(limit)))
        {
            return Cell::Calculated(ops);
        }
        if !expr.is_empty() {
            self.issues.push(format!("Check the source, arithmetic and units of {expr}. Copy a single number with its unit exactly."));
        }
        Cell::Label("—".into())
    }

    // Two different options on two different lines cannot be one bill.
    // Match calculated prices too, since formulas and labels can differ.
    fn includes_alternatives(&self, costs: &[Vec<Cell>], unit: &str) -> bool {
        let Some(Part::Table { columns, rows, .. }) = self
            .answer
            .blocks
            .iter()
            .find(|b| b.id == 7)
            .map(|b| &b.part)
        else {
            return false;
        };
        let Some(options) = rows.first() else {
            return false;
        };
        let mut ctx = self.context();
        let mut price = |cell: &Cell| {
            let Cell::Calculated(ops) = cell else {
                return None;
            };
            if let Some(Op::Unit(u)) = ops.last()
                && u != unit
                && !sums::units::same_currency(u, unit)
            {
                return None;
            }
            ctx.eval(ops, None).ok()
        };
        let prices: Vec<_> = costs.iter().map(|row| price(&row[1])).collect();
        let mut billed = HashSet::new();
        let mut choices = HashSet::new();
        for (name, option) in columns.iter().zip(options).skip(1) {
            let amount = price(option);
            for (i, row) in costs.iter().enumerate() {
                let named = matches!(&row[0], Cell::Label(label) if !name.is_empty() && contains_value(label, name));
                if named || (amount.is_some() && amount == prices[i]) {
                    billed.insert(i);
                    choices.insert(name);
                }
            }
        }
        billed.len() > 1 && choices.len() > 1
    }

    fn expenses(&mut self, v: &Value) {
        let costs = list(&v["costs"]);
        if costs.is_empty() {
            return;
        }
        let unit = words(&v["currency"]);
        // The model sometimes writes the amount or the quantity index.
        // Match the actual currency and budget before subtracting.
        let requested = amounts(self.request);
        let mut limit = self
            .answer
            .blocks
            .iter()
            .find_map(|b| match &b.part {
                Part::Control {
                    unit: u,
                    value,
                    decimals,
                    ..
                } if !self.verified.contains(&b.id)
                    && (sums::units::same_currency(u, unit) || u.is_empty())
                    && (requested.iter().any(|(_, n)| {
                        *n == i128::from(*value) * ONE / 10_i128.pow((*decimals).into())
                    }) || (requested.is_empty() && id(&v["limit"]) == Some(b.id))) =>
                {
                    Some(b.id)
                }
                _ => None,
            })
            .unwrap_or(0);
        if limit == 0
            && let [(_, amount)] = requested.as_slice()
            && *amount > 0
        {
            let name = match self.answer.language() {
                "es" => "Presupuesto",
                _ => "Budget",
            };
            if self
                .control(
                    4,
                    &json!({"label":name,"value":*amount as f64/ONE as f64,"unit":unit}),
                )
                .is_some()
            {
                limit = 4
            }
        }
        // Keep the budget within reach of its initial setting, including
        // a budget inferred from the question. Other rates keep their bounds.
        if let Some(Block {
            part:
                Part::Control {
                    input: Input::Number { min, max },
                    value,
                    ..
                },
            ..
        }) = self.answer.blocks.iter_mut().find(|b| b.id == limit)
            && *value > 1
        {
            *min = (*min).max(*value / 2);
            *max = (*max).min(*value * 2);
        }
        let labels = &v["labels"];
        let label = |k: &str, d: &str| self.label(&labels[k], d);
        let [item, cost, subtotal, left] = match self.answer.language().split('-').next() {
            Some("es") => ["Concepto", "Coste", "Total parcial", "Restante"],
            Some("fr") => ["Poste", "Coût", "Total partiel", "Reste"],
            Some("de") => ["Posten", "Kosten", "Teilsumme", "Übrig"],
            _ => ["Item", "Cost", "Partial total", "Remaining"],
        };
        let columns = vec![label("item", item), label("cost", cost)];
        let unknown = label("unknown", "—");
        let partial = label("partial", subtotal);
        let total = label("total", "Total");
        let remaining = label("remaining", left);
        let mut rows = vec![];
        let mut sum = vec![];
        let mut missing = costs.len() > 12;
        for item in costs.iter().take(12) {
            let mut cell = self.cell(item, unit, limit);
            if let Cell::Calculated(ops) = &cell
                && sum.len() + ops.len() + 4 < MAX_OPS
            {
                let add = !sum.is_empty();
                sum.extend(ops.iter().filter(|o| !matches!(o, Op::Unit(_))).cloned());
                if add {
                    sum.push(Op::Add)
                }
            } else {
                missing = true;
                cell = Cell::Label(unknown.clone());
            }
            rows.push(vec![Cell::Label(self.label(&item["label"], "—")), cell]);
        }
        if rows.len() > 1 && self.includes_alternatives(&rows, unit) {
            return;
        }
        // A translated label for "Total" is not evidence of a shared bill.
        let total_requested = limit != 0 || !list(&v["steps"]).is_empty();
        if costs.len() > 1 && !total_requested {
            self.issues.push(
                "Use ranking for alternatives. Give costs only for a shared budget or plan.".into(),
            );
        }
        if !sum.is_empty() && total_requested {
            let calculated = |mut ops: Formula| {
                ops.push(Op::Unit(unit.into()));
                Cell::Calculated(ops)
            };
            rows.push(vec![
                Cell::Label(if missing { partial } else { total }),
                calculated(sum.clone()),
            ]);
            if self.context().controls.contains_key(&limit) {
                sum.insert(0, Op::Control(limit));
                sum.push(Op::Sub);
                rows.push(vec![Cell::Label(remaining), calculated(sum)]);
            }
        }
        if !self.put(
            5,
            Part::Table {
                title: String::new(),
                columns,
                rows,
                pick: None,
                units: vec![],
            },
        ) {
            self.issues.push("Check budget lines.".into())
        }
    }

    fn ranking(&mut self, v: &Value) -> bool {
        let unit = words(&v["unit"]);
        let mut columns = vec![String::new()];
        let mut row = vec![Cell::Label(self.label(&v["metric"], "—"))];
        let options = list(&v["options"]);
        for item in options.iter().take(11) {
            let cell = self.cell(item, unit, 0);
            columns.push(self.label(&item["name"], ""));
            row.push(cell)
        }
        let winner = words(&v["winner"]);
        let most = match words(&v["direction"]).to_ascii_lowercase().as_str() {
            "less" | "least" | "lower" | "min" => Some(false),
            "more" | "most" | "higher" | "max" => Some(true),
            _ => None,
        };
        let mut table = Part::Table {
            title: String::new(),
            columns: columns.clone(),
            rows: vec![row],
            pick: None,
            units: vec![],
        };
        if let Some(most) = most
            && (2..=11).contains(&options.len())
        {
            let mut ranked = self.answer.clone();
            if let Some(d) = &mut ranked.design {
                d.choice = if most { Choice::Most } else { Choice::Least };
                d.options = columns[1..].to_vec();
                ranked.basis = Some((String::new(), self.cites.clone()));
            }
            if let Part::Table { pick, .. } = &mut table {
                *pick = Some(vec![if most { Op::Most } else { Op::Least }]);
            }
            if ranked
                .put(Block {
                    id: 7,
                    part: table.clone(),
                })
                .is_ok()
                && let Ok(outputs) = ranked.refresh(self.sources, self.request)
                && let Some(Output::Table(rows, pick)) = outputs.get(&7)
            {
                let Some(i) = *pick else {
                    // The calculation settles a tie even when the writer
                    // picked a side. Keep its live table and calculated lead.
                    self.answer = ranked;
                    return winner.eq_ignore_ascii_case("tie");
                };
                let actual = &columns[i];
                let normalize = |s: &str| {
                    s.to_lowercase()
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|w| !w.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                };
                let proposed = normalize(winner);
                let named = |name: &str| {
                    !proposed.is_empty()
                        && normalize(name)
                            .windows(proposed.len())
                            .any(|words| words == proposed)
                };
                if winner.to_lowercase() == actual.to_lowercase()
                    || (named(actual) && columns.iter().filter(|s| named(s)).count() == 1)
                {
                    self.answer = ranked;
                    return true;
                }
                self.issues.push(format!("Your winner was {winner}. The calculation gives {actual} from {columns:?} {rows:?}. Check direction, inputs and winner."));
            } else {
                self.issues
                    .push("Give one supported formula per distinct option.".into());
            }
            if let Part::Table { pick, .. } = &mut table {
                *pick = None
            }
        } else {
            self.issues
                .push("Give the metric, direction, winner and all comparable options.".into())
        }
        self.put(7, table);
        false
    }

    // A plain table has no formulas or direction. Only declare equality
    // when the same measure is given for each option on a cited page.
    fn plain_tie(&self, rows: &[Vec<Cell>]) -> Option<Part> {
        let [_, Cell::Label(amount)] = rows.first()?.as_slice() else {
            return None;
        };
        let mut names = Vec::new();
        for row in rows {
            let [Cell::Label(name), Cell::Label(value)] = row.as_slice() else {
                return None;
            };
            if value != amount || names.contains(&name.as_str()) {
                return None;
            }
            names.push(name.as_str());
        }
        let pages = self.cites.iter().filter_map(|n| self.page(*n));
        for &name in &names {
            let separate = |line: &str| {
                line.contains(name)
                    && line.contains(amount)
                    && !names
                        .iter()
                        .any(|&other| other != name && line.contains(other))
                    && contains_value(line, name)
                    && contains_value(line, amount)
            };
            if !pages.clone().flat_map(str::lines).any(separate) {
                return None;
            }
        }
        let title = names.join(" = ");
        safe(&title, 160).then(|| {
            self.text(
                title,
                verdict::language::tie(self.answer.language(), amount),
            )
        })
    }

    fn parts(&mut self, v: &Value) {
        if self.picks(v) {
            return;
        }
        for (i, c) in list(&v["controls"]).iter().take(3).enumerate() {
            if self.control(i as u16 + 1, c).is_none() {
                self.issues
                    .push(format!("Check control c{} and its default.", i + 1));
            }
        }
        let ranking = v["ranking"].is_object();
        let agreed = !ranking || self.ranking(&v["ranking"]);
        // A comparison can accompany a plan, but the alternatives
        // themselves must never become line items of the same bill.
        let plan = !list(&v["steps"]).is_empty() || !amounts(self.request).is_empty();
        if !ranking || plan {
            self.expenses(v);
        }
        if !agreed || self.cites.is_empty() {
            return;
        }
        let prose = words(&v["lead"]);
        let supported = prose
            .split_inclusive(". ")
            .filter(|s| self.prose(s, 4096, &self.cites))
            .collect::<String>();
        let lead = supported.trim();
        if lead != prose {
            self.issues
                .push("Omit unsupported figures and links in the lead.".into())
        }
        if self.prose(lead, 4096, &self.cites) {
            if !ranking {
                self.put(100, self.text(self.label(&v["title"], ""), lead.into()));
            } else if lead.len() <= 2048 && self.answer.qualitative(lead) {
                let mut next = self.answer.clone();
                next.basis = Some((lead.into(), self.cites.clone()));
                if next.refresh(self.sources, self.request).is_ok() {
                    self.answer = next;
                }
            }
        } else {
            self.issues
                .push("Give a cited lead without unsupported figures or links.".into())
        }
        let details = words(&v["details"]);
        if self.prose(details, 4096, &self.cites) && (!ranking || self.answer.qualitative(details))
        {
            self.put(102, self.text(String::new(), details.into()));
        }
        let mut items = vec![];
        for step in list(&v["steps"]).iter().take(24) {
            if let Some(f) = fact(step, self.cites.first().copied())
                && self.page(f.source).is_some()
                && self.prose(&f.text, 2048, &[f.source])
            {
                items.push(f)
            } else {
                self.issues
                    .push("Check step sources and omit unsupported numbers.".into())
            }
        }
        if !items.is_empty() {
            self.put(
                6,
                Part::Plan {
                    title: self.label(&v["heading"], ""),
                    items,
                    days: v["days"] == true,
                    tasks: false,
                },
            );
        }
        if !ranking && v["table"].is_object() {
            let t = &v["table"];
            let columns: Vec<_> = list(&t["columns"])
                .iter()
                .take(12)
                .map(|c| self.label(c, ""))
                .collect();
            let rows: Vec<Vec<Cell>> = list(&t["rows"])
                .iter()
                .take(32)
                .filter(|r| list(r).len() == columns.len())
                .map(|r| {
                    list(r)
                        .iter()
                        .map(|c| Cell::Label(self.label(c, "—")))
                        .collect()
                })
                .collect();
            // A plain table can smuggle an unchecked verdict into the lead.
            // Keep the figures but ask for the missing calculation.
            let context = [
                self.request,
                words(&v["title"]),
                words(&t["title"]),
                lead,
                details,
            ]
            .join("\n")
            .to_lowercase();
            let names_option = |row: &Vec<Cell>| matches!(&row[0], Cell::Label(name) if !name.is_empty() && context.contains(&name.to_lowercase()));
            let comparison = columns.len() == 2
                && rows.len() >= 2
                && rows.iter().all(
                    |row| matches!(&row[1], Cell::Label(value) if formula::amount(value).is_some()),
                )
                && rows.iter().any(names_option);
            let tie = if comparison {
                self.plain_tie(&rows)
            } else {
                None
            };
            if self.put(
                8,
                Part::Table {
                    title: if comparison {
                        String::new()
                    } else {
                        self.label(&t["title"], "")
                    },
                    columns,
                    rows,
                    pick: None,
                    units: vec![],
                },
            ) && comparison
            {
                self.answer
                    .blocks
                    .retain(|b| !matches!(b.part, Part::Text { .. }));
                if !tie.is_some_and(|part| self.put(100, part)) {
                    self.issues.push("Compare the figures with ranking, including ties. If incomparable explain why and omit the numeric table.".into());
                }
            }
        }
        for (i, extra) in list(&v["extras"]).iter().take(4).enumerate() {
            let Ok(part) = serde_json::from_value::<Part>(extra.clone()) else {
                continue;
            };
            let valid = match &part {
                Part::Excerpt { quote } => self.page(quote.source).is_some(),
                Part::Figures { items } => items.iter().all(|f| {
                    self.prose(&f.label, 64, &self.cites)
                        && f.fact
                            .as_ref()
                            .is_some_and(|fact| self.page(fact.source).is_some())
                }),
                Part::Diagram {
                    title,
                    nodes,
                    edges,
                } => {
                    self.prose(title, 80, &self.cites)
                        && nodes.iter().all(|n| {
                            n.source.is_some_and(|id| {
                                self.page(id).is_some()
                                    && self.prose(&format!("{} {}", n.label, n.note), 145, &[id])
                            })
                        })
                        && edges
                            .iter()
                            .all(|e| e.label.is_empty() || self.prose(&e.label, 32, &self.cites))
                }
                Part::Chart {
                    points,
                    title,
                    unit,
                } => {
                    self.prose(title, 80, &self.cites)
                        && points.iter().all(|p| {
                            self.page(p.label.source).is_some()
                                && typed_number(&p.value, self.request).is_none()
                                && self
                                    .answer
                                    .check_formula(&p.value, unit, self.sources, None)
                                    .is_ok()
                        })
                }
                _ => false,
            };
            if valid {
                self.put(10 + i as u16, part);
            }
        }
    }
}

pub(in crate::workspace) fn check(
    v: &Value,
    sources: &[Source],
    request: &str,
    pages: &[Citation],
) -> (Answer, Vec<String>) {
    let language = words(&v["language"]);
    let language = if safe(language, 16) { language } else { "en" };
    let mut draft = Draft {
        sources,
        request,
        cites: vec![],
        issues: vec![],
        verified: vec![],
        fixed: BTreeMap::new(),
        answer: Answer {
            design: Some(Design {
                language: language.into(),
                choice: Choice::None,
                options: vec![],
                controls: vec![],
            }),
            ..Default::default()
        },
    };
    for n in list(&v["sources"])
        .iter()
        .chain([&v["sources"]])
        .filter_map(id)
    {
        draft.cite(n)
    }
    if draft.cites.is_empty() {
        draft.issues.push("Name the numbered pages used.".into());
        if let [page] = pages {
            draft.cite(*page);
        }
    }
    draft.parts(v);
    if draft.cites.is_empty() {
        draft.cites.extend(pages.iter().copied().take(16));
    }
    draft.answer.drop_idle_controls();
    // A control may occur in a formula yet cancel out, or never change
    // a displayed value at the available precision.
    let controls = draft.context().controls.keys().copied().collect::<Vec<_>>();
    for id in controls {
        let ctx = draft.context();
        let (input, value, places) = ctx.controls[&id];
        let now = draft.answer.render(sources, request).unwrap_or_default();
        let mut moves = false;
        for setting in Answer::settings(input) {
            let mut next = draft.answer.clone();
            if next.set(id, setting).is_err() {
                break;
            }
            let Ok(changed) = next.refresh(sources, request) else {
                moves = false;
                break;
            };
            moves |= changed
                .iter()
                .any(|(i, o)| *i != id && now.get(i) != Some(o));
        }
        if !moves
            && let Ok(fixed) = i64::try_from(i128::from(value) * ONE / 10_i128.pow(places.into()))
        {
            let mut next = draft.answer.clone();
            for block in &mut next.blocks {
                if let Part::Table { rows, .. } = &mut block.part {
                    for cell in rows.iter_mut().flatten() {
                        if let Cell::Calculated(ops) = cell {
                            for op in ops {
                                if *op == Op::Control(id) {
                                    *op = Op::Millionths(fixed);
                                }
                            }
                        }
                    }
                }
            }
            next.drop_idle_controls();
            if next.render(sources, request).is_ok() {
                draft.answer = next;
            }
        }
    }
    if !draft.answer.blocks.iter().any(|b| b.id == 100)
        && let Some(details) = draft.answer.blocks.iter_mut().find(|b| b.id == 102)
    {
        details.id = 100;
    }
    if draft.answer.blocks.is_empty() {
        let text = verdict::language::unknown(language);
        draft.put(100, draft.text(String::new(), text.into()));
    }
    draft
        .answer
        .blocks
        .sort_by_key(|b| if b.id == 100 { 0 } else { b.id });
    (draft.answer, draft.issues)
}

// Match numeric tokens, never substrings of longer prices or dates. Keep the
// page's own spelling, preferring context from the supplied quotation.
fn nearest(page: &str, quote: &str) -> Option<String> {
    let n = formula::amount(quote)?;
    if contains_value(page, quote) {
        return Some(quote.into());
    }
    let terms = quote
        .split(|c: char| !c.is_alphabetic())
        .filter(|s| s.len() > 1)
        .map(str::to_lowercase)
        .take(12)
        .collect::<Vec<_>>();
    let mut best = None;
    let mut score = 0;
    for raw in digits(page) {
        if formula::amount(raw) != Some(n) {
            continue;
        }
        let at = raw.as_ptr() as usize - page.as_ptr() as usize;
        let left = &page[page.floor_char_boundary(at.saturating_sub(80))..at];
        let right =
            &page[at + raw.len()..page.ceil_char_boundary((at + raw.len() + 80).min(page.len()))];
        let window = format!("{left}{raw}{right}").to_lowercase();
        let hits = terms.iter().filter(|w| window.contains(w.as_str())).count();
        if best.is_none() || hits > score {
            let before = left
                .rsplit(['|', '\n', ';', ':'])
                .next()
                .unwrap_or("")
                .trim_start();
            let after = right
                .split(['|', '\n', ';', ':'])
                .next()
                .unwrap_or("")
                .trim_end();
            let from = at - before.len();
            let to = at + raw.len() + after.len();
            let candidate = &page[from..to];
            let literal = if hits > 0
                && formula::amount(candidate) == Some(n)
                && contains_value(page, candidate)
            {
                candidate
            } else if let Some(sign) = left.chars().next_back().filter(|s| "€£$¥".contains(*s))
            {
                &page[at - sign.len_utf8()..at + raw.len()]
            } else {
                raw
            };
            best = Some(literal);
            score = hits;
        }
    }
    best.map(str::to_owned)
}
