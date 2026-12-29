//! A question and its answer, drawn on the canvas as one sheet. It begins
//! with what was asked and the pages read for it, and becomes the answer in
//! the same place, with the way there folded into one line at its foot.
//!
//! The product supplies evaluated values and the order of comparison rows.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, px, AnyElement, AppContext as _, Context, Div, Entity, EventEmitter, InteractiveElement,
    IntoElement, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};
use gpui_component::input::InputState;
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::tokens::ActiveLook as _;

use super::Shell;
use crate::model::{CanvasBounds, CardId};

mod after;
pub(super) use after::in_words;
mod hands;
mod layer;
mod parts;
mod pictures;
pub(super) mod read;
pub(in crate::shell) mod road;
mod run;
mod sheet;
mod small;
mod stands;
mod work;
mod world;
mod written;

pub use layer::AnswerLayer;
pub(in crate::shell) use layer::TURN;
pub use read::{short, shown};
pub use run::{Now, Remedy, RunIntent, RunView, Running};
pub(in crate::shell) use stands::comes::{belongs, subjects, Seats};
pub(in crate::shell) use stands::stands_as;
pub use world::{Listing, Twofold};
pub(in crate::shell) use written::{told_parts, Stretch};

/// A citation: the place of a source in [`AnswerView::sources`], from 1.
pub type Cite = u16;

/// Where a part of the answer came from.
#[derive(Clone)]
pub struct Source {
    pub card: Option<CardId>,
    /// What a person calls the site, never its address.
    pub site: SharedString,
    /// The site's own icon, as the page gave it.
    pub icon: Option<Arc<RenderImage>>,
    /// The page's own title, when it was a page.
    pub title: SharedString,
    pub url: Option<SharedString>,
    /// The page is open on the canvas, not only read.
    pub live: bool,
    /// It was read signed in as the person, and is looked up nowhere else.
    pub entered: bool,
    /// What the open page looks like.
    pub picture: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub enum Cell {
    Text(SharedString),
    Observed(SharedString, Cite),

    /// A row heading.
    Label(SharedString),
}

#[derive(Clone)]
pub enum InputKind {
    Choice(Vec<SharedString>),
    Range {
        min: i64,
        max: i64,
        step: i64,
        format: crate::pages::runs::ControlFormat,
    },
}

/// One option of a comparison.
#[derive(Clone)]
pub struct Candidate {
    pub name: SharedString,
    pub source: Cite,
    /// The value of each field as the page wrote it.
    pub values: Vec<SharedString>,
    pub eligible: bool,
    pub rank: usize,
}

/// A box of a diagram.
#[derive(Clone)]
pub struct Node {
    pub label: SharedString,
    pub note: SharedString,
    pub source: Option<Cite>,
}

#[derive(Clone)]
pub enum Part {
    /// A stretch of the page the answer is written as.
    Written(zephium_host::cards::runs::Section),
    Text {
        /// The verdict, as a headline; empty for a plain paragraph.
        title: SharedString,
        text: SharedString,
        sources: Vec<Cite>,
        /// The words follow the controls by themselves.
        live: bool,
    },
    /// Key numbers: what, how much, and from where.
    Figures {
        items: Vec<(SharedString, SharedString, Option<Cite>)>,
    },
    Table {
        title: SharedString,
        columns: Vec<SharedString>,
        rows: Vec<Vec<Cell>>,
        sources: Vec<Cite>,
        /// The chosen column.
        pick: Option<usize>,
    },
    Chart {
        title: SharedString,
        /// What the numbers are, as "USD left" or "MP".
        unit: SharedString,
        points: Vec<(SharedString, Cite, f64)>,
    },
    Diagram {
        title: SharedString,
        nodes: Vec<Node>,
        edges: Vec<(usize, usize, SharedString)>,
    },
    Image {
        picture: Option<Arc<RenderImage>>,
        alt: SharedString,
        source: Cite,
    },
    Excerpt {
        quote: SharedString,
        source: Cite,
    },
    Comparison {
        fields: Vec<SharedString>,
        options: Vec<Candidate>,
    },
    Plan {
        title: SharedString,
        days: bool,
        items: Vec<(SharedString, Cite)>,
        tasks: bool,
    },
    Control {
        label: SharedString,
        input: InputKind,
        value: i64,
    },
    /// A time, an amount or a journey, with both its ends.
    Pair(world::Twofold),
    /// A product, a place to stay or somewhere to go.
    Listing(world::Listing),
    Day {
        date: SharedString,
        events: Vec<zephium_ui::parts::answer::DayEvent>,
    },
    Letter {
        to: SharedString,
        subject: SharedString,
        body: SharedString,
        source: Option<Cite>,
    },
}

#[derive(Clone)]
pub struct Block {
    pub id: u16,
    pub part: Part,
}

/// An answer as the canvas shows it.
#[derive(Clone)]
pub struct AnswerView {
    /// The answer's own card.
    pub card: CardId,
    pub asked: SharedString,
    pub blocks: Vec<Block>,
    pub sources: Vec<Source>,
    /// What the run is making next, while it works.
    pub next: Option<SharedString>,
    /// What they replied to it. It stands as it was until it is written anew.
    pub said: Option<SharedString>,
    /// How it stands on the canvas, where it is more than a page.
    pub stands: Option<Arc<zephium_host::cards::runs::Layout>>,
    /// The way there, where what they want takes more than the answer.
    pub road: Option<Arc<road::RoadView>>,
}

impl Block {
    pub(in crate::shell) fn citations(&self) -> Vec<Cite> {
        parts::cited(&self.part)
    }
}

impl AnswerView {
    /// Whether there is something in it to look at, and not only to read.
    pub(in crate::shell) fn has_to_be_seen(&self) -> bool {
        use zephium_host::cards::runs::{Section as S, Stands};
        let stands = self.stands.as_ref().is_some_and(|l| match &l.stands {
            Stands::Choice { .. } | Stands::Days { .. } | Stands::Idea { .. } => true,
            Stands::Work { shows, .. } => !shows.is_empty(),
            Stands::Note { parts, .. } | Stands::Parts(parts) => {
                parts.iter().any(|part| part.picture > 0)
            }
            _ => false,
        });
        let seen = |block: &Block| match &block.part {
            Part::Text { .. }
            | Part::Excerpt { .. }
            | Part::Control { .. }
            | Part::Letter { .. } => false,
            Part::Written(words) => !matches!(
                words,
                S::Title { .. }
                    | S::Heading { .. }
                    | S::Text { .. }
                    | S::List { .. }
                    | S::Turned { .. }
                    | S::Waits { .. }
                    | S::Parts { .. }
                    | S::Quote { .. }
                    | S::Code { .. }
                    | S::Note { .. }
                    | S::Next { .. }
            ),
            _ => true,
        };
        stands || self.blocks.iter().any(seen)
    }

    /// Whether it asks them something at its end.
    pub(in crate::shell) fn asks_back(&self) -> bool {
        self.stands.as_ref().is_some_and(|s| s.asks.is_some())
    }

    fn source(&self, n: Cite) -> Option<&Source> {
        self.sources.get(usize::from(n).checked_sub(1)?)
    }

    /// The name of this page, where its site alone would not tell it from
    /// another page the answer rests on.
    fn apart(&self, n: Cite) -> SharedString {
        let Some(one) = self.source(n) else {
            return SharedString::default();
        };
        let alike: Vec<&Source> = (self.sources.iter())
            .filter(|s| s.site == one.site && s.url != one.url)
            .collect();
        if alike.is_empty() {
            return SharedString::default();
        }
        let title = one.title.trim();
        if !title.is_empty() && alike.iter().all(|s| s.title.trim() != title) {
            return title.to_owned().into();
        }
        // Two pages under one title differ in where they are. Only the path
        // is said: what follows it may be long, or theirs.
        let path = one.url.as_deref().and_then(|url| {
            let (_, rest) = url.split_once("://")?;
            let (_, path) = rest.split_once('/')?;
            path.split(['?', '#']).next()
        });
        path.unwrap_or_default().to_owned().into()
    }

    /// How many pages it was read from, however often each was read.
    pub fn pages(&self) -> usize {
        pages(self.sources.iter().filter_map(|s| s.url.as_deref()))
    }

    fn controls(&self) -> HashMap<u16, i64> {
        self.blocks
            .iter()
            .filter_map(|b| match b.part {
                Part::Control { value, .. } => Some((b.id, value)),
                _ => None,
            })
            .collect()
    }
}

/// What a site calls itself in the title of its page, where that is its
/// address in other letters: "Tom's Hardware" for tomshardware.com.
pub fn spelled(site: &str, title: &str) -> SharedString {
    let bare = |s: &str| -> String {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let stem = bare(site.split('.').next().unwrap_or(site));
    let ends = [" | ", " - ", " – ", " — ", " · "].into_iter();
    ends.flat_map(|mark| title.split(mark))
        .map(str::trim)
        .find(|name| bare(name) == stem && name.contains(char::is_uppercase))
        .map_or_else(|| site.to_owned().into(), |name| name.to_owned().into())
}

/// How many pages these addresses are.
pub fn pages<'a>(addresses: impl Iterator<Item = &'a str>) -> usize {
    addresses.collect::<std::collections::HashSet<_>>().len()
}

fn ranked(options: &[Candidate]) -> Vec<(usize, bool)> {
    let mut order: Vec<_> = options
        .iter()
        .enumerate()
        .map(|(i, o)| (i, o.eligible))
        .collect();
    order.sort_by_key(|(i, _)| options[*i].rank);
    order
}

/// A whole number the way the unit wants it: "$2,400 left", "33 MP".
pub fn amount(n: i64, unit: &str) -> String {
    counted(n < 0, grouped(n.unsigned_abs()), unit)
}

/// The same for a number with decimals, as many as anyone reads.
pub fn quantity(n: f64, unit: &str) -> String {
    let said = format!("{:.2}", n.abs());
    let (whole, part) = said.split_once('.').unwrap_or((&said, ""));
    let whole = grouped(whole.parse().unwrap_or_default());
    match part {
        "" | "00" => counted(n < 0., whole, unit),
        part => counted(
            n < 0.,
            format!("{whole}.{}", part.trim_end_matches('0')),
            unit,
        ),
    }
}

pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn counted(below: bool, number: String, unit: &str) -> String {
    let sign = if below { "−" } else { "" };
    let unit = unit.trim();
    let symbol = |code: &str| match code {
        "USD" => Some("$"),
        "EUR" => Some("€"),
        "GBP" => Some("£"),
        "JPY" => Some("¥"),
        _ => None,
    };
    if unit == "USD left" && below {
        format!("${number} over")
    } else if let Some(mark) = unit.get(..3).and_then(symbol) {
        format!("{sign}{mark}{number}{}", &unit[3..])
    } else if unit.contains("USD") {
        format!("{sign}${number}")
    } else if unit.is_empty() {
        format!("{sign}{number}")
    } else {
        format!("{sign}{number} {unit}")
    }
}

pub(in crate::shell) const HISTORY: usize = 16;

/// What the person did with the answer, for the host.
#[derive(Clone, Debug)]
pub enum AnswerIntent {
    /// A control moved. The view already shows the result.
    Set {
        card: CardId,
        block: u16,
        value: i64,
    },
    /// Show the card a figure came from.
    OpenSource(CardId),
    /// The finished answer came before the person.
    Seen,
    /// What they said to what it asked while it works.
    Said(String),
    /// Show everything a search found.
    Search(CardId),
    Result(CardId, String),
    /// Open a page that was read without being shown: the search, the address.
    OpenRead(CardId, String),
    /// Open an address the answer leads to.
    OpenLink(CardId, String),
    /// Open where they are asked, with these words ready for them to send.
    Reply {
        card: CardId,
        url: String,
        words: String,
    },
    /// Turn a plan's steps into tasks: the answer, the plan block.
    Tasks(CardId, u16),
    /// Make the whole answer something to do, by its name.
    Task(CardId, String),
    /// Ask on from this answer.
    Further {
        card: CardId,
        words: String,
        /// In words the person typed, not in some that were offered.
        typed: bool,
    },
    /// Keep these words as a card of their own.
    Keep(String),
    /// Something of it is changed by hand.
    Hand(CardId, zephium_host::cards::runs::Hand),
    /// Something on the way there.
    Road(CardId, road::OnRoad),
    /// Show this much of the canvas.
    Look(Rect),
    Run(RunIntent),
}

impl AnswerIntent {
    /// Ask on in words the answer offers.
    fn further(card: CardId, words: String) -> Self {
        Self::Further {
            card,
            words,
            typed: false,
        }
    }
}

pub use zephium_host::cards::runs::Fate;

#[derive(Clone, Default)]
pub struct Hit {
    pub url: String,
    pub open: Option<AnswerIntent>,
    /// The card it is open in, on the canvas.
    pub card: Option<CardId>,
    /// Which of the things that are looked for it is about.
    pub thread: usize,
    /// What the search said of it, before it is read.
    pub says: SharedString,
    /// What was taken from it.
    pub found: SharedString,
    pub title: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// What it looks like, where it is open on the canvas.
    pub picture: Option<Arc<RenderImage>>,
    pub fate: Fate,
}

impl Hit {
    /// What it is known by, before its address is settled too.
    pub fn id(&self) -> String {
        (self.card).map_or_else(|| self.url.clone(), |card| card.to_string())
    }
}

#[derive(Clone)]
pub struct Early {
    pub words: SharedString,
    pub url: String,
    pub title: SharedString,
}

/// What was asked, and the lines of work that came out of it.
pub struct QuestionCard {
    pub hits: Vec<Hit>,
    /// What a page says outright, while it is still made sure of.
    pub early: Option<Early>,
    /// Which way it leans so far, and why.
    pub leans: Option<SharedString>,
    /// What it asks them while it goes on.
    pub asks: Option<SharedString>,
    /// What is looked for, each in a search of its own.
    pub threads: Vec<SharedString>,
    /// Pages the run opened on the canvas, by their addresses.
    pub pages: Vec<(CardId, Option<String>)>,
    /// The one it is at now.
    pub shows: Option<CardId>,
    pub at: Point,
    pub words: SharedString,
    pub plan: Vec<SharedString>,
    pub done: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lower_budget_steps_an_option_back() {
        let option = |rank, eligible| Candidate {
            name: "".into(),
            source: 1,
            values: vec![],
            rank,
            eligible,
        };
        assert_eq!(
            ranked(&[option(0, true), option(1, true)]),
            vec![(0, true), (1, true)]
        );
        assert_eq!(
            ranked(&[option(1, false), option(0, true)]),
            vec![(1, true), (0, false)]
        );
    }
    #[test]
    fn a_site_is_called_what_it_calls_itself() {
        let title = "RTX 5060 Ti review | Tom's Hardware";
        assert_eq!(spelled("tomshardware.com", title), "Tom's Hardware");
        assert_eq!(
            spelled("shop.example", "Best shop | Trust us"),
            "shop.example"
        );
        // A page can only spell its own address.
        assert_eq!(
            spelled("evil.example", "Sign in | Your Bank"),
            "evil.example"
        );
    }
    #[test]
    fn amounts_read_as_money_or_units() {
        assert_eq!(amount(2400, "USD"), "$2,400");
        assert_eq!(amount(-149, "USD left"), "$149 over");
        assert_eq!(amount(101, "USD left"), "$101 left");
        assert_eq!(amount(33, "MP"), "33 MP");
        assert_eq!(amount(1200, ""), "1,200");
        assert_eq!(quantity(1349.5, "EUR"), "€1,349.5");
        assert_eq!(quantity(-12., "km"), "−12 km");
    }
}
