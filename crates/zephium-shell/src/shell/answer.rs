//! The agent's answer, drawn on the canvas as a document of live parts, and a
//! run at work: what it reads, what it does there, and how to steer it.
//!
//! The view mirrors the core's answer blocks. Calculated values carry their
//! small formula, so moving a control recalculates at once; the host's own
//! render replaces the view when it arrives.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::StyledImage as _;
use gpui::{
    canvas, div, px, AnyElement, AppContext as _, Context, Entity, EventEmitter, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::InputState;
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::look::{radius, size, space, text, Elevation, Look};
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::search::{lines_element, source_line, Ink, Z};
use super::Shell;
use crate::model::{CanvasBounds, CardId};

mod compose;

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
}

/// One step of a calculation, read left to right on a stack.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Num(i64),
    /// The value of the control block with this id.
    Control(u16),
    /// A row's number for the field at this place.
    Field(usize),
    Add,
    Sub,
    Mul,
    Div,
    Le,
    Eq,
    If,
}

pub type Calc = Vec<Op>;

/// Runs a calculation; `None` when it does not add up.
pub fn eval(calc: &[Op], controls: &HashMap<u16, i64>, fields: &[Option<i64>]) -> Option<i64> {
    let mut stack: Vec<i64> = Vec::with_capacity(calc.len());
    for op in calc {
        let n = match op {
            Op::Num(n) => *n,
            Op::Control(id) => *controls.get(id)?,
            Op::Field(i) => (*fields.get(*i)?)?,
            Op::If => {
                let no = stack.pop()?;
                let yes = stack.pop()?;
                if stack.pop()? != 0 {
                    yes
                } else {
                    no
                }
            }
            _ => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                match op {
                    Op::Add => a.checked_add(b)?,
                    Op::Sub => a.checked_sub(b)?,
                    Op::Mul => a.checked_mul(b)?,
                    Op::Div => a.checked_div(b)?,
                    Op::Le => i64::from(a <= b),
                    Op::Eq => i64::from(a == b),
                    _ => return None,
                }
            }
        };
        stack.push(n);
    }
    (stack.len() == 1).then(|| stack[0])
}

#[derive(Clone)]
pub enum Cell {
    Text(SharedString),
    Observed(SharedString, Cite),
    Calc(Calc),
    /// A row heading.
    Label(SharedString),
}

#[derive(Clone)]
pub enum InputKind {
    Number { min: i64, max: i64 },
    Choice(Vec<SharedString>),
    Range { min: i64, max: i64, step: i64 },
}

/// One option of a comparison.
#[derive(Clone)]
pub struct Candidate {
    pub name: SharedString,
    pub source: Cite,
    /// The value of each field as the page wrote it.
    pub values: Vec<SharedString>,
    /// The same values as numbers, where they are numbers.
    pub numbers: Vec<Option<i64>>,
    pub eligible: Calc,
    pub score: Calc,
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
        points: Vec<(SharedString, Cite, Calc)>,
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
}

impl AnswerView {
    fn source(&self, n: Cite) -> Option<&Source> {
        self.sources.get(usize::from(n).checked_sub(1)?)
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

/// The options of a comparison, best first: those within the limits by
/// score, then those outside them. Same scores keep their order.
pub fn ranked(options: &[Candidate], controls: &HashMap<u16, i64>) -> Vec<(usize, bool)> {
    let mut rows: Vec<(usize, bool, i64)> = options
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let fits = eval(&o.eligible, controls, &o.numbers).is_some_and(|n| n != 0);
            let score = eval(&o.score, controls, &o.numbers).unwrap_or(i64::MIN);
            (i, fits, score)
        })
        .collect();
    rows.sort_by_key(|&(_, fits, score)| std::cmp::Reverse((fits, score)));
    rows.into_iter().map(|(i, fits, _)| (i, fits)).collect()
}

/// A whole number the way the unit wants it: "$2,400 left", "33 MP".
pub fn amount(n: i64, unit: &str) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if n < 0 { "−" } else { "" };
    let unit = unit.trim();
    let symbol = |code: &str| match code {
        "USD" => Some("$"),
        "EUR" => Some("€"),
        "GBP" => Some("£"),
        "JPY" => Some("¥"),
        _ => None,
    };
    if unit == "USD left" && n < 0 {
        format!("${grouped} over")
    } else if let Some(mark) = unit.get(..3).and_then(symbol) {
        format!("{sign}{mark}{grouped}{}", &unit[3..])
    } else if unit.contains("USD") {
        format!("{sign}${grouped}")
    } else if unit.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped} {unit}")
    }
}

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
    Result(CardId, String),
    /// Open a page that was read without being shown: the search, the address.
    OpenRead(CardId, String),
    Rewrite(CardId),
    /// Turn a plan's steps into tasks: the answer, the plan block.
    Tasks(CardId, u16),
}

const ROW: f32 = 58.;
/// A search the run made, as drawn beside its question.
pub const FINDINGS_W: f32 = 480.;
pub const FINDINGS_H: f32 = 320.;
/// Results a search card lists; the rest count as read.
pub const FINDINGS_HITS: usize = 6;
/// Rows and bars moving to new values settle like a pane.
const MOVE: Duration = Duration::from_millis(260);
/// A part of an answer arriving.
const ARRIVE: Duration = zephium_ui::motion::REVEAL;

pub(super) struct Findings {
    pub card: CardId,
    pub at: Point,
    pub query: SharedString,
    pub status: SharedString,
    pub hits: Vec<Hit>,
    /// Results read beyond the ones shown.
    pub more: usize,
}

/// What became of a search result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Found,
    Reading,
    Read,
    Failed,
}

pub(super) struct Hit {
    pub url: String,
    pub key: String,
    pub title: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub fate: Fate,
}

pub(super) struct QuestionCard {
    pub searches: Vec<Findings>,
    /// Pages the run opened on the canvas.
    pub pages: Vec<CardId>,
    pub at: Point,
    pub words: SharedString,
    pub plan: Vec<SharedString>,
    pub done: bool,
}

/// The answer drawn over the canvas, in world space.
pub struct AnswerLayer {
    pub(super) question: Option<QuestionCard>,
    canvas: Entity<Canvas>,
    look: Look,
    pub(super) doc: Option<(AnswerView, Point)>,
    pub(super) written: HashMap<u16, i64>,
    pub(super) picks: HashMap<u16, Option<Cite>>,
    cards: HashMap<CardId, Rect>,
    arrived: HashMap<u16, Instant>,
    /// Comparison rows on their way from an earlier place: block, option, from.
    moving: HashMap<(u16, usize), (f32, Instant)>,
    /// Chart values on their way from earlier ones.
    bars: HashMap<u16, (Vec<f32>, Instant)>,
    hover: Option<Cite>,
    track: HashMap<u16, Arc<std::sync::Mutex<gpui::Bounds<gpui::Pixels>>>>,
    /// Site icons tuned to the appearance they are drawn on.
    icons: super::icons::Icons,
    /// The composition's size in canvas units, as last laid out.
    extent: Arc<std::sync::Mutex<Option<Point>>>,
    /// Plans already turned into tasks.
    made: std::collections::HashSet<u16>,
}

impl EventEmitter<AnswerIntent> for AnswerLayer {}

impl AnswerLayer {
    pub fn new(canvas: Entity<Canvas>, look: Look, cx: &mut Context<Self>) -> Self {
        cx.observe(&canvas, |_, _, cx| cx.notify()).detach();
        Self {
            canvas,
            look,
            doc: None,
            question: None,
            written: Default::default(),
            picks: Default::default(),
            cards: HashMap::new(),
            arrived: HashMap::new(),
            moving: HashMap::new(),
            bars: HashMap::new(),
            hover: None,
            track: HashMap::new(),
            icons: Default::default(),
            extent: Default::default(),
            made: Default::default(),
        }
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.doc.is_none() && self.question.is_none()
    }

    fn place(&self) -> Option<(CardId, Point)> {
        self.doc.as_ref().map(|(v, at)| (v.card, *at))
    }

    /// Where the answer's source cards are, so a figure can point at its own.
    pub fn set_cards(&mut self, cards: HashMap<CardId, Rect>, cx: &mut Context<Self>) {
        self.cards = cards;
        cx.notify();
    }

    /// Shows an answer with its top left at `at`, or none. Parts already
    /// shown keep their place; new ones join the end.
    pub fn set_answer(&mut self, doc: Option<(AnswerView, Point)>, cx: &mut Context<Self>) {
        let now = Instant::now();
        match &doc {
            Some((view, _)) => {
                let first = self.doc.is_none() || self.look.reduce_motion;
                for b in &view.blocks {
                    self.arrived
                        .entry(b.id)
                        .or_insert(if first { now - ARRIVE } else { now });
                }
            }
            None => {
                self.question = None;
                self.track.clear();
                self.hover = None;
                self.written.clear();
                self.picks.clear();
                self.arrived.clear();
                self.moving.clear();
                self.bars.clear();
                self.made.clear();
                if let Ok(mut e) = self.extent.lock() {
                    *e = None;
                }
            }
        }
        if let (Some((old, _)), Some((new, _))) = (self.doc.take(), &doc) {
            self.note_moves(&old, new, now);
        }
        self.doc = doc;
        cx.notify();
    }

    /// The answer's extent on the canvas, for the camera.
    pub fn bounds(&self) -> Option<Rect> {
        let (_, at) = self.doc.as_ref()?;
        let size = self.extent();
        Some(Rect::new(at.x, at.y, size.x, size.y))
    }

    /// Remembers where rows and bars were, so they travel to where they go.
    fn note_moves(&mut self, old: &AnswerView, new: &AnswerView, now: Instant) {
        if self.look.reduce_motion {
            return;
        }
        let (oc, nc) = (old.controls(), new.controls());
        for b in &new.blocks {
            let Some(before) = old.blocks.iter().find(|o| o.id == b.id) else {
                continue;
            };
            match (&before.part, &b.part) {
                (Part::Comparison { options: a, .. }, Part::Comparison { options, .. }) => {
                    let was = row_tops(&ranked(a, &oc));
                    let is = row_tops(&ranked(options, &nc));
                    for (i, y) in is {
                        if let Some(&(_, from)) = was.iter().find(|(j, _)| *j == i)
                            && (from - y).abs() > 0.5
                        {
                            let from = self.row_now(b.id, i, from);
                            self.moving.insert((b.id, i), (from, now));
                        }
                    }
                }
                (Part::Chart { points: a, .. }, Part::Chart { .. }) => {
                    let was: Vec<f32> = a
                        .iter()
                        .map(|(_, _, c)| eval(c, &oc, &[]).unwrap_or(0) as f32)
                        .collect();
                    let was = self.bars_now(b.id).unwrap_or(was);
                    self.bars.insert(b.id, (was, now));
                }
                _ => {}
            }
        }
    }

    fn row_now(&self, block: u16, i: usize, settled: f32) -> f32 {
        settled
            + self.moving.get(&(block, i)).map_or(0., |(from, at)| {
                let t = ease(at.elapsed().as_secs_f32() / MOVE.as_secs_f32());
                (from - settled) * (1. - t)
            })
    }

    fn bars_now(&self, block: u16) -> Option<Vec<f32>> {
        let (from, at) = self.bars.get(&block)?;
        (at.elapsed() < MOVE).then(|| from.clone())
    }

    pub(super) fn set_control(&mut self, block: u16, value: i64, cx: &mut Context<Self>) {
        let Some((view, at)) = self.doc.clone() else {
            return;
        };
        if self.written.is_empty() {
            self.written = view.controls();
        }
        let mut next = view.clone();
        let mut changed = false;
        for b in &mut next.blocks {
            if b.id == block
                && let Part::Control { value: v, .. } = &mut b.part
                && *v != value
            {
                *v = value;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let card = view.card;
        self.set_answer(Some((next, at)), cx);
        cx.emit(AnswerIntent::Set { card, block, value });
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Where each comparison row sits, in rank order: options within the limits,
/// then a caption, then those outside them.
fn row_tops(order: &[(usize, bool)]) -> Vec<(usize, f32)> {
    let mut y = 0.;
    let mut out = Vec::new();
    let mut crossed = false;
    for &(i, fits) in order {
        if !fits && !crossed {
            crossed = true;
            if y > 0. {
                y += 36.;
            }
        }
        out.push((i, y));
        y += ROW;
    }
    out
}

fn comparison_height(order: &[(usize, bool)]) -> f32 {
    let split = order.iter().any(|o| o.1) && order.iter().any(|o| !o.1);
    order.len() as f32 * ROW + if split { 36. } else { 0. }
}

/// A part's height for placing the answer; the document itself flows.
pub fn part_height(part: &Part) -> f32 {
    let cites = 8. + 24.;
    match part {
        Part::Text { text, .. } => (text.len() as f32 / 72.).ceil().max(1.) * 21. + cites,
        Part::Table { rows, .. } => 28. + rows.len() as f32 * 40. + 12. + 24.,
        Part::Chart { points, .. } => 24. + points.len() as f32 * 40.,
        Part::Image { .. } => (compose::PARTS_W - 56.) * 0.56 + 8. + 32.,
        Part::Figures { .. } => 64.,
        Part::Diagram { nodes, .. } => 40. + (nodes.len() as f32 / 3.).ceil() * 74.,
        Part::Excerpt { quote, .. } => (quote.len() as f32 / 66.).ceil().max(1.) * 21. + cites,
        Part::Comparison { options, .. } => 22. + 6. + options.len() as f32 * ROW + 36.,
        Part::Plan { items, .. } => items.len() as f32 * 34. + 6. + 24.,
        Part::Control { .. } => 90.,
    }
}

impl Render for AnswerLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().top_0().left_0().size_full();
        let (camera, view): (Camera, Rect) = {
            let c = self.canvas.read(cx);
            (c.camera(), c.viewport())
        };
        if view.size.x < 1. {
            return root;
        }
        let look = self.look;
        let p = look.palette;
        let z = Z(camera.zoom());
        let ink = Ink { look, z };
        let screen = |r: Rect| {
            let s = camera.project(r, view);
            Rect::new(
                s.origin.x - view.origin.x,
                s.origin.y - view.origin.y,
                s.size.x,
                s.size.y,
            )
        };
        let viewport = Rect::new(0., 0., view.size.x, view.size.y);
        let surface = |el: gpui::Div, r: Pixels| {
            el.rounded(z.of(r))
                .bg(p.surface.content)
                .border_1()
                .border_color(look.edge())
                .shadow(look.depth(Elevation::Flat))
        };
        let mut kids: Vec<AnyElement> = Vec::new();
        if let Some(q) = &self.question {
            let frame = screen(Rect::new(q.at.x, q.at.y, 360., 340.));
            if frame.overlaps(viewport) {
                kids.push(
                    surface(div(), radius::WINDOW)
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .p(z.of(space::S20))
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S8))
                        .child(ink.step(
                            if q.done { "Answer ready" } else { "Question" },
                            text::CALLOUT,
                            1,
                            if q.done { p.status.positive } else { p.link },
                            FontWeight::MEDIUM,
                        ))
                        .child(ink.step(
                            q.words.clone(),
                            text::TITLE2,
                            4,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .when(!q.plan.is_empty(), |el| {
                            el.child(div().my(z.of(space::S4)).h(px(1.)).bg(p.separator))
                        })
                        .children(q.plan.iter().enumerate().map(|(i, step)| {
                            div()
                                .flex()
                                .gap(z.of(space::S8))
                                .items_baseline()
                                .child(div().w(z.of(space::S16)).child(ink.step(
                                    format!("{}", i + 1),
                                    text::CALLOUT,
                                    1,
                                    p.text.tertiary,
                                    FontWeight::MEDIUM,
                                )))
                                .child(div().flex_1().min_w_0().child(ink.step(
                                    step.clone(),
                                    text::BODY,
                                    2,
                                    p.text.secondary,
                                    FontWeight::NORMAL,
                                )))
                        }))
                        .into_any_element(),
                );
            }
            for search in &q.searches {
                let frame = screen(Rect::new(search.at.x, search.at.y, FINDINGS_W, FINDINGS_H));
                if !frame.overlaps(viewport) {
                    continue;
                }
                let card = search.card;
                let read =
                    search.hits.iter().filter(|h| h.fate == Fate::Read).count() + search.more;
                kids.push(
                    surface(div(), radius::WINDOW)
                        .id(zephium_ui::element_id(
                            b"rsch",
                            u128::from_be_bytes(card.bytes()),
                        ))
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .h(px(frame.size.y))
                        .overflow_hidden()
                        .p(z.of(space::S16))
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S2))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(z.of(space::S6))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(z.of(space::S6))
                                        .child(
                                            Icon::new(IconName::Search)
                                                .size(z.of(size::ICON_SMALL))
                                                .color(p.link),
                                        )
                                        .child(ink.step(
                                            search.status.clone(),
                                            text::CALLOUT,
                                            1,
                                            p.link,
                                            FontWeight::MEDIUM,
                                        )),
                                )
                                .when(read > 0, |el| {
                                    el.child(ink.step(
                                        if read == 1 {
                                            "Read 1".to_string()
                                        } else {
                                            format!("Read {read}")
                                        },
                                        text::CALLOUT,
                                        1,
                                        p.text.tertiary,
                                        FontWeight::NORMAL,
                                    ))
                                }),
                        )
                        .child(div().pb(z.of(space::S6)).child(ink.step(
                            search.query.clone(),
                            text::TITLE3,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        )))
                        .children(search.hits.iter().enumerate().map(|(i, hit)| {
                            let key = hit.key.clone();
                            let other = key.clone();
                            let icon = hit
                                .icon
                                .clone()
                                .map(|icon| self.icons.tune(icon, look.is_dark()));
                            let (mark, color) = match hit.fate {
                                Fate::Found => (None, p.text.secondary),
                                Fate::Reading => (Some(p.accent), p.text.primary),
                                Fate::Read => (Some(p.status.positive), p.text.primary),
                                Fate::Failed => (Some(p.control.border), p.text.tertiary),
                            };
                            div()
                                .id(("result", i))
                                .cursor_pointer()
                                .role(gpui::Role::Link)
                                .aria_label(hit.title.clone())
                                .tab_index(0)
                                .flex()
                                .items_center()
                                .gap(z.of(space::S8))
                                .h(z.u(30.))
                                .mx(z.of(-space::S6))
                                .px(z.of(space::S6))
                                .rounded(z.of(radius::CONTROL))
                                .hover(|el| el.bg(p.control.fill))
                                .focus(|el| el.bg(p.control.fill))
                                .child(div().flex_none().child(ink.site_mark(
                                    icon,
                                    &hit.site,
                                    size::ICON_SMALL,
                                )))
                                .child(div().flex_1().min_w_0().child(ink.step(
                                    hit.title.clone(),
                                    text::BODY,
                                    1,
                                    color,
                                    FontWeight::NORMAL,
                                )))
                                .child(
                                    div()
                                        .flex_none()
                                        .size(z.u(7.))
                                        .rounded_full()
                                        .when_some(mark, |el, c| el.bg(c)),
                                )
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(AnswerIntent::Result(card, key.clone()))
                                }))
                                .on_key_down(cx.listener(
                                    move |_, e: &gpui::KeyDownEvent, _, cx| {
                                        if e.keystroke.key == "enter" {
                                            cx.stop_propagation();
                                            cx.emit(AnswerIntent::Result(card, other.clone()));
                                        }
                                    },
                                ))
                        }))
                        .into_any_element(),
                );
            }
        }
        if let Some(links) = self.links(&screen) {
            kids.insert(0, links);
        }
        let Some(paper) = self.bounds() else {
            return root.children(kids);
        };
        if !screen(paper).overlaps(viewport) && self.hover.is_none() {
            return root.children(kids);
        }
        let Some((doc, _)) = &self.doc else {
            return root.children(kids);
        };
        let doc = doc.clone();
        let ps = screen(paper);

        // The figure being pointed at leads to its card.
        if let Some(target) = self.hover.and_then(|n| doc.source(n)).and_then(|s| s.card)
            && let Some(card) = self.cards.get(&target)
        {
            let cs = screen(*card);
            kids.push(
                div()
                    .absolute()
                    .size_full()
                    .child(lines_element(
                        source_line(
                            ps,
                            cs,
                            self.cards
                                .iter()
                                .filter(|(id, _)| **id != target && **id != doc.card)
                                .map(|(_, r)| screen(*r)),
                            p.accent,
                        )
                        .into_iter()
                        .collect(),
                    ))
                    .into_any_element(),
            );
            kids.push(
                div()
                    .absolute()
                    .left(px(cs.origin.x - 4.))
                    .top(px(cs.origin.y - 4.))
                    .w(px(cs.size.x + 8.))
                    .h(px(cs.size.y + 8.))
                    .rounded(z.of(radius::WINDOW))
                    .border_2()
                    .border_color(p.accent)
                    .into_any_element(),
            );
        }

        let (answer, busy) = self.compose(&doc, ps, &ink, cx);
        kids.push(answer);
        if busy {
            window.request_animation_frame();
        }
        root.children(kids)
    }
}

fn cited(part: &Part) -> Vec<Cite> {
    match part {
        Part::Figures { items } => items.iter().filter_map(|i| i.2).collect(),
        Part::Diagram { nodes, .. } => nodes.iter().filter_map(|n| n.source).collect(),
        Part::Text { sources, .. } | Part::Table { sources, .. } => sources.clone(),
        Part::Chart { points, .. } => points.iter().map(|p| p.1).collect(),
        Part::Image { source, .. } | Part::Excerpt { source, .. } => vec![*source],
        Part::Comparison { options, .. } => options.iter().map(|o| o.source).collect(),
        Part::Plan { items, .. } => items.iter().map(|i| i.1).collect(),
        Part::Control { .. } => vec![],
    }
}

impl AnswerLayer {
    /// The sites behind these citations, each once, in the order first cited.
    fn sites(&self, doc: &AnswerView, list: &[Cite]) -> Vec<(SharedString, Vec<Cite>)> {
        let mut out: Vec<(SharedString, Vec<Cite>)> = Vec::new();
        let mut list = list.to_vec();
        list.sort_unstable();
        list.dedup();
        for n in list {
            let Some(s) = doc.source(n) else {
                continue;
            };
            match out.iter_mut().find(|(site, _)| *site == s.site) {
                Some((_, cites)) => cites.push(n),
                None => out.push((s.site.clone(), vec![n])),
            }
        }
        out
    }

    /// Where a part came from: one mark per site, with its icon and name.
    /// Each leads to the first page read there; more pages say how many.
    fn cites(
        &self,
        doc: &AnswerView,
        list: &[Cite],
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        div()
            .flex()
            .flex_wrap()
            .gap(z.of(space::S6))
            .children(self.sites(doc, list).into_iter().enumerate().filter_map(
                |(i, (site, cites))| {
                    let first = *cites.first()?;
                    let s = doc.source(first)?;
                    let lit = self.hover.is_some_and(|h| cites.contains(&h));
                    let card = s.card;
                    let icon = s
                        .icon
                        .clone()
                        .map(|icon| self.icons.tune(icon, look.is_dark()));
                    let label: SharedString = if cites.len() > 1 {
                        format!("Sources from {site}: {} pages", cites.len()).into()
                    } else {
                        format!("Source: {site}").into()
                    };
                    Some(
                        div()
                            .id(("cite", (first as u64) << 8 | i as u64))
                            .role(gpui::Role::Link)
                            .aria_label(label)
                            .when(card.is_some(), |el| {
                                el.tab_index(0)
                                    .focus_visible(move |el| el.shadow(look.focus_ring()))
                                    .on_key_down(cx.listener(
                                        move |_, e: &gpui::KeyDownEvent, _, cx| {
                                            if e.keystroke.key == "enter"
                                                && let Some(id) = card
                                            {
                                                cx.stop_propagation();
                                                cx.emit(AnswerIntent::OpenSource(id));
                                            }
                                        },
                                    ))
                            })
                            .h(z.of(size::CONTROL))
                            .pl(z.of(space::S6))
                            .pr(z.of(space::S8))
                            .rounded(z.of(radius::CONTROL))
                            .flex()
                            .items_center()
                            .gap(z.of(space::S6))
                            .bg(if lit { p.accent_tint } else { p.control.fill })
                            .when(card.is_some(), |el| el.cursor_pointer())
                            .child(ink.site_mark(icon, &site, size::ICON_SMALL))
                            .child(ink.step(
                                site.clone(),
                                text::CALLOUT,
                                1,
                                if lit { p.link } else { p.text.secondary },
                                FontWeight::MEDIUM,
                            ))
                            .when(cites.len() > 1, |el| {
                                el.child(ink.step(
                                    cites.len().to_string(),
                                    text::CALLOUT,
                                    1,
                                    p.text.tertiary,
                                    FontWeight::NORMAL,
                                ))
                            })
                            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                                let next = on.then_some(first);
                                if this.hover != next && (*on || this.hover == Some(first)) {
                                    this.hover = next;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if let Some(card) = card {
                                    cx.emit(AnswerIntent::OpenSource(card));
                                }
                            })),
                    )
                },
            ))
            .into_any_element()
    }

    fn control(
        &mut self,
        id: u16,
        label: &SharedString,
        input: &InputKind,
        value: i64,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ink.look.palette;
        let z = ink.z;
        let currency = ["USD", "EUR", "GBP"]
            .into_iter()
            .find(|c| label.contains(c))
            .or_else(|| label.contains('$').then_some("USD"))
            .or_else(|| label.contains('€').then_some("EUR"))
            .or_else(|| label.contains('£').then_some("GBP"));
        let name: SharedString = label
            .replace(['(', ')'], " ")
            .replace(currency.unwrap_or("\u{0}"), "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .into();
        let shown = match input {
            InputKind::Choice(labels) => labels
                .get(value.max(0) as usize)
                .cloned()
                .unwrap_or_default(),
            _ => amount(value, currency.unwrap_or("")).into(),
        };
        let choice = matches!(input, InputKind::Choice(_));
        let top = div()
            .flex()
            .items_baseline()
            .justify_between()
            .gap(z.of(space::S12))
            .child(ink.step(
                name.clone(),
                text::BODY,
                1,
                p.text.secondary,
                FontWeight::MEDIUM,
            ))
            .when(!choice, |el| {
                el.child(ink.step(shown, text::TITLE2, 1, p.text.primary, FontWeight::SEMIBOLD))
            });
        let body: AnyElement = match input {
            // Segments drawn at the canvas's zoom, so they stay the
            // answer's size wherever the camera is.
            InputKind::Choice(labels) => {
                let look = ink.look;
                let chosen = value.max(0) as usize;
                div()
                    .id(("answer-choice", id as u64))
                    .role(gpui::Role::RadioGroup)
                    .aria_label(name.clone())
                    .flex()
                    .p(z.u(3.))
                    .gap(z.u(3.))
                    .rounded(z.of(radius::BUTTON))
                    .bg(p.control.fill)
                    .children(labels.iter().enumerate().map(|(i, label)| {
                        let on = i == chosen;
                        div()
                            .id(("answer-segment", (id as u64) << 8 | i as u64))
                            .role(gpui::Role::RadioButton)
                            .aria_label(label.clone())
                            .tab_index(0)
                            .flex_1()
                            .min_w_0()
                            .h(z.of(size::CONTROL_LARGE))
                            .px(z.of(space::S8))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(z.of(radius::CONTROL))
                            .cursor_pointer()
                            .when(on, |el| {
                                el.bg(p.surface.content).shadow(look.depth(Elevation::Flat))
                            })
                            .when(!on, |el| el.hover(|el| el.bg(p.control.fill)))
                            .focus_visible(move |el| el.shadow(look.focus_ring()))
                            .child(ink.step(
                                label.clone(),
                                text::BODY,
                                1,
                                if on { p.text.primary } else { p.text.secondary },
                                FontWeight::MEDIUM,
                            ))
                            .on_click(
                                cx.listener(move |l, _, _, cx| l.set_control(id, i as i64, cx)),
                            )
                            .on_key_down(cx.listener(move |l, e: &gpui::KeyDownEvent, _, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    l.set_control(id, i as i64, cx)
                                }
                            }))
                    }))
                    .into_any_element()
            }
            InputKind::Number { min, max } => self.track(id, (*min, *max, 1), value, ink, cx),
            InputKind::Range { min, max, step } => {
                self.track(id, (*min, *max, (*step).max(1)), value, ink, cx)
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(z.of(space::S8))
            .p(z.of(space::S16))
            .rounded(z.of(radius::WINDOW))
            .bg(p.surface.content)
            .border_1()
            .border_color(ink.look.edge())
            .shadow(ink.look.depth(Elevation::Flat))
            .child(top)
            .child(body)
            .into_any_element()
    }

    /// A track to drag along, drawn as the kit's slider. Every step is a
    /// place to land.
    fn track(
        &mut self,
        id: u16,
        (min, max, step): (i64, i64, i64),
        value: i64,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let span = max.abs_diff(min).max(1);
        let f = (value.abs_diff(min) as f32 / span as f32).clamp(0., 1.);
        let bounds = self
            .track
            .entry(id)
            .or_insert_with(|| Arc::new(std::sync::Mutex::new(gpui::Bounds::default())))
            .clone();
        let set = bounds.clone();
        let pick = move |x: gpui::Pixels| -> Option<i64> {
            let b = *bounds.lock().ok()?;
            let w = f32::from(b.size.width);
            if w < 1. {
                return None;
            }
            let f = (f32::from(x - b.origin.x) / w).clamp(0., 1.);
            let steps = max.abs_diff(min) / step as u64;
            let offset = ((f64::from(f) * span as f64 / step as f64).round() as u64).min(steps);
            Some(min.wrapping_add_unsigned(offset * step as u64))
        };
        let pick2 = pick.clone();
        let knob = 16.;
        div()
            .id(("answer-track", id as u64))
            .role(gpui::Role::Slider)
            .aria_label(
                self.doc
                    .as_ref()
                    .and_then(|(d, _)| {
                        d.blocks.iter().find_map(|b| match &b.part {
                            Part::Control { label, .. } if b.id == id => Some(label.clone()),
                            _ => None,
                        })
                    })
                    .unwrap_or_default(),
            )
            .tab_index(0)
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                let n = match e.keystroke.key.as_str() {
                    "left" | "down" => value.checked_sub(step),
                    "right" | "up" => value.checked_add(step),
                    "home" => Some(min),
                    "end" => Some(max.wrapping_sub_unsigned(max.abs_diff(min) % step as u64)),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(n) = n.filter(|n| (min..=max).contains(n)) {
                    this.set_control(id, n, cx);
                }
            }))
            .aria_numeric_value(value as f64)
            .aria_min_numeric_value(min as f64)
            .aria_max_numeric_value(max as f64)
            .relative()
            .h(z.u(20.))
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    if let Some(n) = pick(e.position.x) {
                        this.set_control(id, n, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(gpui::MouseButton::Left)
                    && let Some(n) = pick2(e.position.x)
                {
                    this.set_control(id, n, cx);
                }
            }))
            .child(
                canvas(
                    move |b, _, _| {
                        if let Ok(mut s) = set.lock() {
                            *s = b;
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(z.u(8.))
                    .left_0()
                    .w_full()
                    .h(z.u(4.))
                    .rounded_full()
                    .bg(p.control.border),
            )
            .child(
                div()
                    .absolute()
                    .top(z.u(8.))
                    .left_0()
                    .w(gpui::relative(f))
                    .h(z.u(4.))
                    .rounded_full()
                    .bg(p.accent),
            )
            .child(
                div()
                    .id(("answer-knob", id as u64))
                    .absolute()
                    .top(z.u(2.))
                    .left(gpui::relative(f))
                    .ml(z.u(-knob / 2.))
                    .size(z.u(knob))
                    .rounded_full()
                    .bg(if look.is_dark() {
                        p.text.primary
                    } else {
                        p.surface.content
                    })
                    .border_1()
                    .border_color(p.separator)
                    .shadow(look.depth(Elevation::Popover)),
            )
            .focus_visible(move |el| el.rounded(z.of(radius::CONTROL)).shadow(look.focus_ring()))
            .into_any_element()
    }

    fn comparison(
        &self,
        id: u16,
        (fields, options, order): (&[SharedString], &[Candidate], &[(usize, bool)]),
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let col = (300. / fields.len().max(1) as f32).min(150.);
        let tops = row_tops(order);
        let best = order.first().filter(|o| o.1).map(|o| o.0);
        let split = order.iter().any(|o| o.1) && order.iter().any(|o| !o.1);
        let caption_y = tops
            .iter()
            .zip(order)
            .find(|(_, o)| !o.1)
            .map(|((_, y), _)| y - 30.);
        let mut rows: Vec<AnyElement> = Vec::new();
        for ((i, settled), &(_, fits)) in tops.iter().zip(order) {
            let Some(o) = options.get(*i) else {
                continue;
            };
            let y = self.row_now(id, *i, *settled);
            let is_best = self
                .picks
                .get(&id)
                .map_or(best == Some(*i), |choice| *choice == Some(o.source));
            let rank = order.iter().position(|r| r.0 == *i).unwrap_or(0) + 1;
            let lit = self.hover == Some(o.source);
            let src = o.source;
            let source = doc.source(src);
            let card = source.and_then(|s| s.card);
            let site = source.map(|s| s.site.clone()).unwrap_or_default();
            let icon = source
                .and_then(|s| s.icon.clone())
                .map(|icon| self.icons.tune(icon, look.is_dark()));
            rows.push(
                div()
                    .id(("answer-row", (id as u64) << 16 | *i as u64))
                    .role(gpui::Role::Link)
                    .aria_label(SharedString::from(if is_best {
                        format!("{}, best fit, from {site}", o.name)
                    } else {
                        format!("{}, from {site}", o.name)
                    }))
                    .when(card.is_some(), |el| {
                        el.tab_index(0)
                            .focus_visible(move |el| el.shadow(look.focus_ring()))
                            .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                                if e.keystroke.key == "enter"
                                    && let Some(id) = card
                                {
                                    cx.stop_propagation();
                                    cx.emit(AnswerIntent::OpenSource(id));
                                }
                            }))
                    })
                    .absolute()
                    .left(z.of(-space::S12))
                    .right(z.of(-space::S12))
                    .top(z.u(y))
                    .h(z.u(ROW - 4.))
                    .px(z.of(space::S12))
                    .rounded(z.of(radius::PANEL))
                    .flex()
                    .items_center()
                    .gap(z.of(space::S12))
                    .when(is_best, |el| el.bg(p.accent_tint))
                    .when(lit && !is_best, |el| el.bg(p.control.fill))
                    .opacity(if fits { 1. } else { 0.55 })
                    .when(card.is_some(), |el| el.cursor_pointer())
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        let next = on.then_some(src);
                        if this.hover != next && (*on || this.hover == Some(src)) {
                            this.hover = next;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(card) = card {
                            cx.emit(AnswerIntent::OpenSource(card));
                        }
                    }))
                    .child(div().w(z.of(space::S16)).child(ink.step(
                        rank.to_string(),
                        text::CALLOUT,
                        1,
                        if is_best { p.link } else { p.text.tertiary },
                        FontWeight::SEMIBOLD,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(z.of(space::S2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(z.of(space::S6))
                                    .child(div().min_w_0().child(ink.step(
                                        o.name.clone(),
                                        text::TITLE3,
                                        1,
                                        if fits {
                                            p.text.primary
                                        } else {
                                            p.text.secondary
                                        },
                                        FontWeight::SEMIBOLD,
                                    )))
                                    .when(is_best, |el| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .px(z.of(space::S6))
                                                .h(z.u(18.))
                                                .rounded(z.of(radius::SMALL))
                                                .bg(p.accent)
                                                .flex()
                                                .items_center()
                                                .child(ink.step(
                                                    "Best fit",
                                                    text::SUBHEAD,
                                                    1,
                                                    gpui::white(),
                                                    FontWeight::SEMIBOLD,
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(z.of(space::S4))
                                    .child(ink.site_mark(icon, &site, px(12.)))
                                    .child(ink.step(
                                        site.clone(),
                                        text::CALLOUT,
                                        1,
                                        p.text.tertiary,
                                        FontWeight::NORMAL,
                                    )),
                            ),
                    )
                    .children(o.values.iter().map(|v| {
                        div().w(z.u(col)).flex().justify_end().child(ink.step(
                            v.clone(),
                            text::BODY,
                            2,
                            if fits {
                                p.text.primary
                            } else {
                                p.text.secondary
                            },
                            FontWeight::MEDIUM,
                        ))
                    }))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(z.of(space::S6))
            .child(
                div()
                    .flex()
                    .gap(z.of(space::S12))
                    .child(div().flex_1())
                    .children(fields.iter().map(|f| {
                        div().w(z.u(col)).flex().justify_end().child(ink.step(
                            capital(f),
                            text::CALLOUT,
                            1,
                            p.text.tertiary,
                            FontWeight::MEDIUM,
                        ))
                    })),
            )
            .when(!order.iter().any(|o| o.1), |el| {
                el.child(ink.step(
                    "No options match these settings",
                    text::BODY,
                    2,
                    p.text.secondary,
                    FontWeight::MEDIUM,
                ))
            })
            .child(
                div()
                    .relative()
                    .h(z.u(comparison_height(order)))
                    .when_some(caption_y.filter(|_| split), |el, y| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(z.u(y))
                                .h(z.u(24.))
                                .flex()
                                .items_center()
                                .gap(z.of(space::S8))
                                .child(ink.step(
                                    "Outside what you set",
                                    text::CALLOUT,
                                    1,
                                    p.text.tertiary,
                                    FontWeight::MEDIUM,
                                ))
                                .child(div().flex_1().h(px(1.)).bg(p.separator)),
                        )
                    })
                    .children(rows),
            )
            .into_any_element()
    }

    fn chart(
        &self,
        (unit, points): (&SharedString, &[(SharedString, Cite, Calc)]),
        (values, shown): (&[f32], &[f32]),
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let hi = values.iter().chain(shown).fold(0f32, |m, v| m.max(*v));
        let lo = values.iter().chain(shown).fold(0f32, |m, v| m.min(*v));
        let span = (hi - lo).max(1.);
        let zero = -lo / span;
        div()
            .flex()
            .flex_col()
            .gap(z.of(space::S4))
            .child(div().pb(z.of(space::S4)).child(ink.step(
                if unit.as_ref() == "USD left" {
                    "Left from your budget".into()
                } else {
                    capital(unit)
                },
                text::CALLOUT,
                1,
                p.text.tertiary,
                FontWeight::MEDIUM,
            )))
            .children(points.iter().enumerate().zip(values.iter().zip(shown)).map(
                |((n, (label, src, _)), (v, s))| {
                    let src = *src;
                    let lit = self.hover == Some(src);
                    let card = doc.source(src).and_then(|s| s.card);
                    let (from, to) = if *s >= 0. {
                        (zero, zero + s / span)
                    } else {
                        (zero + s / span, zero)
                    };
                    div()
                        .id(("answer-bar", n as u64))
                        .role(gpui::Role::Link)
                        .aria_label(SharedString::from(format!(
                            "{label}: {}",
                            amount(v.round() as i64, unit)
                        )))
                        .when(card.is_some(), |el| {
                            el.tab_index(0)
                                .focus_visible(move |el| el.shadow(look.focus_ring()))
                                .on_key_down(cx.listener(
                                    move |_, e: &gpui::KeyDownEvent, _, cx| {
                                        if e.keystroke.key == "enter"
                                            && let Some(id) = card
                                        {
                                            cx.stop_propagation();
                                            cx.emit(AnswerIntent::OpenSource(id));
                                        }
                                    },
                                ))
                        })
                        .h(z.u(36.))
                        .mx(z.of(-space::S8))
                        .px(z.of(space::S8))
                        .rounded(z.of(radius::BUTTON))
                        .flex()
                        .items_center()
                        .gap(z.of(space::S12))
                        .when(lit, |el| el.bg(p.control.fill))
                        .when(card.is_some(), |el| el.cursor_pointer())
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                            let next = on.then_some(src);
                            if this.hover != next && (*on || this.hover == Some(src)) {
                                this.hover = next;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(card) = card {
                                cx.emit(AnswerIntent::OpenSource(card));
                            }
                        }))
                        .child(div().w(z.u(120.)).child(ink.step(
                            label.clone(),
                            text::BODY,
                            1,
                            p.text.primary,
                            FontWeight::MEDIUM,
                        )))
                        .child(
                            div()
                                .flex_1()
                                .h(z.u(12.))
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .top(z.u(-4.))
                                        .bottom(z.u(-4.))
                                        .left(gpui::relative(zero))
                                        .w(px(1.))
                                        .bg(p.control.border),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(from))
                                        .w(gpui::relative((to - from).max(0.004)))
                                        .rounded(z.of(radius::SMALL))
                                        .bg(if *v < 0. {
                                            p.text.tertiary.opacity(0.45)
                                        } else {
                                            p.accent
                                        }),
                                ),
                        )
                        .child(div().w(z.u(96.)).flex().justify_end().child(ink.step(
                            amount(v.round() as i64, unit),
                            text::BODY,
                            1,
                            if *v < 0. {
                                p.text.secondary
                            } else {
                                p.text.primary
                            },
                            FontWeight::SEMIBOLD,
                        )))
                },
            ))
            .into_any_element()
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

// A run at work ---------------------------------------------------------------

/// Where a run stands, as the field says it.
#[derive(Clone)]
pub enum Now {
    /// Accepted; nothing done yet.
    Starting,
    /// Working: what it does right now, in words.
    Working(SharedString),
    /// Asked to stop; the host has not said it has.
    Stopping,
    /// Stopped by the person: what it finished and kept. It can go on from
    /// there.
    Stopped(SharedString),
    /// It could not go on: what happened, and what can be done.
    Failed {
        what: SharedString,
        remedies: Vec<Remedy>,
    },
    /// No model is chosen yet. Calm: nothing went wrong.
    NotSetUp,
    /// Finished: what it made.
    Done(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Remedy {
    TryAgain,
    /// Go on from what the run has read and kept.
    Continue,
    /// Open the page it needs, to sign in or look.
    Open(CardId, SharedString),
    /// Change what it uses to answer.
    SetUp,
}

#[derive(Clone)]
pub struct RunView {
    pub id: u64,
    pub asked: SharedString,
    pub now: Now,
    /// The pages it reads right now, newest first.
    pub pages: Vec<String>,
}

/// What the person told a run, for the host.
#[derive(Clone, Debug)]
pub enum RunIntent {
    /// Words typed while it works: a correction or something to add.
    Say {
        run: u64,
        text: String,
    },
    Stop(u64),
    Cancel(u64),
    Continue(u64),
    TryAgain(u64),
    Open(CardId),
    /// Opens what the finished run made.
    Result,
    SetUp,
    Dismiss(u64),
}

pub struct Running {
    pub(super) view: RunView,
    pub(super) say: Entity<InputState>,
    /// The words last sent, shown until the run takes them in.
    pub(super) said: Option<SharedString>,
}

impl EventEmitter<RunIntent> for Shell {}
impl EventEmitter<AnswerIntent> for Shell {}

impl Shell {
    /// The run working in this workspace, or none.
    pub fn set_run(&mut self, run: Option<RunView>, window: &mut Window, cx: &mut Context<Self>) {
        self.running = match (self.running.take(), run) {
            (_, None) => {
                self.field.run_open = false;
                None
            }
            (Some(mut r), Some(mut v)) if r.view.id == v.id => {
                // A run asked to stop says so until the host says it has.
                if matches!(r.view.now, Now::Stopping)
                    && matches!(v.now, Now::Starting | Now::Working(_))
                {
                    v.now = Now::Stopping;
                }
                if matches!(v.now, Now::Working(_)) && !matches!(r.view.now, Now::Working(_)) {
                    r.said = None;
                }
                r.view = v;
                Some(r)
            }
            (_, Some(v)) => {
                // The view goes along with a new run from its start.
                self.canvas.update(cx, |canvas, _| canvas.untouch());
                let say = cx.new(|cx| {
                    InputState::new(window, cx).placeholder("Steer now: what should change")
                });
                Some(Running {
                    view: v,
                    say,
                    said: None,
                })
            }
        };
        cx.notify();
    }

    /// Shows the answer of this workspace, or none. It keeps the place it
    /// was first given: its own card's, or beside every card.
    pub fn show_answer(&mut self, view: Option<AnswerView>, cx: &mut Context<Self>) {
        let rects: HashMap<CardId, Rect> = self
            .cards()
            .iter()
            .map(|c| (c.id, c.bounds.rect()))
            .collect();
        let held = self.answer_layer.read(cx).place();
        let doc = view.map(|v| {
            let at = match held {
                Some((card, at)) if card == v.card && at.x >= self.free_spot().x => at,
                _ => rects
                    .get(&v.card)
                    .map(|r| r.origin)
                    .or_else(|| {
                        let b = self.run_cards().get(&v.card)?.bounds;
                        Some(Point::new(b.x as f32, b.y as f32))
                    })
                    .unwrap_or_else(|| {
                        let mut at = self.free_spot();
                        if let Some(map) = self.search.read(cx).bounds() {
                            at.x = at.x.max(map.end().x + 120.)
                        }
                        at
                    }),
            };
            (v, at)
        });
        self.answer_layer.update(cx, |l, cx| {
            l.set_cards(rects, cx);
            l.set_answer(doc, cx);
        });
    }

    /// Every card's place on the canvas.
    pub fn card_rects(&self) -> Vec<Rect> {
        self.cards().iter().map(|c| c.bounds.rect()).collect()
    }

    /// The answer's extent on the canvas.
    pub fn answer_bounds(&self, cx: &gpui::App) -> Option<Rect> {
        self.answer_layer.read(cx).bounds()
    }

    /// Points at a source of the answer, as hovering a figure does.
    pub fn point_at_source(&mut self, cite: Option<Cite>, cx: &mut Context<Self>) {
        self.answer_layer.update(cx, |l, cx| {
            l.hover = cite;
            cx.notify();
        });
    }

    pub(super) fn run_intent(&mut self, i: RunIntent, window: &mut Window, cx: &mut Context<Self>) {
        // Stop says Stopping at once, and a second Stop changes nothing.
        if let (RunIntent::Stop(id) | RunIntent::Cancel(id), Some(r)) = (&i, &mut self.running)
            && r.view.id == *id
        {
            match r.view.now {
                Now::Stopping => return,
                Now::Starting | Now::Working(_) => r.view.now = Now::Stopping,
                _ => {}
            }
        }
        if let (RunIntent::Say { text, .. }, Some(r)) = (&i, &mut self.running) {
            r.said = Some(text.clone().into());
            r.say.update(cx, |s, cx| s.set_value("", window, cx));
        }
        if let (RunIntent::Dismiss(_), true) = (&i, self.running.is_some()) {
            self.running = None;
        }
        cx.emit(i);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(name: &str, price: i64, mp: i64) -> Candidate {
        Candidate {
            name: name.to_string().into(),
            source: 1,
            values: vec![],
            numbers: vec![Some(price), Some(mp)],
            eligible: vec![Op::Field(0), Op::Control(2), Op::Le],
            score: vec![Op::Field(1)],
        }
    }

    #[test]
    fn a_lower_budget_steps_an_option_back() {
        let options = [option("A7C II", 2199, 33), option("A7 III", 1499, 24)];
        let mut controls = HashMap::from([(2, 2400)]);
        assert_eq!(ranked(&options, &controls), vec![(0, true), (1, true)]);
        controls.insert(2, 1800);
        assert_eq!(ranked(&options, &controls), vec![(1, true), (0, false)]);
        assert_eq!(
            eval(&[Op::Control(2), Op::Num(1499), Op::Sub], &controls, &[]),
            Some(301)
        );
        assert_eq!(eval(&[Op::Add], &controls, &[]), None);
    }

    #[test]
    fn amounts_read_as_money_or_units() {
        assert_eq!(amount(2400, "USD"), "$2,400");
        assert_eq!(amount(-149, "USD left"), "$149 over");
        assert_eq!(amount(101, "USD left"), "$101 left");
        assert_eq!(amount(33, "MP"), "33 MP");
        assert_eq!(amount(1200, ""), "1,200");
    }
}
