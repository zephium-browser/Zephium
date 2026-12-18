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
use crate::model::CardId;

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

pub const ANSWER_W: f32 = 600.;
const PAD: f32 = 32.;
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
    /// Site icons tuned to the appearance they are drawn on.
    icons: super::icons::Icons,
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
            icons: Default::default(),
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
                .map(|b| part_height(&b.part) + 24.)
                .sum::<f32>()
            + if view.next.is_some() { 32. } else { 0. };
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
    let cites = 8. + 24.;
    match part {
        Part::Text { text, .. } => (text.len() as f32 / 72.).ceil().max(1.) * 21. + cites,
        Part::Table { rows, .. } => 28. + rows.len() as f32 * 40. + 12. + 24.,
        Part::Chart { points, .. } => 24. + points.len() as f32 * 40.,
        Part::Image { .. } => (ANSWER_W - PAD * 2.) * 0.56 + 8. + 32.,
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
                .bg(p.surface)
                .border_1()
                .border_color(look.edge())
                .shadow(look.depth(Elevation::Rest))
        };
        let mut kids: Vec<AnyElement> = Vec::new();
        if let Some(q) = &self.question {
            let frame = screen(Rect::new(q.at.x, q.at.y, 360., 340.));
            if frame.overlaps(viewport) {
                kids.push(
                    surface(div(), radius::XL)
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .p(z.of(space::S7))
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S4))
                        .child(ink.step(
                            if q.done { "Answer ready" } else { "Question" },
                            text::SMALL,
                            1,
                            if q.done { p.positive } else { p.accent_ink },
                            FontWeight::MEDIUM,
                        ))
                        .child(ink.step(
                            q.words.clone(),
                            text::TITLE,
                            4,
                            p.ink,
                            FontWeight::SEMIBOLD,
                        ))
                        .when(!q.plan.is_empty(), |el| {
                            el.child(div().my(z.of(space::S2)).h(px(1.)).bg(p.line))
                        })
                        .children(q.plan.iter().enumerate().map(|(i, step)| {
                            div()
                                .flex()
                                .gap(z.of(space::S4))
                                .items_baseline()
                                .child(div().w(z.of(space::S6)).child(ink.step(
                                    format!("{}", i + 1),
                                    text::SMALL,
                                    1,
                                    p.ink_faint,
                                    FontWeight::MEDIUM,
                                )))
                                .child(div().flex_1().min_w_0().child(ink.step(
                                    step.clone(),
                                    text::UI,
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
                    surface(div(), radius::XL)
                        .id(("run-search", card))
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.x))
                        .p(z.of(space::S6))
                        .flex()
                        .flex_col()
                        .gap(z.of(space::S2))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(z.of(space::S3))
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(z.of(size::ICON_SM))
                                        .color(p.accent_ink),
                                )
                                .child(ink.step(
                                    search.status.clone(),
                                    text::SMALL,
                                    1,
                                    p.accent_ink,
                                    FontWeight::MEDIUM,
                                )),
                        )
                        .child(div().pb(z.of(space::S3)).child(ink.step(
                            search.query.clone(),
                            text::LEAD,
                            2,
                            p.ink,
                            FontWeight::SEMIBOLD,
                        )))
                        .children(search.hits.iter().enumerate().map(|(i, (key, title))| {
                            let key = key.clone();
                            let other = key.clone();
                            div()
                                .id(("result", i))
                                .cursor_pointer()
                                .role(gpui::Role::Link)
                                .aria_label(title.clone())
                                .tab_index(0)
                                .mx(z.of(-space::S3))
                                .px(z.of(space::S3))
                                .py(z.of(space::S2))
                                .rounded(z.of(radius::SM))
                                .hover(|el| el.bg(p.hover))
                                .focus(|el| el.bg(p.hover))
                                .child(ink.step(
                                    title.clone(),
                                    text::UI,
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
                    .rounded(z.of(radius::XL))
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
                Part::Text {
                    text: words,
                    sources,
                } => {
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
                        .gap(z.of(space::S4))
                        .when(changed, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(z.of(space::S4))
                                    .px(z.of(space::S5))
                                    .py(z.of(space::S3))
                                    .rounded(z.of(radius::MD))
                                    .bg(p.warning_soft)
                                    .child(div().flex_1().min_w_0().child(ink.step(
                                        format!("Written for {settings}"),
                                        text::SMALL,
                                        2,
                                        p.ink_soft,
                                        FontWeight::MEDIUM,
                                    )))
                                    .child(
                                        Button::new("rewrite-opening", "Rewrite")
                                            .kind(ButtonKind::Secondary)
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
                        .child(ink.step(words.clone(), text::BODY, 16, p.ink, FontWeight::NORMAL))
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
                            .gap(z.of(space::S5))
                            .h(z.u(if head { 28. } else { 40. }))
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
                                    ink.step(
                                        c.clone(),
                                        text::SMALL,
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
                                            Cell::Text(s) | Cell::Observed(s, _) => s.clone(),
                                            Cell::Calc(f) => eval(f, &controls, &[])
                                                .map_or("—".into(), |n| amount(n, "").into()),
                                        };
                                        ink.step(
                                            s,
                                            text::UI,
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
                                .pt(z.of(space::S4))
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
                    .gap(z.of(space::S4))
                    .child(
                        div()
                            .w_full()
                            .h(z.u((ANSWER_W - PAD * 2.) * 0.56))
                            .rounded(z.of(radius::LG))
                            .overflow_hidden()
                            .bg(p.sunken)
                            .border_1()
                            .border_color(p.line)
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
                            .gap(z.of(space::S5))
                            .child(div().flex_1().min_w_0().child(ink.step(
                                alt.clone(),
                                text::SMALL,
                                2,
                                p.ink_soft,
                                FontWeight::NORMAL,
                            )))
                            .child(self.cites(&doc, &[*source], &ink, cx)),
                    )
                    .into_any_element(),
                Part::Excerpt { quote, source } => div()
                    .pl(z.of(space::S6))
                    .border_l(z.u(2.))
                    .border_color(p.line_strong)
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S4))
                    .child(ink.step(
                        format!("“{quote}”"),
                        text::BODY,
                        8,
                        p.ink_soft,
                        FontWeight::NORMAL,
                    ))
                    .child(self.cites(&doc, &[*source], &ink, cx))
                    .into_any_element(),
                Part::Plan { days, items } => {
                    let cited: Vec<Cite> = items.iter().map(|i| i.1).collect();
                    div()
                        .flex()
                        .flex_col()
                        .children(items.iter().enumerate().map(|(i, (item, _))| {
                            div()
                                .flex()
                                .items_baseline()
                                .gap(z.of(space::S5))
                                .py(z.of(space::S3))
                                .when(i > 0, |el| el.border_t_1().border_color(p.line))
                                .child(div().w(z.u(if *days { 48. } else { 20. })).child(ink.step(
                                    if *days {
                                        format!("Day {}", i + 1)
                                    } else {
                                        format!("{}", i + 1)
                                    },
                                    text::SMALL,
                                    1,
                                    p.ink_faint,
                                    FontWeight::MEDIUM,
                                )))
                                .child(div().flex_1().min_w_0().child(ink.step(
                                    item.clone(),
                                    text::BODY,
                                    3,
                                    p.ink,
                                    FontWeight::NORMAL,
                                )))
                        }))
                        .child(
                            div()
                                .pt(z.of(space::S3))
                                .child(self.cites(&doc, &cited, &ink, cx)),
                        )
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
            busy |= !look.reduce_motion && window.is_window_active();
            parts.push(
                div()
                    .flex()
                    .items_center()
                    .gap(z.of(space::S4))
                    .child(div().size(z.u(8.)).rounded_full().bg(p.alive.opacity(
                        if look.reduce_motion {
                            0.8
                        } else {
                            0.35 + 0.55 * beat
                        },
                    )))
                    .child(ink.step(next.clone(), text::UI, 1, p.ink_faint, FontWeight::NORMAL))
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
        let sites = self.sites(&doc, &seen);
        let marks = sites.iter().take(4).enumerate().map(|(i, (site, cites))| {
            let icon = cites
                .first()
                .and_then(|n| doc.source(*n))
                .and_then(|s| s.icon.clone())
                .map(|icon| self.icons.tune(icon, look.is_dark()));
            div()
                .flex_none()
                .p(z.u(1.5))
                .rounded(z.of(radius::SM))
                .bg(p.surface)
                .when(i > 0, |el| el.ml(z.u(-5.)))
                .child(ink.site_mark(icon, site, size::ICON))
        });
        let summary = match (pages, sites.len(), doc.next.is_some()) {
            (0, _, true) => "Looking for sources".to_string(),
            (0, _, false) => "No sources".to_string(),
            (1, _, w) => format!("From 1 page{}", if w { " so far" } else { "" }),
            (n, 1, w) => format!(
                "From {n} pages on {}{}",
                sites[0].0,
                if w { " so far" } else { "" }
            ),
            (n, s, w) => format!(
                "From {n} pages on {s} sites{}",
                if w { " so far" } else { "" }
            ),
        };
        let head = div()
            .flex()
            .flex_col()
            .gap(z.of(space::S4))
            .child(ink.step(
                doc.asked.clone(),
                text::HEADLINE,
                3,
                p.ink,
                FontWeight::SEMIBOLD,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(z.of(space::S3))
                    .child(div().flex().items_center().children(marks))
                    .child(ink.step(summary, text::SMALL, 1, p.ink_faint, FontWeight::NORMAL)),
            );

        kids.push(
            surface(div(), radius::PANEL)
                .id("answer")
                .absolute()
                .left(px(ps.origin.x))
                .top(px(ps.origin.y))
                .w(px(ps.size.x))
                .p(z.u(PAD))
                .flex()
                .flex_col()
                .gap(z.of(space::S8))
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
            .gap(z.of(space::S3))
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
                            .h(z.of(size::CONTROL_SM))
                            .pl(z.of(space::S3))
                            .pr(z.of(space::S4))
                            .rounded(z.of(radius::SM))
                            .flex()
                            .items_center()
                            .gap(z.of(space::S3))
                            .bg(if lit { p.accent_soft } else { p.sunken })
                            .when(card.is_some(), |el| el.cursor_pointer())
                            .child(ink.site_mark(icon, &site, size::ICON_SM))
                            .child(ink.step(
                                site.clone(),
                                text::SMALL,
                                1,
                                if lit { p.accent_ink } else { p.ink_soft },
                                FontWeight::MEDIUM,
                            ))
                            .when(cites.len() > 1, |el| {
                                el.child(ink.step(
                                    cites.len().to_string(),
                                    text::SMALL,
                                    1,
                                    p.ink_faint,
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
        let money = label.contains("USD") || label.contains('$');
        let name: SharedString = label.replace("(USD)", "").trim().to_string().into();
        let shown = match input {
            InputKind::Choice(labels) => labels
                .get(value.max(0) as usize)
                .cloned()
                .unwrap_or_default(),
            _ => amount(value, if money { "USD" } else { "" }).into(),
        };
        let choice = matches!(input, InputKind::Choice(_));
        let top = div()
            .flex()
            .items_baseline()
            .justify_between()
            .gap(z.of(space::S5))
            .child(ink.step(name.clone(), text::UI, 1, p.ink_soft, FontWeight::MEDIUM))
            .when(!choice, |el| {
                el.child(ink.step(shown, text::TITLE, 1, p.ink, FontWeight::SEMIBOLD))
            });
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
            .gap(z.of(space::S5))
            .p(z.of(space::S6))
            .rounded(z.of(radius::LG))
            .bg(p.sunken)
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
                    .bg(p.line_strong),
            )
            .child(
                div()
                    .absolute()
                    .top(z.u(8.))
                    .left_0()
                    .w(gpui::relative(f))
                    .h(z.u(4.))
                    .rounded_full()
                    .bg(p.solid),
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
                    .bg(if look.is_dark() { p.ink } else { p.surface })
                    .border_1()
                    .border_color(p.line)
                    .shadow(look.depth(Elevation::Lifted)),
            )
            .focus_visible(move |el| el.rounded(z.of(radius::SM)).shadow(look.focus_ring()))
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
                    .left(z.of(-space::S5))
                    .right(z.of(-space::S5))
                    .top(z.u(y))
                    .h(z.u(ROW - 4.))
                    .px(z.of(space::S5))
                    .rounded(z.of(radius::LG))
                    .flex()
                    .items_center()
                    .gap(z.of(space::S5))
                    .when(is_best, |el| el.bg(p.accent_soft))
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
                    .child(div().w(z.of(space::S6)).child(ink.step(
                        rank.to_string(),
                        text::SMALL,
                        1,
                        if is_best { p.accent_ink } else { p.ink_faint },
                        FontWeight::SEMIBOLD,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(z.of(space::S1))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(z.of(space::S3))
                                    .child(div().min_w_0().child(ink.step(
                                        o.name.clone(),
                                        text::LEAD,
                                        1,
                                        if fits { p.ink } else { p.ink_soft },
                                        FontWeight::SEMIBOLD,
                                    )))
                                    .when(is_best, |el| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .px(z.of(space::S3))
                                                .h(z.u(18.))
                                                .rounded(z.of(radius::XS))
                                                .bg(p.accent)
                                                .flex()
                                                .items_center()
                                                .child(ink.step(
                                                    "Best fit",
                                                    text::MICRO,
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
                                    .gap(z.of(space::S2))
                                    .child(ink.site_mark(icon, &site, px(12.)))
                                    .child(ink.step(
                                        site.clone(),
                                        text::SMALL,
                                        1,
                                        p.ink_faint,
                                        FontWeight::NORMAL,
                                    )),
                            ),
                    )
                    .children(o.values.iter().map(|v| {
                        div().w(z.u(col)).flex().justify_end().child(ink.step(
                            v.clone(),
                            text::UI,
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
            .gap(z.of(space::S3))
            .child(
                div()
                    .flex()
                    .gap(z.of(space::S5))
                    .child(div().flex_1())
                    .children(fields.iter().map(|f| {
                        div().w(z.u(col)).flex().justify_end().child(ink.step(
                            capital(f),
                            text::SMALL,
                            1,
                            p.ink_faint,
                            FontWeight::MEDIUM,
                        ))
                    })),
            )
            .when(!order.iter().any(|o| o.1), |el| {
                el.child(ink.step(
                    "No options match these settings",
                    text::UI,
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
                                .gap(z.of(space::S4))
                                .child(ink.step(
                                    "Outside what you set",
                                    text::SMALL,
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
            .gap(z.of(space::S2))
            .child(div().pb(z.of(space::S2)).child(ink.step(
                if unit.as_ref() == "USD left" {
                    "Left from your budget".into()
                } else {
                    capital(unit)
                },
                text::SMALL,
                1,
                p.ink_faint,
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
                        .mx(z.of(-space::S4))
                        .px(z.of(space::S4))
                        .rounded(z.of(radius::MD))
                        .flex()
                        .items_center()
                        .gap(z.of(space::S5))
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
                        .child(div().w(z.u(120.)).child(ink.step(
                            label.clone(),
                            text::UI,
                            1,
                            p.ink,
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
                                        .bg(p.line_strong),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(from))
                                        .w(gpui::relative((to - from).max(0.004)))
                                        .rounded(z.of(radius::XS))
                                        .bg(if *v < 0. {
                                            p.ink_faint.opacity(0.45)
                                        } else {
                                            p.accent
                                        }),
                                ),
                        )
                        .child(div().w(z.u(96.)).flex().justify_end().child(ink.step(
                            amount(v.round() as i64, unit),
                            text::UI,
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
    pub(super) say: Entity<InputState>,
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
            (_, None) => {
                self.field.run_open = false;
                None
            }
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
