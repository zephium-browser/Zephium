//! What a search found, told the way a person would: first the thing itself,
//! then what there is to see about it. Pure: the same results and the same
//! pages always tell the same story.

mod about;
mod sort;
mod words;

pub use about::price;
pub(crate) use words::head;
pub use words::{when, when_short};

use crate::{Detail, Kind, Mode, Money, Part, Picture, Subject};
use std::collections::{HashMap, HashSet};
use url::Url;

/// What the pages behind the results said about themselves. `None` is a page
/// that could not be read; a page that is missing has not answered yet.
#[derive(Clone, Default)]
pub struct Details(HashMap<Url, Option<Detail>>);

impl Details {
    pub fn insert(&mut self, url: Url, detail: Option<Detail>) {
        self.0.insert(url, detail);
    }
    pub fn get(&self, url: &Url) -> Option<&Detail> {
        self.0.get(url)?.as_ref()
    }
    pub fn answered(&self, url: &Url) -> bool {
        self.0.contains_key(url)
    }
}

/// One direction to look in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    Shops,
    Products,
    Figures,
    Papers,
    People,
    Companies,
    Views,
    Discussions,
    Pictures,
    Videos,
    News,
    Filings,
    Related,
    /// Results that use the words for something else.
    Other,
}

impl Topic {
    pub fn name(self) -> &'static str {
        match self {
            Self::Shops => "Where to buy",
            Self::Products => "Products",
            Self::Figures => "Over time",
            Self::Papers => "Papers",
            Self::People => "People",
            Self::Companies => "Companies",
            Self::Views => "Worth reading",
            Self::Discussions => "What people say",
            Self::Pictures => "Pictures",
            Self::Videos => "Videos",
            Self::News => "News",
            Self::Filings => "Filings",
            Self::Related => "Related",
            Self::Other => "Also found",
        }
    }
    /// How many are worth showing before "More".
    pub fn first(self) -> usize {
        match self {
            Self::Products => 6,
            Self::Pictures | Self::News | Self::Papers | Self::Shops | Self::Filings => 5,
            Self::Views | Self::People | Self::Companies | Self::Related => 4,
            Self::Discussions | Self::Figures => 3,
            Self::Videos => 2,
            Self::Other => 0,
        }
    }
    /// What is read first stands beside the subject with its pictures, and
    /// what others show and say about it farther out.
    pub fn far(self) -> bool {
        matches!(
            self,
            Self::Discussions | Self::Videos | Self::News | Self::Filings | Self::Related
        )
    }
}

/// The thing the search is about.
#[derive(Clone, Default)]
pub struct About {
    /// The result it was taken from, when there is one.
    pub id: Option<String>,
    pub name: String,
    pub url: Option<Url>,
    pub source: Option<String>,
    pub icon: Option<Url>,
    pub text: Option<String>,
    pub pictures: Vec<Picture>,
    pub facts: Vec<(String, String)>,
    pub parts: Vec<Part>,
    /// Where else it speaks for itself, such as a channel or a profile.
    pub places: Vec<Part>,
    /// Pages that may still add a picture, words or facts.
    pub waiting: bool,
}

#[derive(Clone, Default)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub url: Option<Url>,
    pub source: Option<String>,
    pub icon: Option<Url>,
    pub text: Option<String>,
    /// The first that can be had is shown.
    pub pictures: Vec<Picture>,
    pub when: Option<String>,
    pub price: Option<Money>,
    pub stock: Option<bool>,
    pub rating: Option<(u8, Option<u32>)>,
    pub seconds: Option<u32>,
    pub points: Vec<(String, f32)>,
    pub unit: Option<String>,
    /// Its page may still add a picture.
    pub waiting: bool,
}

#[derive(Clone)]
pub struct Branch {
    pub topic: Topic,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Default)]
pub struct Story {
    pub about: About,
    pub branches: Vec<Branch>,
    /// Pages worth reading for more, the most wanted first.
    pub wants: Vec<Url>,
    /// Results that now speak for the subject itself.
    taken: HashSet<String>,
}

/// The most pages read for one search.
pub const MAX_READS: usize = 12;

impl Story {
    pub fn new(subject: &Subject, details: &Details) -> Self {
        let mut sorted = sort::Sorted::new(subject, details);
        let about = about::about(&mut sorted);
        let mut branches = sorted.branches(&about);
        let wants = sorted.wants(&about, &branches);
        // Nobody waits for a page that will not be read.
        for entry in branches.iter_mut().flat_map(|b| &mut b.entries) {
            entry.waiting &= entry.url.as_ref().is_some_and(|u| wants.contains(u));
        }
        Self {
            about,
            branches,
            wants,
            taken: sorted.taken,
        }
    }

    pub fn branch(&self, topic: Topic) -> Option<&Branch> {
        self.branches.iter().find(|b| b.topic == topic)
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.branches
            .iter()
            .flat_map(|b| &b.entries)
            .find(|e| e.id == id)
    }

    /// Keeps everything that was already shown in its place: what is new goes
    /// after it, and nothing changes its topic.
    pub fn follow(&mut self, before: &Story) {
        let mut branches: Vec<Branch> = Vec::new();
        for old in &before.branches {
            let mut entries = Vec::new();
            // What the subject took since is not shown beside it as well.
            for was in old.entries.iter().filter(|e| !self.taken.contains(&e.id)) {
                let now = self.branches.iter_mut().find_map(|b| {
                    let at = b.entries.iter().position(|e| e.id == was.id)?;
                    Some(b.entries.remove(at))
                });
                // Nothing more comes for what is no longer told.
                entries.push(now.unwrap_or_else(|| Entry {
                    waiting: false,
                    ..was.clone()
                }));
            }
            if !entries.is_empty() {
                branches.push(Branch {
                    topic: old.topic,
                    entries,
                });
            }
        }
        for new in std::mem::take(&mut self.branches) {
            if new.entries.is_empty() {
                continue;
            }
            match branches.iter_mut().find(|b| b.topic == new.topic) {
                Some(branch) => branch.entries.extend(new.entries),
                None => branches.push(new),
            }
        }
        // What there is to read comes first, however late it came in.
        branches.sort_by_key(|b| match b.topic {
            Topic::Other => 2,
            Topic::Pictures => 1,
            _ => 0,
        });
        self.branches = branches;
    }

    /// The prices a budget can run between, when there are enough to choose by.
    pub fn prices(&self) -> Option<(f32, f32, String)> {
        let mut prices = self
            .branches
            .iter()
            .flat_map(|b| &b.entries)
            .filter_map(|e| e.price.as_ref());
        let first = prices.next()?;
        let mut low = first.amount.parse::<f32>().ok()?;
        let mut high = low;
        let mut count = 1;
        for price in prices.filter(|p| p.currency == first.currency) {
            let Ok(amount) = price.amount.parse::<f32>() else {
                continue;
            };
            low = low.min(amount);
            high = high.max(amount);
            count += 1;
        }
        (count >= 3 && high > low).then(|| (low, high, first.currency.clone()))
    }
}

/// Whether a search still waits for a part of this kind.
pub(crate) fn pending(subject: &Subject, kind: Kind) -> bool {
    subject.cost().is_none()
        && subject.expected().contains(&kind)
        && !subject.failures().contains_key(&kind)
        && !subject
            .hits()
            .iter()
            .flat_map(|h| h.records())
            .any(|r| r.part == kind)
}

pub(crate) fn shopping(subject: &Subject) -> bool {
    subject.request().mode == Mode::Shopping
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(id: &str) -> Story {
        let entry = Entry {
            id: id.into(),
            waiting: true,
            ..Default::default()
        };
        Story {
            branches: vec![Branch {
                topic: Topic::Views,
                entries: vec![entry],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn nothing_waits_once_it_is_no_longer_told() {
        let before = told("article");
        let mut gone = Story::default();
        gone.follow(&before);
        assert!(!gone.entry("article").unwrap().waiting);

        let mut taken = Story {
            taken: HashSet::from(["article".to_owned()]),
            ..Default::default()
        };
        taken.follow(&before);
        assert!(taken.branches.is_empty());
    }
}
