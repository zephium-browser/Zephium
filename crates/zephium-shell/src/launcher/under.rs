//! What follows what was found: other figures for the same question, and the
//! ways the words can still go, to the web and to an agent.

use zephium_find::{Found, Thing, What};
use zephium_search::{instant, Quick};

use super::Launcher;

/// The most other currencies or units, and sums from before.
const FIGURES: usize = 3;
/// The most that is shown of a workspace before anything is typed for it.
const WITHIN: usize = 5;

fn figure(quick: Quick) -> Found {
    let name = quick.value.clone();
    Found::from(&Thing::new(What::Answer(Box::new(quick)), name, 0.))
}

impl Launcher {
    /// The words changed, and what they lead to is known.
    pub(super) fn under_words(&mut self) {
        let more = self.split();
        let figures = match self.rows.first().map(|row| &row.what) {
            Some(What::Answer(_)) => self.figures(),
            _ => Vec::new(),
        };
        self.under = figures;
        self.under.extend(self.ways_on());
        self.under.extend(more);
    }

    /// Where the words can go when nothing that was found is meant.
    pub(super) fn ways_on(&self) -> Vec<Found> {
        let words = self.typed.trim();
        let search = |row: &Found| matches!(row.what, What::Search { .. });
        // Where the words themselves stand large, both are said there.
        if words.is_empty() || self.rows.first().is_some_and(search) {
            return Vec::new();
        }
        let mut ways = Vec::with_capacity(2);
        if !self.rows.iter().any(search) {
            let url = self
                .web
                .clone()
                .or_else(|| self.around.reader()?.web(words));
            ways.extend(url.map(|url| {
                let words = words.to_owned();
                let search = What::Search {
                    url,
                    words: words.clone(),
                };
                Found::from(&Thing::new(search, words, 0.).detail("Search the web"))
            }));
        }
        if !self.around.private() {
            let ask = What::Ask(words.to_owned());
            ways.push(Found::from(&Thing::new(
                ask,
                format!("Ask about “{words}”"),
                0.,
            )));
        }
        ways
    }

    /// The same in the units next to it, or the sums before this one.
    fn figures(&self) -> Vec<Found> {
        let words = self.typed.trim();
        let near = zephium_search::neighbours(words);
        if !near.is_empty() {
            let figure = |(words, _): (String, _)| {
                let answer = instant(&words, None)?;
                Some(figure(answer.quick(&words)))
            };
            return near.into_iter().filter_map(figure).take(FIGURES).collect();
        }
        if !zephium_search::is_sum(words) {
            return Vec::new();
        }
        let mind = self.around.mind();
        let before = mind.habits.sums().iter().filter(|(sum, _)| sum != words);
        let again = |(sum, value): &(String, String)| {
            let again = Thing::new(What::Again(sum.clone()), sum.clone(), 0.);
            Found::from(&again.detail(format!("= {value}")))
        };
        before.take(FIGURES).map(again).collect()
    }

    /// The same amount in the other currencies they asked for before, as
    /// words to ask with.
    pub(super) fn other_money(&self) -> Vec<(String, String)> {
        let Some((amount, from, to)) = zephium_search::money(&self.typed) else {
            return Vec::new();
        };
        let mind = self.around.mind();
        let other = mind.habits.money().iter();
        other
            .filter(|code| **code != from && **code != to)
            .take(FIGURES)
            .map(|code| {
                let words = format!("{amount} {from} in {code}").to_lowercase();
                (code.to_uppercase(), words)
            })
            .collect()
    }

    /// What is in this workspace, the last used first, until words narrow it.
    pub(super) fn within(&self, of: &Found, words: &str) -> Vec<Found> {
        let What::Workspace(room) = of.what else {
            return Vec::new();
        };
        let mind = self.around.mind();
        let mut there = self.sources(|s| {
            let sources = zephium_find::Sources {
                named: &[&mind.named, &mind.inside],
                here: Some(room),
                ..*s
            };
            sources.within(room, words, if words.is_empty() { WITHIN } else { 24 })
        });
        for row in &mut there {
            // All of them are open here.
            if matches!(row.what, What::Card(..)) {
                row.tag = None;
            }
        }
        there
    }

    /// Something was worked out here and is left, or was taken along.
    pub(super) fn keep_figure(&self) {
        if let Some(What::Answer(quick)) = self.rows.first().map(|row| &row.what)
            && !quick.copy.is_empty()
            && self.with.is_none()
            && !self.around.private()
        {
            let words = self.typed.trim();
            if zephium_search::is_sum(words) || zephium_search::money(words).is_some() {
                self.around
                    .worked_out(words.to_owned(), quick.value.clone());
            }
        }
    }
}
