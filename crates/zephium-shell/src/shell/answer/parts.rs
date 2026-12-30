//! The parts of an answer, each drawn in a file of its own: what it is
//! called, what it shows, and which pages it rests on.

use zephium_ui::parts::answer::{self as look, Act};

use super::layer::{AnswerLayer, Sight};
use super::*;

mod chart;
mod comparison;
mod control;
mod diagram;
mod excerpt;
mod figures;
mod image;
mod plan;
mod table;
mod text;
mod world;

pub(super) use control::named;
pub(super) use image::still;
pub(in crate::shell) use image::{ground, photograph};
pub(super) use table::empty;

/// A part, ready to be placed.
pub(super) struct Drawn {
    pub name: SharedString,
    pub body: AnyElement,
    /// The pages it rests on, where it does not name them itself.
    pub cites: Vec<Cite>,
    /// What can be done with it, beside its name.
    pub act: Option<AnyElement>,
}

impl Drawn {
    fn new(name: impl Into<SharedString>, body: impl IntoElement) -> Self {
        Self {
            name: name.into(),
            body: body.into_any_element(),
            cites: Vec::new(),
            act: None,
        }
    }
    fn from(mut self, cites: Vec<Cite>) -> Self {
        self.cites = cites;
        self
    }
}

impl AnswerLayer {
    /// A part `width` wide, in the canvas's own measure.
    pub(super) fn part(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let id = block.id;
        match &block.part {
            Part::Text {
                title,
                text,
                sources,
                ..
            } => Some(self.text(id, title, text, sources, sight)),
            Part::Table { .. } => self.table(block, sight, cx),
            Part::Chart { .. } => self.chart(block, sight, cx),
            Part::Comparison { .. } => self.comparison(doc, block, sight, cx),
            Part::Plan { .. } => self.plan(doc, block, sight, cx),
            Part::Diagram { .. } => self.diagram(block, width, sight, cx),
            Part::Image { .. } => self.image(block, width, sight),
            Part::Excerpt { quote, source } => Some(self.excerpt(quote, *source, sight, cx)),
            Part::Figures { items } => {
                let figures = self.figures(id, items, width, sight, cx);
                Some(Drawn::new("", figures))
            }
            Part::Control {
                label,
                input,
                value,
            } => Some(Drawn::new(
                "",
                self.control(id, label, input, *value, sight, cx),
            )),
            Part::Pair(pair) => Some(self.pair(id, pair, sight, cx)),
            Part::Listing(item) => {
                let list = [(id, item.clone())];
                Some(Drawn::new("", self.listings(doc, &list, width, sight, cx)))
            }
            Part::Day { date, events } => Some(self.day(id, date, events, sight, cx)),
            Part::Letter {
                to, subject, body, ..
            } => Some(self.letter(id, (to, subject, body), sight, cx)),
            // The page is laid out as a whole.
            Part::Written(_) => None,
        }
    }
}

/// The pages a part rests on.
pub(super) fn cited(part: &Part) -> Vec<Cite> {
    match part {
        Part::Figures { items } => items.iter().filter_map(|i| i.2).collect(),
        Part::Diagram { nodes, .. } => nodes.iter().filter_map(|n| n.source).collect(),
        Part::Text { sources, .. } | Part::Table { sources, .. } => sources.clone(),
        Part::Chart { points, .. } => points.iter().map(|p| p.1).collect(),
        Part::Image { source, .. } | Part::Excerpt { source, .. } => vec![*source],
        Part::Comparison { options, .. } => options.iter().map(|o| o.source).collect(),
        Part::Plan { items, .. } => items.iter().map(|i| i.1).collect(),
        Part::Pair(pair) => pair.source.into_iter().collect(),
        Part::Listing(item) => vec![item.source],
        Part::Day { events, .. } => events.iter().filter_map(|e| e.source).collect(),
        Part::Letter { source, .. } => source.iter().copied().collect(),
        Part::Written(section) => super::written::cites(section),
        Part::Control { .. } => vec![],
    }
}

/// "eur left" as a heading would have it.
pub(super) fn capital(s: &str) -> String {
    // "iOS" and "macOS" are written as they are.
    let first = s.split(' ').next().unwrap_or(s);
    if first.chars().skip(1).any(char::is_uppercase) {
        return s.to_owned();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}
