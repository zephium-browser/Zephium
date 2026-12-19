//! The answer laid out: one sheet with what it comes to, its parts beside
//! it, each at the end of a line from the sheet, and the pages it was read
//! from under it.

use std::cell::Cell as Spot;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{canvas, Bounds, Pixels};
use zephium_ui::parts::answer::{
    origins, part_name, words, Lead, Origin, PageFace, PageTile, Told,
};
use zephium_ui::parts::found::{paint_cable, Cable, Still};
use zephium_ui::tokens::{radius, space, text};

use super::after::first_line;
use super::layer::{eased, AnswerLayer, Sight};
use super::parts::{cited, still};
use super::*;

/// The sheet, the room beside it, and the column its wide parts stand in.
pub(super) const LEAD: f32 = 512.;
const GUTTER: f32 = 52.;
const SIDE: f32 = 552.;
pub(super) const WIDTH: f32 = LEAD + GUTTER + SIDE;
/// The least both can be read in.
const LEAD_LEAST: f32 = 472.;
const SIDE_LEAST: f32 = 420.;
/// How far parts under the sheet stand in from its edge.
const INDENT: f32 = 28.;
/// Where lines leave the sheet, and where the first part's name stands.
pub(super) const LEVEL: f32 = 38.;
/// Between two parts, and between a line's end and what it leads to.
const APART: f32 = 44.;
const OFF: f32 = 11.;
/// What the frame keeps free beside the answer.
const AIR: f32 = 64.;

/// How wide the sheet is in a window this wide, and what stands beside it,
/// so that both are whole at full size. None: one goes under the other.
pub(super) fn split(window: f32) -> (f32, Option<f32>) {
    let room = window - AIR - GUTTER;
    if room < LEAD_LEAST + SIDE_LEAST {
        return (LEAD, None);
    }
    let lead = (room - SIDE_LEAST).clamp(LEAD_LEAST, LEAD);
    (lead, Some((room - lead).min(SIDE)))
}

pub(in crate::shell) type Probe = Rc<Spot<Option<Bounds<Pixels>>>>;

/// Says where it is once everything has its place.
fn probe(at: &Probe) -> impl IntoElement + use<> {
    let at = at.clone();
    canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| ())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// How high a part will be, near enough to choose its column.
fn high(part: &Part) -> f32 {
    let lines = |words: &str, wide: f32| (words.chars().count() as f32 / wide).ceil().max(1.);
    let own = match part {
        Part::Text { text, .. } => lines(text, 66.) * 22.,
        Part::Table { rows, .. } => 40. + rows.len() as f32 * 44.,
        Part::Chart { points, .. } => 22. + points.len() as f32 * 34.,
        Part::Comparison { options, .. } => 60. + options.len() as f32 * 48.,
        Part::Plan { items, .. } => {
            let each = items.iter().map(|i| 42. + lines(&i.0, 66.) * 22.);
            each.sum()
        }
        Part::Diagram { nodes, .. } => (nodes.len() as f32 / 2.).ceil() * 80.,
        Part::Excerpt { quote, .. } => lines(quote, 62.) * 22.,
        Part::Image { .. } => 290.,
        Part::Figures { .. } => 50.,
        Part::Control { .. } => 70.,
    };
    own + 60.
}

/// What stands on the sheet itself.
fn on_sheet(view: &AnswerView) -> (Option<u16>, Option<u16>) {
    let lead = view
        .blocks
        .iter()
        .find(|b| matches!(b.part, Part::Text { .. }));
    let cover = view.blocks.iter().find(|b| {
        matches!(
            b.part,
            Part::Image {
                picture: Some(_),
                ..
            }
        )
    });
    (lead.map(|b| b.id), cover.map(|b| b.id))
}

/// How large an answer will be, before it has been drawn.
pub(super) fn guess(view: &AnswerView) -> Point {
    let (lead, cover) = on_sheet(view);
    let wide = |p: &Part| {
        matches!(
            p,
            Part::Table { .. }
                | Part::Chart { .. }
                | Part::Comparison { .. }
                | Part::Diagram { .. }
        )
    };
    let (mut left, mut right) = (120f32, 0f32);
    for b in &view.blocks {
        let own = high(&b.part);
        if wide(&b.part) {
            right += own;
        } else {
            left += own;
        }
        if Some(b.id) == lead || Some(b.id) == cover {
            left += 20.;
        }
    }
    let width = if right > 0. {
        LEAD + GUTTER + SIDE
    } else {
        LEAD
    };
    Point::new(width, left.max(right))
}

pub(super) struct Plan {
    narrow: bool,
    under: Vec<u16>,
    beside: Vec<u16>,
    pages_far: bool,
    pages: Vec<Cite>,
    found: HashMap<Cite, SharedString>,
    cards: Vec<CardId>,
}

impl AnswerLayer {
    fn sheet_plan(&mut self, doc: &AnswerView, narrow: bool) -> Rc<Plan> {
        if let Some(plan) = &self.plan
            && plan.narrow == narrow
        {
            return plan.clone();
        }
        let (under, beside, pages_far) = self.columns(doc, narrow);
        let mut counts: HashMap<Cite, usize> = HashMap::new();
        for n in doc.blocks.iter().flat_map(|b| cited(&b.part)) {
            *counts.entry(n).or_default() += 1;
        }
        let found = doc.found();
        let mut seen = HashSet::new();
        let mut pages: Vec<(Cite, &Source)> = doc
            .sources
            .iter()
            .zip(1..)
            .filter(|(s, _)| s.url.as_ref().is_some_and(|u| seen.insert(u.clone())))
            .map(|(s, n)| (n, s))
            .collect();
        pages.sort_by_key(|(n, _)| std::cmp::Reverse(counts.get(n).copied().unwrap_or(0)));

        let cards = doc
            .sources
            .iter()
            .zip(1..)
            .filter(|(s, n)| s.live && counts.contains_key(n))
            .filter_map(|(s, _)| s.card)
            .collect();
        let pages = pages.into_iter().map(|(n, _)| n).collect();
        let plan = Rc::new(Plan {
            narrow,
            under,
            beside,
            pages_far,
            pages,
            found,
            cards,
        });
        self.plan = Some(plan.clone());
        plan
    }

    /// Which column a part stands in. It keeps the one it was given.
    /// The last is whether the pages stand in the far one.
    fn columns(&mut self, view: &AnswerView, narrow: bool) -> (Vec<u16>, Vec<u16>, bool) {
        let (lead, cover) = on_sheet(view);
        let mut sides = (Vec::new(), Vec::new());
        let mut ends = (0f32, 0f32);
        for b in &view.blocks {
            let on = Some(b.id) == lead
                || Some(b.id) == cover
                || matches!(b.part, Part::Figures { .. } | Part::Control { .. });
            let own = high(&b.part);
            if on {
                ends.0 += own;
                continue;
            }
            let wide = matches!(
                b.part,
                Part::Table { .. }
                    | Part::Chart { .. }
                    | Part::Comparison { .. }
                    | Part::Diagram { .. }
            );
            let far = *self
                .far
                .entry(b.id)
                .or_insert(wide || ends.1 + own * 0.5 <= ends.0);
            if far && !narrow {
                ends.1 += own;
                sides.1.push(b.id);
            } else {
                ends.0 += own;
                sides.0.push(b.id);
            }
        }
        let far = !sides.1.is_empty() && ends.1 + 160. < ends.0;
        (sides.0, sides.1, far)
    }

    /// What a page looks like: as it is open, or as it presents itself.
    pub(super) fn page_look(&mut self, source: Option<&Source>, cx: &mut Context<Self>) -> Still {
        let Some(source) = source else {
            return Still::None;
        };
        if let Some(url) = source.url.clone() {
            let look = self.look_of(&url, cx);
            if matches!(look, Still::Ready { .. }) {
                return look;
            }
        }
        source.picture.clone().map_or(Still::None, still)
    }

    pub(super) fn draw_answer(
        &mut self,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
        kids: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(paper) = self.bounds() else { return };
        let visible = self.extent.get().is_none() || sight.sees(paper);
        if !visible && self.cards.is_empty() {
            return;
        }
        let Some((doc, at)) = self.doc.clone() else {
            return;
        };
        let s = sight.scale;
        let (front, aside) = split(sight.wide());
        let (narrow, aside) = (aside.is_none(), aside.unwrap_or(SIDE));
        let plan = self.sheet_plan(&doc, narrow);
        self.cables_in(&doc, at, sight, lines);
        if !visible {
            return;
        }
        let pages_far = plan.pages_far;
        let lead: Probe = Default::default();
        #[cfg(feature = "check-app")]
        {
            self.measured.clear();
            self.measured.push(lead.clone());
        }
        let sheet = self.sheet(&doc, sight, window, cx);
        let pages = match pages_far {
            true if aside < 500. => self.pages(&doc, 3, aside, sight, cx),
            true => self.pages(&doc, 4, aside, sight, cx),
            false => self.pages(&doc, 3, front - INDENT, sight, cx),
        };
        let mut ends: [Vec<Probe>; 2] = Default::default();
        let mut column = |this: &mut Self, ids: &[u16], far: bool, cx: &mut Context<Self>| {
            let width = if far { aside } else { front - INDENT };
            let blocks = doc.blocks.iter().filter(|b| ids.contains(&b.id));
            let mut out: Vec<AnyElement> = Vec::new();
            for block in blocks {
                let Some((el, end)) = this.standing(&doc, block, width, sight, cx) else {
                    continue;
                };
                ends[usize::from(far)].push(end);
                out.push(el);
            }
            out
        };
        let mut below = column(self, &plan.under, false, cx);
        let mut side = column(self, &plan.beside, true, cx);
        if let Some((pages, end)) = pages {
            ends[usize::from(pages_far)].push(end);
            if pages_far { &mut side } else { &mut below }.push(pages);
        }
        let wide = !side.is_empty();
        let (ink, from, extent) = (sight.ink(false), lead.clone(), self.extent.clone());
        let origin = sight.at(Rect::new(at.x, at.y, 1., 1.)).origin;
        let cables = canvas(
            move |bounds, _, _| {
                let size = Point::new(
                    f32::from(bounds.size.width) / s.0,
                    f32::from(bounds.size.height) / s.0,
                );
                extent.set(Some(size));
            },
            move |_, _, window, _| {
                let Some(sheet) = from.get() else { return };
                let draw = |points: Vec<gpui::Point<Pixels>>, window: &mut Window| {
                    paint_cable(
                        &Cable {
                            points,
                            ink,
                            dot: true,
                        },
                        s,
                        window,
                    )
                };
                let level = sheet.top() + s.at(LEVEL);
                for end in ends[1].iter().filter_map(|p| p.get()) {
                    let (x, y) = (end.left() - s.at(OFF), end.center().y);
                    let trunk = sheet.right() + s.at(GUTTER / 2.);
                    let mut points = vec![gpui::point(sheet.right(), level)];
                    if (y - level).abs() > s.at(1.) {
                        points.extend([gpui::point(trunk, level), gpui::point(trunk, y)]);
                    }
                    points.push(gpui::point(x, y));
                    draw(points, window);
                }
                let stem = sheet.left() + s.at(INDENT / 2. - 4.);
                for end in ends[0].iter().filter_map(|p| p.get()) {
                    let (x, y) = (end.left() - s.at(OFF - 2.), end.center().y);
                    let points = vec![
                        gpui::point(stem, sheet.bottom()),
                        gpui::point(stem, y),
                        gpui::point(x, y),
                    ];
                    draw(points, window);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let answer = div()
            .id("answer")
            .role(gpui::Role::Article)
            .aria_label(doc.name())
            .absolute()
            .left(px(origin.x))
            .top(px(origin.y))
            .flex()
            .items_start()
            .gap(s.at(GUTTER))
            .child(cables)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(s.at(front))
                    .child(div().relative().child(sheet).child(probe(&lead)))
                    .when(!below.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(s.at(APART))
                                .pl(s.at(INDENT))
                                .pt(s.at(32.))
                                .children(below),
                        )
                    }),
            )
            .when(wide, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(s.at(aside))
                        .pt(s.at(LEVEL - 13.))
                        .gap(s.at(APART))
                        .children(side),
                )
            });
        kids.push(answer.into_any_element());
    }

    /// The pages that stand on the canvas lead into the answer.
    fn cables_in(
        &self,
        doc: &AnswerView,
        at: Point,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
    ) {
        let mut seen = HashSet::new();
        let own = self
            .question
            .iter()
            .flat_map(|q| q.pages.iter().map(|p| p.0));
        let cards = self.plan.iter().flat_map(|plan| plan.cards.iter().copied());
        let lit = self.hover.and_then(|n| doc.source(n)).and_then(|s| s.card);
        for card in own.chain(cards).filter(|c| seen.insert(*c)) {
            let Some(page) = self.cards.get(&card) else {
                continue;
            };
            let (right, y) = (page.end().x, page.center().y);
            // A page the person put somewhere else stays on its own.
            if right + 24. > at.x || at.x - right > 900. {
                continue;
            }
            let level = at.y + LEVEL;
            let trunk = at.x - 44.;
            if !sight.sees(
                Rect::between(Point::new(right.min(trunk), y), Point::new(at.x, level))
                    .expand(Point::new(OFF, OFF)),
            ) {
                continue;
            }
            let mut points = vec![(right, y)];
            if (y - level).abs() > 1. {
                points.extend([(trunk, y), (trunk, level)]);
            }
            points.push((at.x - OFF, level));
            lines.push(sight.cable(&points, lit == Some(card)));
        }
    }

    /// The sheet: what was asked, the answer, why, its numbers and what can
    /// be set.
    fn sheet(
        &mut self,
        doc: &AnswerView,
        sight: &Sight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (lead, cover) = on_sheet(doc);
        let of = |id: Option<u16>| {
            doc.blocks
                .iter()
                .find(|b| Some(b.id) == id)
                .map(|b| &b.part)
        };
        let mut told = Told {
            asked: first_line(&doc.asked),
            ..Told::default()
        };
        let mut sources = Vec::new();
        if let Some(Part::Text {
            title,
            text,
            sources: own,
            ..
        }) = of(lead)
        {
            told.title = title.clone();
            told.words = text.clone();
            told.new = lead.map_or(0., |id| self.fresh(id, 0));
            sources = own.clone();
        }
        let picture = match of(cover) {
            Some(Part::Image {
                picture: Some(picture),
                ..
            }) => still(picture.clone()),
            _ => Still::None,
        };
        let mut under: Vec<AnyElement> = Vec::new();
        if !sources.is_empty() {
            under.push(self.origins(doc, &sources, sight, cx));
        }
        for b in &doc.blocks {
            if let Part::Figures { items } = &b.part
                && !items.is_empty()
            {
                under.push(self.figures(b.id, items, sight, cx));
            }
        }
        for b in &doc.blocks {
            if let Part::Control {
                label,
                input,
                value,
            } = &b.part
            {
                under.push(self.control(b.id, label, input, *value, sight, cx));
            }
        }
        under.extend(self.rewrite(doc, sight, cx));
        // A lower budget may say it shorter; the control stays under the hand.
        let moved = self.moved(doc);
        told.high = self.high.get();
        told.hold = moved;
        Lead {
            told,
            picture,
            past: self.outdated(doc),
            measure: (!moved).then(|| self.high.clone()),
            under,
            foot: Some(self.foot(doc, sight, window, cx)),
            scale: sight.scale,
        }
        .into_any_element()
    }

    /// The sites behind these citations, each once, in the order first cited.
    fn origins(
        &self,
        doc: &AnswerView,
        list: &[Cite],
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut out: Vec<Origin> = Vec::new();
        let mut list = list.to_vec();
        list.sort_unstable();
        for n in list {
            let Some(s) = doc.source(n) else { continue };
            if out.iter().all(|o| o.site != s.site) {
                out.push(Origin {
                    source: n,
                    icon: self.tuned(&s.icon, &sight.look),
                    site: s.site.clone(),
                });
            }
        }
        origins(out, &self.trace(cx), &sight.look, sight.scale).into_any_element()
    }

    /// One part with its name, at the end of its line.
    fn standing(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Probe)> {
        let (s, look) = (sight.scale, sight.look);
        let drawn = self.part(doc, block, width, sight, cx)?;
        let id = block.id;
        let end: Probe = Default::default();
        let came = self.arrived.get(&id).map_or(1., |at| eased(*at));
        let over = self.over == Some(id);
        let keep = self.keep_part(block, sight, cx);
        let named = !drawn.name.is_empty();
        let head = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h(s.at(26.))
                    .flex()
                    .items_center()
                    .when(named, |el| el.child(part_name(drawn.name, &look, s)))
                    .child(
                        // The line ends level with the first line of the name.
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .h(s.at(26.))
                            .child(probe(&end)),
                    ),
            )
            .children(drawn.act)
            .children(keep.map(|keep| div().opacity(if over { 1. } else { 0. }).child(keep)));
        let el = div()
            .id(("part", id as usize))
            .relative()
            .bg(look.tone.well)
            .top(s.at((1. - came) * 8.))
            .opacity(came)
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                let to = inside.then_some(id);
                if this.over != to && (*inside || this.over == Some(id)) {
                    this.over = to;
                    cx.notify();
                }
            }))
            .child(head)
            .child(drawn.body)
            .when(!drawn.cites.is_empty(), |el| {
                el.child(div().pt(s.of(space::s4())).child(self.origins(
                    doc,
                    &drawn.cites,
                    sight,
                    cx,
                )))
            });
        #[cfg(feature = "check-app")]
        let el = el.child(self.measure_part());
        Some((el.into_any_element(), end))
    }

    #[cfg(feature = "check-app")]
    fn measure_part(&mut self) -> impl IntoElement + use<> {
        let part = Probe::default();
        let marker = probe(&part);
        self.measured.push(part);
        marker
    }

    /// The pages it was read from, as small pages: those it rests on first.
    fn pages(
        &mut self,
        doc: &AnswerView,
        across: usize,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Probe)> {
        /// Between two pages.
        const BETWEEN: f32 = 16.;
        let (s, look) = (sight.scale, sight.look);
        let wide = (width - BETWEEN * (across as f32 - 1.)) / across as f32;
        let plan = self.plan.clone()?;
        let total = plan.pages.len();
        if total == 0 {
            return None;
        }
        let shown = if self.all_pages { total } else { across * 2 };
        let more = total.saturating_sub(shown);
        let end: Probe = Default::default();
        let trace = self.trace(cx);
        let mut tiles: Vec<AnyElement> = plan
            .pages
            .iter()
            .copied()
            .filter_map(|n| Some((n, doc.source(n)?)))
            .take(shown)
            .map(|(n, source)| {
                let picture = self.page_look(Some(source), cx);
                let tile = PageTile {
                    title: source.title.clone(),
                    site: source.site.clone(),
                    icon: self.tuned(&source.icon, &look),
                    picture,
                    found: plan.found.get(&n).cloned().unwrap_or_default(),
                    face: PageFace::Plain,
                    lit: self.hover == Some(n),
                    turning: self.turning,
                    scale: s,
                };
                let el = div()
                    .id(("source", n as usize))
                    .w(s.at(wide))
                    .flex_none()
                    .child(tile);
                let name = format!("{}, {}", source.title, source.site).into();
                trace
                    .wire(el, Some(n), name, s.of(radius::row()), &look)
                    .into_any_element()
            })
            .collect();
        // Rows of their own: a row that wraps does so elsewhere when zoomed.
        let mut rows = Vec::new();
        while !tiles.is_empty() {
            let rest = tiles.split_off(across.min(tiles.len()));
            let row = std::mem::replace(&mut tiles, rest);
            rows.push(div().flex().items_start().gap(s.at(BETWEEN)).children(row));
        }
        let count = if total == 1 {
            "Read from one page".to_owned()
        } else {
            format!("Read from {total} pages")
        };
        let el = div()
            .flex()
            .flex_col()
            .bg(look.tone.well)
            .gap(s.of(space::s12()))
            .child(
                div()
                    .relative()
                    .h(s.at(26.))
                    .flex()
                    .items_center()
                    .child(words(count, text::label(), 1, look.ink.secondary, s))
                    .child(probe(&end)),
            )
            .child(div().flex().flex_col().gap(s.at(20.)).children(rows))
            .when(more > 0, |el| {
                el.child(
                    div()
                        .id("answer-more-pages")
                        .role(gpui::Role::Button)
                        .aria_label(format!("Show {more} more pages"))
                        .tab_index(0)
                        .cursor_pointer()
                        .child(words(
                            format!("{more} more"),
                            text::small(),
                            1,
                            look.ink.tertiary,
                            s,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.all_pages = true;
                            cx.notify();
                        })),
                )
            });
        #[cfg(feature = "check-app")]
        let el = el.relative().child(self.measure_part());
        Some((el.into_any_element(), end))
    }
}

impl AnswerView {
    /// What each source gave the answer, in one line: the first value taken
    /// from it, with its name.
    pub(super) fn found(&self) -> HashMap<Cite, SharedString> {
        const SHORT: usize = 20;
        let mut out: HashMap<Cite, SharedString> = HashMap::new();
        let mut take = |n: Cite, name: &str, value: &str| {
            // What would be cut off says nothing.
            let fits = name.chars().count() + value.chars().count() <= SHORT;
            if fits && !super::parts::empty(value) {
                out.entry(n)
                    .or_insert_with(|| format!("{name}: {value}").into());
            }
        };
        for b in &self.blocks {
            match &b.part {
                Part::Figures { items } => {
                    for (name, value, source) in items {
                        if let Some(n) = source {
                            take(*n, name, value);
                        }
                    }
                }
                Part::Table { rows, .. } => {
                    for row in rows {
                        let name = row.first().map(|c| c.words().clone()).unwrap_or_default();
                        for cell in row.iter().skip(1) {
                            if let Cell::Observed(value, n) = cell {
                                take(*n, &name, value);
                            }
                        }
                    }
                }
                Part::Comparison { fields, options } => {
                    for o in options {
                        if let (Some(field), Some(value)) = (fields.first(), o.values.first()) {
                            take(o.source, &super::parts::capital(field), value);
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }
}
