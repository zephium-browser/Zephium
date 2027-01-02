//! The way to an answer, from left to right: what was asked, a line to each
//! thing that is looked for with the page it is read on, and from each page a
//! line on to what comes of it. Whoever is at work stands on that line, where
//! the work is. All of it stays where it came, and the answer stands at its
//! end.

use zephium_host::cards::runs::Asks;
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::parts::answer::Scale;
use zephium_ui::parts::card;
use zephium_ui::parts::found::{
    cables, say, site_mark, width, Cable, PageSeen, Still, Taken, Whose,
};
use zephium_ui::tokens::{radius, size, Depth};

use super::foot::Go;
use super::*;
use crate::shell::creature;

/// How wide what was asked stands, and the page of each thing.
const ASKED: f32 = 264.;
const PAGE: f32 = 300.;
/// From what was asked to the pages, and from them to the answer. The line
/// goes up and down in the middle of it.
pub(in crate::shell::answer) const ON: f32 = 80.;
/// One line runs through what was asked, the first page and the answer, so
/// far down. The name of the page stands over it.
pub(in crate::shell::answer) const LINE_AT: f32 = 42.;
/// A question longer than this is set smaller.
const LONG: usize = 90;
/// The name over a page, and from there to it.
const NAMED: (f32, f32) = (18., 8.);
/// From a page to what was taken from it, and from there to the next name.
const UNDER: f32 = 10.;
const NEXT: f32 = 28.;
/// How high what it asks is, with the answers to choose from and the line for
/// their own.
const ASKS: f32 = 170.;
/// So much of a page is seen under the next that was opened for the same.
const PILE: f32 = 5.;
/// Pages stand in no more places than this, one below the other.
const PLACES: usize = 6;
/// Between what lies deepest in a pile and the answer.
pub(in crate::shell::answer) const CLEAR: f32 = ON - 2. * PILE;
/// So much of the lines to an answer is seen where the pages have no room, and
/// nothing of those.
pub(in crate::shell::answer) const ENDS: f32 = 10.;
/// Where nothing says what each page is for, they stand in so many.
const LOOSE: usize = 3;
/// Whoever is at work, and the ground it stands on.
const WHO: f32 = 26.;
const GROUND: f32 = 34.;

/// How high the picture of a page is with so many of them, and how many lines
/// of what was taken from it are read.
fn measures(places: usize) -> (f32, usize) {
    match places {
        0..=2 => (168., 3),
        3 => (150., 2),
        4 => (108., 2),
        _ => (76., 1),
    }
}

/// One thing that is looked for, and the pages it is read on.
#[derive(Debug, PartialEq)]
struct Strand {
    place: usize,
    name: SharedString,
    pages: Vec<usize>,
    /// The one of them that lies on top.
    front: usize,
}

/// The search as it branches out, kept between frames.
#[derive(Default)]
pub(in crate::shell::answer) struct Reads {
    /// The pages in the order they came up, so that none takes another's
    /// place, and the one on top in each place.
    order: Vec<String>,
    fronts: HashMap<usize, String>,
    /// Where each stands in it: from, to, since.
    slots: HashMap<u64, (Rect, Rect, Instant)>,
    /// Whoever is at work, on the way from one place to the next.
    walk: Option<(Vec<Point>, Instant)>,
    /// The pages that are open on the canvas, and where the way to the answer
    /// has a place for each.
    open: Vec<(CardId, u64)>,
    seats: Vec<(CardId, Rect)>,
    /// Those of them with nothing on them yet.
    unread: HashSet<CardId>,
    turned: bool,
    /// Those that lie there, so that nothing is drawn over them.
    seated: HashSet<CardId>,
}

/// Pages that are open found their places in what is read.
pub(in crate::shell) struct Seats;
impl EventEmitter<Seats> for AnswerLayer {}

impl Reads {
    /// The place a page stands in.
    fn place(&self, q: &QuestionCard, hit: &Hit) -> usize {
        if q.threads.len() > 1 {
            return hit.thread.min(PLACES - 1);
        }
        let id = hit.id();
        self.order.iter().position(|o| *o == id).unwrap_or(0) % LOOSE
    }

    /// All of it stands elsewhere now, the answer at its end too.
    pub fn shift(&mut self, by: Point) {
        if let Some((from, to, _)) = self.slots.get_mut(&key("answer")) {
            (*from, *to) = (from.translated(by), to.translated(by));
        }
    }

    pub fn note(&mut self, q: &QuestionCard) {
        let there = || q.hits.iter().filter(|h| h.fate != Fate::Failed);
        for hit in there() {
            if !self.order.iter().any(|id| *id == hit.id()) {
                self.order.push(hit.id());
            }
        }
        let mut places: HashMap<usize, Vec<&Hit>> = HashMap::new();
        for id in &self.order {
            if let Some(hit) = there().find(|h| h.id() == *id) {
                places.entry(self.place(q, hit)).or_default().push(hit);
            }
        }
        // The page it is at lies on top, and stays there until it goes on to
        // another for the same.
        for (place, pages) in places {
            let at = |hit: &&&Hit| hit.card.is_some() && hit.card == q.shows;
            let now = self.fronts.get(&place);
            let now = pages.iter().find(|h| now.is_some_and(|id| *id == h.id()));
            let reading = || pages.iter().find(|h| h.fate == Fate::Reading);
            let next = match (pages.iter().find(at), now) {
                (Some(at), _) => at,
                (None, Some(now)) if now.fate == Fate::Reading => now,
                (None, Some(now)) => reading().unwrap_or(now),
                (None, None) => {
                    let gave = pages.iter().find(|h| !h.found.is_empty());
                    reading().or(gave).unwrap_or(&pages[0])
                }
            };
            self.fronts.insert(place, next.id());
        }
    }

    pub fn moving(&self) -> bool {
        self.slots.values().any(|s| s.2.elapsed() < motion::open())
            || (self.walk.as_ref()).is_some_and(|walk| walk.1.elapsed() < walks())
    }

    /// Where the thing is, on its way to `to`.
    fn slot(&mut self, key: u64, to: Rect, still: bool) -> Rect {
        let now = Instant::now();
        let slot = self
            .slots
            .entry(key)
            .or_insert((to, to, now - motion::open()));
        if slot.1 != to {
            *slot = (between(slot), to, now);
        }
        if still {
            slot.0 = to;
        }
        between(slot)
    }

    /// Where whoever is at work is, on the way to `to` along the lines. From
    /// the pages on to the answer that leads through the one it was at.
    fn walks_to(&mut self, to: Point, still: bool) -> Point {
        let there = |way: &Vec<Point>| way.last().is_some_and(|end| *end == to);
        let (way, since) = match self.walk.take() {
            Some(walk) if there(&walk.0) && !still => walk,
            Some((way, since)) if !still => {
                let from = along(&way, walked(since));
                let way = match (from.x - to.x).abs() < 1. {
                    true => vec![from, to],
                    false => vec![from, Point::new(to.x, from.y), to],
                };
                (way, Instant::now())
            }
            _ => (vec![to], Instant::now() - walks()),
        };
        let now = along(&way, walked(since));
        self.walk = Some((way, since));
        now
    }
}

fn walks() -> std::time::Duration {
    motion::open() * 2
}

fn walked(since: Instant) -> f32 {
    let t = (since.elapsed().as_secs_f32() / walks().as_secs_f32().max(0.001)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn between((from, to, since): &(Rect, Rect, Instant)) -> Rect {
    let part = eased(*since);
    let mid = |a: Point, b: Point| a + (b - a).scaled(part);
    Rect {
        origin: mid(from.origin, to.origin),
        size: mid(from.size, to.size),
    }
}

/// The first `part` of a way through these points.
fn grown(points: &[Point], part: f32) -> Vec<Point> {
    let long = |a: Point, b: Point| (a.x - b.x).abs() + (a.y - b.y).abs();
    let all: f32 = points.windows(2).map(|w| long(w[0], w[1])).sum();
    let mut left = all * part.clamp(0., 1.);
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for two in points.windows(2) {
        let step = long(two[0], two[1]);
        if step <= 0. {
            continue;
        }
        if left < step {
            out.push(two[0] + (two[1] - two[0]).scaled(left / step));
            break;
        }
        left -= step;
        out.push(two[1]);
    }
    out
}

fn along(points: &[Point], part: f32) -> Point {
    grown(points, part).last().copied().unwrap_or_default()
}

/// What stands below each other: a place for each thing that is looked for,
/// or for the first pages where all of them are for the same.
fn strands(q: &QuestionCard, reads: &Reads) -> Vec<Strand> {
    let mut seen = HashSet::new();
    let mut shown: Vec<usize> = (0..q.hits.len())
        .filter(|i| q.hits[*i].fate != Fate::Failed && seen.insert(q.hits[*i].id()))
        .collect();
    shown.sort_by_key(|i| {
        let id = q.hits[*i].id();
        reads.order.iter().position(|o| *o == id)
    });
    let named = q.threads.len() > 1;
    let places = if named {
        q.threads.len().min(PLACES)
    } else {
        LOOSE
    };
    // Where no page opened its name leads nowhere. It comes back with the
    // first one that does.
    let of = |place: usize| q.hits.iter().filter(move |h| h.thread == place);
    let mut out = Vec::new();
    for place in 0..places {
        let pages: Vec<usize> = (shown.iter().copied())
            .filter(|i| reads.place(q, &q.hits[*i]) == place)
            .collect();
        let waits = named && !q.done && of(place).next().is_none();
        if pages.is_empty() && !waits {
            continue;
        }
        let top = reads.fronts.get(&place);
        let top = pages
            .iter()
            .find(|i| top.is_some_and(|id| *id == q.hits[**i].id()));
        out.push(Strand {
            place,
            name: match named {
                true => q.threads[place].clone(),
                false => SharedString::default(),
            },
            front: top.or(pages.first()).copied().unwrap_or_default(),
            pages,
        });
    }
    out
}

/// How wide the way is, with the pages on it or without.
fn wide_of(pages: bool) -> f32 {
    match pages {
        true => ASKED + ON + PAGE,
        false => ASKED,
    }
}

/// The pages of an answer, and all of the way, up to where it stands.
const BESIDE: f32 = PAGE + ON;
pub(in crate::shell::answer) const WHOLE: f32 = ASKED + ON + BESIDE;

impl AnswerLayer {
    /// Where the way stands, from what was asked to the last page.
    pub(in crate::shell) fn way(&self) -> Option<Rect> {
        let q = self.question.as_ref()?;
        let most = strands(q, &self.reads).len();
        let high = self.way_extent.get().map_or_else(
            || 120f32.max((measures(most).0 + 110.) * most as f32),
            |size| size.y,
        );
        // What stands beside it keeps clear of what it asks as well.
        let wide = match most == 0 && self.waits_for_them() {
            true => self.room_to_ask(),
            false => wide_of(most > 0),
        };
        Some(Rect::new(q.at.x, q.at.y, wide, high))
    }

    /// What was asked, while nothing else is there yet.
    pub(in crate::shell) fn asked_alone(&self) -> Option<Rect> {
        let q = self.question.as_ref()?;
        let alone = strands(q, &self.reads).is_empty();
        let (wide, high) = match self.waits_for_them() {
            true => (self.room_to_ask(), LINE_AT + ASKS),
            false => (ASKED, LINE_AT * 2.),
        };
        alone.then(|| Rect::new(q.at.x, q.at.y, wide, high))
    }

    /// Whether it goes on only once they have said what it asks.
    pub(in crate::shell) fn waits_for_them(&self) -> bool {
        let q = self.question.as_ref().filter(|q| !q.done);
        q.and_then(|q| q.asks.as_ref()).is_some_and(Asks::waits)
    }

    /// With nothing to read yet there is more room for what it asks, as far as
    /// the window has it.
    fn room_to_ask(&self) -> f32 {
        (ASKED + BESIDE).min(self.room).max(ASKED)
    }

    /// The room for all of a way that has just begun.
    pub(in crate::shell) fn way_ahead(at: Point) -> Rect {
        let (high, lines) = measures(LOOSE);
        let one = NAMED.0 + NAMED.1 + f32::from(card::head()) + high;
        let one = one + UNDER + lines as f32 * f32::from(text::body().line);
        let all = (one + NEXT) * LOOSE as f32 - NEXT;
        Rect::new(at.x, at.y, wide_of(true), all)
    }

    /// Where the answer to it stands: at the end of the way, with its first
    /// line on the one that runs through all of it.
    pub(in crate::shell) fn at_its_end(&self, view: &AnswerView) -> Option<Point> {
        let q = self.question.as_ref()?;
        let pages = !strands(q, &self.reads).is_empty();
        let large = super::super::sheet::wide(view).min(self.room) >= BOTH;
        let headed = view.stands.as_ref().is_some_and(|l| l.head.is_some());
        let first = match headed && large {
            true => text::display(),
            false => text::heading(),
        };
        let above = LINE_AT - f32::from(first.line) / 2.;
        Some(Point::new(q.at.x + wide_of(pages) + ON, q.at.y + above))
    }

    /// The pages it is from, or what was asked where there are none: what is
    /// seen with an answer where there is room for both.
    pub(in crate::shell) fn before_it(&self) -> Option<Rect> {
        let way = self.way()?;
        let from = match way.size.x > ASKED {
            true => ASKED + ON,
            false => 0.,
        };
        Some(Rect {
            origin: way.origin + Point::new(from, 0.),
            size: way.size - Point::new(from, 0.),
        })
    }

    /// Where the answer is now. What stands before it may have become more.
    pub(in super::super) fn stands_at(&mut self, at: Point, sight: &Sight) -> Point {
        let at = Rect::new(at.x, at.y, 0., 0.);
        let still = sight.look.reduce_motion;
        self.reads.slot(key("answer"), at, still).origin
    }

    /// The way in its place on the canvas.
    pub(in super::super) fn way_drawn(
        &mut self,
        q: &QuestionCard,
        doc: Option<&AnswerView>,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = sight.scale;
        self.settled = sight.look.reduce_motion || self.came.is_empty() && q.done;
        self.reads.open.clear();
        let strands = strands(q, &self.reads);
        let (branches, high) = self.branches(q, doc, &strands, sight, cx);
        let asked = self.asked(q, doc, strands.is_empty(), sight, cx);
        let wide = wide_of(!strands.is_empty());
        let sizes = (self.way_extent.clone(), self.way_measured.clone());
        let probe = self.probe(sizes, Default::default(), s, cx);
        let at = sight.at(Rect::new(q.at.x, q.at.y, 1., 1.));
        // Over pages that lie on the canvas itself there is no ground.
        let bare = self.seated_pages().next().is_none();
        div()
            .absolute()
            .left(px(at.origin.x))
            .top(px(at.origin.y))
            .w(s.at(wide))
            .min_h(s.at(high))
            .children(bare.then(|| super::super::sheet::clear_ground(sight)))
            .child(branches)
            .child(asked)
            .child(probe)
    }

    /// What was asked, what it had to know from them, and what it went by.
    fn asked(
        &mut self,
        q: &QuestionCard,
        doc: Option<&AnswerView>,
        alone: bool,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (sight.scale, sight.look);
        let (words, step) = asked_in(q);
        let wide = self.even(&words, step, ASKED, 6, cx);
        let asked = look::words(words, step, 6, look.ink.primary, s);
        let asked = div().max_w(s.at(wide)).child(asked);
        let asked = self.coming("asked", asked, sight);
        let given = q.given.clone().filter(|_| !q.done && q.asks.is_none());
        let given = given.map(|given| {
            let said = look::words(given, text::reading(), 3, look.ink.secondary, s);
            self.opening("given", said).into_any_element()
        });
        let layout = doc.and_then(|doc| Some((doc, doc.stands.clone()?)));
        let told = layout.as_ref().is_some_and(|(_, l)| l.told.is_some());
        // Once they said it, that stands under the question.
        let asks = q.asks.clone().filter(|_| !q.done && !told);
        let waits = asks.as_ref().is_some_and(|asks| asks.waits());
        let room = match waits && alone {
            true => self.room_to_ask(),
            false => ASKED,
        };
        let asks = asks.map(|asks| self.asks_first(&asks, sight, cx).into_any_element());
        let state = self.state(q, sight).map(IntoElement::into_any_element);
        let by = layout.and_then(|(doc, layout)| {
            let trace = self.trace(cx);
            let on = On {
                doc,
                sight,
                trace: &trace,
                width: ASKED,
                free: true,
                led: false,
                way: true,
                apart: false,
            };
            self.based(&layout, on, cx)
        });
        let under = [given, asks, by, state].into_iter().flatten();
        let above = LINE_AT - f32::from(step.line) / 2.;
        div()
            .relative()
            .w(s.at(room))
            .pt(s.at(above))
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .child(asked)
            .children(under)
    }

    /// The lines, the pages on them, and what was taken from each.
    fn branches(
        &mut self,
        q: &QuestionCard,
        doc: Option<&AnswerView>,
        strands: &[Strand],
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> (Div, f32) {
        let (s, look) = (sight.scale, sight.look);
        let still = look.reduce_motion;
        let trace = self.trace(cx);
        let (words, step) = asked_in(q);
        let ends = self.even(&words, step, ASKED, 6, cx).min(ASKED);
        let ends = ends.min(width(&words, step, cx)) + 10.;
        let trunk = ASKED + ON / 2.;
        let from = Point::new(ends, LINE_AT);
        let x = ASKED + ON;
        let says = doc.filter(|doc| doc.stands.is_some() || !doc.blocks.is_empty());
        let to = says.map(|_| {
            let end = wide_of(!strands.is_empty());
            (end + ON / 2., Point::new(end + ON - 12., LINE_AT))
        });
        let pointed = self.hover.and_then(|n| doc?.source(n)?.url.clone());
        let used = says.map(|doc| self.used(doc)).unwrap_or_default();
        let (picture_high, lines_most) = measures(strands.len());
        let mut cables_: Vec<(bool, Vec<Point>)> = Vec::new();
        let mut kids: Vec<AnyElement> = Vec::new();
        let mut levels: Vec<(usize, f32)> = Vec::new();
        let mut waits: Vec<Point> = Vec::new();
        let mut y = LINE_AT - f32::from(card::head()) / 2. - NAMED.0 - NAMED.1;
        for strand in strands {
            let front = pointed
                .as_deref()
                .and_then(|url| (strand.pages.iter()).find(|i| q.hits[**i].url == url));
            let lit = front.is_some();
            let front = front.copied().unwrap_or(strand.front);
            let hit = strand.pages.contains(&front).then(|| &q.hits[front]);
            let key_of = |what: &str| key(("strand", what, strand.place, q.threads.len() > 1));
            let part = self.came(("branch", strand.place, &strand.name));
            // The name, and at its end the site of each page there is.
            if !strand.name.is_empty() || strand.pages.len() > 1 {
                let to = Rect::new(x, y, PAGE, NAMED.0);
                let at = self.reads.slot(key_of("name"), to, still);
                let ink = look.ink.primary;
                let name = say(strand.name.clone(), text::label(), 1, ink, s).flex_1();
                let marks = self.sites_of(q, strand, front, sight, cx);
                let line = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s12()))
                    .child(name)
                    .children(marks);
                kids.push(place(at, s).opacity(part).child(line).into_any_element());
            }
            let first = strand.place == strands[0].place;
            if first || !strand.name.is_empty() || strand.pages.len() > 1 {
                y += NAMED.0 + NAMED.1;
            }
            let head = f32::from(card::head());
            let picture = hit.map(|hit| self.seen_of(hit, cx));
            let pictured = picture.as_ref().is_some_and(|p| !p.is_none());
            let high = match pictured {
                true => head + picture_high,
                false => head,
            };
            let to_ = Rect::new(x, y, PAGE, high);
            let at = self.reads.slot(key_of("page"), to_, still);
            let mid = at.origin.y + head / 2.;
            levels.push((strand.place, y + head / 2.));
            let end = match hit.is_some() {
                true => at.origin.x,
                false => at.origin.x + 4.,
            };
            let way = [
                from,
                Point::new(trunk, from.y),
                Point::new(trunk, mid),
                Point::new(end, mid),
            ];
            waits.extend(hit.is_none().then_some(way[3]));
            cables_.push((lit, grown(&way, part)));
            let line = f32::from(text::body().line);
            let Some((hit, picture)) = hit.zip(picture) else {
                // Its page has its place before it is there.
                y += head + picture_high + UNDER + line * lines_most as f32 + NEXT;
                continue;
            };
            let under = match pictured {
                true => (strand.pages.len() - 1).min(2),
                false => 0,
            };
            for n in (1..=under).rev() {
                let off = PILE * n as f32;
                let part = self.came(("pile", strand.place, n));
                let edge = place(at.translated(Point::new(off * part, off * part)), s)
                    .rounded(s.of(radius::card()))
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Control))
                    .child(edge_layer(
                        s.of(radius::card()),
                        look.edge(Relief::Raised, Reach::Panel),
                    ));
                kids.push(edge.opacity(part).into_any_element());
            }
            let pile = PILE * under as f32;
            // It leads on to the answer that rests on it.
            let gave = used.is_empty() && !hit.found.is_empty()
                || (strand.pages.iter()).any(|i| used.contains(q.hits[*i].url.as_str()));
            if let Some((turn, end)) = to.filter(|_| gave) {
                let way = [
                    Point::new(at.end().x + pile, mid),
                    Point::new(turn, mid),
                    Point::new(turn, end.y),
                    end,
                ];
                let part = self.came(("on", strand.place));
                cables_.push((lit, grown(&way, part)));
            }
            let url = key(("page", hit.url.as_str()));
            let seen = self.came(("reads", hit.id()));
            let live = !q.done && self.lies_open(hit, url);
            let page = PageSeen {
                title: hit.title.clone(),
                whose: Whose {
                    name: hit.site.clone(),
                    icon: self.tuned(&hit.icon, &look),
                },
                picture,
                live,
                reads: hit.fate == Fate::Reading,
                over: lit || self.at == Some(url as usize),
                focused: false,
                turning: self.turning,
                scale: s,
            };
            let go = hit.open.clone().map_or(Go::Nowhere, Go::Found);
            let name = format!("{}, {}", hit.title, hit.site);
            let page = self
                .opens(url as usize, name, go, sight, &trace, cx)
                .child(page);
            let page = div().opacity(seen).child(page);
            let page = self.rides(url, at.size.x, at.size.y, page, sight);
            // The next one is laid on top of it.
            let falls = at.translated(Point::new(0., -RISE * (1. - seen)));
            kids.push(place(falls, s).child(page).into_any_element());
            y += high + pile + UNDER;
            let wide = PAGE - 8.;
            if hit.found.is_empty() {
                y += match hit.fate == Fate::Reading && !q.done {
                    true => line * lines_most as f32,
                    false => -UNDER,
                };
            } else {
                let high = Taken::height(&hit.found, wide, lines_most, cx);
                let top = at.origin.y + at.size.y + pile + UNDER;
                let taken = Taken {
                    words: hit.found.clone(),
                    lines: lines_most,
                    wide,
                    drawn: self.pen_at(&hit.found).max(0.001),
                    hangs: UNDER,
                    scale: s,
                };
                let taken = place(Rect::new(x + 4., top, wide, high), s)
                    .opacity(seen)
                    .child(taken);
                kids.push(taken.into_any_element());
                y += match q.done {
                    true => high,
                    false => high.max(line * lines_most as f32),
                };
            }
            y += NEXT;
        }
        if strands.is_empty() {
            let (turn, end) = to.unwrap_or((trunk, Point::new(trunk, from.y)));
            let way = [from, Point::new(turn, from.y), Point::new(turn, end.y), end];
            // It leads nowhere before they have said what it needs to know,
            // and sets out again from there.
            let part = match q.asks.as_ref().filter(|_| !q.done).map(Asks::waits) {
                Some(true) => 1. - self.came("waits"),
                Some(false) => self.came("goes on"),
                None => self.came("branch"),
            };
            cables_.extend((part > 0.).then(|| (false, grown(&way, part))));
        }
        let who = self.who_works(q, strands, &levels, (trunk, from.y), to, sight);
        // The bright ones lie over the rest.
        cables_.sort_by_key(|(lit, _)| *lit);
        waits.extend(to.map(|to| to.1));
        let lines = cables_.into_iter().map(|(lit, points)| Cable {
            dot: points.last().is_some_and(|end| waits.contains(end)),
            points: (points.iter())
                .map(|p| gpui::point(s.at(p.x), s.at(p.y)))
                .collect(),
            ink: sight.ink(lit),
        });
        let el = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(cables(lines.collect(), s))
            .children(who)
            .children(kids);
        (el, (y - NEXT).max(0.))
    }

    /// Whoever is at work, where the work is: at the page that is read, or at
    /// what comes of it.
    fn who_works(
        &mut self,
        q: &QuestionCard,
        strands: &[Strand],
        levels: &[(usize, f32)],
        (trunk, first): (f32, f32),
        to: Option<(f32, Point)>,
        sight: &Sight,
    ) -> Option<Div> {
        let (s, look) = (sight.scale, sight.look);
        let works = matches!(
            self.now,
            Some((_, Now::Starting | Now::Working(_) | Now::NeedsPage(_)))
        );
        let asks = q.asks.as_ref().is_some_and(|asks| asks.waits());
        if !works || q.done || asks {
            self.reads.walk = None;
            return None;
        }
        let at = |hit: &Hit| hit.card.is_some() && hit.card == q.shows;
        let reads = |hit: &Hit| hit.fate == Fate::Reading;
        let of = |by: &dyn Fn(&Hit) -> bool| {
            let strand = (strands.iter()).find(|t| t.pages.iter().any(|i| by(&q.hits[*i])))?;
            levels.iter().find(|(place, _)| *place == strand.place)
        };
        let to = match (to, of(&at).or_else(|| of(&reads))) {
            (Some((turn, end)), _) => Point::new(turn, end.y),
            (None, Some((_, level))) => Point::new(trunk, *level),
            // It thinks about what it read last.
            (None, None) => match self.reads.walk.as_ref().and_then(|w| w.0.last()) {
                Some(last) => *last,
                None => Point::new(trunk, first),
            },
        };
        let now = self.reads.walks_to(to, look.reduce_motion);
        let half = Point::new(GROUND / 2., GROUND / 2.);
        let origin = now - half;
        let who = creature::small(creature::State::Reads, s.at(WHO));
        Some(
            place(Rect::new(origin.x, origin.y, GROUND, GROUND), s)
                .rounded_full()
                .bg(look.tone.well)
                .flex()
                .items_center()
                .justify_center()
                .child(who),
        )
    }

    /// The addresses an answer rests on.
    fn used(&mut self, doc: &AnswerView) -> HashSet<SharedString> {
        let plan = self.plan_of(doc);
        let leaves = plan.leaves.iter().filter_map(|n| doc.source(*n));
        leaves.filter_map(|s| s.url.clone()).collect()
    }

    /// The sites of all pages for one thing. Pressed, its page comes to lie
    /// on top.
    fn sites_of(
        &self,
        q: &QuestionCard,
        strand: &Strand,
        front: usize,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if strand.pages.len() < 2 {
            return vec![];
        }
        let (s, look) = (sight.scale, sight.look);
        let side = f32::from(size::mark());
        let sites = strand.pages.iter().take(6).map(|i| {
            let hit = &q.hits[*i];
            let (place, id) = (strand.place, hit.id());
            let mark = site_mark(self.tuned(&hit.icon, &look), side, &look, s);
            div()
                .id(("site", key((place, &id)) as usize))
                .role(gpui::Role::Button)
                .aria_label(hit.site.clone())
                .cursor_pointer()
                .flex_none()
                .opacity(if *i == front { 1. } else { 0.5 })
                .hover(|el| el.opacity(1.))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.reads.fronts.insert(place, id.clone());
                    cx.notify();
                }))
                .child(mark)
                .into_any_element()
        });
        sites.collect()
    }

    /// What a page is seen by.
    fn seen_of(&mut self, hit: &Hit, cx: &mut Context<Self>) -> Still {
        let own = || hit.picture.clone().map(super::super::parts::still);
        if hit.at_line {
            return own().unwrap_or(Still::None);
        }
        if hit.card.is_some() && !self.shows_nothing(hit) {
            return own().unwrap_or(Still::Coming);
        }
        match self.look_of(&hit.url, cx) {
            Still::None => own().unwrap_or(Still::None),
            look => look,
        }
    }

    /// Whether a page was read some time ago and there is still nothing to be
    /// seen of it. No empty plate waits for that.
    fn shows_nothing(&self, hit: &Hit) -> bool {
        let lies = |card: &CardId| self.reads.seated.contains(card);
        let read = self.landed.get(&hit.url).map(Instant::elapsed);
        hit.fate == Fate::Read
            && !hit.card.as_ref().is_some_and(lies)
            && read.is_some_and(|since| since > motion::open() * 12)
    }

    /// Whether the canvas draws the page there itself. One that is open and
    /// not there yet is asked to come.
    fn lies_open(&mut self, hit: &Hit, key: u64) -> bool {
        let Some(card) = hit.card else {
            return false;
        };
        self.reads.open.push((card, key));
        // One that has loaded may still be all white. What was read is there.
        self.reads.turned |= match hit.fate {
            Fate::Read => self.reads.unread.remove(&card),
            _ => self.reads.unread.insert(card),
        };
        self.reads.seated.contains(&card)
    }

    /// How far the pen has come along what was taken from a page.
    fn pen_at(&self, taken: &str) -> f32 {
        self.landed.get(taken).map_or(1., |at| {
            let part = at.elapsed().as_secs_f32() / motion::pen().as_secs_f32().max(0.001);
            let part = part.clamp(0., 1.);
            // It sets out at once and comes to rest.
            1. - (1. - part).powi(2)
        })
    }

    /// Another question begins, and what was open for this one goes back.
    pub(in super::super) fn forget_reads(&mut self, cx: &mut Context<Self>) {
        self.way_extent.set(None);
        if !std::mem::take(&mut self.reads).seats.is_empty() {
            cx.emit(Seats);
        }
    }

    /// Says where the open pages belong, once that has changed.
    pub(in super::super) fn settle_seats(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.question.as_ref().is_none_or(|q| q.done) {
            self.reads.open.clear();
            self.reads.turned |= !std::mem::take(&mut self.reads.unread).is_empty();
        }
        let noted = self.noted.iter().filter(|_| self.is_written_out());
        let noted: Vec<_> = noted
            .map(|(card, _)| (*card, super::note::note_key()))
            .collect();
        let most = self.reads.open.len() + noted.len();
        let seats: Vec<(CardId, Rect)> = {
            let spots = self.spots.borrow();
            let open = self.reads.open.iter();
            let rect = |r: Rect| {
                let whole = |p: Point| Point::new(p.x.round(), p.y.round());
                Rect {
                    origin: whole(r.origin),
                    size: whole(r.size),
                }
            };
            open.map(|(card, key)| (*card, *key))
                .chain(noted)
                .filter_map(|(card, key)| Some((card, rect(spots.of(key)?))))
                .collect()
        };
        if seats.len() < most {
            // Its place is known once it was laid out.
            window.request_animation_frame();
        }
        if seats != self.reads.seats || std::mem::take(&mut self.reads.turned) {
            self.reads.seats = seats;
            cx.emit(Seats);
        }
    }

    /// Whether what stands there is a text that is a note of theirs.
    fn is_written_out(&self) -> bool {
        let stands = self.doc.as_ref().and_then(|(doc, _)| doc.stands.as_ref());
        stands.is_some_and(|layout| matches!(layout.stands, Stands::Note { .. }))
    }

    /// The open pages among what lies there.
    pub(in crate::shell) fn seated_pages(&self) -> impl Iterator<Item = CardId> + '_ {
        let read =
            |(card, _): &&(CardId, Rect)| self.reads.open.iter().any(|(open, _)| open == card);
        self.reads.seats.iter().filter(read).map(|(card, _)| *card)
    }

    /// Whether there is something to see on it already.
    pub(in crate::shell) fn unread(&self) -> &HashSet<CardId> {
        &self.reads.unread
    }

    /// Where open pages lie while they are read.
    pub(in crate::shell) fn seats(&self) -> &[(CardId, Rect)] {
        &self.reads.seats
    }

    /// The canvas has them there now.
    pub(in crate::shell) fn have_seats(&mut self, cx: &mut Context<Self>) {
        let seated = self.reads.seats.iter().map(|(card, _)| *card).collect();
        if self.reads.seated != seated {
            self.reads.seated = seated;
            cx.notify();
        }
    }

    /// The ground that open pages and words share while they are read.
    pub(in crate::shell) fn clearing(&self) -> Option<Rect> {
        let reads = self.seated_pages().next().is_some();
        reads.then(|| self.way()).flatten()
    }
}

/// What was asked, as it stands at the beginning of the way.
fn asked_in(q: &QuestionCard) -> (String, Step) {
    let asked = super::super::after::first_line(&q.words);
    let asked = zephium_host::cards::runs::regional(&asked);
    let asked = super::super::parts::capital(&asked);
    let step = match asked.chars().count() <= LONG {
        true => text::heading(),
        false => text::title(),
    };
    (asked.to_string(), step)
}

fn place(at: Rect, s: Scale) -> Div {
    div()
        .absolute()
        .left(s.at(at.origin.x))
        .top(s.at(at.origin.y))
        .w(s.at(at.size.x))
        .h(s.at(at.size.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(url: &str, thread: usize, fate: Fate) -> Hit {
        Hit {
            url: url.into(),
            thread,
            fate,
            ..Hit::default()
        }
    }

    fn asked(threads: &[&'static str], hits: Vec<Hit>) -> QuestionCard {
        QuestionCard {
            hits,
            asks: None,
            given: None,
            threads: threads.iter().map(|t| (*t).into()).collect(),
            pages: vec![],
            shows: None,
            at: Point::default(),
            words: "".into(),
            plan: vec![],
            done: false,
        }
    }

    fn stand(q: &QuestionCard, reads: &mut Reads) -> Vec<(usize, usize, Vec<usize>)> {
        reads.note(q);
        let all = strands(q, reads).into_iter();
        all.map(|s| (s.place, s.front, s.pages)).collect()
    }

    #[test]
    fn pages_stand_under_what_they_were_looked_for() {
        let hits = vec![
            hit("a", 0, Fate::Read),
            hit("b", 1, Fate::Reading),
            hit("c", 0, Fate::Failed),
            hit("d", 0, Fate::Reading),
        ];
        let mut q = asked(&["Price", "Privacy", "Weight"], hits);
        let reads = &mut Reads::default();
        // One that could not be read is nowhere, and what nothing was found
        // for yet keeps its place.
        let all = stand(&q, reads);
        assert_eq!(all, [(0, 3, vec![0, 3]), (1, 1, vec![1]), (2, 0, vec![])]);
        // It is over, and nothing was found: its name isn't left alone.
        q.done = true;
        assert_eq!(stand(&q, reads).len(), 2);
    }

    #[test]
    fn the_page_it_is_at_lies_on_top_until_it_goes_on() {
        let card = |url, thread| Hit {
            card: Some(CardId::generate()),
            ..hit(url, thread, Fate::Reading)
        };
        let hits = vec![card("a", 0), card("b", 1), card("c", 0)];
        let mut q = asked(&["One", "Two"], hits);
        q.shows = q.hits[2].card;
        let reads = &mut Reads::default();
        assert_eq!(stand(&q, reads)[0], (0, 2, vec![0, 2]));
        // At another line now, and this one stays as it was.
        q.shows = q.hits[1].card;
        assert_eq!(stand(&q, reads)[0], (0, 2, vec![0, 2]));
        q.shows = q.hits[0].card;
        assert_eq!(stand(&q, reads)[0], (0, 0, vec![0, 2]));
    }

    #[test]
    fn pages_for_one_thing_keep_their_places_while_more_come() {
        let hits = ["a", "b", "c"].map(|url| hit(url, 0, Fate::Read));
        let mut q = asked(&[], hits.into());
        let reads = &mut Reads::default();
        let three = stand(&q, reads);
        assert_eq!(three.len(), LOOSE);
        q.hits.push(hit("d", 0, Fate::Reading));
        let four = stand(&q, reads);
        assert_eq!((four.len(), &four[0].2), (LOOSE, &vec![0, 3]));
        assert_eq!(four[1..], three[1..]);
    }

    #[test]
    fn a_line_grows_along_its_way() {
        let way = [(0., 0.), (0., 10.), (30., 10.)].map(|(x, y)| Point::new(x, y));
        assert_eq!(grown(&way, 1.), way.to_vec());
        assert_eq!(grown(&way, 0.5), vec![way[0], way[1], Point::new(10., 10.)]);
        assert_eq!(grown(&way, 0.), vec![way[0], way[0]]);
    }
}
