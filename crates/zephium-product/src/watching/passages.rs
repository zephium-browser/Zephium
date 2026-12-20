use super::*;

// A marked passage may move. If its text changed too, require its neighbours
// to still identify the same place before using the replacement.
fn marked(old: &[String], new: &[String], quote: &str) -> Result<usize, Problem> {
    let mut found = new.iter().enumerate().filter(|(_, s)| s.contains(quote));
    if let Some((i, _)) = found.next() {
        return if found.next().is_none() {
            Ok(i)
        } else {
            Err(Problem::Changed)
        };
    }
    let Some(i) = old.iter().position(|v| v.contains(quote)) else {
        return Err(Problem::Changed);
    };
    if old.len() != new.len()
        || (i > 0 && old[i - 1] != new[i - 1])
        || old.get(i + 1) != new.get(i + 1)
    {
        return Err(Problem::Changed);
    }
    Ok(i)
}

impl Watching {
    pub(super) fn excerpt(&mut self, lines: Vec<String>) -> Result<Reading, Problem> {
        if lines.is_empty()
            || lines.len() > 128
            || lines.iter().any(|v| !safe(v, 1024))
            || lines.iter().map(String::len).sum::<usize>() > 32768
        {
            return Err(Problem::Unsafe);
        }
        let plan = self.plan.as_mut().ok_or(Problem::Changed)?;
        let quote = &plan.options.at.quote;
        let rule = Rule::parse(&plan.options.words).ok_or(Problem::Changed)?;
        let old = &plan.lines;
        let at = if !quote.is_empty() {
            Some(marked(old, &lines, plan.mark.as_deref().unwrap_or(quote))?)
        } else {
            None
        };
        let selected = at.map_or(lines.as_slice(), |i| &lines[i..=i]);
        let mut observed = Observation::Present;
        let value = match rule {
            Rule::Change => {
                let i = at.unwrap_or_else(|| {
                    old.iter()
                        .zip(&lines)
                        .position(|(a, b)| a != b)
                        .unwrap_or_else(|| old.len().min(lines.len() - 1))
                });
                if old == &lines {
                    return self
                        .last_value()
                        .map(|s| Reading::Place(observed, s.value.clone()))
                        .ok_or(Problem::Changed);
                }
                if let Some(previous) = self.history.last_mut()
                    && let Some(value) = old.get(i)
                {
                    previous.value = value.clone();
                }
                lines[i].clone()
            }
            Rule::Price(ref currency, _) => {
                let symbol = match currency.as_str() {
                    "USD" => "$",
                    "EUR" => "€",
                    "GBP" => "£",
                    _ => return Err(Problem::Currency),
                };
                let mut prices = selected
                    .iter()
                    .flat_map(|line| crate::workspace::prices(line));
                let (raw, sign, n) = prices.next().ok_or(Problem::Changed)?;
                if sign != symbol {
                    return Err(Problem::Currency);
                }
                if prices.any(|(_, s, v)| v != n || s != sign) {
                    return Err(Problem::Changed);
                }
                let whole = (n / zephium_search::formula::ONE)
                    .try_into()
                    .map_err(|_| Problem::Changed)?;
                observed = Observation::Number(whole);
                raw.to_owned()
            }
            Rule::Merged | Rule::Release(_) | Rule::Equals(_) => {
                let mut matches = selected
                    .iter()
                    .flat_map(|line| {
                        if matches!(rule, Rule::Release(_)) {
                            line.split_ascii_whitespace().collect::<Vec<_>>()
                        } else {
                            vec![line.as_str()]
                        }
                    })
                    .filter(|v| match rule {
                        Rule::Merged => matches!(*v, "Merged" | "Open" | "Closed" | "Draft"),
                        Rule::Release(_) => {
                            v.contains('.')
                                && v.trim_start_matches('v')
                                    .split('.')
                                    .all(|n| n.parse::<u32>().is_ok())
                        }
                        _ => at.is_some() || rule.matches(v),
                    });
                let Some(value) = matches.next() else {
                    if matches!(rule, Rule::Equals(_)) && at.is_none() {
                        return Ok(Reading::Place(observed, "Not present".to_owned()));
                    }
                    return Err(Problem::Changed);
                };
                if matches.any(|v| v != value) {
                    return Err(Problem::Changed);
                }
                value.to_owned()
            }
        };
        plan.mark = at.map(|i| lines[i].clone());
        if at.is_some() || matches!(rule, Rule::Change) {
            plan.lines = lines;
        }
        Ok(Reading::Place(observed, value))
    }
}
