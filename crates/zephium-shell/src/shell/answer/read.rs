//! Turns a block of the product's answer, and what its formulas come to, into
//! what is drawn.

use zephium_host::cards::runs as core;

use super::*;

/// A block as it is drawn, with the values it has now.
pub fn shown(block: &core::Block, output: &core::Output) -> Option<Block> {
    use core::{Input, Output as O, Part as P};
    let part = match (&block.part, output) {
        (
            P::Text {
                title,
                text,
                sources,
                cases,
                values,
            },
            out,
        ) => {
            let (case, numbers) = match out {
                O::Lead { case, values } => (*case, values.as_slice()),
                _ => (0, &[][..]),
            };
            let (title, text) = case
                .checked_sub(1)
                .and_then(|i| cases.get(i))
                .map_or((title, text), |c| {
                    (if c.title.is_empty() { title } else { &c.title }, &c.text)
                });
            let fill = |words: &str| {
                let mut words = plain(words);
                for (i, (n, v)) in numbers.iter().zip(values).enumerate() {
                    words = words.replace(&format!("{{{}}}", i + 1), &amount(*n, &v.unit));
                }
                words
            };
            Part::Text {
                title: fill(title).into(),
                text: fill(text).into(),
                sources: sources.clone(),
                live: !cases.is_empty() || !values.is_empty(),
            }
        }
        (P::Figures { items }, O::Figures(values)) => Part::Figures {
            items: items
                .iter()
                .zip(values)
                .map(|(f, v)| {
                    let (shown, source) = match (&f.fact, &f.amount, v) {
                        (Some(fact), _, _) => (fact.text.clone(), Some(fact.source)),
                        (None, Some(a), Some(n)) => (amount(*n, &a.unit), None),
                        _ => (String::new(), None),
                    };
                    (f.label.clone().into(), shown.into(), source)
                })
                .collect(),
        },
        (
            P::Diagram {
                title,
                nodes,
                edges,
            },
            _,
        ) => Part::Diagram {
            title: title.clone().into(),
            nodes: nodes
                .iter()
                .map(|n| Node {
                    label: n.label.clone().into(),
                    note: n.note.clone().into(),
                    source: n.source,
                })
                .collect(),
            edges: edges
                .iter()
                .filter_map(|e| {
                    let at = |id: &str| nodes.iter().position(|n| n.id == id);
                    Some((at(&e.from)?, at(&e.to)?, e.label.clone().into()))
                })
                .collect(),
        },
        (P::Excerpt { quote }, _) => Part::Excerpt {
            source: quote.source,
            quote: quote.text.clone().into(),
        },
        (P::Image { source, alt }, _) => Part::Image {
            source: *source,
            alt: alt.clone().into(),
            picture: None,
        },
        (
            P::Plan {
                title,
                days,
                items,
                tasks,
            },
            _,
        ) => Part::Plan {
            title: title.clone().into(),
            days: *days,
            items: items
                .iter()
                .map(|f| (plain(&f.text).into(), f.source))
                .collect(),
            tasks: *tasks,
        },
        (P::Control { label, input, .. }, O::Control(value)) => Part::Control {
            label: label.clone().into(),
            value: *value,
            input: match input {
                Input::Choice(v) => InputKind::Choice(v.iter().cloned().map(Into::into).collect()),
                Input::Number { min, max } => InputKind::Number {
                    min: *min,
                    max: *max,
                },
                Input::Range { min, max, step } => InputKind::Range {
                    min: *min,
                    max: *max,
                    step: *step,
                },
            },
        },
        (
            P::Table {
                title,
                columns,
                rows,
                units,
                ..
            },
            O::Table(values, pick),
        ) => {
            let mut sources = Vec::new();
            for cell in rows.iter().flatten() {
                match cell {
                    core::Cell::Observed(f) => sources.push(f.source),
                    core::Cell::Calculated(ops) => {
                        sources.extend(ops.iter().filter_map(|op| match op {
                            core::Op::Value { source, .. } | core::Op::Money { source, .. } => {
                                Some(*source)
                            }
                            _ => None,
                        }))
                    }
                    core::Cell::Label(_) => {}
                }
            }
            sources.sort_unstable();
            sources.dedup();
            Part::Table {
                title: title.clone().into(),
                columns: columns.iter().cloned().map(Into::into).collect(),
                rows: values
                    .iter()
                    .zip(rows)
                    .map(|(row, cells)| {
                        row.iter()
                            .zip(cells)
                            .enumerate()
                            .map(|(i, (s, cell))| match cell {
                                core::Cell::Observed(f) => {
                                    Cell::Observed(s.clone().into(), f.source)
                                }
                                core::Cell::Calculated(ops) => Cell::Text(
                                    s.parse::<i64>()
                                        .map(|n| {
                                            amount(
                                                n,
                                                match ops.last() {
                                                    Some(core::Op::Unit(unit)) => unit,
                                                    _ => units.get(i).map_or("", String::as_str),
                                                },
                                            )
                                        })
                                        .unwrap_or_else(|_| s.clone())
                                        .into(),
                                ),
                                core::Cell::Label(_) => Cell::Label(s.clone().into()),
                            })
                            .collect()
                    })
                    .collect(),
                sources,
                pick: *pick,
            }
        }
        (
            P::Chart {
                points,
                unit,
                title,
            },
            O::Chart(values),
        ) => Part::Chart {
            title: title.clone().into(),
            unit: unit.clone().into(),
            points: points
                .iter()
                .zip(values)
                .map(|(p, v)| (p.label.text.clone().into(), p.label.source, *v))
                .collect(),
        },
        (P::Comparison { .. } | P::Shortlist { .. }, O::Comparison { rows, .. }) => {
            let (fields, sources): (Vec<SharedString>, Vec<_>) = match &block.part {
                P::Comparison { fields, options } => (
                    fields.iter().cloned().map(Into::into).collect(),
                    options.iter().map(|o| o.name.source).collect(),
                ),
                P::Shortlist { options, .. } => {
                    let mut fields = vec!["From the page".into()];
                    if options.first()?.price.is_some() {
                        fields.push("Price".into());
                    }
                    (fields, options.iter().map(|o| o.name.source).collect())
                }
                _ => return None,
            };
            Part::Comparison {
                fields,
                options: sources
                    .into_iter()
                    .filter_map(|src| {
                        let (rank, r) = rows
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.name.source == src)?;
                        Some(Candidate {
                            name: r.name.text.clone().into(),
                            source: r.name.source,
                            values: r.values.iter().map(|v| v.text.clone().into()).collect(),
                            rank,
                            eligible: r.eligible,
                        })
                    })
                    .collect(),
            }
        }
        _ => return None,
    };
    Some(Block { id: block.id, part })
}

/// How a page begins, after its own title, without the marks its words were
/// kept with.
pub fn begins(text: &str, title: &str) -> SharedString {
    let lines = text.lines().map(str::trim);
    let words: Vec<&str> = lines
        .filter(|l| !l.is_empty() && *l != title)
        .take(24)
        .collect();
    let mut tag = false;
    let mut plain = String::new();
    for c in words.join(" ").chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => plain.push(c),
            _ => {}
        }
    }
    let words = plain
        .chars()
        .filter(|c| !matches!(c, '\\' | '[' | ']' | '|' | '#' | '*'));
    words.take(420).collect::<String>().into()
}

/// Model text is shown as written words: emphasis marks and inline source
/// numbers are dropped, since the sources row carries the citations.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**").or_else(|| rest.strip_prefix("__")) {
            rest = after;
            continue;
        }
        if c == '['
            && let Some(end) = rest.find(']')
            && end > 1
            && rest[1..end]
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b',' || b == b' ')
        {
            rest = &rest[end + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".")
        .replace(" ,", ",")
        .replace(" ;", ";")
}
