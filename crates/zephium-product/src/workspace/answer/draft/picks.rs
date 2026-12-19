//! A recommendation is a choice between products, never a bill.
use super::*;
use crate::workspace::money::prices;

struct Item<'a> {
    name: &'a str,
    reason: &'a str,
    source: Citation,
    price: Option<&'a str>,
    over: bool,
}

// Keep the spelling on the page, including a ceiling such as "$100 or
// less". A second listing, a discount or an old price is not this offer.
fn offer<'a>(
    page: &'a str,
    name: &str,
    quote: &str,
    picks: &[Value],
) -> Option<(&'a str, &'static str, i128)> {
    let wanted = prices(quote).next();
    if wanted.is_none() && !quote.is_empty() {
        return None;
    }
    for (at, _) in page.match_indices(name).take(32) {
        let start = at + name.len();
        let near = &page[start..page.floor_char_boundary((start + 512).min(page.len()))];
        let Some((raw, sign, n)) = prices(near).next() else {
            continue;
        };
        let from = raw.as_ptr() as usize - near.as_ptr() as usize;
        let end = from + raw.len();
        let (before, tail) = (&near[..from], &near[end..]);
        let immediate = before
            .trim_matches(|c: char| c.is_whitespace() || ":–—-".contains(c))
            .is_empty();
        if before.contains(['[', ';'])
            || picks
                .iter()
                .take(8)
                .map(|p| words(&p["name"]))
                .any(|other| !other.is_empty() && other != name && before.contains(other))
            || !purchase_price(before, tail)
            || wanted.is_some_and(|(_, currency, value)| sign != currency || n != value)
            || wanted.is_none() && !immediate && !tail.starts_with(" or less")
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
        let shopping = request
            .split_whitespace()
            .any(|w| matches!(w, "recommend" | "buy" | "poleć" | "recomienda" | "empfehle"))
            || request.contains("find me ")
            || (limit.is_some()
                && request
                    .split_whitespace()
                    .any(|w| matches!(w, "best" | "find" | "pick" | "choose" | "znajdź")));
        if picks.is_empty()
            && (!shopping || v["ranking"].is_object() || !list(&v["steps"]).is_empty())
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
            let Some(source) = id(&p["source"]) else {
                continue;
            };
            let Some(page) = self.page(source) else {
                continue;
            };
            if !self.prose(name, 100, &[source])
                || !contains_value(page, name)
                || (!name.contains(char::is_whitespace) && !name.contains(char::is_numeric))
                || !self.prose(reason, 64, &[source])
                || prices(reason).next().is_some()
                || items
                    .iter()
                    .any(|i: &Item| i.name.eq_ignore_ascii_case(name))
            {
                continue;
            }
            let price = offer(page, name, quote, picks);
            let over = matches!((limit,price), (Some((_,currency,max)),Some((_,sign,n)))
                if currency == sign && (n > max || strict && n == max));
            if price.is_none() && (!quote.is_empty() || prices(page).next().is_some()) {
                self.issues.push(format!(
                    "Check the purchase price beside {name} on page {source}."
                ));
            }
            self.cite(source);
            items.push(Item {
                name,
                reason,
                source,
                price: price.map(|p| p.0),
                over,
            });
            if items.len() == 4 {
                break;
            }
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
        // Keep the writer's preference among options inside the limit.
        if limit.is_some() {
            items.sort_by_key(|i| (i.over, i.price.is_none()));
        }
        let Some(first) = items.first() else {
            return false;
        };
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
                    Some(p) if item.over => Cell::Label(truncate(&format!("{p} · {over}"), 64).0),
                    Some(p)
                        if self
                            .page(item.source)
                            .is_some_and(|page| contains_value(page, p)) =>
                    {
                        observed(p)
                    }
                    // The price can directly abut a label in extracted text.
                    // In that case the model name carries the row citation.
                    Some(p) => Cell::Label(p.into()),
                };
                vec![observed(item.name), price, Cell::Label(item.reason.into())]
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
        let lead = words(&v["lead"]);
        let supported = self.prose(lead, 4096, &self.cites)
            && lead.to_lowercase().contains(&first.name.to_lowercase())
            && prices(lead).all(|(p, _, _)| {
                first
                    .price
                    .is_some_and(|q| prices(q).any(|(price, _, _)| price == p))
                    || limit.is_some_and(|(amount, _, _)| amount == p)
            });
        let text = if supported && !first.over {
            lead.to_owned()
        } else {
            self.issues
                .push("Lead with the first eligible model and why.".into());
            let status = match first.price {
                None => missing,
                Some(p) if first.over => format!("{p} · {over}"),
                Some(p) => p.into(),
            };
            format!("{} ({status}) — {}", first.name, first.reason)
        };
        let title = self.label(&v["title"], "");
        let title =
            if prices(&title).all(|(p, _, _)| limit.is_some_and(|(amount, _, _)| amount == p)) {
                title
            } else {
                String::new()
            };
        self.put(100, self.text(title, text));
        true
    }
}
