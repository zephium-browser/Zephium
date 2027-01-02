//! The answer laid out: one sheet, as wide as what it holds asks for, with
//! its parts one under the other. It begins as the question, takes in the
//! pages that are read for it, and says the answer in the same place.

use std::cell::Cell as Spot;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{canvas, Bounds, Pixels};
use zephium_ui::parts::answer::{
    marks, origins, part_name, words, Far, Folded, Lead, Origin, Told, Trace, PAD,
};
use zephium_ui::parts::found::{Cable, Still};
use zephium_ui::tokens::{line, space, text};

use super::after::first_line;
use super::layer::{eased, AnswerLayer, Sight};
use super::parts::{cited, still};
use super::*;

/// One fact, words to read, and things against each other.
pub(super) const FACT: f32 = 460.;
const READ: f32 = super::written::MEASURE + PAD * 2.;
const WIDE: f32 = 880.;
/// The room an answer may come to need, with the way that leads to it.
pub(super) const WIDTH: f32 = super::stands::SPREAD + super::stands::way::WHOLE;
/// What the window keeps free beside the sheet.
const AIR: f32 = 64.;
/// So much smaller the pages and the answer may be to be seen together, and
/// how wide an answer is that needs no more.
const BOTH_SEEN: f32 = 0.9;
const ENOUGH: f32 = 880.;
/// Where lines from open pages reach the sheet, and how far off they end.
const LEVEL: f32 = 38.;
const OFF: f32 = 11.;
/// Under this zoom a sheet is its picture and its name, until it is again
/// this much nearer.
const FAR: f32 = 0.44;
const NEAR: f32 = 0.48;
/// Marks of pages beside the line the work folds into.
const MARKS: usize = 8;

/// How large something came out, once it was drawn.
type Extent = Rc<Spot<Option<Point>>>;

pub(in crate::shell) type Probe = Rc<Spot<Option<Bounds<Pixels>>>>;

/// How high a part will be, near enough to place the sheet before it has
/// been drawn.
fn high(part: &Part) -> f32 {
    let lines = |words: &str, wide: f32| (words.chars().count() as f32 / wide).ceil().max(1.);
    let own = match part {
        Part::Text { text, .. } => lines(text, 84.) * 22.,
        Part::Table { rows, .. } => 76. + rows.len() as f32 * 40.,
        Part::Chart { points, .. } => 64. + points.len() as f32 * 34.,
        Part::Comparison { options, .. } => 60. + options.len() as f32 * 48.,
        Part::Plan { items, .. } => {
            let each = items.iter().map(|i| 42. + lines(&i.0, 84.) * 22.);
            each.sum()
        }
        Part::Diagram { nodes, .. } => (nodes.len() as f32 / 2.).ceil() * 80.,
        Part::Excerpt { quote, .. } => lines(quote, 80.) * 22.,
        Part::Image { .. } | Part::Listing(_) => 250.,
        Part::Figures { .. } => 50.,
        Part::Control { .. } => 70.,
        Part::Pair(_) => 80.,
        Part::Day { events, .. } => events.len() as f32 * 56.,
        Part::Letter { body, .. } => 120. + lines(body, 80.) * 22.,
        Part::Written(section) => super::written::high(section),
    };
    own + 50.
}

/// What the sheet says first, and the picture beside it.
fn first(view: &AnswerView) -> (Option<u16>, Option<u16>) {
    let text = |b: &&Block| matches!(b.part, Part::Text { .. });
    let cover = |b: &&Block| {
        matches!(
            b.part,
            Part::Image {
                picture: Some(_),
                ..
            }
        )
    };
    let id = |b: &Block| b.id;
    (
        view.blocks.iter().find(text).map(id),
        view.blocks.iter().find(cover).map(id),
    )
}

/// Whether the answer is one fact, with a few words about it at most.
fn fact(view: &AnswerView) -> bool {
    let long: usize = view.blocks.iter().map(|b| b.part.letters()).sum();
    let small = view.blocks.iter().all(|b| match &b.part {
        Part::Pair(pair) => !pair.alike,
        Part::Figures { items } => items.len() < 3,
        part => part.is_text(),
    });
    // While more of it comes, it is not the whole of it yet.
    small && long <= 220 && (view.next.is_none() || !view.written())
}

/// How wide the sheet is for what it holds.
pub(super) fn wide(view: &AnswerView) -> f32 {
    if view.made.is_some() {
        return crate::shell::made::CROWN;
    }
    if let Some(layout) = &view.stands {
        return super::stands::wide(layout);
    }
    if fact(view) {
        return FACT;
    }
    let sources: HashSet<Cite> = view
        .blocks
        .iter()
        .filter_map(|b| match &b.part {
            Part::Listing(item) => Some(item.source),
            _ => None,
        })
        .collect();
    let across = view.blocks.iter().any(|b| match &b.part {
        Part::Table { columns, .. } => columns.len() > 2,
        Part::Comparison { .. } | Part::Diagram { .. } => true,
        _ => false,
    });
    if !view.written() && (across || sources.len() > 1) {
        WIDE
    } else {
        READ
    }
}

/// The room for an answer on a canvas this wide, where `before` of it stands
/// at its left. It is seen with that where both can be read, and else alone,
/// with the lines that lead to it.
pub(super) fn room(view: f32, before: Option<f32>) -> f32 {
    let all = view - AIR;
    let room = match before {
        Some(before) => {
            let beside = all - before;
            let nearly = (all / BOTH_SEEN - before).min(ENOUGH);
            match (beside >= ENOUGH, nearly >= super::stands::BOTH) {
                (true, _) => beside,
                (_, true) => nearly,
                _ => all - super::stands::way::ON,
            }
        }
        None => all,
    };
    room.max(FACT)
}

/// How large an answer will be, before it has been drawn.
pub(super) fn guess(view: &AnswerView) -> Point {
    if view.made.is_some() {
        return Point::new(1200., 900.);
    }
    let parts: f32 = view.blocks.iter().map(|b| high(&b.part)).sum();
    match &view.stands {
        Some(layout) => Point::new(super::stands::guess(layout), (130. + parts).min(720.)),
        None => Point::new(wide(view), 130. + parts),
    }
}

impl Part {
    fn is_text(&self) -> bool {
        use zephium_host::cards::runs::Section as S;
        matches!(
            self,
            Self::Text { .. } | Self::Written(S::Text { .. } | S::Title { .. } | S::Next { .. })
        )
    }
    pub(super) fn letters(&self) -> usize {
        match self {
            Self::Text { title, text, .. } => title.chars().count() + text.chars().count(),
            Self::Written(section) => super::written::letters(section),
            _ => 0,
        }
    }
}

/// What is worked out once for an answer, not for every frame.
pub(super) struct Plan {
    /// One source for each site, those the answer rests on most first.
    marks: Vec<Cite>,
    pages: usize,
    /// The pages it rests on, those it rests on most first.
    pub(super) leaves: Vec<Cite>,
    pub(super) found: HashMap<Cite, SharedString>,
    /// Pages of it that are open on the canvas.
    cards: Vec<CardId>,
}

impl Plan {
    fn of(doc: &AnswerView) -> Self {
        let mut counts: HashMap<Cite, usize> = HashMap::new();
        for n in doc.blocks.iter().flat_map(|b| cited(&b.part)) {
            *counts.entry(n).or_default() += 1;
        }
        let mut order: Vec<(Cite, &Source)> = (1..).zip(&doc.sources).collect();
        order.retain(|(_, s)| s.url.is_some());
        order.sort_by_key(|(n, _)| std::cmp::Reverse(counts.get(n).copied().unwrap_or(0)));
        let mut seen = HashSet::new();
        let cards = order
            .iter()
            .filter(|(n, s)| s.live && counts.contains_key(n));
        Self {
            cards: cards.filter_map(|(_, s)| s.card).collect(),
            marks: order
                .iter()
                .filter(|(_, s)| seen.insert(s.site.clone()))
                .map(|(n, _)| *n)
                .collect(),
            pages: doc.pages(),
            leaves: {
                let mut seen = HashSet::new();
                let named = order.iter().filter(|(n, _)| counts.contains_key(n));
                let named = named.filter(|(_, s)| seen.insert(s.url.clone()));
                named.map(|(n, _)| *n).collect()
            },
            found: doc.found(),
        }
    }
}

/// Plain ground under what is read on the canvas itself.
pub(super) fn clear_ground(sight: &Sight) -> Div {
    let reach = -sight.scale.of(space::s16());
    div()
        .absolute()
        .top(reach)
        .bottom(reach)
        .left(reach)
        .right(reach)
        .bg(sight.look.tone.well)
}

impl AnswerLayer {
    pub(super) fn plan_of(&mut self, doc: &AnswerView) -> Rc<Plan> {
        let plan = self.plan.take().unwrap_or_else(|| Rc::new(Plan::of(doc)));
        self.plan = Some(plan.clone());
        plan
    }

    /// Where all of it stands: what was asked, the way, and the answer.
    pub(in crate::shell) fn paper(&self) -> Option<Rect> {
        let both = self.way().into_iter().chain(self.bounds());
        both.reduce(crate::model::union)
    }

    /// How wide the sheet is now. It only grows while an answer comes in.
    fn width(&mut self, view: f32) -> f32 {
        let wants = self
            .doc
            .as_ref()
            .map_or(super::stands::BROAD, |(doc, _)| wide(doc));
        let before = self.before_it().map(|r| r.size.x + super::stands::way::ON);
        let room = room(view, before);
        self.room = room;
        let now = match self.wide {
            Some((from, to, at)) if to != wants => {
                let here = from + (to - from) * eased(at);
                self.wide = Some((here, wants, Instant::now()));
                here
            }
            Some((from, to, at)) => from + (to - from) * eased(at),
            None => {
                self.wide = Some((wants, wants, Instant::now()));
                wants
            }
        };
        now.min(room)
    }

    /// What a page looks like: as it is open, or as it presents itself.
    pub(super) fn page_look(&mut self, source: Option<&Source>, cx: &mut Context<Self>) -> Still {
        let Some(source) = source else {
            return Still::None;
        };
        if let Some(url) = source.url.clone().filter(|_| !source.entered) {
            let look = self.look_of(&url, cx);
            if !look.is_none() {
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
        let Some(paper) = self.paper() else { return };
        self.marks.anew(self.by_hand(cx));
        self.earlier(paper, sight, lines, kids, cx);
        let doc = self.doc.clone().map(|d| d.0);
        self.cables_in(doc.as_deref(), paper, sight, lines);
        let seen = self.extent.get().or(self.way_extent.get()).is_some();
        if seen && !sight.sees(paper) {
            self.blocks_away(cx);
            return;
        }
        if let Some(doc) = &doc {
            kids.push(
                self.sheet_of(doc, sight, Some(window), cx)
                    .into_any_element(),
            );
        }
        let way = self.way_to_it(doc.as_deref(), sight, cx);
        kids.extend(way.map(IntoElement::into_any_element));
        self.settle_seats(window, cx);
    }

    /// The answer itself, at the end of the way.
    fn sheet_of(
        &mut self,
        doc: &AnswerView,
        sight: &Sight,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let bounds = self.bounds().unwrap_or_default();
        let drawn = self.extent.get().is_some();
        let s = sight.scale;
        let live = window.is_some();
        if live {
            let reduce = sight.look.reduce_motion || !drawn;
            let off = if self.far.heads_open() {
                s.0 < NEAR
            } else {
                s.0 < FAR
            };
            self.far.turn(off && drawn, reduce);
        }
        let width = self.width(sight.wide());
        let drawn = (drawn && live).then_some(bounds);
        let sheet = self.answered(doc, width, drawn, sight, window, cx);
        let at = self.stands_at(bounds.origin, sight);
        let bare = doc.stands.is_some() || doc.made.is_some();
        let sheet = self.laid(at, width, bare, sheet, sight, cx);
        self.holds(sheet, cx)
            .id("answer")
            .role(gpui::Role::Article)
            .aria_label(match doc.still_open() {
                open if open.is_empty() => doc.name(),
                open => format!("{}. {open}", doc.name()).into(),
            })
    }

    /// What was asked, and the pages that lead from it to the answer.
    fn way_to_it(
        &mut self,
        doc: Option<&AnswerView>,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let q = self.question.take()?;
        let way = self.way_drawn(&q, doc, sight, cx);
        let name = SharedString::from(format!("What was asked: {}", first_line(&q.words)));
        self.question = Some(q);
        let way = self.holds(way, cx).id("the-way");
        Some(way.role(gpui::Role::Group).aria_label(name))
    }

    /// An answer in its place on the canvas, which notes how large it is.
    fn laid(
        &mut self,
        at: Point,
        width: f32,
        bare: bool,
        sheet: AnyElement,
        sight: &Sight,
        cx: &Context<Self>,
    ) -> Div {
        let s = sight.scale;
        let place: Probe = Probe::default();
        #[cfg(feature = "check-app")]
        {
            self.measured = Some(place.clone());
        }
        let sizes = (self.extent.clone(), self.measured_at.clone());
        let probe = self.probe(sizes, place, s, cx);
        // What stands on the canvas itself is read on plain ground.
        let clear = bare.then(|| clear_ground(sight));
        let at = sight.at(Rect::new(at.x, at.y, 1., 1.));
        div()
            .absolute()
            .left(px(at.origin.x))
            .top(px(at.origin.y))
            // What stands on the canvas itself is as wide as all of it.
            .when(!bare, |el| el.w(s.at(width)))
            .children(clear)
            .child(sheet)
            .child(probe)
    }

    /// Notes how large the thing around it is, in canvas units.
    pub(super) fn probe(
        &self,
        (extent, measured_at): (Extent, Rc<Spot<f32>>),
        place: Probe,
        s: zephium_ui::parts::answer::Scale,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let layer = cx.weak_entity();
        canvas(
            move |bounds, _, cx| {
                let size = Point::new(
                    f32::from(bounds.size.width) / s.0,
                    f32::from(bounds.size.height) / s.0,
                );
                let was = extent.replace(Some(size));
                // Words break a little differently on the way to another
                // nearness.
                let is_still = measured_at.replace(s.0) == s.0;
                if is_still
                    && was.is_none_or(|was| {
                        let off = was - size;
                        off.x.abs().max(off.y.abs()) > 1.
                    })
                {
                    // Whoever keeps it in view hears how high it came out.
                    cx.defer(move |cx| {
                        let _ = layer.update(cx, |_, cx| cx.notify());
                    });
                }
                place.set(Some(bounds));
            },
            |_, _, _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// What was asked and answered before this, and the lines along which
    /// one went on.
    fn earlier(
        &mut self,
        paper: Rect,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
        kids: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        self.line_up(paper.origin, cx);
        let mut next = paper;
        for (i, turn) in self.history.clone().iter().enumerate().rev() {
            let turn_ = turn.read(cx);
            let Some((answer, place)) = turn_.bounds().zip(turn_.paper()) else {
                continue;
            };
            lines.push(turn_.goes_on(answer, next, sight));
            next = place;
            let known = turn_.extent.get().is_some();
            turn.update(cx, |turn, cx| {
                turn.looks.frame();
                turn.marks.anew(turn.by_hand(cx));
                if (!known || sight.sees(place))
                    && let Some((doc, _)) = turn.doc.clone()
                {
                    let page = turn.sheet_of(&doc, sight, None, cx);
                    kids.push(page.id(("earlier-turn", i)).into_any_element());
                    let way = turn.way_to_it(Some(&doc), sight, cx);
                    kids.extend(way.map(|way| way.id(("earlier-way", i)).into_any_element()));
                }
                turn.looks.trim(cx);
            });
        }
    }

    /// The line from where one asked on to what came of it.
    fn goes_on(&self, from: Rect, to: Rect, sight: &Sight) -> (bool, Cable) {
        let spots = self.spots.borrow();
        let asked = super::stands::asked_at(self.led).and_then(|key| spots.of(key));
        let y = asked.map_or(from.end().y - LEVEL, |at| at.center().y);
        let (start, end) = (from.end().x + OFF, to.origin.x - OFF);
        let level = to.origin.y + super::stands::way::LINE_AT;
        sight.cable(Point::new(start, y), Point::new(end, level), false)
    }

    /// The pages that stand on the canvas lead into the sheet.
    fn cables_in(
        &self,
        doc: Option<&AnswerView>,
        paper: Rect,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
    ) {
        /// What lies nearer is beside it, and needs no line to say so.
        const NEAR: f32 = 64.;
        let mut seen = HashSet::new();
        let own = self
            .question
            .iter()
            .flat_map(|q| q.pages.iter().map(|p| p.0));
        let cards = self.plan.iter().flat_map(|plan| plan.cards.iter().copied());
        let lit = self.hover.and_then(|n| doc?.source(n)).and_then(|s| s.card);
        let level = match self.question.is_some() {
            true => paper.origin.y + super::stands::way::LINE_AT,
            false => paper.origin.y + LEVEL,
        };
        for card in own.chain(cards).filter(|c| seen.insert(*c)) {
            let Some(page) = self.cards.get(&card) else {
                continue;
            };
            let y = page.center().y;
            // A page the person put somewhere else stays on its own.
            let (from, to) = if page.origin.x > paper.end().x + NEAR {
                (page.origin.x - OFF, paper.end().x + OFF)
            } else if page.end().x + NEAR < paper.origin.x {
                (page.end().x + OFF, paper.origin.x - OFF)
            } else {
                continue;
            };
            if (from - to).abs() > 900. {
                continue;
            }
            let ends = Rect::between(Point::new(from, y), Point::new(to, level));
            if !sight.sees(ends.expand(Point::new(OFF, OFF))) {
                continue;
            }
            let (from, to) = (Point::new(from, y), Point::new(to, level));
            lines.push(sight.cable(from, to, lit == Some(card)));
        }
    }

    /// The sheet with the answer: what it comes to, its parts in their
    /// order, and at its foot where it is from and what to do with it.
    pub(super) fn answered(
        &mut self,
        doc: &AnswerView,
        width: f32,
        drawn: Option<Rect>,
        sight: &Sight,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let room = width - PAD * 2.;
        if doc.made.is_some() {
            let blocks = self.drawn_blocks(doc, sight, window, cx);
            return blocks.unwrap_or_else(|| div().into_any_element());
        }
        if let Some(layout) = &doc.stands {
            return self.composed(doc, layout, width, sight, window, cx);
        }
        if doc.written() {
            return self.written(doc, width, drawn, sight, window, cx);
        }
        let (lead, cover) = first(doc);
        let pairs = |b: &Block| matches!(&b.part, Part::Pair(pair) if !pair.alike);
        // A worked out fact is the answer, and words about it follow.
        let leads = !doc.blocks.first().is_some_and(pairs);
        let mut told = Told {
            asked: zephium_host::cards::runs::regional(&first_line(&doc.asked)).into(),
            ..Told::default()
        };
        let mut under: Vec<AnyElement> = Vec::new();
        let of = |id: Option<u16>| doc.blocks.iter().find(|b| Some(b.id) == id);
        if leads && let Some(Part::Text { title, text, .. }) = of(lead).map(|b| &b.part) {
            told.title = title.clone();
            told.words = text.clone();
            told.new = lead.map_or(0., |id| self.fresh(id, 0));
        }
        let picture = match of(cover).map(|b| &b.part) {
            Some(Part::Image {
                picture: Some(picture),
                ..
            }) => still(picture.clone()),
            _ => Still::None,
        };
        let numbers = |b: &&Block| matches!(b.part, Part::Figures { .. } | Part::Control { .. });
        for b in doc.blocks.iter().filter(numbers) {
            match &b.part {
                Part::Figures { items } if !items.is_empty() => {
                    under.push(self.figures(b.id, items, room, sight, cx));
                }
                Part::Control {
                    label,
                    input,
                    value,
                } => {
                    if window.is_some() {
                        under.push(self.control(b.id, label, input, *value, sight, cx));
                    } else {
                        let (name, currency) = super::parts::named(label);
                        let line = format!("{} · {}", name, input.reads(*value, currency));
                        under.push(
                            words(line, text::body(), 2, sight.look.ink.secondary, sight.scale)
                                .into_any_element(),
                        );
                    }
                }
                _ => {}
            }
        }
        let shown = doc.blocks.iter().find_map(|b| match &b.part {
            Part::Pair(pair) => Some(pair),
            _ => None,
        });
        let again = |b: &Block| match &b.part {
            Part::Text { title, text, .. } => {
                title.is_empty() && shown.is_some_and(|pair| pair.repeats(text))
            }
            _ => false,
        };
        let said = |b: &&Block| {
            let first = Some(b.id) == cover || Some(b.id) == lead && leads;
            !first && !numbers(b) && !again(b)
        };
        let mut rest = doc.blocks.iter().filter(said).peekable();
        while let Some(block) = rest.next() {
            let Part::Listing(item) = &block.part else {
                under.extend(self.standing(doc, block, room, sight, cx));
                continue;
            };
            // Things of a kind stand beside each other.
            let mut list = vec![(block.id, item.clone())];
            while let Some((id, next)) = rest.peek().and_then(|b| match &b.part {
                Part::Listing(next) => Some((b.id, next.clone())),
                _ => None,
            }) {
                list.push((id, next));
                rest.next();
            }
            under.push(self.listings(doc, &list, room, sight, cx));
        }
        // A lower budget may say it shorter; the control stays under the hand.
        let moved = self.moved(doc);
        told.high = self.high.get();
        told.hold = moved;
        let far = drawn.filter(|_| self.far.part() > 0.).map(|r| Far {
            name: doc.says(),
            says: told.words.clone(),
            picture: match picture.is_none() {
                true => self.far_picture(doc, cx),
                false => picture.clone(),
            },
            size: (width, r.size.y),
            part: self.far.part(),
        });
        let foot = window.map(|w| self.foot(doc, room, sight, w, cx));
        Lead {
            told,
            picture,
            beside: room > 700.,
            past: self.outdated(doc),
            measure: (!moved).then(|| self.high.clone()),
            under,
            foot,
            far,
            scale: sight.scale,
        }
        .into_any_element()
    }

    /// The same for an answer that is written as one page.
    fn written(
        &mut self,
        doc: &AnswerView,
        width: f32,
        drawn: Option<Rect>,
        sight: &Sight,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let room = width - PAD * 2.;
        let trace = self.trace(cx);
        let page = self.paper_of(doc, room, (sight, &trace), (window.is_some(), true), cx);
        let mut under = vec![page];
        if window.is_some() {
            under.extend(self.again(doc, sight, cx));
        }
        let far = drawn.filter(|_| self.far.part() > 0.).map(|r| Far {
            name: doc.title_of().or_else(|| doc.opening()).unwrap_or_default(),
            says: match doc.title_of() {
                Some(_) => doc.opening().unwrap_or_default(),
                None => SharedString::default(),
            },
            picture: self.far_picture(doc, cx),
            size: (width, r.size.y),
            part: self.far.part(),
        });
        let foot = window.map(|w| self.foot(doc, room, sight, w, cx));
        Lead {
            told: Told::default(),
            picture: Still::None,
            beside: false,
            past: false,
            measure: None,
            under,
            foot,
            far,
            scale: sight.scale,
        }
        .into_any_element()
    }

    /// What an answer without a picture of its own looks like from far off:
    /// the first thing it names that has one.
    fn far_picture(&mut self, doc: &AnswerView, cx: &mut Context<Self>) -> Still {
        let shows = doc.blocks.iter().filter_map(|b| match &b.part {
            Part::Listing(item) => Some(item.source),
            Part::Comparison { options, .. } => {
                options.iter().min_by_key(|o| o.rank).map(|o| o.source)
            }
            Part::Written(section) => super::written::face(section),
            _ => None,
        });
        let shows: Vec<Cite> = shows.take(3).collect();
        shows
            .into_iter()
            .map(|n| self.page_look(doc.source(n), cx))
            .find(|look| matches!(look, Still::Ready { .. }))
            .unwrap_or_default()
    }

    /// Where the answer is from: the line its work folds into, the marks of
    /// its pages, and the work itself while that is open.
    fn way_there(
        &mut self,
        doc: &AnswerView,
        room: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        let plan = self.plan_of(doc);
        let part = self.fold.part();
        let sites = plan.marks.iter().take(MARKS).filter_map(|n| {
            let source = doc.source(*n)?;
            Some(Origin {
                source: *n,
                icon: self.tuned(&source.icon, &look),
                site: source.site.clone(),
                page: doc.apart(*n),
            })
        });
        let marks = marks(sites.collect(), &self.trace(cx), &look, s);
        let count = match plan.pages {
            0 => String::new(),
            1 => "1 page".into(),
            n => format!("{n} pages"),
        };
        let end = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(s.of(space::s8()))
            .child(marks)
            // One page is named by its mark.
            .when(plan.pages > 1, |el| {
                el.child(words(count, text::small(), 1, look.ink.tertiary, s))
            });
        let layer = cx.weak_entity();
        let more = doc.next.is_some()
            || (self.question.as_ref()).is_some_and(|q| self.state(q, sight).is_some());
        let line = Folded {
            name: if more {
                "What I read so far".into()
            } else {
                "How I got this".into()
            },
            open: part,
            end: end.into_any_element(),
            turn: std::rc::Rc::new(move |_, cx| {
                let _ = layer.update(cx, |this, cx| this.unfold(!this.unfolded, cx));
            }),
            scale: s,
        };
        let body = (part > 0.).then(|| self.way_body(doc, room, part, sight, cx));
        div()
            .flex()
            .flex_col()
            .child(line)
            .children(body)
            .into_any_element()
    }

    /// Every page it opened, as far as that is unfolded.
    pub(super) fn way_body(
        &mut self,
        doc: &AnswerView,
        room: f32,
        part: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = sight.scale;
        let question = self.question.take();
        let work = question
            .as_ref()
            .map(|q| self.work(q, Some(doc), room, sight, cx))
            .unwrap_or_default();
        self.question = question;
        let high = self.fold_high.clone();
        let whole = high.get();
        let body = div()
            .relative()
            .overflow_hidden()
            .h(s.at(whole * part))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .opacity(part)
                    .pt(s.of(space::s16()))
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s24()))
                    .children(work)
                    .child(
                        canvas(
                            move |b, window, _| {
                                let now = f32::from(b.size.height) / s.0;
                                if (high.replace(now) - now).abs() > 0.5 {
                                    window.refresh();
                                }
                            },
                            |_, _, _, _| (),
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    ),
            );
        zephium_ui::movement::pointer_when(self.fold.heads_open(), body)
    }

    /// The sheet's foot: where the run stands while there is more to come,
    /// then where it is from, then what can be done with it.
    fn foot(
        &mut self,
        doc: &AnswerView,
        room: f32,
        sight: &Sight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        let hair = zephium_ui::parts::answer::rule(&look);
        let row = || {
            div()
                .border_t(line::edge())
                .border_color(hair)
                .px(s.at(PAD))
                .py(s.of(space::s12()))
        };
        let state = self.question.as_ref().and_then(|q| self.state(q, sight));
        // Nothing is to be done with it while more of it comes.
        let comes = doc.next.is_some() || state.is_some();
        // A fact worked out here has no way to show.
        let way = doc.pages() > 0 || self.question.as_ref().is_some_and(|q| !q.hits.is_empty());
        div()
            .flex()
            .flex_col()
            .children(state.map(|state| row().child(state)))
            .when(way, |el| {
                el.child(row().child(self.way_there(doc, room, sight, cx)))
            })
            .when(!comes, |el| {
                el.child(row().child(self.onward(doc, sight, window, cx)))
            })
            .into_any_element()
    }

    /// One part with its name.
    pub(super) fn standing(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (s, look) = (sight.scale, sight.look);
        let drawn = self.part(doc, block, width, sight, cx)?;
        let id = block.id;
        let came = self.arrived.get(&id).map_or(1., |at| eased(*at));
        let over = self.over == Some(id);
        let named = !drawn.name.is_empty();
        let keep = self.keep_part(block, sight, cx).filter(|_| named);
        let head = (named || drawn.act.is_some()).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(s.of(space::s12()))
                .min_h(s.at(26.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(named, |el| el.child(part_name(drawn.name, &look, s))),
                )
                .children(keep.map(|keep| div().opacity(if over { 1. } else { 0. }).child(keep)))
                .children(drawn.act)
        });
        // What names its pages in its own cells says them no second time.
        // The sheet's own foot names them where one part rests on pages.
        let lead = first(doc).1.or(first(doc).0);
        let cites = |b: &&Block| Some(b.id) != lead && !super::parts::cited(&b.part).is_empty();
        let many = doc.blocks.iter().filter(cites).count() > 1;
        let says = matches!(
            block.part,
            Part::Text { .. } | Part::Excerpt { .. } | Part::Image { .. } | Part::Pair(_)
        );
        Some(
            div()
                .id(("part", id as usize))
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
                .children(head)
                .child(drawn.body)
                .when(says && many && !drawn.cites.is_empty(), |el| {
                    el.child(self.origins(doc, &drawn.cites, (sight, &self.trace(cx))))
                })
                .into_any_element(),
        )
    }

    /// The sites behind these citations, each once, in the order first cited.
    pub(super) fn origins(
        &self,
        doc: &AnswerView,
        list: &[Cite],
        (sight, trace): (&Sight, &Trace),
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
                    page: doc.apart(n),
                });
            }
        }
        origins(out, trace, &sight.look, sight.scale).into_any_element()
    }
}

impl AnswerView {
    /// What it comes to, in the fewest words it has.
    fn says(&self) -> SharedString {
        const SHORT: usize = 120;
        let name = self.name();
        let alone = self.blocks.iter().find_map(|b| match &b.part {
            Part::Text { title, text, .. } if title.is_empty() => Some(text.clone()),
            _ => None,
        });
        let alone = alone.filter(|t| name == first_line(&self.asked) && t.chars().count() <= SHORT);
        alone.unwrap_or(name)
    }

    /// What each source gave the answer, in one line.
    fn found(&self) -> HashMap<Cite, SharedString> {
        const SHORT: usize = 24;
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
        let written = self.blocks.iter().filter_map(|b| match &b.part {
            Part::Written(section) => Some(section),
            _ => None,
        });
        for (n, line) in zephium_host::cards::runs::taken(written) {
            out.entry(n).or_insert_with(|| line.into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(parts: Vec<Part>) -> AnswerView {
        AnswerView {
            card: CardId::from(1u128),
            asked: "".into(),
            blocks: (1..)
                .zip(parts)
                .map(|(id, part)| Block { id, part })
                .collect(),
            sources: vec![],
            next: None,
            said: None,
            stands: None,
            made: None,
            road: None,
        }
    }
    fn text(letters: usize) -> Part {
        Part::Text {
            title: "".into(),
            text: "a".repeat(letters).into(),
            sources: vec![],
            live: false,
        }
    }

    #[test]
    fn a_sheet_is_the_size_of_the_question() {
        assert_eq!(wide(&view(vec![text(80)])), FACT);
        assert_eq!(wide(&view(vec![text(900)])), READ);
        let table = Part::Table {
            title: "".into(),
            columns: vec!["".into(); 3],
            rows: vec![],
            sources: vec![],
            pick: None,
        };
        assert_eq!(wide(&view(vec![text(80), table])), WIDE);
    }
}
