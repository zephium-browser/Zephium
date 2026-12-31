//! An answer as things on the canvas, with no card around it: what it comes
//! to, as large as the name of what a search is for, the things themselves,
//! and at their foot the pages they are from and the way on.

use std::hash::{Hash, Hasher};

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::runs::{spoken, Layout, Section, Spot, Stands, Words};
use zephium_ui::parts::answer::{self as look, Hears, Prose, Run, Trace};
use zephium_ui::parts::found::lines;
use zephium_ui::tokens::{motion, space, text, Step};

use super::hands::Where;
use super::layer::{eased, AnswerLayer, Sight};
use super::*;
use gpui::canvas;

mod beside;
pub(super) mod blocks;
mod by;
mod choice;
pub(super) mod comes;
mod days;
mod each;
mod fact;
mod foot;
pub(super) mod glide;
mod idea;
mod lines;
mod note;
mod parts;
mod renewed;
mod see;
mod sheets;
mod waits;
pub(super) mod way;

pub(super) use by::based_on;
use glide::Glide;
pub(super) use lines::Tables;
pub(super) use renewed::Renewed;

/// As wide as the first part of it stands where there is room, and where it
/// has more in it, and from where on its things stand side by side.
const OPENS: f32 = 700.;
pub(in crate::shell) const BROAD: f32 = 1108.;
/// All of one with two columns beside its first part.
pub(super) const SPREAD: f32 = OPENS + 2. * (beside::BETWEEN + beside::PLACE);
pub(super) const BOTH: f32 = 680.;
/// Words are read in lines no longer than this.
const LINE: f32 = 800.;
/// Between its regions, and between things of one kind.
const APART: f32 = 28.;
const NEAR: f32 = 12.;
/// How much higher than it is a picture may be drawn, to end where the words
/// beside it end. No more of it is cut than this.
const STRETCH: f32 = 1.07;
/// How high a page is shown of what stands alone, of its width.
const SEEN: f32 = 0.6;
/// How far a thing rises as it comes.
const RISE: f32 = 10.;

/// What everything in one answer is drawn with.
#[derive(Clone, Copy)]
struct On<'a> {
    doc: &'a AnswerView,
    sight: &'a Sight,
    trace: &'a Trace,
    width: f32,
    /// It lies on the canvas, and not in a column beside a page.
    free: bool,
    /// What it comes to is told above it already.
    led: bool,
    /// What was asked and the pages read for it stand at its left.
    way: bool,
    /// What it says beyond its first part stands at the right of that.
    apart: bool,
}

impl On<'_> {
    fn both(&self) -> bool {
        self.width >= BOTH
    }
    /// It is still at work on what stands there.
    fn open(&self) -> bool {
        self.doc.stands.as_ref().is_some_and(|layout| layout.open)
    }
    /// Its words are all there is of it, and stay as they were written.
    fn told(&self) -> bool {
        self.doc.stands.as_ref().is_some_and(|layout| {
            matches!(
                layout.stands,
                Stands::Page | Stands::Coming | Stands::Said | Stands::Note { .. }
            )
        })
    }
    fn wide(self, width: f32) -> Self {
        Self { width, ..self }
    }
}

/// The way it stands. What comes to nothing that could be said above it is a
/// small sheet.
pub(in crate::shell) fn stands_as(layout: Layout) -> Option<Arc<Layout>> {
    let own = !matches!(layout.stands, Stands::Page);
    (own || layout.head.is_some()).then(|| Arc::new(layout))
}

/// How wide it stands where there is room for all of it.
pub(super) fn wide(layout: &Layout) -> f32 {
    match layout.stands {
        Stands::Fact(_) | Stands::Said => fact::NARROW,
        Stands::Choice { ref things, .. } if things.len() > 3 => BROAD,
        Stands::Coming
        | Stands::Page
        | Stands::Choice { .. }
        | Stands::Days { .. }
        | Stands::Waits { .. }
        | Stands::Note { .. } => OPENS,
        _ => BROAD,
    }
}

/// How wide all of it is, before it has been drawn.
pub(super) fn guess(layout: &Layout) -> f32 {
    let days = match &layout.stands {
        Stands::Days { days, .. } => days.len() as f32,
        Stands::Fact(_) | Stands::Said => return wide(layout),
        _ => 0.,
    };
    let more = !layout.rest.is_empty() || !beside::brief(&layout.words).1.is_empty();
    let own = days + if more { 1. } else { 0. };
    wide(layout) + (beside::PLACE + beside::BETWEEN) * own
}

/// What a thing is known by from one frame to the next.
fn key(what: impl Hash) -> u64 {
    let mut key = std::collections::hash_map::DefaultHasher::new();
    what.hash(&mut key);
    key.finish()
}

/// The page whose picture a block shows, and what is to be seen on it.
fn picture_of(doc: &AnswerView, id: u16) -> Option<(Cite, String)> {
    let block = doc.blocks.iter().find(|b| b.id == id)?;
    match &block.part {
        Part::Written(Section::Pictures { items }) => match &items[..] {
            [one] => Some((one.source, one.text.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// Where a line leaves an answer: at the thing that was asked about, or at
/// the words themselves.
pub(super) fn asked_at(thing: Option<usize>) -> Option<u64> {
    Some(thing.map_or_else(foot::own_key, choice::key_of))
}

impl AnswerLayer {
    /// How far something has come since it was first there.
    fn came(&mut self, what: impl Hash) -> f32 {
        let now = Instant::now();
        let still = self.settled;
        let at = self.came.entry(key(what)).or_insert_with(|| {
            if still {
                now.checked_sub(motion::open()).unwrap_or(now)
            } else {
                now
            }
        });
        eased(*at)
    }

    /// `el` as it comes in where it stays.
    pub(super) fn coming(&mut self, what: impl Hash, el: impl IntoElement, sight: &Sight) -> Div {
        let part = self.came(what);
        div()
            .relative()
            .top(sight.scale.at(RISE * (1. - part)))
            .opacity(part)
            .child(el)
    }

    /// `el` as it comes in where something else stood, once that has gone on.
    fn opening(&mut self, what: impl Hash, el: impl IntoElement) -> Div {
        const GONE_ON: f32 = 0.7;
        let part = (self.came(what) - GONE_ON) / (1. - GONE_ON);
        div().opacity(part.max(0.)).child(el)
    }

    /// `el` in a place of this size, on its way there if it stood elsewhere.
    fn glide(&self, key: u64, wide: f32, high: f32, el: Div, sight: &Sight) -> AnyElement {
        let size = gpui::size(sight.scale.at(wide), sight.scale.at(high));
        Glide {
            key,
            size,
            spots: self.spots.clone(),
            sight: sight.frame(),
            still: sight.look.reduce_motion,
            rides: false,
            child: el.size_full().into_any_element(),
        }
        .into_any_element()
    }

    /// The same for something that is moved by what it stands in. Where it is
    /// gets noted, so that it can go on from there.
    fn rides(&self, key: u64, wide: f32, high: f32, el: Div, sight: &Sight) -> AnyElement {
        let size = gpui::size(sight.scale.at(wide), sight.scale.at(high));
        Glide {
            key,
            size,
            spots: self.spots.clone(),
            sight: sight.frame(),
            still: true,
            rides: true,
            child: el.size_full().into_any_element(),
        }
        .into_any_element()
    }

    /// Notes where the thing around it stands, for a line that leaves it.
    fn stood(&self, key: u64, sight: &Sight) -> impl IntoElement {
        let (spots, (camera, view)) = (self.spots.clone(), sight.frame());
        canvas(
            move |b, _, _| {
                let at = Point::new(b.origin.x.into(), b.origin.y.into());
                let size = Point::new(b.size.width.into(), b.size.height.into());
                let size = size.scaled(camera.zoom().recip());
                let origin = camera.world(at, view);
                spots.borrow_mut().note(key, Rect { origin, size });
            },
            |_, _, _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The same in a column beside a page, which has its own way to ask on.
    pub(super) fn column(
        &mut self,
        doc: &AnswerView,
        layout: &Layout,
        (width, led): (f32, bool),
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.settled = true;
        self.free = false;
        let on = On {
            doc,
            sight,
            trace,
            width,
            free: false,
            led,
            way: false,
            apart: false,
        };
        self.stand(layout, on, cx).into_any_element()
    }

    pub(super) fn composed(
        &mut self,
        doc: &AnswerView,
        layout: &Layout,
        width: f32,
        sight: &Sight,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let trace = self.trace(cx);
        self.settled = self.came.is_empty() || sight.look.reduce_motion;
        self.free = true;
        let on = On {
            doc,
            sight,
            trace: &trace,
            width,
            free: true,
            led: false,
            way: self.question.is_some(),
            apart: layout.head.is_some()
                && !matches!(layout.stands, Stands::Fact(_) | Stands::Said),
        };
        let small = self.later(layout, on);
        // What they moved stands last, and what it changes right under it.
        let again = window.is_some().then(|| self.again(doc, sight, cx));
        let again = again.flatten().map(|again| {
            let wide = sight.scale.at(width.min(super::written::MEASURE));
            let again = div().w(wide).child(again);
            div().pt(sight.scale.at(NEAR)).child(again)
        });
        if on.apart {
            return self.composed_apart(layout, on, (small, again), window, cx);
        }
        let foot = match layout.stands {
            Stands::Coming => div().into_any_element(),
            Stands::Fact(_) | Stands::Said => {
                let foot = self.small_foot(on, window, cx);
                let foot = div().pt(sight.scale.at(APART)).child(foot);
                foot.into_any_element()
            }
            _ => self.foot_of(small, on, window, cx),
        };
        self.stand(layout, on, cx)
            .relative()
            .children(again)
            .child(foot)
            .into_any_element()
    }

    /// What it comes to, with the first of its things under it and all else
    /// beside it, at the right.
    fn composed_apart(
        &mut self,
        layout: &Layout,
        on: On,
        (small, again): (Option<Vec<foot::Leaf>>, Option<Div>),
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let (head, main) = self.head_and_main(layout, on, cx);
        let ids = match layout.stands {
            Stands::Coming | Stands::Page => &layout.plain,
            _ => &layout.rest,
        };
        let road = on.doc.road.clone();
        let road = road.filter(|_| !matches!(layout.stands, Stands::Coming));
        let shown = (ids.iter().copied())
            .find_map(|id| Some((id, picture_of(on.doc, id)?)))
            .filter(|_| road.is_some());
        let mut ids: Vec<u16> = ids.clone();
        ids.retain(|id| shown.as_ref().is_none_or(|(shown, _)| shown != id));
        // With nothing else to hold against each other, what comes first under
        // the words stands there too, and so do the steps to take.
        let led = match layout.stands {
            Stands::Coming | Stands::Page => beside::led(on.doc, &ids),
            _ => 0,
        };
        let mut rest = ids.split_off(led);
        let stood = |id: u16| self.came.contains_key(&key(("under", id)));
        let wide = beside::under(on.doc, layout, (&ids, &rest), stood);
        rest.retain(|id| !wide.contains(id));
        let wide = self.group_under(&wide, on, cx);
        let under = match &layout.stands {
            Stands::Days { days, .. } => Some(self.days_under(days, on, cx)),
            _ => self.others(&ids, false, on, cx).map(Div::into_any_element),
        };
        let mut all = Vec::new();
        let mut steps = None;
        if let Some(road) = &road {
            let width = match main.is_some() || under.is_some() {
                true => beside::STEPS,
                false => super::road::alone(on.width),
            };
            let drawn = self.steps((on.doc.card, road), shown.map(|s| s.1), on.wide(width), cx);
            match main.is_some() || under.is_some() {
                true => all.extend(drawn),
                false => steps = Some(drawn),
            }
        }
        let mut beyond = self.beyond(layout, &rest, on, cx);
        // The steps, and what to do next, stand with what there is to see and
        // to do, and before what is only said.
        let said = match on.told() {
            true => beyond.len(),
            false => (beyond.iter().position(|own| own.said)).unwrap_or(beyond.len()),
        };
        let mut next = said + all.len();
        beyond.splice(said..said, all);
        if next == 0 {
            next = beyond.len();
        }
        let below = |el: AnyElement| div().pt(s.at(APART)).child(el);
        // The way on stands under what it goes on from, unless that is as
        // high as the window already.
        let high = matches!(layout.stands, Stands::Days { .. } | Stands::Note { .. });
        let mut foot = None;
        if self.has_foot(on, window.is_some()) {
            let beside = high && !beyond.is_empty();
            let wide = if beside { beside::PLACE } else { on.width };
            let drawn = self.foot_of(small, on.wide(wide), window, cx);
            match beside {
                false => foot = Some(drawn),
                true => beyond.insert(
                    next,
                    beside::Own {
                        key: key("own-foot"),
                        wide,
                        least: 150.,
                        said: false,
                        name: None,
                        line: None,
                        part: self.came("own-foot"),
                        drawn,
                    },
                ),
            }
        }
        let by = (!on.way).then(|| self.based(layout, on, cx)).flatten();
        let first = div()
            .relative()
            .flex_none()
            .w(s.at(on.width))
            .flex()
            .flex_col()
            .child(head)
            .children(main.map(below))
            .children(under.map(below))
            .children(wide.map(below))
            .children(by.map(|el| div().pt(s.at(16.)).child(el)))
            .children(again)
            .children(steps.into_iter().flatten().map(|own| below(own.drawn)))
            .children(foot.map(below));
        if beyond.is_empty() {
            self.ends.borrow_mut().clear();
            return first.into_any_element();
        }
        let name = layout.head.clone().unwrap_or_default();
        let step = if on.both() {
            text::display()
        } else {
            text::heading()
        };
        let long = self.even(&name, step, on.width, 4, cx);
        let long = zephium_ui::parts::found::width(&name, step, cx).min(long);
        let beside = beside::Beside {
            all: beyond,
            from: on.width - long + beside::BETWEEN - 16.,
            level: f32::from(step.line) / 2.,
            ink: on.sight.ink(false),
            spots: self.spots.clone(),
            sight: on.sight.frame(),
            still: on.sight.look.reduce_motion || self.settled,
            ends: self.ends.clone(),
            before: on.width + beside::BETWEEN,
            scale: s,
        };
        div()
            .flex()
            .items_start()
            .gap(s.at(beside::BETWEEN))
            .child(first)
            .child(beside)
            .into_any_element()
    }

    /// What it comes to, and the things it holds up for that.
    fn head_and_main(
        &mut self,
        layout: &Layout,
        on: On,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        match &layout.stands {
            Stands::Work { .. } => {
                let (head, main) = self.see(layout, on, cx);
                (head, Some(main))
            }
            Stands::Choice { .. } => {
                let main = self.choice(layout, on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Waits { .. } => {
                let main = self.waits(layout, on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Note {
                title, text, parts, ..
            } => {
                let main = self.written_out((title, text, parts), on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Parts(parts) => {
                let main = self.parts(parts, on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Days { days, costs } if on.apart => {
                let main = self.days_led((days, costs.as_ref()), on, cx);
                (self.verdict(layout, on, cx), main)
            }
            Stands::Days { days, costs } => {
                let main = self.days((days, costs.as_ref()), on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Idea { .. } => {
                let main = self.idea(layout, on, cx);
                (self.verdict(layout, on, cx), Some(main))
            }
            Stands::Fact(id) => match self.fact(*id, layout, on, cx) {
                Some(fact) => (fact, None),
                None => (self.verdict(layout, on, cx), None),
            },
            Stands::Said => (self.sentence(&layout.words, on, cx), None),
            Stands::Coming | Stands::Page => (self.verdict(layout, on, cx), None),
        }
    }

    /// What it comes to, its things, and what is said after them.
    fn stand(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> Div {
        let s = on.sight.scale;
        let road = on
            .doc
            .road
            .clone()
            .filter(|_| !matches!(layout.stands, Stands::Coming));
        let choice = matches!(layout.stands, Stands::Choice { .. });
        let shown = (layout.rest.iter().copied())
            .find_map(|id| Some((id, picture_of(on.doc, id)?)))
            .filter(|_| choice);
        // The steps stand beside a picture of what they lead to, where both
        // have their room. It is as high as they are, so one alone is too low.
        let abreast = shown.is_some()
            && on.width >= super::road::ABREAST
            && road.as_ref().is_some_and(|road| road.legs.len() > 1);
        let (head, main) = self.head_and_main(layout, on, cx);
        let (below, after) = match layout.stands {
            Stands::Coming | Stands::Page => (&layout.plain, false),
            _ => (&layout.rest, true),
        };
        let below: Vec<u16> = (below.iter().copied())
            .filter(|id| shown.as_ref().is_none_or(|(shown, _)| shown != id))
            .collect();
        let rest = match layout.stands {
            Stands::Parts(_) | Stands::Note { .. } => self.sheets(&below, on, cx),
            _ => self
                .others(&below, after, on, cx)
                .map(Div::into_any_element),
        };
        let mut places = None;
        let mut way = None;
        if let Some(road) = &road {
            let road = (on.doc.card, &**road);
            let width = match &layout.stands {
                _ if abreast => on.width - super::road::before(on.width) - 16.,
                // As wide as the text whose steps they are.
                Stands::Note { parts, .. } => note::wide(on.width, !parts.is_empty()),
                _ => super::road::alone(on.width),
            };
            let steps = self.road(road, width, on.sight, cx);
            let steps = self.coming("the-way", steps, on.sight);
            places = self.places(road, on.width, on.sight, cx);
            way = Some(match shown.clone().filter(|_| abreast) {
                Some((_, (n, words))) => {
                    let wide = super::road::before(on.width);
                    let shown = self.shows((n, words), (wide, None), on, cx);
                    div()
                        .flex()
                        .items_stretch()
                        .justify_between()
                        .child(shown)
                        .child(steps)
                        .into_any_element()
                }
                None => steps.into_any_element(),
            });
        }
        // Else it stands alone, as wide as the steps are.
        let alone = shown.filter(|_| !abreast).map(|(_, shown)| {
            let wide = on.width.min(super::road::beside(on.width));
            let shown = self.shows(shown, (wide, Some((wide * SEEN).round())), on, cx);
            shown.into_any_element()
        });
        // Of things held against each other only the values come in again.
        let whole = if choice {
            1.
        } else {
            self.renewed.body("main")
        };
        let main = main.map(|el| match whole < 1. {
            true => div().opacity(whole).child(el).into_any_element(),
            false => el,
        });
        let part = self.renewed.body("rest");
        let rest = rest.map(|el| match part < 1. {
            true => div().opacity(part).child(el).into_any_element(),
            false => el,
        });
        // Where what was asked stands beside it, that stands under it.
        let by = (!on.way).then(|| self.based(layout, on, cx)).flatten();
        let near = |el: AnyElement| div().pt(s.at(16.)).child(el);
        let below = |el: AnyElement| div().pt(s.at(APART)).child(el);
        // What parts are made from lies right under them.
        let (under, rest) = match layout.stands {
            Stands::Parts(_) | Stands::Note { .. } => (rest.map(near), None),
            _ => (None, rest.map(below)),
        };
        div()
            .w(s.at(on.width))
            .flex()
            .flex_col()
            .child(head)
            .children(main.map(below))
            .children(under)
            .children(way.map(below))
            .children(places.map(|places| near(places.into_any_element())))
            .children(alone.map(below))
            .children(rest)
            .children(by.map(near))
    }

    /// What the way leads to, with what it shows said under it. It is as high
    /// as the steps beside it where no height is given.
    fn shows(
        &mut self,
        (n, words): (Cite, String),
        (wide, high): (f32, Option<f32>),
        on: On,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let source = on.doc.source(n).cloned();
        let mut still = self.page_look(source.as_ref(), cx);
        // It is where the steps lead, and no thing to be seen alone.
        if let zephium_ui::parts::found::Still::Ready { ground, .. } = &mut still {
            *ground = None;
        }
        let plate = self.plate(n, still, None, on, cx);
        let part = self.came("shown");
        div()
            .flex_none()
            .w(s.at(wide))
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .opacity(part)
            .child(
                div()
                    .relative()
                    .map(|el| match high {
                        Some(high) => el.h(s.at(high)),
                        None => el.flex_1(),
                    })
                    .child(plate.absolute().size_full()),
            )
            .child(look::words(words, text::body(), 1, look.ink.secondary, s))
    }

    /// What it comes to, and the few words that decide.
    fn verdict(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> AnyElement {
        if on.led {
            return div().into_any_element();
        }
        let (s, ink) = (on.sight.scale, on.sight.look.ink);
        // In a conversation it is the first thing said, and no headline.
        let step = match (on.free, on.both()) {
            (false, _) => text::title(),
            (_, true) => text::display(),
            _ => text::heading(),
        };
        // What was asked stands at its left, and is said once.
        if on.way && layout.head.is_none() {
            let words = self.told(layout, on, cx);
            return div().children(words).into_any_element();
        }
        let head = layout
            .head
            .clone()
            .unwrap_or_else(|| super::parts::capital(&on.doc.asked));
        let wide = self.even(&head, step, on.width.min(BROAD), 4, cx);
        let drawn = on.trace.words(head.clone(), step, 4, ink.primary, s);
        let block = super::hands::head_of(on.doc).filter(|_| on.free && self.theirs(on.doc, cx));
        let head = match block {
            Some(block) => {
                let place = Where {
                    block,
                    at: Spot::All,
                    words: head,
                };
                let step = (step, ink.primary);
                self.writable("the-head", place, drawn, step, on.sight, cx)
            }
            None => drawn.into_any_element(),
        };
        let head = div().max_w(s.at(wide)).child(head);
        let head = head.opacity(self.renewed.part("head", &layout.head));
        let head = self.coming("head", head, on.sight);
        let words = self.told(layout, on, cx);
        div()
            .flex()
            .flex_col()
            .child(head)
            .children(words.map(|words| words.mt(s.of(space::s8()))))
            .into_any_element()
    }

    /// How wide a head may run for its lines to be of about one length, so
    /// that no single word is left on the last.
    fn even(&mut self, words: &str, step: Step, most: f32, rows: usize, cx: &gpui::App) -> f32 {
        // While it is written, every word more is another head.
        if self.evened.len() > 32 {
            self.evened.clear();
        }
        *self
            .evened
            .entry(key((words, most.to_bits(), f32::from(step.size).to_bits())))
            .or_insert_with(|| {
                let lines = |wide: f32| lines(words, step, wide, rows, cx);
                let full = lines(most);
                if full == 1 {
                    return most;
                }
                let (mut low, mut high) = (most * 0.5, most);
                while high - low > 12. {
                    let half = (low + high) / 2.;
                    if lines(half) > full {
                        low = half;
                    } else {
                        high = half;
                    }
                }
                high.ceil() + 1.
            })
    }

    /// The words that carry it.
    fn told(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> Option<Div> {
        let s = on.sight.scale;
        let brief = on.apart.then(|| beside::brief(&layout.words).0);
        let words = brief.as_ref().unwrap_or(&layout.words);
        if words.is_empty() {
            return None;
        }
        let step = if on.both() {
            text::lead()
        } else {
            text::reading()
        };
        let ink = match on.free {
            true => on.sight.look.ink.secondary,
            false => on.sight.look.ink.primary,
        };
        let mut told = Vec::new();
        for (i, words) in words.iter().enumerate() {
            let drawn = Prose {
                id: format!("told-{i}").into(),
                runs: match layout.stands {
                    Stands::Waits { .. } => self.unrepeated(self.runs(on.doc, words, on.sight)),
                    _ => self.runs(on.doc, words, on.sight),
                },
                step,
                ink,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            };
            // It is written over as a whole, though it goes on beside this.
            let whole = &layout.words[i];
            told.push(match super::written::of_block(on.doc, whole) {
                Some(block) => {
                    let place = Where {
                        block,
                        at: Spot::All,
                        words: spoken(whole),
                    };
                    self.open_to(on.doc, place, drawn, (step, ink), on.sight, cx)
                }
                None => drawn.into_any_element(),
            });
        }
        // One paragraph never leaves a word alone on its last line.
        let most = match &words[..] {
            [only] if on.free => self.even(&spoken(only), step, on.width.min(LINE), 24, cx),
            _ => LINE,
        };
        let told = div()
            .max_w(s.at(most))
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .children(told);
        let says: Vec<String> = words.iter().map(|w| spoken(w)).collect();
        let told = told.opacity(self.renewed.part("told", says));
        Some(match layout.stands {
            Stands::Coming => self.opening("told", told),
            _ => self.coming("told", told, on.sight),
        })
    }

    /// The words without several marks in a row of pages that each stand below
    /// them as a thing of their own.
    fn unrepeated(&self, runs: Vec<Run>) -> Vec<Run> {
        let mark = |at: usize| matches!(runs.get(at), Some(Run::Mark(_)));
        let row = |at: usize| mark(at + 1) || at > 0 && mark(at - 1);
        let again = |run: &Run| matches!(run, Run::Mark(c) if self.stood.contains(&c.source));
        let kept: Vec<bool> = (0..runs.len())
            .map(|at| !(again(&runs[at]) && row(at)))
            .collect();
        let runs = runs.into_iter().zip(kept);
        runs.filter_map(|(run, kept)| kept.then_some(run)).collect()
    }

    /// What has no place of its own, one below the other as it was written.
    fn others(&mut self, ids: &[u16], after: bool, on: On, cx: &mut Context<Self>) -> Option<Div> {
        let blocks: Vec<&Block> = on
            .doc
            .blocks
            .iter()
            .filter(|b| ids.contains(&b.id))
            .collect();
        let width = on.width.min(super::written::MEASURE);
        let drawn: Vec<AnyElement> = blocks
            .into_iter()
            .filter_map(|b| match after {
                true => self.said_after(on.doc, b, width, (on.sight, on.trace), cx),
                false => self.said(on.doc, b, width, (on.sight, on.trace), true, cx),
            })
            .collect();
        (!drawn.is_empty()).then(|| {
            div()
                .w(on.sight.scale.at(width))
                .flex()
                .flex_col()
                .gap(on.sight.scale.of(space::s16()))
                .children(drawn)
        })
    }

    fn lead_to(&self, url: String, cx: &mut Context<Self>) -> zephium_ui::parts::Handler {
        let open: Hears<SharedString> = self.follows(cx);
        std::rc::Rc::new(move |window, cx| open(url.clone().into(), window, cx))
    }
}
