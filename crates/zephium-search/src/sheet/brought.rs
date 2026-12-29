//! What the service added to a free search, with what it is good for: a price,
//! how large a company is, how often a paper is cited.

use super::good::many;
use super::list::row;
use super::{names, Page, Sheet};
use crate::words;
use crate::{Extra, Item, Mode, Subject, Value};

/// One of them, and what is said of it in a few words.
#[derive(Clone)]
pub struct Brought {
    pub page: Page,
    pub facts: Vec<String>,
}

impl Extra {
    /// The one that brings this and nothing free does.
    fn of(item: &Item) -> Option<Self> {
        let own = |extra: &Self| *extra != Self::Media && extra.parts().contains(&item.kind);
        Self::ALL.into_iter().find(own)
    }
}

fn number(item: &Item, name: &str) -> Option<f64> {
    let fact = item.facts.iter().find(|f| f.name == name)?;
    match &fact.value {
        Value::Number(number) => number.as_f64().filter(|n| *n > 0.),
        _ => None,
    }
}

fn count(item: &Item, name: &str) -> Option<String> {
    number(item, name).map(|n| many(n as u64))
}

fn text(item: &Item, name: &str) -> Option<String> {
    let fact = item.facts.iter().find(|f| f.name == name)?;
    match &fact.value {
        Value::Text(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        _ => None,
    }
}

/// The year of a date such as "2024-03-12".
fn year(item: &Item) -> Option<String> {
    let year = item.published.as_deref()?.get(..4)?;
    let is_year = year.bytes().all(|b| b.is_ascii_digit());
    is_year.then(|| year.to_owned())
}

fn facts(extra: Extra, item: &Item, price: Option<String>, site: &str) -> Vec<String> {
    let site = Some(site.to_owned()).filter(|s| !s.is_empty());
    let when = || item.published.as_deref().and_then(words::when);
    let all = match extra {
        Extra::Products => {
            let rated = number(item, "Rating").map(|rating| match count(item, "Reviews") {
                Some(by) => format!("{rating:.1} ({by})"),
                None => format!("{rating:.1}"),
            });
            vec![price, site, rated]
        }
        Extra::Companies => vec![
            text(item, "Industry"),
            count(item, "Employees").map(|n| format!("{n} people")),
            text(item, "Latest round"),
        ],
        Extra::Papers => vec![
            text(item, "Author").or(site),
            year(item),
            count(item, "Citations").map(|n| format!("cited {n} times")),
        ],
        Extra::Filings => vec![site, when()],
        Extra::People => {
            let said = item.text.as_deref().and_then(names::passage);
            vec![said.or(site)]
        }
        Extra::Media => vec![site, when()],
    };
    all.into_iter().flatten().collect()
}

impl Sheet {
    /// Takes them out of the pages, where they would stand last. Without a
    /// free result beside them they are the pages.
    pub(super) fn tell_brought(&mut self, subject: &Subject) {
        let has_free = |s: &Subject| s.hits().iter().any(|h| Extra::of(&h.first.item).is_none());
        if subject.request().mode != Mode::Everything || !has_free(subject) {
            return;
        }
        for hit in subject.hits() {
            let item = &hit.first.item;
            let Some(extra) = Extra::of(item) else {
                continue;
            };
            if item.title.trim().is_empty() || *self.brought_by.get_or_insert(extra) != extra {
                continue;
            }
            let (site, _) = names::site(&item.site.name);
            let price = hit.price().map(|(money, _)| crate::price(money));
            self.brought.push(Brought {
                facts: facts(extra, item, price.clone(), &site),
                page: Page {
                    price,
                    picture: item.picture.clone(),
                    icon: item.site.icon.clone(),
                    text: item.text.as_deref().and_then(names::passage),
                    site,
                    ..row(item.id.clone(), item.url.clone(), item.title.clone())
                },
            });
        }
    }

    pub(super) fn is_brought(&self, item: &Item) -> bool {
        self.brought_by.is_some() && self.brought_by == Extra::of(item)
    }
}
