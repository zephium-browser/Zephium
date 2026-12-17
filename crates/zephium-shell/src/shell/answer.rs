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
    canvas, div, px, AnyElement, AppContext as _, Context, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::look::{radius, space, text, Elevation, Look};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::search::{lines_element, source_line, Ink, Z};
use super::Shell;
use crate::model::CardId;

/// A citation: the place of a source in [`AnswerView::sources`], from 1.
pub type Cite = u16;

/// Where a part of the answer came from.
#[derive(Clone)]
pub struct Source {
    pub card: Option<CardId>,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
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

#[derive(Clone)]
pub enum Part {
    Text {
        text: SharedString,
        sources: Vec<Cite>,
    },
    Table {
        columns: Vec<SharedString>,
        rows: Vec<Vec<Cell>>,
        sources: Vec<Cite>,
    },
    Chart {
        /// What the numbers are, as "USD left" or "MP".
        unit: SharedString,
        points: Vec<(SharedString, Cite, Calc)>,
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
        days: bool,
        items: Vec<(SharedString, Cite)>,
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
    if unit == "USD left" && n < 0 {
        format!("${grouped} over")
    } else if let Some(rest) = unit.strip_prefix("USD") {
        format!("{sign}${grouped}{rest}")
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
    Rewrite(CardId),
}

pub const ANSWER_W: f32 = 680.;
const PAD: f32 = 40.;
const ROW: f32 = 58.;
const MOVE: Duration = Duration::from_millis(420);
const ARRIVE: Duration = Duration::from_millis(320);

pub(super) struct Findings {
    pub card: CardId,
    pub at: Point,
    pub query: SharedString,
    pub status: SharedString,
    pub hits: Vec<(String, SharedString)>,
}

pub(super) struct QuestionCard {
    pub searches: Vec<Findings>,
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
    started: Instant,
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
            started: Instant::now(),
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
        let (view, at) = self.doc.as_ref()?;
        let h = PAD * 2.
            + 96.
            + view
                .blocks
                .iter()
                .map(|b| part_height(&b.part) + 32.)
                .sum::<f32>()
            + if view.next.is_some() { 40. } else { 0. };
        Some(Rect::new(at.x, at.y, ANSWER_W, h))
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
    match part {
        Part::Text { text, .. } => (text.len() as f32 / 64.).ceil().max(1.) * 27. + 30.,
        Part::Table { rows, .. } => 40. + rows.len() as f32 * 44. + 30.,
        Part::Chart { points, .. } => 30. + points.len() as f32 * 44. + 30.,
        Part::Image { .. } => (ANSWER_W - PAD * 2.) * 0.56 + 52.,
        Part::Excerpt { quote, .. } => (quote.len() as f32 / 60.).ceil().max(1.) * 25. + 34.,
        Part::Comparison { options, .. } => 34. + options.len() as f32 * ROW + 36.,
        Part::Plan { items, .. } => items.len() as f32 * 36. + 30.,
        Part::Control { .. } => 72.,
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
        let mut kids: Vec<AnyElement> = Vec::new();
        if let Some(q) = &self.question {
            let frame = screen(Rect::new(q.at.x, q.at.y, 360., 340.));
            if frame.overlaps(viewport) {
                kids.push(
                    div()
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .p(z.u(22.))
                        .rounded(z.u(18.))
                        .border_1()
                        .border_color(p.line)
                        .shadow(look.depth(Elevation::Rest))
                        .bg(p.surface)
                        .flex()
                        .flex_col()
                        .gap(z.u(13.))
                        .child(ink.text(
                            if q.done { "Answer ready" } else { "Question" },
                            13.,
                            18.,
                            1,
                            if q.done { p.positive } else { p.accent_ink },
                            FontWeight::MEDIUM,
                        ))
                        .child(ink.text(q.words.clone(), 19., 25., 4, p.ink, FontWeight::SEMIBOLD))
                        .when(!q.plan.is_empty(), |el| {
                            el.child(div().h(px(1.)).bg(p.line))
                        })
                        .children(q.plan.iter().enumerate().map(|(i, step)| {
                            div()
                                .flex()
                                .gap(z.u(10.))
                                .items_baseline()
                                .child(ink.text(
                                    format!("{:02}", i + 1),
                                    12.,
                                    18.,
                                    1,
                                    p.ink_faint,
                                    FontWeight::MEDIUM,
                                ))
                                .child(div().flex_1().min_w_0().child(ink.text(
                                    step.clone(),
                                    14.,
                                    19.,
                                    2,
                                    p.ink_soft,
                                    FontWeight::NORMAL,
                                )))
                        }))
                        .into_any_element(),
                );
            }
            for search in &q.searches {
                let frame = screen(Rect::new(search.at.x, search.at.y, 376., 216.));
                if !frame.overlaps(viewport) {
                    continue;
                }
                let card = search.card;
                kids.push(
                    div()
                        .id(("run-search", card))
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .p(z.u(18.))
                        .rounded(z.u(16.))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.surface)
                        .flex()
                        .flex_col()
                        .gap(z.u(10.))
                        .child(ink.text(
                            search.status.clone(),
                            13.,
                            17.,
                            1,
                            p.accent_ink,
                            FontWeight::MEDIUM,
                        ))
                        .child(ink.text(
                            search.query.clone(),
                            16.,
                            21.,
                            2,
                            p.ink,
                            FontWeight::SEMIBOLD,
                        ))
                        .children(search.hits.iter().enumerate().map(|(i, (key, title))| {
                            let key = key.clone();
                            let other = key.clone();
                            div()
                                .id(("result", i))
                                .cursor_pointer()
                                .role(gpui::Role::Link)
                                .aria_label(title.clone())
                                .tab_index(0)
                                .rounded(z.u(5.))
                                .hover(|el| el.bg(p.hover))
                                .focus(|el| el.bg(p.hover))
                                .child(ink.text(
                                    title.clone(),
                                    14.,
                                    19.,
                                    1,
                                    p.ink_soft,
                                    FontWeight::NORMAL,
                                ))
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
        let controls = doc.controls();
        let mut busy = false;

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
                    .rounded(z.u(18.))
                    .border_2()
                    .border_color(p.accent)
                    .into_any_element(),
            );
        }

        let mut parts: Vec<AnyElement> = Vec::new();
        let card = doc.card;
        let mut opening = true;
        let settings = doc
            .blocks
            .iter()
            .filter_map(|b| {
                let Part::Control {
                    label,
                    input,
                    value,
                } = &b.part
                else {
                    return None;
                };
                let before = *self.written.get(&b.id)?;
                if *value == before {
                    return None;
                }
                Some(match input {
                    InputKind::Choice(choices) => {
                        format!("{label} {}", choices.get(before as usize)?)
                    }
                    _ if label.contains("USD") => format!(
                        "{} {}",
                        label.trim_end_matches(" (USD)"),
                        amount(before, "USD")
                    ),
                    _ => format!("{label} {before}"),
                })
            })
            .collect::<Vec<_>>()
            .join(", ");
        for b in &doc.blocks {
            let t = self
                .arrived
                .get(&b.id)
                .map_or(1., |a| a.elapsed().as_secs_f32() / ARRIVE.as_secs_f32())
                .min(1.);
            busy |= t < 1.;
            let el = match &b.part {
                Part::Text { text, sources } => {
                    let changed = opening
                        && !settings.is_empty()
                        && doc.next.is_none()
                        && doc
                            .blocks
                            .iter()
                            .any(|b| matches!(b.part, Part::Comparison { .. }));
                    opening = false;
                    div()
                        .flex()
                        .flex_col()
                        .gap(z.u(10.))
                        .when(changed, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(z.u(10.))
                                    .child(ink.text(
                                        format!("Written for {settings}"),
                                        13.,
                                        18.,
                                        2,
                                        p.ink_soft,
                                        FontWeight::MEDIUM,
                                    ))
                                    .child(
                                        Button::new("rewrite-opening", "Rewrite")
                                            .kind(ButtonKind::Ghost)
                                            .size(ButtonSize::Small)
                                            .on_click({
                                                let weak = cx.weak_entity();
                                                move |_, cx| {
                                                    let _ = weak.update(cx, |_, cx| {
                                                        cx.emit(AnswerIntent::Rewrite(card))
                                                    });
                                                }
                                            }),
                                    ),
                            )
                        })
                        .child(ink.text(text.clone(), 17., 27., 14, p.ink, FontWeight::NORMAL))
                        .child(self.cites(&doc, sources, &ink, cx))
                        .into_any_element()
                }
                Part::Control {
                    label,
                    input,
                    value,
                } => self.control(b.id, label, input, *value, &ink, cx),
                Part::Comparison { fields, options } => {
                    let order = ranked(options, &controls);
                    busy |= order.iter().any(|(i, _)| {
                        self.moving
                            .get(&(b.id, *i))
                            .is_some_and(|m| m.1.elapsed() < MOVE)
                    });
                    self.comparison(b.id, (fields, options, &order), &doc, &ink, cx)
                }
                Part::Chart { unit, points } => {
                    let values: Vec<f32> = points
                        .iter()
                        .map(|(_, _, c)| eval(c, &controls, &[]).unwrap_or(0) as f32)
                        .collect();
                    let shown = match self.bars.get(&b.id) {
                        Some((from, at)) if at.elapsed() < MOVE && from.len() == values.len() => {
                            busy = true;
                            let k = ease(at.elapsed().as_secs_f32() / MOVE.as_secs_f32());
                            from.iter()
                                .zip(&values)
                                .map(|(a, v)| a + (v - a) * k)
                                .collect()
                        }
                        _ => values.clone(),
                    };
                    self.chart((unit, points), (&values, &shown), &doc, &ink, cx)
                }
                Part::Table {
                    columns,
                    rows,
                    sources,
                } => {
                    let line = |cells: Vec<AnyElement>, head: bool| {
                        div()
                            .flex()
                            .items_center()
                            .h(z.u(if head { 34. } else { 44. }))
                            .when(!head, |el| el.border_t_1().border_color(p.line))
                            .children(cells.into_iter().enumerate().map(|(i, c)| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(i > 0, |el| el.flex().justify_end())
                                    .child(c)
                            }))
                    };
                    div()
                        .flex()
                        .flex_col()
                        .child(line(
                            columns
                                .iter()
                                .map(|c| {
                                    ink.text(
                                        c.clone(),
                                        13.,
                                        16.,
                                        1,
                                        p.ink_faint,
                                        FontWeight::MEDIUM,
                                    )
                                })
                                .collect(),
                            true,
                        ))
                        .children(rows.iter().map(|row| {
                            line(
                                row.iter()
                                    .enumerate()
                                    .map(|(i, c)| {
                                        let s: SharedString = match c {
                                            Cell::Text(s) => s.clone(),
                                            Cell::Observed(s, n) => format!("{s}  [{n}]").into(),
                                            Cell::Calc(f) => eval(f, &controls, &[])
                                                .map_or("—".into(), |n| amount(n, "").into()),
                                        };
                                        ink.text(
                                            s,
                                            15.,
                                            20.,
                                            2,
                                            if i == 0 { p.ink } else { p.ink_soft },
                                            if i == 0 {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            },
                                        )
                                    })
                                    .collect(),
                                false,
                            )
                        }))
                        .child(
                            div()
                                .pt(z.u(10.))
                                .child(self.cites(&doc, sources, &ink, cx)),
                        )
                        .into_any_element()
                }
                Part::Image {
                    picture,
                    alt,
                    source,
                } => div()
                    .flex()
                    .flex_col()
                    .gap(z.u(10.))
                    .child(
                        div()
                            .w_full()
                            .h(z.u((ANSWER_W - PAD * 2.) * 0.56))
                            .rounded(z.u(12.))
                            .overflow_hidden()
                            .bg(p.sunken)
                            .when_some(picture.clone(), |el, img| {
                                el.child(
                                    gpui::img(img)
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Cover),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(z.u(12.))
                            .child(ink.text(
                                alt.clone(),
                                13.,
                                18.,
                                2,
                                p.ink_soft,
                                FontWeight::NORMAL,
                            ))
                            .child(self.cites(&doc, &[*source], &ink, cx)),
                    )
                    .into_any_element(),
                Part::Excerpt { quote, source } => div()
                    .pl(z.u(18.))
                    .border_l(z.u(3.))
                    .border_color(p.line_strong)
                    .flex()
                    .flex_col()
                    .gap(z.u(10.))
                    .child(ink.text(
                        format!("“{quote}”"),
                        16.,
                        25.,
                        8,
                        p.ink_soft,
                        FontWeight::NORMAL,
                    ))
                    .child(self.cites(&doc, &[*source], &ink, cx))
                    .into_any_element(),
                Part::Plan { days, items } => {
                    let mut cited: Vec<Cite> = items.iter().map(|i| i.1).collect();
                    cited.dedup();
                    div()
                        .flex()
                        .flex_col()
                        .children(items.iter().enumerate().map(|(i, (item, _))| {
                            div()
                                .flex()
                                .items_baseline()
                                .gap(z.u(14.))
                                .py(z.u(7.))
                                .child(div().w(z.u(if *days { 52. } else { 22. })).child(ink.text(
                                    if *days {
                                        format!("Day {}", i + 1)
                                    } else {
                                        format!("{}", i + 1)
                                    },
                                    13.,
                                    20.,
                                    1,
                                    p.ink_faint,
                                    FontWeight::MEDIUM,
                                )))
                                .child(div().flex_1().min_w_0().child(ink.text(
                                    item.clone(),
                                    15.,
                                    22.,
                                    3,
                                    p.ink,
                                    FontWeight::NORMAL,
                                )))
                        }))
                        .child(div().pt(z.u(6.)).child(self.cites(&doc, &cited, &ink, cx)))
                        .into_any_element()
                }
            };
            parts.push(
                div()
                    .id(("answer-block", b.id as u64))
                    .opacity(t)
                    .mt(z.u(6. * (1. - t)))
                    .child(el)
                    .into_any_element(),
            );
        }
        if let Some(next) = &doc.next {
            let beat = (self.started.elapsed().as_secs_f32() * 2.4).sin() * 0.5 + 0.5;
            parts.push(
                div()
                    .flex()
                    .items_center()
                    .gap(z.u(10.))
                    .child(div().size(z.u(8.)).rounded_full().bg(p.accent.opacity(
                        if look.reduce_motion {
                            0.8
                        } else {
                            0.35 + 0.55 * beat
                        },
                    )))
                    .child(ink.text(next.clone(), 15., 20., 1, p.ink_faint, FontWeight::NORMAL))
                    .into_any_element(),
            );
        }

        let mut seen: Vec<Cite> = Vec::new();
        for b in &doc.blocks {
            seen.extend(cited(&b.part));
        }
        seen.sort_unstable();
        seen.dedup();
        let pages = seen.len();
        let head = div()
            .flex()
            .flex_col()
            .gap(z.u(10.))
            .child(ink.text(doc.asked.clone(), 26., 32., 3, p.ink, FontWeight::SEMIBOLD))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(z.u(8.))
                    .child(
                        div()
                            .flex()
                            .children(seen.iter().take(4).enumerate().map(|(i, n)| {
                                let icon = doc.source(*n).and_then(|s| s.icon.clone());
                                div()
                                    .size(z.u(18.))
                                    .when(i > 0, |el| el.ml(z.u(-5.)))
                                    .rounded(z.u(5.))
                                    .border_1()
                                    .border_color(p.surface)
                                    .bg(p.sunken)
                                    .overflow_hidden()
                                    .when_some(icon, |el, i| el.child(gpui::img(i).size_full()))
                            })),
                    )
                    .child(ink.text(
                        match (pages, doc.next.is_some()) {
                            (0, true) => "Looking".to_string(),
                            (1, w) => format!("From 1 page{}", if w { " so far" } else { "" }),
                            (n, w) => format!("From {n} pages{}", if w { " so far" } else { "" }),
                        },
                        13.,
                        18.,
                        1,
                        p.ink_faint,
                        FontWeight::NORMAL,
                    )),
            );

        kids.push(
            div()
                .id("answer")
                .absolute()
                .left(px(ps.origin.x))
                .top(px(ps.origin.y))
                .w(px(ps.size.x))
                .p(z.u(PAD))
                .rounded(z.u(22.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .shadow(look.depth(Elevation::Rest))
                .flex()
                .flex_col()
                .gap(z.u(28.))
                .child(head)
                .children(parts)
                .into_any_element(),
        );
        if busy {
            window.request_animation_frame();
        }
        root.children(kids)
    }
}

fn cited(part: &Part) -> Vec<Cite> {
    match part {
        Part::Text { sources, .. } | Part::Table { sources, .. } => sources.clone(),
        Part::Chart { points, .. } => points.iter().map(|p| p.1).collect(),
        Part::Image { source, .. } | Part::Excerpt { source, .. } => vec![*source],
        Part::Comparison { options, .. } => options.iter().map(|o| o.source).collect(),
        Part::Plan { items, .. } => items.iter().map(|i| i.1).collect(),
        Part::Control { .. } => vec![],
    }
}

impl AnswerLayer {
    /// Small marks naming where a part came from; each leads to its card.
    fn cites(
        &self,
        doc: &AnswerView,
        list: &[Cite],
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ink.look.palette;
        let z = ink.z;
        let mut list = list.to_vec();
        list.sort_unstable();
        list.dedup();
        div()
            .flex()
            .flex_wrap()
            .gap(z.u(6.))
            .children(list.into_iter().filter_map(|n| {
                let s = doc.source(n)?;
                let lit = self.hover == Some(n);
                let card = s.card;
                Some(
                    div()
                        .id(("cite", n as u64))
                        .role(gpui::Role::Link)
                        .when(card.is_some(), |el| {
                            el.tab_index(0)
                                .focus(|el| el.bg(p.hover))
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
                        .aria_label(SharedString::from(format!("Source {n}: {}", s.site)))
                        .h(z.u(24.))
                        .px(z.u(8.))
                        .rounded(z.u(7.))
                        .flex()
                        .items_center()
                        .gap(z.u(6.))
                        .bg(if lit {
                            p.accent.opacity(0.1)
                        } else {
                            p.sunken.opacity(0.7)
                        })
                        .when(card.is_some(), |el| el.cursor_pointer())
                        .child(ink.text(
                            n.to_string(),
                            12.,
                            14.,
                            1,
                            p.ink_faint,
                            FontWeight::SEMIBOLD,
                        ))
                        .when_some(s.icon.clone(), |el, i| {
                            el.child(gpui::img(i).size(z.u(12.)).rounded(z.u(3.)))
                        })
                        .child(ink.text(
                            s.site.clone(),
                            13.,
                            16.,
                            1,
                            if lit { p.accent_ink } else { p.ink_soft },
                            FontWeight::MEDIUM,
                        ))
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                            let next = on.then_some(n);
                            if this.hover != next && (*on || this.hover == Some(n)) {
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
            }))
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
        let money = label.contains("USD") || label.contains('$');
        let name: SharedString = label.replace("(USD)", "").trim().to_string().into();
        let shown = match input {
            InputKind::Choice(labels) => labels
                .get(value.max(0) as usize)
                .cloned()
                .unwrap_or_default(),
            _ => amount(value, if money { "USD" } else { "" }).into(),
        };
        let top = div()
            .flex()
            .items_baseline()
            .justify_between()
            .child(ink.text(name.clone(), 14., 20., 1, p.ink_soft, FontWeight::MEDIUM))
            .child(ink.text(shown, 22., 28., 1, p.ink, FontWeight::SEMIBOLD));
        let body: AnyElement = match input {
            InputKind::Choice(labels) => {
                let layer = cx.entity().downgrade();
                zephium_ui::controls::Segmented::new(
                    ("answer-choice", id as u64),
                    name.clone(),
                    labels
                        .iter()
                        .cloned()
                        .map(zephium_ui::controls::Segment::new)
                        .collect(),
                    value.max(0) as usize,
                )
                .on_change(move |i, _, cx| {
                    let _ = layer.update(cx, |l, cx| l.set_control(id, i as i64, cx));
                })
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
            .gap(z.u(12.))
            .p(z.u(18.))
            .rounded(z.u(14.))
            .bg(p.sunken.opacity(0.6))
            .child(top)
            .child(body)
            .into_any_element()
    }

    /// A track to drag along. Every step is a place to land; at most 60.
    fn track(
        &mut self,
        id: u16,
        (min, max, step): (i64, i64, i64),
        value: i64,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ink.look.palette;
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
        let knob = 20.;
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
            .focus(|el| el.bg(p.hover))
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
            .h(z.u(28.))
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
                    .top(z.u(12.))
                    .left_0()
                    .w_full()
                    .h(z.u(4.))
                    .rounded_full()
                    .bg(p.line_strong),
            )
            .child(
                div()
                    .absolute()
                    .top(z.u(12.))
                    .left_0()
                    .w(gpui::relative(f))
                    .h(z.u(4.))
                    .rounded_full()
                    .bg(p.accent),
            )
            .child(
                div()
                    .absolute()
                    .top(z.u(4.))
                    .left(gpui::relative(f))
                    .ml(z.u(-knob / 2.))
                    .size(z.u(knob))
                    .rounded_full()
                    .bg(if ink.look.is_dark() { p.ink } else { p.surface })
                    .border_1()
                    .border_color(p.line)
                    .shadow(ink.look.depth(Elevation::Lifted)),
            )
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
        let p = ink.look.palette;
        let z = ink.z;
        let col = (330. / fields.len().max(1) as f32).min(275.);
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
            let card = doc.source(src).and_then(|s| s.card);
            rows.push(
                div()
                    .id(("answer-row", (id as u64) << 16 | *i as u64))
                    .role(gpui::Role::Link)
                    .aria_label(SharedString::from(format!("Source for {}", o.name)))
                    .when(card.is_some(), |el| {
                        el.tab_index(0)
                            .focus(|el| el.bg(p.hover))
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
                    .left(z.u(-12.))
                    .right(z.u(-12.))
                    .top(z.u(y))
                    .h(z.u(ROW - 4.))
                    .px(z.u(12.))
                    .rounded(z.u(12.))
                    .flex()
                    .items_center()
                    .gap(z.u(14.))
                    .when(is_best, |el| el.bg(p.accent.opacity(0.07)))
                    .when(lit && !is_best, |el| el.bg(p.hover))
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
                    .child(div().w(z.u(18.)).child(ink.text(
                        rank.to_string(),
                        13.,
                        18.,
                        1,
                        p.ink_faint,
                        FontWeight::MEDIUM,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(z.u(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(z.u(8.))
                                    .child(ink.text(
                                        o.name.clone(),
                                        16.,
                                        21.,
                                        1,
                                        if fits { p.ink } else { p.ink_soft },
                                        FontWeight::SEMIBOLD,
                                    ))
                                    .when(is_best, |el| {
                                        el.child(
                                            div()
                                                .px(z.u(7.))
                                                .h(z.u(20.))
                                                .rounded(z.u(6.))
                                                .bg(p.accent.opacity(0.14))
                                                .flex()
                                                .items_center()
                                                .child(ink.text(
                                                    "Best fit",
                                                    12.5,
                                                    15.,
                                                    1,
                                                    p.accent_ink,
                                                    FontWeight::SEMIBOLD,
                                                )),
                                        )
                                    }),
                            )
                            .child(ink.text(
                                doc.source(src).map(|s| s.site.clone()).unwrap_or_default(),
                                13.,
                                16.,
                                1,
                                p.ink_faint,
                                FontWeight::NORMAL,
                            )),
                    )
                    .children(o.values.iter().map(|v| {
                        div().w(z.u(col)).flex().justify_end().child(ink.text(
                            v.clone(),
                            15.,
                            20.,
                            2,
                            if fits { p.ink } else { p.ink_soft },
                            FontWeight::MEDIUM,
                        ))
                    }))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(z.u(8.))
            .child(
                div()
                    .flex()
                    .gap(z.u(14.))
                    .child(div().flex_1())
                    .children(fields.iter().map(|f| {
                        div().w(z.u(col)).flex().justify_end().child(ink.text(
                            capital(f),
                            13.,
                            16.,
                            1,
                            p.ink_faint,
                            FontWeight::MEDIUM,
                        ))
                    })),
            )
            .when(!order.iter().any(|o| o.1), |el| {
                el.child(ink.text(
                    "No options match these settings",
                    14.,
                    20.,
                    2,
                    p.ink_soft,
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
                                .gap(z.u(10.))
                                .child(ink.text(
                                    "Outside what you set",
                                    13.,
                                    16.,
                                    1,
                                    p.ink_faint,
                                    FontWeight::MEDIUM,
                                ))
                                .child(div().flex_1().h(px(1.)).bg(p.line)),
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
        let p = ink.look.palette;
        let z = ink.z;
        let hi = values.iter().chain(shown).fold(0f32, |m, v| m.max(*v));
        let lo = values.iter().chain(shown).fold(0f32, |m, v| m.min(*v));
        let span = (hi - lo).max(1.);
        let zero = -lo / span;
        div()
            .flex()
            .flex_col()
            .gap(z.u(6.))
            .child(ink.text(
                if unit.as_ref() == "USD left" {
                    "Left from your budget".into()
                } else {
                    capital(unit)
                },
                13.,
                16.,
                1,
                p.ink_faint,
                FontWeight::MEDIUM,
            ))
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
                        .aria_label(SharedString::from(format!("Source for {label}")))
                        .when(card.is_some(), |el| {
                            el.tab_index(0)
                                .focus(|el| el.bg(p.hover))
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
                        .h(z.u(38.))
                        .mx(z.u(-10.))
                        .px(z.u(10.))
                        .rounded(z.u(10.))
                        .flex()
                        .items_center()
                        .gap(z.u(14.))
                        .when(lit, |el| el.bg(p.hover))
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
                        .child(div().w(z.u(120.)).child(ink.text(
                            label.clone(),
                            14.,
                            18.,
                            1,
                            p.ink,
                            FontWeight::MEDIUM,
                        )))
                        .child(
                            div()
                                .flex_1()
                                .h(z.u(22.))
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(zero))
                                        .w(px(1.))
                                        .bg(p.line_strong),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(from))
                                        .w(gpui::relative((to - from).max(0.004)))
                                        .rounded(z.u(5.))
                                        .bg(if *v < 0. {
                                            p.ink_faint.opacity(0.45)
                                        } else {
                                            p.accent.opacity(0.85)
                                        }),
                                ),
                        )
                        .child(div().w(z.u(100.)).flex().justify_end().child(ink.text(
                            amount(v.round() as i64, unit),
                            14.,
                            18.,
                            1,
                            if *v < 0. { p.ink_soft } else { p.ink },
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

/// Where a run stands, as the bar above the field says it.
#[derive(Clone)]
pub enum Now {
    /// Working: what it does right now, in words.
    Working(SharedString),
    /// Stopped by the person; it can go on from where it was.
    Stopped(SharedString),
    /// It could not go on: what happened, and what can be done.
    Failed {
        what: SharedString,
        remedies: Vec<Remedy>,
    },
    /// No model is chosen yet. Calm: nothing went wrong.
    NotSetUp,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Remedy {
    TryAgain,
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
    SetUp,
    Dismiss(u64),
}

pub struct Running {
    pub(super) view: RunView,
    say: Entity<InputState>,
    /// The words last sent, shown until the run takes them in.
    pub(super) said: Option<SharedString>,
}

impl Running {
    pub(super) fn working(&self) -> bool {
        matches!(self.view.now, Now::Working(_))
    }
}

impl EventEmitter<RunIntent> for Shell {}
impl EventEmitter<AnswerIntent> for Shell {}

impl Shell {
    /// The run working in this workspace, or none.
    pub fn set_run(&mut self, run: Option<RunView>, window: &mut Window, cx: &mut Context<Self>) {
        self.running = match (self.running.take(), run) {
            (_, None) => None,
            (Some(mut r), Some(v)) if r.view.id == v.id => {
                if matches!(v.now, Now::Working(_)) && !matches!(r.view.now, Now::Working(_)) {
                    r.said = None;
                }
                r.view = v;
                Some(r)
            }
            (_, Some(v)) => {
                let say =
                    cx.new(|cx| InputState::new(window, cx).placeholder("Add to it or correct it"));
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
                Some((card, at))
                    if card == v.card
                        && (self.store.product().is_none() || at.x >= self.free_spot().x) =>
                {
                    at
                }
                _ => rects.get(&v.card).map(|r| r.origin).unwrap_or_else(|| {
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

    /// The run's bar, just above the field.
    pub(super) fn render_run(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let r = self.running.as_ref()?;
        let look = self.look;
        let p = look.palette;
        let run = r.view.id;
        let w = (cw - 48.).min(640.);
        let x = (cw - w) / 2.;
        let working = run != 0 && matches!(r.view.now, Now::Working(_));
        let h = if working { 118. } else { 76. };
        let y = ch - h - 100.;
        let shell = cx.entity().downgrade();
        let intent = move |i: RunIntent| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| this.run_intent(i.clone(), window, cx));
            }
        };
        let beat = (self.started.elapsed().as_secs_f32() * 2.4).sin() * 0.5 + 0.5;
        let (mark, tone): (AnyElement, Hsla) = match &r.view.now {
            Now::Working(_) => (
                div()
                    .size(px(10.))
                    .rounded_full()
                    .bg(p.accent.opacity(if look.reduce_motion {
                        1.
                    } else {
                        0.4 + 0.6 * beat
                    }))
                    .into_any_element(),
                p.accent,
            ),
            Now::Stopped(_) => (
                Icon::new(IconName::Stop)
                    .size(px(15.))
                    .color(p.ink_soft)
                    .into_any_element(),
                p.ink_soft,
            ),
            Now::Failed { .. } => (
                Icon::new(IconName::Alert)
                    .size(px(16.))
                    .color(p.warning)
                    .into_any_element(),
                p.warning,
            ),
            Now::NotSetUp => (
                Icon::new(IconName::Sparkles)
                    .size(px(16.))
                    .color(p.ink_soft)
                    .into_any_element(),
                p.ink_soft,
            ),
        };
        let sentence: SharedString = match &r.view.now {
            Now::Working(doing) => match &r.said {
                Some(said) => format!("Taking in “{said}”").into(),
                None => doing.clone(),
            },
            Now::Stopped(done) => done.clone(),
            Now::Failed { what, .. } => what.clone(),
            Now::NotSetUp => "Answers are not set up. Connect a model to ask Zephium.".into(),
        };
        let mut buttons: Vec<AnyElement> = Vec::new();
        match &r.view.now {
            Now::Working(_) => {
                if working {
                    buttons.push(
                        Button::new("run-cancel", "Cancel")
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::Small)
                            .on_click(intent(RunIntent::Cancel(run)))
                            .into_any_element(),
                    );
                }
                buttons.push(
                    Button::new("run-stop", if working { "Pause" } else { "Stop" })
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::Stop(run)))
                        .into_any_element(),
                );
            }
            Now::Stopped(_) => {
                buttons.push(
                    Button::new("run-dismiss", "Close")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::Dismiss(run)))
                        .into_any_element(),
                );
                buttons.push(
                    Button::new("run-continue", "Continue")
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::Continue(run)))
                        .into_any_element(),
                );
            }
            Now::Failed { remedies, .. } => {
                buttons.push(
                    Button::new("run-dismiss", "Leave it")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::Dismiss(run)))
                        .into_any_element(),
                );
                for (n, m) in remedies.iter().enumerate() {
                    let (label, i): (SharedString, RunIntent) = match m {
                        Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(run)),
                        Remedy::Open(card, label) => (label.clone(), RunIntent::Open(*card)),
                        Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                    };
                    buttons.push(
                        Button::new(("run-remedy", n), label)
                            .kind(if n + 1 == remedies.len() {
                                ButtonKind::Primary
                            } else {
                                ButtonKind::Secondary
                            })
                            .size(ButtonSize::Small)
                            .on_click(intent(i))
                            .into_any_element(),
                    );
                }
            }
            Now::NotSetUp => {
                buttons.push(
                    Button::new("run-later", "Not now")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::Dismiss(run)))
                        .into_any_element(),
                );
                buttons.push(
                    Button::new("run-setup", "Check setup")
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Small)
                        .on_click(intent(RunIntent::SetUp))
                        .into_any_element(),
                );
            }
        }
        let say = r.say.clone();
        let send = {
            let shell = cx.entity().downgrade();
            let say = say.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                let text = say.read(cx).value().trim().to_string();
                if text.is_empty() {
                    return;
                }
                let _ = shell.update(cx, |this, cx| {
                    this.run_intent(RunIntent::Say { run, text }, window, cx)
                });
            }
        };
        let send2 = send.clone();
        let el = div()
            .id("run")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(18.))
            .bg(if look.is_dark() { p.raised } else { p.surface })
            .border_1()
            .border_color(if look.is_dark() {
                p.line_strong
            } else {
                p.line
            })
            .shadow(look.depth(Elevation::Float))
            .occlude()
            .px(space::S6)
            .flex()
            .flex_col()
            .justify_center()
            .gap(space::S4)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S5)
                    .child(
                        div()
                            .flex_none()
                            .size(px(32.))
                            .rounded(radius::LG)
                            .bg(tone.opacity(if look.is_dark() { 0.16 } else { 0.1 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(mark),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .one_line()
                                    .text_step(text::MICRO)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink_faint)
                                    .child(r.view.asked.clone()),
                            )
                            .child(
                                div()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .text_step(text::UI)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink)
                                    .child(sentence),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .children(buttons),
                    ),
            )
            .when(working, |el| {
                el.child(
                    div()
                        .h(px(36.))
                        .pl(space::S4)
                        .pr(px(4.))
                        .rounded(px(11.))
                        .bg(p.sunken.opacity(if look.is_dark() { 0.8 } else { 0.7 }))
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                            if e.keystroke.key == "enter" {
                                send(window, cx);
                            }
                        })
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&say).appearance(false).text_size(px(13.))),
                        )
                        .child(
                            Button::icon("run-say", IconName::Forward, "Send to the run")
                                .size(ButtonSize::Small)
                                .on_click(send2),
                        ),
                )
            })
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
        ))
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
