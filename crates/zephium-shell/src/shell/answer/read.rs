//! Turns a block of the product's answer, and what its formulas come to, into
//! what is drawn.

use zephium_host::cards::runs::{self as core, regional};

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
                regional(&whole(&words))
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
                    // The number has its name under it already.
                    let shown = match shown.rsplit_once(": ") {
                        Some((_, n)) if n.contains(|c: char| c.is_ascii_digit()) => n.to_owned(),
                        _ => shown,
                    };
                    (f.label.clone().into(), regional(&shown).into(), source)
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
                .map(|f| (regional(&plain(&f.text)).into(), f.source))
                .collect(),
            tasks: *tasks,
        },
        (P::Control { label, input, .. }, O::Control(value, format)) => Part::Control {
            label: label.clone().into(),
            value: *value,
            input: match input {
                Input::Choice(v) => InputKind::Choice(v.iter().cloned().map(Into::into).collect()),
                Input::Number { min, max } => InputKind::Range {
                    step: 1,
                    format: format.clone(),
                    min: *min,
                    max: *max,
                },
                Input::Range { min, max, step } => InputKind::Range {
                    format: format.clone(),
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
            let adds = |cell: &core::Cell| matches!(cell, core::Cell::Calculated(ops) if ops.contains(&core::Op::Add));
            let subtotal = rows.len() > 1 && rows.last().is_some_and(|row| row.iter().any(adds));
            if !subtotal && let Some(few) = few(rows, values, units) {
                return Some(Block {
                    id: block.id,
                    part: few,
                });
            }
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
                                    Cell::Observed(regional(s).into(), f.source)
                                }
                                core::Cell::Calculated(ops) => Cell::Text(
                                    regional(
                                        &s.parse::<i64>()
                                            .map(|n| {
                                                amount(
                                                    n,
                                                    match ops.last() {
                                                        Some(core::Op::Unit(unit)) => unit,
                                                        _ => {
                                                            units.get(i).map_or("", String::as_str)
                                                        }
                                                    },
                                                )
                                            })
                                            .unwrap_or_else(|_| s.clone()),
                                    )
                                    .into(),
                                ),
                                core::Cell::Label(_) => Cell::Label(regional(s).into()),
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
            O::Chart(_) | O::PreciseChart(_),
        ) => {
            let values: Vec<f64> = match output {
                O::Chart(values) => values.iter().map(|v| *v as f64).collect(),
                O::PreciseChart(values) => values.iter().map(|v| *v as f64 / 1e6).collect(),
                _ => Vec::new(),
            };
            Part::Chart {
                title: title.clone().into(),
                unit: unit.clone().into(),
                points: points
                    .iter()
                    .zip(values)
                    .map(|(p, v)| (regional(&p.label.text).into(), p.label.source, v))
                    .collect(),
            }
        }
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
                            values: r.values.iter().map(|v| regional(&v.text).into()).collect(),
                            rank,
                            eligible: r.eligible,
                        })
                    })
                    .collect(),
            }
        }
        (P::Written { section }, _) => Part::Written(section.clone()),
        (part, output) => super::world::shown(part, output)?,
    };
    Some(Block { id: block.id, part })
}

/// A few amounts with a name each are read as numbers, not as a table.
fn few(rows: &[Vec<core::Cell>], values: &[Vec<String>], units: &[String]) -> Option<Part> {
    const FEW: usize = 3;
    const SHORT: usize = 12;
    if rows.is_empty() || rows.len() > FEW {
        return None;
    }
    let item = |(cells, said): (&Vec<core::Cell>, &Vec<String>)| {
        let ([core::Cell::Label(_), cell], [name, value]) = (&cells[..], &said[..]) else {
            return None;
        };
        let (value, source) = match cell {
            core::Cell::Observed(f) => (value.clone(), Some(f.source).filter(|n| *n > 0)),
            core::Cell::Calculated(ops) => {
                let unit = match ops.last() {
                    Some(core::Op::Unit(unit)) => unit,
                    _ => units.get(1).map_or("", String::as_str),
                };
                let n = value.parse::<f64>().ok();
                (n.map_or_else(|| value.clone(), |n| quantity(n, unit)), None)
            }
            core::Cell::Label(_) => (value.clone(), None),
        };
        let counts = value.chars().any(|c| c.is_ascii_digit());
        (counts && value.chars().count() <= SHORT)
            .then(|| (name.clone().into(), regional(&value).into(), source))
    };
    let items = rows
        .iter()
        .zip(values)
        .map(item)
        .collect::<Option<Vec<_>>>()?;
    Some(Part::Figures { items })
}

/// These words without a sentence that still waits for a value: "{2}" is
/// never shown to anyone.
fn whole(words: &str) -> String {
    let waits = |words: &str| {
        words.match_indices('{').any(|(at, _)| {
            let inside = words[at + 1..].split('}').next().unwrap_or_default();
            !inside.is_empty()
                && words[at + 1 + inside.len()..].starts_with('}')
                && inside.bytes().all(|b| b.is_ascii_digit())
        })
    };
    if !waits(words) {
        return words.to_owned();
    }
    let sentences = words.split_inclusive(['.', '!', '?', '\n']);
    // "1.5" ends no sentence: what follows one begins with a space.
    let mut all: Vec<String> = Vec::new();
    for piece in sentences {
        match all.last_mut() {
            Some(last) if !piece.starts_with([' ', '\n']) && !last.ends_with('\n') => {
                last.push_str(piece)
            }
            _ => all.push(piece.to_owned()),
        }
    }
    all.retain(|sentence| !waits(sentence));
    all.concat().trim().to_owned()
}

#[test]
fn a_value_that_never_came_is_never_shown() {
    assert_eq!(
        whole("Take the X5. It adds {1} for {2} more. It weighs 1.5 kg."),
        "Take the X5. It weighs 1.5 kg."
    );
    assert_eq!(whole("It adds {1}"), "");
    assert_eq!(
        whole("Write {name} and {} as they are"),
        "Write {name} and {} as they are"
    );
}

/// These words, or as many whole ones as `most` letters hold. It never ends
/// on a little word that only leads to the next.
pub fn short(words: &str, most: usize) -> String {
    let words = words.trim();
    if words.chars().count() <= most {
        return words.to_owned();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut long = 0;
    for word in words.split_whitespace() {
        long += word.chars().count() + usize::from(!kept.is_empty());
        if long > most {
            break;
        }
        kept.push(word);
    }
    while kept.len() > 2 && kept.last().is_some_and(|w| w.chars().count() < 4) {
        kept.pop();
    }
    let cut = match kept.is_empty() {
        true => words.chars().take(most).collect(),
        false => kept.join(" "),
    };
    format!(
        "{}…",
        cut.trim_end_matches([',', ':', ';', '.', '-', '–', '—', ' '])
    )
}

#[test]
fn a_name_is_cut_between_words() {
    assert_eq!(
        short("Headphones for flights", 30),
        "Headphones for flights"
    );
    let asked = "A weekend in Lisbon in March for two, flying from Berlin";
    assert_eq!(short(asked, 30), "A weekend in Lisbon in March…");
    assert_eq!(
        short("Which of these is cheaper to run", 28),
        "Which of these is cheaper…"
    );
}

/// Model text is shown as written words: emphasis marks and inline source
/// numbers are dropped, since the sources row carries the citations.
pub(super) fn plain(text: &str) -> String {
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
