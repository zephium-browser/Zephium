use super::*;
use crate::workspace::comparison::{as_written, contains_value};

/// Adjacent slots for the same suggested activity form a single interval.
/// Never merge supplied appointments or hide an invalid time.
pub(super) fn join_intervals(events: &mut Vec<answer::Appointment>) {
    events.dedup_by(|next, prev| {
        if prev.source != 0
            || next.source != 0
            || prev.title != next.title
            || prev.end != next.start
        {
            return false;
        }
        let time = |s: &str| s.parse::<jiff::civil::Time>().ok();
        if let (Some(a), Some(b), Some(c)) = (time(&prev.start), time(&prev.end), time(&next.end))
            && a < b
            && b < c
        {
            prev.end = std::mem::take(&mut next.end);
            return true;
        }
        false
    });
}

fn listing(sources: &[Source], item: &Value, stay: bool) -> Option<Part> {
    let source = Citation::try_from(item["source"].as_u64()?).ok()?;
    let s = sources.get(usize::from(source).checked_sub(1)?)?;
    s.page.as_ref()?;
    let words = item["words"].as_str().filter(|w| safe(w, 512))?;
    let mut name = as_written(&s.text, words)?;
    // Shops sometimes prefix a complete listing with its brand again.
    if let Some((brand, rest)) = name.split_once(' ')
        && brand.chars().all(char::is_alphabetic)
        && rest.split_whitespace().next() == Some(brand)
    {
        name = rest.to_owned();
    }
    if name.len() > 160 {
        let (prefix, _) = name[..name.floor_char_boundary(161)].rsplit_once(' ')?;
        name.truncate(prefix.len());
    }
    let price = answer::listing_price(&s.text, &name, item["price"].as_str());
    if stay {
        Some(Part::Stay {
            name,
            price,
            source,
            place: String::new(),
            rating: None,
        })
    } else {
        Some(Part::Product {
            name,
            price,
            source,
            detail: String::new(),
        })
    }
}

fn quote<'a>(value: &Value, sources: &'a [Source]) -> Option<(&'a str, Op)> {
    let source = Citation::try_from(value["source"].as_u64()?).ok()?;
    let s = sources.get(usize::from(source).checked_sub(1)?)?;
    s.page.as_ref()?;
    let text = value["amount"].as_str().filter(|v| safe(v, 64))?;
    let text = as_written(&s.text, text)
        .or_else(|| as_written(&s.text, &text.replace('/', " per ")))
        .or_else(|| {
            // A space before a unit can be optional (100 km or 100km).
            let compact: String = text.split_whitespace().collect();
            let start = compact.chars().next()?;
            s.text.match_indices(start).find_map(|(i, _)| {
                let mut chars = s.text[i..]
                    .char_indices()
                    .filter(|(_, c)| !c.is_whitespace());
                let mut end = 0;
                for c in compact.chars() {
                    let (offset, next) = chars.next()?;
                    if c != next || offset >= 64 {
                        return None;
                    }
                    end = i + offset + next.len_utf8();
                }
                as_written(&s.text, &s.text[i..end])
            })
        })?;
    Some((&s.text, Op::Money { source, text }))
}

pub(super) fn budget(
    v: &Value,
    sources: &[Source],
    mut doc: Answer,
    question: &str,
) -> Option<(Answer, u16)> {
    let free = |a: &Answer| (1..=99).find(|n| !a.blocks().iter().any(|b| b.id == *n));
    let table = free(&doc)?;
    let mut next = table;
    use crate::workspace::{formula, money};
    let unit = v["currency"].as_str()?;
    let symbol = match unit {
        "USD" => "$",
        "GBP" => "£",
        "EUR" => "€",
        _ => return None,
    };
    let items = v["rows"]
        .as_array()
        .filter(|a| (1..=10).contains(&a.len()))?;
    let mut total = vec![];
    let mut rows = vec![];
    for item in items {
        let label = item["label"].as_str().filter(|s| safe(s, 100))?;
        let count = item["count"].as_i64().filter(|n| (1..=1000).contains(n))?;
        let price = item["amount"].as_str().filter(|s| safe(s, 64))?;
        let (raw, sign, value) = money::prices(price).next()?;
        if sign != symbol || price != raw || value <= 0 {
            return None;
        }
        let estimate = item["source"].as_u64()? == 0;
        let mut line = if estimate {
            next = (next + 1..=99).find(|n| !doc.blocks().iter().any(|b| b.id == *n))?;
            if value % (formula::ONE / 100) != 0 {
                return None;
            }
            let ticks = i64::try_from(value / (formula::ONE / 100)).ok()?;
            doc.put(Block {
                id: next,
                part: Part::Control {
                    label: format!("≈ {label}"),
                    unit: unit.into(),
                    decimals: 2,
                    value: ticks,
                    input: Input::Number {
                        min: 0,
                        max: ticks.checked_mul(10)?,
                    },
                },
            })
            .ok()?;
            vec![Op::Control(next)]
        } else {
            vec![quote(item, sources)?.1]
        };
        if count > 1 {
            line.extend([Op::Constant(count), Op::Mul]);
        }
        total.extend(line.iter().cloned());
        if !rows.is_empty() {
            total.push(Op::Add);
        }
        line.push(Op::Unit(unit.into()));
        let mut name = label.to_owned();
        if count > 1 && estimate {
            name.push_str(&format!(" × {count}"));
        } else if count > 1 {
            name.push_str(&format!(
                " · {count} × {}",
                formula::precise(value, unit, "en", false)?
            ));
        }
        if estimate {
            name.insert_str(0, "≈ ");
        }
        rows.push(vec![Cell::Label(name), Cell::Calculated(line)]);
    }
    total.push(Op::Unit(unit.into()));
    rows.push(vec![
        Cell::Label(v["total"].as_str().filter(|s| safe(s, 80))?.into()),
        Cell::Calculated(total),
    ]);
    let part = Part::Table {
        title: v["title"]
            .as_str()
            .filter(|s| safe(s, 80))
            .unwrap_or("Budget")
            .into(),
        columns: vec![String::new(), unit.into()],
        rows,
        pick: None,
        units: vec![],
    };
    answer::unsupported(&part, sources, question).ok()?;
    doc.check_sums(&part, sources, question).ok()?;
    doc.put(Block { id: table, part }).ok()?;
    Some((doc, table))
}

fn measure(value: &Value, sources: &[Source], question: &str) -> Option<Point> {
    let (page, op) = quote(value, sources)?;
    let Op::Money { source, .. } = op else {
        return None;
    };
    let label = value["label"].as_str().filter(|v| safe(v, 64))?;
    // A longer description may include a make or a measure which
    // isn't in the name. Keep the longest shared, whole-word name.
    let text = as_written(page, label)
        .or_else(|| answer::milestone(page, label))
        .or_else(|| contains_value(page, label).then(|| label.to_owned()))
        .or_else(|| {
            let words = label.split_whitespace().collect::<Vec<_>>();
            (1..=words.len())
                .rev()
                .flat_map(|n| words.windows(n))
                .map(|w| w.join(" "))
                .find_map(|s| {
                    (s.len() >= 3
                        && s.chars().any(char::is_alphabetic)
                        && contains_value(question, &s))
                    .then(|| as_written(page, &s))?
                })
        })?;
    Some(Point {
        label: Fact { source, text },
        value: vec![op],
    })
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    fn free_id(&self) -> Option<u16> {
        (1..=99).find(|n| !self.answer().blocks().iter().any(|b| b.id == *n))
    }
    async fn part(&mut self, part: Part, replace: Option<u16>) -> Result<Option<u16>> {
        let Some(id) = replace.or_else(|| self.free_id()) else {
            return Ok(None);
        };
        if self.answer().blocks().iter().any(|b| b.part == part) {
            return Ok(None);
        }
        take_why();
        match self.publish(Block { id, part }).await {
            Ok(()) => Ok(self
                .answer()
                .blocks()
                .iter()
                .any(|b| b.id == id)
                .then_some(id)),
            Err(Error::Invalid | Error::Capacity) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) async fn listings(&mut self, items: &Value, stay: bool) -> Result<Vec<Value>> {
        let mut shown = vec![];
        for item in items.as_array().into_iter().flatten().take(6) {
            let Some(part) = listing(&self.state.sources, item, stay) else {
                continue;
            };
            let (name, price, source) = match &part {
                Part::Product {
                    name,
                    price,
                    source,
                    ..
                }
                | Part::Stay {
                    name,
                    price,
                    source,
                    ..
                } => (name, price, source),
                _ => continue,
            };
            let mut receipt = json!({"name":name,"price":price,"source":source});
            // An offer may fill in a price on a previously shown model.
            // Replace the entire listing, including its source, atomically.
            let prior = self.answer().blocks().iter().find_map(|b| {
                let (old, from, amount) = match &b.part {
                    Part::Product {
                        name,
                        source,
                        price,
                        ..
                    } if !stay => (name, source, price),
                    Part::Stay {
                        name,
                        source,
                        price,
                        ..
                    } if stay => (name, source, price),
                    _ => return None,
                };
                let same =
                    source == from && (contains_value(name, old) || contains_value(old, name));
                let same_model = !stay
                    && name.eq_ignore_ascii_case(old)
                    && (amount.is_none() || price.is_none());
                (same || same_model).then_some((
                    b.id,
                    amount.is_none() && price.is_some() && name.eq_ignore_ascii_case(old),
                ))
            });
            let replace = match prior {
                Some((_, false)) => continue,
                Some((id, true)) => Some(id),
                None => None,
            };
            if let Some(id) = self.part(part, replace).await? {
                receipt["shown"] = json!(id);
                shown.push(receipt);
            }
        }
        Ok(shown)
    }

    pub(super) async fn observations(&mut self, v: &Value, early: bool) -> Result<()> {
        if !v["costs"].is_object() && !v["chart"].is_object() && (early || v["choosing"] == true) {
            self.listings(&v["products"], false).await?;
        }
        self.listings(&v["stays"], true).await?;
        if v["budget"].is_object()
            && !self
                .answer()
                .blocks()
                .iter()
                .any(|b| matches!(b.part, Part::Table { .. }))
            && let Some((mut doc, id)) = budget(
                &v["budget"],
                &self.state.sources,
                self.answer().clone(),
                &self.state.request.words,
            )
            && let Ok(outputs) = doc.refresh(&self.state.sources, &self.state.request.words)
        {
            self.show_answer(doc, outputs, id).await?;
            if let Some(missing) = v["budget"]["missing"].as_str().filter(|s| safe(s, 512)) {
                self.speak(missing).await?;
            }
        }
        if !v["costs"].is_object()
            && let Some(unit) = v["chart"]["unit"].as_str()
            && let Some(points) = v["chart"]["points"].as_array().and_then(|array| {
                if !(2..=16).contains(&array.len()) {
                    return None;
                }
                // A guessed baseline must not suppress two measured readings.
                let supported: Vec<_> = array
                    .iter()
                    .filter_map(|p| measure(p, &self.state.sources, &self.state.request.words))
                    .collect();
                (supported.len() >= 2).then_some(supported)
            })
        {
            // The checked version can recover a milestone the draft missed.
            let prior = self.answer().blocks().iter().find_map(|b| match &b.part {
                Part::Chart { points, .. } => Some((b.id, points.len())),
                _ => None,
            });
            if prior.is_some_and(|(_, n)| early || n > points.len()) {
                return Ok(());
            }
            self.part(
                Part::Chart {
                    title: v["chart"]["title"]
                        .as_str()
                        .filter(|t| safe(t, 80))
                        .map(|t| speech::inline(t, &self.state.sources))
                        .unwrap_or_default(),
                    unit: speech::inline(unit, &self.state.sources),
                    points,
                },
                prior.map(|(id, _)| id),
            )
            .await?;
        }
        Ok(())
    }

    pub(super) async fn checked(&mut self, v: &Value) -> Result<bool> {
        let Some(decision) = v["decision"].as_str().filter(|s| safe(s, 2048)) else {
            return Ok(false);
        };
        let detail = v["detail"].as_str().filter(|s| safe(s, 8192)).unwrap_or("");
        if ![decision, detail].iter().any(|text| {
            let plain = speech::inline(text, &self.state.sources);
            !speech::citations(&plain, &self.state.sources, &self.state.request.words)
                .1
                .is_empty()
        }) {
            return Ok(false);
        }
        self.speak(decision).await?;
        self.observations(v, false).await?;
        if let Some(days) = v["days"].as_array() {
            let items = days
                .iter()
                .take(14)
                .filter_map(|day| {
                    let raw = day["text"].as_str().filter(|v| safe(v, 512))?;
                    let (mut text, ids) = speech::citations(
                        &speech::inline(raw, &self.state.sources),
                        &self.state.sources,
                        &self.state.request.words,
                    );
                    // A suggested day can cite more than one place. Keep
                    // each verified reference and bind the first to the row.
                    let source = match ids.first() {
                        Some(&id) => id,
                        None => Citation::try_from(day["source"].as_u64()?).ok()?,
                    };
                    if source != 0 && ids.is_empty() {
                        let page = self.source(source).ok()?;
                        page.page.as_ref()?;
                        if answer::unsourced_amount(&text, [page], &self.state.request.words)
                            .is_some()
                        {
                            return None;
                        }
                        text.push_str(&format!(" [{source}]"));
                    }
                    safe(&text, 544).then_some(Fact { source, text })
                })
                .collect::<Vec<_>>();
            if !items.is_empty() {
                let Some(id) = self.free_id() else {
                    return Ok(true);
                };
                let mut answer = self.answer().clone();
                // Suggested stops can be original prose just like spoken
                // bullets. Never turn a suggested time into a booking.
                answer.put(Block {
                    id,
                    part: Part::Plan {
                        title: String::new(),
                        days: false,
                        tasks: false,
                        items,
                    },
                })?;
                let outputs = answer.render(&self.state.sources, &self.state.request.words)?;
                self.show_answer(answer, outputs, id).await?;
            }
        }
        if v["costs"].is_object() {
            self.costs(&v["costs"]).await?;
        }
        self.speak(detail).await?;
        Ok(true)
    }
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    async fn costs(&mut self, v: &Value) -> Result<()> {
        let (Some(q), Some(unit), Some(basis), Some(usage), Some(options)) = (
            v["quantity"].as_i64(),
            v["unit"].as_str(),
            v["basis"].as_i64(),
            v["usage_unit"].as_str(),
            v["options"].as_array(),
        ) else {
            return Ok(());
        };
        if !(1..=1_000_000_000).contains(&q)
            || !matches!(basis, 1 | 10 | 100 | 1000)
            || !safe(unit, 24)
            || !safe(usage, 24)
            || !(2..=6).contains(&options.len())
            || !answer::numbers(&self.state.words())
                .any(|n| n == i128::from(q) * crate::workspace::formula::ONE)
        {
            return Ok(());
        }
        let Some(points) = options
            .iter()
            .map(|p| measure(p, &self.state.sources, &self.state.request.words))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(());
        };
        let distance = unit.split_once('/').map_or(unit, |(u, _)| u).trim();
        let denominator = if basis == 1 {
            distance.to_lowercase()
        } else {
            format!("{basis}{distance}").to_lowercase()
        };
        if points.iter().any(|point| {
            let [Op::Money { text, .. }] = point.value.as_slice() else {
                return true;
            };
            let rate = text.to_lowercase().replace(" per ", "/").replace(' ', "");
            !rate.ends_with(&format!("{usage}/{denominator}").to_lowercase())
        }) {
            return Ok(());
        }
        let Some(id) = self.free_id() else {
            return Ok(());
        };
        let control = Block {
            id,
            part: Part::Control {
                label: unit.into(),
                unit: unit.into(),
                decimals: 0,
                value: q,
                input: Input::Number {
                    min: 1,
                    max: q * 10,
                },
            },
        };
        let tariff = quote(&v["tariff"], &self.state.sources).and_then(|(_, op)| {
            let Op::Money { text, .. } = &op else {
                return None;
            };
            if !text
                .to_lowercase()
                .replace(" per ", "/")
                .replace(' ', "")
                .ends_with(&format!("/{usage}").to_lowercase())
            {
                return None;
            }
            let currency = v["currency"].as_str().filter(|s| safe(s, 12))?;
            let label = v["tariff"]["label"].as_str().filter(|s| safe(s, 100))?;
            Some((op, currency, label))
        });
        let mut next = self.answer().clone();
        if next.put(control.clone()).is_err() {
            return Ok(());
        }
        let Some(table_id) = (1..=99).find(|n| !next.blocks().iter().any(|b| b.id == *n)) else {
            return Ok(());
        };
        // Check the whole pair before exposing an editable input. If
        // the tariff is unusable, usage alone is still a useful result.
        for with_price in [true, false] {
            let price = tariff.as_ref().filter(|_| with_price);
            if with_price && price.is_none() {
                continue;
            }
            let mut columns = vec![String::new(), usage.to_string()];
            if let Some((_, currency, _)) = price {
                columns.push(currency.to_string())
            }
            let mut quantities: Vec<(String, Formula)> = points
                .iter()
                .map(|point| {
                    let mut ops = point.value.clone();
                    ops.extend([Op::Control(id), Op::Mul, Op::Constant(basis), Op::Div]);
                    (point.label.text.clone(), ops)
                })
                .collect();
            if let [(a, x), (b, y)] = quantities.as_slice() {
                let mut diff = y.clone();
                diff.extend(x.clone());
                diff.push(Op::Sub);
                quantities.push((format!("{b} − {a}"), diff));
            }
            let rows = quantities
                .into_iter()
                .map(|(mut label, ops)| {
                    let mut usage_ops = ops.clone();
                    usage_ops.push(Op::Unit(usage.to_string()));
                    let mut cells = vec![Cell::Calculated(usage_ops)];
                    if let Some((op, currency, conditions)) = price {
                        let period = conditions
                            .split(|c: char| !c.is_ascii_digit())
                            .find(|s| s.len() == 4);
                        if let Some(year) = period {
                            label.push_str(&format!(" · {year}"));
                        }
                        let mut total = ops;
                        total.extend([op.clone(), Op::Mul, Op::Unit(currency.to_string())]);
                        cells.push(Cell::Calculated(total));
                    }
                    cells.insert(0, Cell::Label(label));
                    cells
                })
                .collect();
            let table = Block {
                id: table_id,
                part: Part::Table {
                    title: match price {
                        Some((Op::Money { source, text }, _, label)) => {
                            let rate = format!("{text} [{source}]");
                            let mut caption = label.trim();
                            while caption.len() + rate.len() + 4 > 80 {
                                caption = caption
                                    .rsplit_once([',', ';'])
                                    .map_or("", |(prefix, _)| prefix.trim());
                                if caption.is_empty() {
                                    break;
                                }
                            }
                            if caption.is_empty() {
                                rate
                            } else {
                                format!("{caption} · {rate}")
                            }
                        }
                        _ => String::new(),
                    },
                    columns,
                    rows,
                    pick: None,
                    units: vec![],
                },
            };
            let question = self.state.words();
            let sources = &self.state.sources;
            let mut document = next.clone();
            if answer::unsupported(&table.part, sources, &question).is_err()
                || next.check_sums(&table.part, sources, &question).is_err()
                || document.put(table).is_err()
            {
                continue;
            }
            let Ok(outputs) = document.refresh(sources, &self.state.request.words) else {
                continue;
            };
            self.publish(control).await?;
            self.show_answer(document, outputs, table_id).await?;
            break;
        }
        Ok(())
    }
}
