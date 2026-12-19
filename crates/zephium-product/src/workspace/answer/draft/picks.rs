//! A recommendation is a choice between products, never a bill.
use super::*;
use crate::workspace::money::prices;

struct Item<'a> {
    name: String,
    reason: &'a str,
    source: Citation,
    price: Option<(&'a str, Citation)>,
    over: bool,
    support: usize,
}

// A standalone amount separated from its heading by prose needs
// corroboration. The same amount must be in the table for that brand.
fn corroborated(page: &str, name: &str, price: &str) -> bool {
    let Some((brand, _)) = name.split_once(' ') else {
        return false;
    };
    page.lines().any(|line| {
        let mut cells = line.split(" | ");
        cells.any(|c| {
            c.split_once(' ')
                .is_some_and(|(make, _)| make == brand && digits(c).eq(digits(name)))
        }) && cells.any(|c| c == price)
    })
}

fn price_column(prefix: &str, gap: &str) -> bool {
    if !gap.starts_with(" | ") || !gap.ends_with("| ") || gap.contains('\n') {
        return false;
    }
    let mut lines = prefix.rsplit('\n');
    let column = lines.next().unwrap_or_default().matches('|').count() + gap.matches('|').count();
    lines.take_while(|line| line.contains('|')).any(|line| {
        line.split('|')
            .nth(column)
            .is_some_and(|c| c.trim().eq_ignore_ascii_case("price"))
    })
}

// A category limit, an adjacent model or a saving can be closer to a
// model name than its own price. Require a listing, not just proximity.
fn offer<'a>(
    page: &'a str,
    name: &str,
    quote: &str,
    picks: &[Value],
) -> Option<(&'a str, &'static str, i128)> {
    let wanted = prices(quote).next();
    for (at, _) in page.match_indices(name).take(32) {
        let start = at + name.len();
        if page[..at].ends_with(char::is_alphanumeric)
            || page[start..].starts_with(char::is_alphanumeric)
        {
            continue;
        }
        let near = &page[start..page.floor_char_boundary((start + 512).min(page.len()))];
        let Some((raw, sign, n)) = prices(near).next() else {
            continue;
        };
        let from = raw.as_ptr() as usize - near.as_ptr() as usize;
        let end = from + raw.len();
        let (before, tail) = (&near[..from], &near[end..]);
        let gap = before.trim_matches(|c: char| c.is_whitespace() || ":–—-()".contains(c));
        let row = page[..at].rsplit('\n').next().unwrap_or_default();
        let table = price_column(&page[..at], before);
        let section = row.is_empty()
            && !gap.is_empty()
            && before.starts_with('\n')
            && before.ends_with('\n')
            && (tail.is_empty() || tail.starts_with('\n'))
            && before.lines().count() <= 5
            && before
                .lines()
                .skip(1)
                .all(|s| s.eq_ignore_ascii_case("price") || (s.len() >= 40 && !s.contains('|')))
            && (before.ends_with("\nPrice\n") || corroborated(page, name, raw));
        let card = row.contains('[')
            && before.contains("out of 5 stars")
            && before.ends_with('\n')
            && before.lines().all(|l| l.ends_with('\\'));
        let ceiling = tail.starts_with(" or less")
            && before.starts_with("\nThis ")
            && before.lines().count() == 2
            && before.ends_with("for ");
        let direct = matches!(
            gap.to_ascii_lowercase().as_str(),
            "" | "price"
                | "costs"
                | "for"
                | "on sale for"
                | "now"
                | "at"
                | "around"
                | "about"
                | "from"
                | "roughly"
                | "for around"
                | "for about"
        );
        if !(direct || table || section || card || ceiling)
            || before.contains(['[', ';'])
            || picks
                .iter()
                .take(8)
                .map(|p| words(&p["name"]))
                .any(|other| {
                    !other.is_empty() && !other.eq_ignore_ascii_case(name) && before.contains(other)
                })
            || !purchase_price(before, tail)
            || wanted.is_some_and(|(_, currency, value)| sign != currency || n != value)
        {
            continue;
        }
        let price = if tail.starts_with(" or less") {
            &near[from..end + " or less".len()]
        } else if let Some(prefix) = ["around ", "about ", "from ", "roughly "]
            .into_iter()
            .find(|p| before.ends_with(p))
        {
            &near[from - prefix.len()..end]
        } else {
            raw
        };
        if price.len() <= 32 {
            return Some((price, sign, n));
        }
    }
    None
}

pub(in crate::workspace) fn shopping(request: &str) -> bool {
    let request = request.to_lowercase();
    request
        .split_whitespace()
        .any(|w| matches!(w, "recommend" | "buy" | "poleć" | "recomienda" | "empfehle"))
        || request.contains("find me ")
        || (prices(&request).next().is_some()
            && request
                .split_whitespace()
                .any(|w| matches!(w, "best" | "find" | "pick" | "choose" | "znajdź")))
}

impl Answer {
    // Only the checked model names in the shopping table can leave the run.
    pub(in crate::workspace) fn price_query(&self) -> Option<String> {
        let Part::Table { rows, .. } = &self.blocks.iter().find(|b| b.id == 8)?.part else {
            return None;
        };
        let names = rows
            .iter()
            .filter_map(|row| {
                let [Cell::Observed(model), Cell::Label(status), _] = row.as_slice() else {
                    return None;
                };
                (prices(status).next().is_none()
                    && model
                        .text
                        .chars()
                        .all(|c| c.is_alphanumeric() || " -().+".contains(c)))
                .then(|| format!("\"{}\"", model.text))
            })
            .collect::<Vec<_>>();
        (!names.is_empty()).then(|| format!("{} price", names.join(" OR ")))
    }
}

impl Draft<'_> {
    pub(super) fn picks(&mut self, v: &Value) -> bool {
        let picks = list(&v["picks"]);
        let request = self.request.to_lowercase();
        let limit = prices(self.request).next();
        let strict = [
            "under ",
            "less than ",
            "below ",
            "moins de ",
            "unter ",
            "poniżej ",
        ]
        .iter()
        .any(|w| request.contains(w));
        if picks.is_empty()
            && (!shopping(self.request)
                || v["ranking"].is_object()
                || !list(&v["steps"]).is_empty())
        {
            return false;
        }
        let mut items = Vec::new();
        for p in picks.iter().take(8) {
            let (name, reason, quote) =
                (words(&p["name"]), words(&p["reason"]), words(&p["price"]));
            let reason = reason
                .split([';', '—'])
                .next()
                .unwrap_or(reason)
                .split(". ")
                .next()
                .unwrap_or(reason)
                .trim();
            let reason = if reason.len() > 64 {
                reason.split(", ").next().unwrap_or(reason)
            } else {
                reason
            };
            if !safe(name, 100) || name.contains(['|', '\n', '@']) || prices(name).next().is_some()
            {
                continue;
            }
            let cited = id(&p["source"]);
            let mut matches: Vec<_> = (1..=self.sources.len() as Citation)
                .filter_map(|n| {
                    let page = self.page(n)?;
                    let exact = as_written(page, name)?;
                    Some((n, page, exact))
                })
                .collect();
            matches.sort_by_key(|(n, ..)| Some(*n) != cited);
            let Some((source, _, exact)) = matches.first() else {
                continue;
            };
            let source = *source;
            if !self.prose(exact, 100, &[source])
                || (!name.contains(char::is_whitespace) && !name.contains(char::is_numeric))
                || !self.prose(reason, 64, &[source])
                || prices(reason).next().is_some()
                || reason.to_ascii_lowercase().contains("price unavailable")
                || items
                    .iter()
                    .any(|i: &Item| i.name.eq_ignore_ascii_case(name))
            {
                continue;
            }
            let find = |quote| {
                matches.iter().find_map(|(n, page, exact)| {
                    let (p, sign, value) = offer(page, exact, quote, picks)?;
                    Some(((p, *n), sign, value))
                })
            };
            let quoted = find(quote);
            let price = if quote.is_empty() {
                quoted
            } else {
                quoted.or_else(|| find(""))
            };
            let over = matches!((limit,price), (Some((_,currency,max)),Some((_,sign,n)))
                if currency == sign && (n > max || strict && n == max));
            if quoted.is_none() && !quote.is_empty() {
                self.issues
                    .push(format!("Check the price of {name} on the numbered pages."));
            }
            self.cite(source);
            if let Some(((_, n), ..)) = price {
                self.cite(n);
            }
            if let Some((n, ..)) = matches.get(1) {
                self.cite(*n);
            }
            items.push(Item {
                name: exact.clone(),
                support: matches.len(),
                reason,
                source,
                price: price.map(|p| p.0),
                over,
            });
        }
        let has_prices = self
            .sources
            .iter()
            .any(|s| s.page.is_some() && prices(&s.text).next().is_some());
        if items.len() < picks.len().min(4)
            || items.is_empty()
            || (has_prices && (items.len() < 2 || items.iter().all(|i| i.price.is_none())))
        {
            self.issues.push("Give picks with distinct exact model names, a short reason, source and quoted price for each where available. Include alternatives the pages support.".into());
        }
        // Keep the writer's pick when eligible. Break ties between the
        // alternatives by how many pages independently name the model.
        items.sort_by_key(|i| (i.over, limit.is_some() && i.price.is_none()));
        let Some((_, rest)) = items.split_first_mut() else {
            return false;
        };
        rest.sort_by_key(|i| (i.over, i.price.is_none(), std::cmp::Reverse(i.support)));
        items.truncate(4);
        let first = &items[0];
        let labels = &v["labels"];
        let (missing, over) = match self.answer.language().split('-').next() {
            Some("en") => ("Price unavailable".to_string(), "Over budget".to_string()),
            _ => (
                self.label(&labels["missing"], "Price unavailable"),
                self.label(&labels["over"], "Over budget"),
            ),
        };
        let rows = items
            .iter()
            .map(|item| {
                let observed = |text: &str| {
                    Cell::Observed(Fact {
                        text: text.into(),
                        source: item.source,
                    })
                };
                let price = match item.price {
                    None => Cell::Label(missing.clone()),
                    Some((p, _)) if item.over => {
                        Cell::Label(truncate(&format!("{p} · {over}"), 64).0)
                    }
                    Some((p, source)) => Cell::Observed(Fact {
                        text: p.into(),
                        source,
                    }),
                };
                vec![observed(&item.name), price, Cell::Label(item.reason.into())]
            })
            .collect();
        let columns = [("model", "Model"), ("price", "Price"), ("why", "Why")]
            .map(|(key, default)| self.label(&labels[key], default));
        if !self.put(
            8,
            Part::Table {
                title: String::new(),
                columns: columns.into(),
                rows,
                pick: None,
                units: vec![],
            },
        ) {
            self.issues
                .push("Check the model names and prices against the numbered pages.".into());
            return false;
        }
        self.pick_lead(v, first, &items[1..], &missing);
        true
    }

    fn pick_lead(&mut self, v: &Value, first: &Item<'_>, rest: &[Item<'_>], missing: &str) {
        let all_missing = first.price.is_none() && rest.iter().all(|i| i.price.is_none());
        let limit = prices(self.request).next();
        let lead = words(&v["lead"]);
        let missing = missing.to_lowercase();
        let mut text = lead
            .split_inclusive(". ")
            .filter(|s| {
                self.prose(s, 4096, &self.cites)
                    && !s.to_lowercase().contains(&missing)
                    && prices(s).all(|(p, _, _)| {
                        first.price.is_some_and(|(q, _)| {
                            s.contains(q) && prices(q).any(|(raw, _, _)| raw == p)
                        }) || (!first.over
                            && first.price.is_some()
                            && limit.is_some_and(|(amount, _, _)| {
                                amount == p && s.contains(&format!("under {p}"))
                            }))
                    })
            })
            .collect::<String>()
            .trim()
            .to_owned();
        // The lead can omit the brand if the model still identifies one row.
        let names_pick = !first.over
            && (as_written(&text, &first.name).is_some()
                || first.name.split_once(' ').is_some_and(|(_, model)| {
                    (model.contains(' ')
                        || model.contains(char::is_alphabetic) && model.contains(char::is_numeric))
                        && as_written(&text, model).is_some()
                        && !rest.iter().any(|i| as_written(&i.name, model).is_some())
                }));
        if text != lead || !names_pick {
            self.issues.push(format!(
                "Write one sentence naming {} and why, without prices.",
                first.name
            ));
        }
        if !names_pick {
            text.clear();
        }
        if all_missing
            && !text.to_lowercase().contains("price")
            && self.answer.language().starts_with("en")
        {
            let note = "I couldn’t verify prices for these models.";
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(note);
        }
        if text.is_empty() {
            return;
        }
        let title = self.label(&v["title"], "");
        let title = if !title.to_lowercase().contains(&missing)
            && prices(&title).all(|(p, _, _)| limit.is_some_and(|(amount, _, _)| amount == p))
        {
            title
        } else {
            String::new()
        };
        self.put(100, self.text(title, text));
    }
}
