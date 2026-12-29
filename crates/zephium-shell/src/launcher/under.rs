//! What stands under very little: more of the same question, or what can be
//! done with the one thing that was found. Nothing above it moves for it, and
//! where nothing helps there is nothing.

use gpui::{Context, Pixels};
use zephium_find::doing::Doing;
use zephium_find::{Found, Thing, What};
use zephium_search::{instant, Quick};
use zephium_ui::parts::field::under::{pad, Hit, Hits};
use zephium_ui::parts::launcher::Glimpse;

use super::draw::body_high;
use super::{At, Launcher};

/// So many found things leave most of the room empty.
const FEW: usize = 3;
/// The most that can be done with the chosen one, before the rest behind Tab.
const DEEDS: usize = 3;
/// The most other currencies or units, and sums from before.
const FIGURES: usize = 4;
/// The most that is shown of a workspace before anything is typed for it.
const WITHIN: usize = 5;

fn figure(quick: Quick) -> Found {
    let name = quick.value.clone();
    Found::from(&Thing::new(What::Answer(Box::new(quick)), name, 0.))
}

impl Launcher {
    /// The list is short, and its first row is something that was found.
    pub(super) fn is_few(&self) -> bool {
        self.with.is_none()
            && !self.is_turned()
            && (1..=FEW).contains(&self.rows.len())
            && self.rows.iter().any(|row| self.has_more(row))
    }

    /// The words changed. What stood there stays while it is about the same.
    pub(super) fn under_words(&mut self) {
        match self.rows.first().map(|row| &row.what) {
            Some(What::Answer(quick)) if quick.copy.is_empty() => {}
            Some(What::Answer(_)) => {
                self.under = self.figures();
                self.under_of = None;
            }
            _ => {
                let same = |of: &Found| self.chosen().is_some_and(|row| row.what == of.what);
                if !self.is_few() || !self.under_of.as_ref().is_some_and(same) {
                    self.under.clear();
                    self.under_of = None;
                }
            }
        }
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
    pub(super) fn other_money(&self) -> Vec<String> {
        let Some((amount, from, to)) = zephium_search::money(&self.typed) else {
            return Vec::new();
        };
        let mind = self.around.mind();
        let other = mind.habits.money().iter();
        other
            .filter(|code| **code != from && **code != to)
            .take(FIGURES)
            .map(|code| format!("{amount} {from} in {code}").to_lowercase())
            .collect()
    }

    pub(super) fn money_came(&mut self, others: Vec<Quick>) {
        self.under = others.into_iter().map(figure).collect();
        self.under_of = None;
    }

    /// The words rest, or the keys went on to another row.
    pub(super) fn under_chosen(&mut self, cx: &gpui::App) {
        let At::Row(at) = self.at else { return };
        if at >= self.rows.len() || !self.is_few() {
            return;
        }
        let of = self.rows[at].clone();
        if self
            .under_of
            .as_ref()
            .is_some_and(|had| had.what == of.what)
        {
            return;
        }
        let (does, of) = if self.has_more(&of) && !matches!(of.what, What::Files(_)) {
            let all = self.all(&of, "", cx).into_iter().skip(1);
            let does = all.filter(|row| {
                use Doing::{AskWord, Keys, NoKeys};
                !matches!(row.what, What::Do(AskWord | Keys(_) | NoKeys))
            });
            (does.take(DEEDS).collect(), Some(of))
        } else {
            (Vec::new(), None)
        };
        self.under = does;
        self.under_of = of;
    }

    /// How a search of the web goes on, for as much as there is room.
    pub(super) fn phrases_for_few(&mut self, cx: &mut Context<Self>) {
        let searches = |row: &Found| matches!(row.what, What::Search { .. });
        if self.is_few() && !self.rows.iter().any(searches) {
            self.ask_phrases(cx);
        }
    }

    /// How many rows fit below what is there, with the picture of a page.
    pub(super) fn free_below(&mut self, cx: &mut Context<Self>) -> usize {
        let there = [self.rows.len(), self.under.len(), 1];
        let of = self.under_of.clone().or_else(|| self.chosen().cloned());
        let of = of.filter(|of| of.url.is_some());
        let picture = of.is_some_and(|of| self.seen(&of, cx).is_some());
        let picture = if picture {
            Glimpse::height()
        } else {
            Pixels::ZERO
        };
        let free = body_high() - pad() * 2. - picture - Hits::height(&there);
        (free / Hit::height()).max(-1.) as usize + usize::from(free > Pixels::ZERO)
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
