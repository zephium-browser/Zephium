//! How the conversation looks. What the newest comes to stands large over the
//! field that asked it, with the things themselves; what was said before
//! gives way and gets shorter.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    RenderImage, SharedString, StatefulInteractiveElement as _, Styled,
};
use zephium_core::tasks::Date;
use zephium_host::cards::runs::{Asks, Section, Span};
use zephium_ui::parts::answer::{self as look, Marks, Scale, Trace};
use zephium_ui::parts::companion::{self, Leaf, Line, Sheet, Source, Token};
use zephium_ui::parts::found::Still;
use zephium_ui::parts::session::{Step as Did, Steps};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Handler, Stand, StandMark, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _, Step};

use super::dialogue::{fresh, Came, Dialogue, Made, Row, TalkIntent, Turn};
use super::gist::{self, Mark, Thing, Things};
use super::moves::{folded, key, Goes};
use super::pace;
use super::page::Page;
use super::soft::Softened;
use crate::media;
use crate::model::ResourceId;
use crate::shell::answer::{self, Block, Part};
use crate::shell::creature;
use crate::shell::places::words as days;

/// The creature where it waits or reads.
const FACE: f32 = 28.;
/// Between two questions.
const APART: f32 = 36.;
const LINES_APART: f32 = 24.;
/// More than this out of sight at the foot, and there is a way back to it.
const FAR: f32 = 48.;
/// Of what came before so many lines are kept.
const KEPT: usize = 4;
/// The names of the pages take no more letters than fit in one line.
const NAMES: usize = 34;
/// What came of it, in one line.
const GIST: usize = 60;

const HEAD: fn() -> Step = text::heading;

/// The days things were said on.
pub(super) struct Days {
    zone: jiff::tz::TimeZone,
    today: Option<Date>,
}

impl Days {
    pub fn now() -> Self {
        let zone = jiff::tz::TimeZone::system();
        let today = days::local_date(&jiff::Timestamp::now().to_zoned(zone.clone()));
        Self { zone, today }
    }

    /// The day this was asked on. What has no run yet is asked now.
    pub fn of(&self, run: ResourceId) -> Option<Date> {
        if run == fresh() {
            return self.today;
        }
        let at = run.bytes().into_iter().take(6);
        let at = at.fold(0_i64, |ms, byte| ms << 8 | i64::from(byte));
        let at = jiff::Timestamp::from_millisecond(at).ok()?;
        days::local_date(&at.to_zoned(self.zone.clone()))
    }

    pub fn is_today(&self, day: Option<Date>) -> bool {
        day == self.today
    }

    fn said(&self, run: ResourceId) -> Option<String> {
        Some(days::say_day(self.of(run)?, self.today?))
    }
}

fn between(from: Step, to: Step, part: f32) -> Step {
    let mid = |a: Pixels, b: Pixels| a + (b - a) * part;
    Step {
        size: mid(from.size, to.size),
        line: mid(from.line, to.line),
        weight: to.weight,
    }
}

/// Without the marks of pages, which are named below.
fn unmarked(section: &Section) -> Section {
    match section {
        Section::Text { words } => Section::Text {
            words: (words.iter())
                .filter(|s| !matches!(s, Span::Cite(_) | Span::Says { .. }))
                .cloned()
                .collect(),
        },
        other => other.clone(),
    }
}

/// How wide each thing is in a row of `wide`: the one it takes, and the others.
fn sides(many: usize, picked: bool, wide: f32) -> (f32, f32) {
    const MOST: f32 = 124.;
    const TWO: f32 = 150.;
    let gaps = f32::from(space::s8()) * (many as f32 - 1.);
    if !picked {
        let side = ((wide - gaps) / many as f32).min(MOST).floor();
        return (side, side);
    }
    let large = match many {
        2 => TWO,
        3 => wide * 0.375,
        _ => wide * 0.3,
    };
    let large = large.round();
    let small = (wide - gaps - large) / (many as f32 - 1.);
    (large, small.min(MOST).floor())
}

impl Made {
    /// In one line, once the row itself is folded away.
    fn told(&self) -> SharedString {
        match self.end.as_ref() {
            "Taken back" => format!("Taken back: {}", self.name).into(),
            _ => self.name.clone(),
        }
    }
}

impl Turn {
    /// What came of it, in a few words.
    fn gist(&self) -> SharedString {
        let short = |s: &str| {
            let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
            SharedString::from(answer::short(line.trim().trim_end_matches('.'), GIST))
        };
        if let Some((first, _)) = self.first() {
            let words = match self.begins {
                begins if begins.leads() => gist::lead(&first, begins),
                _ => pace::plain(&first),
            };
            if !words.trim().is_empty() {
                return short(&words);
            }
        }
        if let Some(made) = self.came.made.first() {
            return made.told();
        }
        let view = self.came.view.as_ref();
        if let Some(head) = view.and_then(|v| v.stands.as_ref()?.head.clone()) {
            return short(&head);
        }
        match (&self.came.asks, &self.came.lies, &self.came.ended) {
            (Some(asks), ..) => short(&asks.question),
            (_, Some(lies), _) => lies.clone(),
            (.., Some(ended)) => ended.clone(),
            _ => SharedString::default(),
        }
    }

    /// Its words as they are kept once another one is at hand.
    fn kept(&self) -> SharedString {
        let Some((first, _)) = self.first() else {
            let made = self.came.made.iter().map(Made::told);
            return made.collect::<Vec<_>>().join(", ").into();
        };
        let after = match self.begins {
            begins if begins.leads() => gist::rest(&first, begins),
            _ => Some(first),
        };
        let next = || {
            let view = self.came.view.as_ref()?;
            view.blocks.iter().skip(1).find_map(|b| match &b.part {
                Part::Written(s @ Section::Text { .. }) => Some(s.clone()),
                _ => None,
            })
        };
        let words = after.or_else(|| next().filter(|_| !self.is_short()));
        words.map(|s| pace::plain(&s).into()).unwrap_or_default()
    }

    fn token(&self, icon: impl Fn(&str) -> Option<Arc<RenderImage>>) -> Token {
        if let Some(made) = self.came.made.first() {
            return Token::Sign(made.sign);
        }
        if self.came.lies.is_some() {
            return Token::Sign(Sign::Canvas);
        }
        let mark = self.marks.first().filter(|m| m.url.is_some());
        match mark {
            Some(mark) => {
                let url = mark.url.as_deref().unwrap_or_default();
                Token::Site(icon(url), mark.name.clone())
            }
            None if self.came.ended.is_some() => Token::Sign(Sign::Info),
            None => Token::Sign(Sign::Comment),
        }
    }
}

impl Dialogue {
    /// The site's own mark, as it is seen on this look.
    fn icon(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.board.borrow().site_icon(&media::site(url)?)
    }

    fn does(
        &self,
        intent: TalkIntent,
        cx: &Context<Self>,
    ) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
        let this = cx.weak_entity();
        move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(intent.clone()));
        }
    }

    fn trace(&self, run: ResourceId, n: usize, cx: &Context<Self>) -> Trace {
        let (open, over, marking) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        Trace {
            marks: match self.again {
                true => Marks::default(),
                false => self.marks.row(n),
            },
            lit: None,
            open: Rc::new(move |n, _, cx| {
                let _ = open.update(cx, |_, cx| cx.emit(TalkIntent::Cite(run, n, true)));
            }),
            over: Rc::new(move |n, _, cx| {
                let _ = over.update(cx, |_, cx| {
                    let Some(n) = n else {
                        return cx.emit(TalkIntent::Leave);
                    };
                    cx.emit(TalkIntent::Cite(run, n, false));
                });
            }),
            marking: Rc::new(move |cx| {
                let _ = marking.update(cx, |_, cx| cx.notify());
            }),
        }
    }

    fn page(&self, run: ResourceId, n: usize, cx: &Context<Self>) -> Page {
        let open = cx.weak_entity();
        Page {
            scale: Scale(1.),
            look: cx.look(),
            trace: self.trace(run, n, cx),
            open: Rc::new(move |url: SharedString, _, cx| {
                let _ = open.update(cx, |_, cx| {
                    cx.emit(TalkIntent::Link(run, url.to_string()));
                });
            }),
        }
    }

    /// Something that goes where it is put anew.
    fn goes(&self, name: &str, wide: f32, high: f32, child: impl IntoElement) -> AnyElement {
        let size = gpui::size(px(wide), px(high));
        if self.again {
            return div()
                .flex_none()
                .w(size.width)
                .h(size.height)
                .child(child)
                .into_any_element();
        }
        Goes {
            key: key(name),
            size,
            spots: self.spots.clone(),
            child: child.into_any_element(),
        }
        .into_any_element()
    }

    fn face(&self, state: creature::State) -> AnyElement {
        self.goes("face", FACE, FACE, creature::filling(state))
    }

    /// Where it waits before anything was said. From there it goes to work.
    pub(super) fn home(&self, side: f32, it: impl IntoElement) -> AnyElement {
        self.goes("face", side, side, it)
    }

    fn row(&mut self, n: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.rows.get(n)?;
        let before = self.rows.before(n);
        let run = row.run();
        self.in_sight(run, cx);
        let drawn = self.row_of(run, row, n, cx)?;
        let turn = self.turn(run)?;
        let (leads, tells, enters) = (turn.leads.part(), turn.tells.part(), turn.enters.part());
        let carried = turn.things.is_none() && turn.carried.is_some();
        // With what it is about it changes in its place, so nothing of that
        // opens or closes.
        let part = match row {
            Row::Day(_) => enters,
            Row::Line(_) => enters * (1. - tells),
            Row::Asked(_) | Row::Head(_) | Row::Asks(_) => enters * tells,
            Row::Ended(_) | Row::Fault(_) => enters * tells,
            Row::Brief(_) => enters * tells * (1. - leads),
            Row::Things(_) if carried => leads,
            Row::Reads(_) => enters * leads * turn.reading.part(),
            Row::Made(_) => enters * leads * turn.did.part(),
            _ => enters * leads,
        };
        let gap = match (before, row) {
            (None, _) => px(0.),
            (Some(Row::Line(_)), Row::Line(_)) => space::s8(),
            (Some(Row::Day(_)), _) => space::s8(),
            (_, Row::Line(_) | Row::Day(_)) => px(LINES_APART),
            // It was a line until now, and that closes above it.
            (Some(Row::Line(own)), Row::Asked(_)) if own == run && self.is_first(n) => px(0.),
            (_, Row::Asked(_)) => px(APART),
            (_, Row::Head(_) | Row::Asks(_)) => space::s4(),
            (_, Row::More(..)) => space::s4(),
            (_, Row::Brief(_)) => space::s4(),
            (Some(Row::Part(..)), Row::Part(..)) => px(0.),
            (Some(Row::Words(..)), Row::Words(..)) => px(0.),
            (_, Row::Things(_)) => space::s12(),
            (Some(Row::Things(_)), _) => space::s16(),
            (_, Row::Marks(_)) => space::s6(),
            (_, Row::Did(_)) => space::s4(),
            _ => space::s8(),
        };
        let hears = cx.listener(move |this, over: &bool, _, cx| {
            let now = over.then_some(run);
            if this.over != now {
                this.over = now;
                cx.notify();
            }
        });
        // What was only told of opens with a press on any of it.
        let opened = self.is_opened(run);
        let turns = Some(run) != self.last
            && match row {
                Row::Head(_) | Row::Brief(_) => !opened,
                Row::Asked(_) => true,
                _ => false,
            };
        let turns = turns.then(|| cx.listener(move |this, _, _, cx| this.turn_over(run, cx)));
        let row = div()
            .id(("talk-row", n))
            .w_full()
            .px(space::s16())
            .pt(gap)
            .when(!self.again, |el| el.on_hover(hears))
            .when_some(turns, |el, turns| el.cursor_pointer().on_click(turns))
            .child(drawn);
        Some(folded(part, self.wide + space::s16() * 2., row))
    }

    /// Whether nothing of another one stands above this row.
    fn is_first(&self, n: usize) -> bool {
        let own = self.rows.get(n).map(|row| row.run());
        (0..n).all(|n| self.rows.get(n).map(|row| row.run()) == own)
    }

    fn row_of(
        &mut self,
        run: ResourceId,
        row: Row,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let wide = f32::from(self.wide);
        match row {
            Row::Things(_) => {
                let things = self.turn(run)?.about_things()?.clone();
                return Some(self.things(run, &things, cx));
            }
            Row::Line(_) => return self.line(run, cx),
            _ => {}
        }
        let turn = self.turn(run)?;
        let came = &turn.came;
        Some(match row {
            Row::Asked(_) => self.asked(run, turn, n, cx),
            Row::More(_, at) => {
                let mut said = came.said.iter().chain(&turn.more);
                let words = said.nth(usize::from(at))?.clone();
                let asked = came.asks.as_ref().filter(|_| at == 0);
                let asked = asked.map(|asks| {
                    let words = asks.question.clone();
                    look::words(words, text::body(), 3, look.ink.tertiary, Scale(1.))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s2())
                    .children(asked)
                    .child(look::words(
                        words,
                        text::body(),
                        6,
                        look.ink.secondary,
                        Scale(1.),
                    ))
                    .into_any_element()
            }
            Row::Head(_) => self.head(run, turn, cx)?,
            Row::Brief(_) => {
                let kept = turn.kept();
                if kept.is_empty() {
                    return None;
                }
                look::words(kept, text::body(), KEPT, look.ink.secondary, Scale(1.))
                    .into_any_element()
            }
            Row::Reads(_) => self.reads(turn, cx)?,
            Row::Words(_, at) => {
                let page = self.page(run, n, cx);
                let seen = turn.telling.seen();
                match (at, turn.begins) {
                    (0, begins) if begins.leads() => {
                        let first = seen.whole.first().map(|p| (**p).clone()).or(seen.last)?;
                        page.said(&unmarked(&gist::rest(&first, begins)?))?
                    }
                    _ => page.part(0, usize::from(at), &seen, unmarked)?,
                }
            }
            Row::Short(_) => {
                let page = self.page(run, n, cx);
                let said = came.short.as_ref()?;
                let (whole, into) = turn.flow.at();
                let cut = match whole {
                    0 if turn.comes => Some(pace::cut(said, into, turn.flow.is_calm())?),
                    _ => None,
                };
                let said = cut.as_ref().unwrap_or(said);
                let said = match turn.begins {
                    begins if begins.leads() => gist::rest(said, begins)?,
                    _ => said.clone(),
                };
                page.said(&unmarked(&said))?
            }
            Row::Asks(_) => {
                let asks = came.asks.as_ref()?;
                self.asks(run, (asks, came), n, cx)
            }
            Row::Part(_, part, before) => {
                let view = came.view.clone()?;
                let trace = self.trace(run, n, cx);
                let (whole, into) = turn.flow.at();
                let own = |section: Section| {
                    let block = view.blocks.get(part.0)?;
                    Some(Block {
                        id: block.id,
                        part: Part::Written(section),
                    })
                };
                let written = view.blocks.get(part.0).and_then(|b| match &b.part {
                    Part::Written(section) => Some(section),
                    _ => None,
                });
                let mut last = (part.0 == whole && turn.comes)
                    .then_some(written)
                    .flatten()
                    .and_then(|section| pace::cut(section, into, turn.flow.is_calm()));
                // It is begun, and no word of it is there yet.
                if part.0 == whole && last.is_none() && turn.comes {
                    return Some(div().into_any_element());
                }
                if turn.begins.leads() && part.0 == 0 {
                    last = Some(gist::rest(last.as_ref().or(written)?, turn.begins)?);
                }
                // The pages of the first words are named right under them.
                let paragraph = |b: &Block| matches!(b.part, Part::Written(Section::Text { .. }));
                if view.blocks.iter().position(paragraph) == Some(part.0) {
                    last = last.or_else(|| written.cloned()).map(|s| unmarked(&s));
                }
                let last = last.and_then(own);
                self.answers.update(cx, |layer, cx| {
                    layer.margin_part(&view, (part, before, last.as_ref()), wide, &trace, cx)
                })?
            }
            Row::Whole(_, led) => {
                let view = came.view.clone()?;
                let trace = self.trace(run, n, cx);
                let marks = view.blocks.iter().map(|_| vec![]).collect();
                let parts = self.answers.update(cx, |layer, cx| {
                    layer.margin(&view, wide, trace, (marks, led), cx)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .children(parts)
                    .into_any_element()
            }
            Row::Made(_) => self.made(run, came, cx),
            Row::Lies(_) => self.lies(run, turn, cx)?,
            // The last one can be taken up again, also after a restart.
            Row::Ended(_) if came.goes_on.is_some() && self.last == Some(run) => {
                let again = vec![(came.goes_on.clone()?, TalkIntent::GoOn(run))];
                self.stopped(came.ended.clone()?, again, cx)
            }
            Row::Ended(_) => look::words(
                came.ended.clone()?,
                text::small(),
                3,
                look.ink.tertiary,
                Scale(1.),
            )
            .into_any_element(),
            Row::Fault(_) => {
                let fault = self.fault.as_ref()?;
                let helps = fault.helps.iter();
                let helps = helps
                    .map(|(name, intent)| (name.clone(), TalkIntent::Help(intent.clone())))
                    .collect();
                self.stopped(fault.what.clone(), helps, cx)
            }
            Row::Marks(_) => self.under(run, turn, cx),
            Row::Did(_) => self.did(run, turn, cx),
            Row::Day(_) => div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(Days::now().said(run)?)
                .into_any_element(),
            Row::Things(_) | Row::Line(_) => return None,
        })
    }

    /// What the person said, small over what came of it.
    fn asked(&self, run: ResourceId, turn: &Turn, n: usize, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let leads = turn.leads.heads_open();
        let words = SharedString::from(turn.asked.trim().to_owned());
        let (ink, lines) = match leads {
            true => (look.ink.secondary, 6),
            false => (look.ink.tertiary, 2),
        };
        let trace = match run == fresh() {
            true => super::page::traceless(),
            false => self.trace(run, n, cx),
        };
        let words = trace.words(words, text::body(), lines, ink, Scale(1.));
        let about = turn.about.clone().filter(|_| leads).map(|about| {
            let sign = Glyph::new(Sign::Page)
                .size(size::icon_s())
                .color(look.ink.tertiary);
            div()
                .flex()
                .items_center()
                .gap(space::s4())
                .pb(space::s2())
                .child(sign)
                .child(look::words(
                    about,
                    text::small(),
                    1,
                    look.ink.tertiary,
                    Scale(1.),
                ))
        });
        let change = self.over == Some(run) && run != fresh() && leads && !turn.came.live;
        let change = change.then(|| {
            let button = Button::icon("talk-change", Sign::Rename, "Change what you asked")
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Change(run), cx));
            // It stands on the first line and takes no room of its own.
            let up = (size::control_s() - text::body().line) / 2.;
            div().absolute().right_0().top(-up).child(button)
        });
        div()
            .relative()
            .when(leads, |el| el.pr(size::control_m()))
            .children(about)
            .child(words)
            .children(change)
            .into_any_element()
    }

    /// The few words that lead. Until there are any, who works on it and on
    /// what.
    fn head(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        if turn.speaks() {
            let begins = turn.begins;
            if !begins.leads() {
                return None;
            }
            let (first, _) = turn.first()?;
            let whole = gist::lead(&first, begins);
            let shown = match turn.writes() {
                true if turn.comes && turn.flow.at().0 == 0 => {
                    let into = turn.flow.at().1;
                    pace::cut(&first, into, turn.flow.is_calm())
                }
                true => Some(first),
                false => {
                    let seen = turn.telling.seen();
                    seen.whole.first().map(|p| (**p).clone()).or(seen.last)
                }
            };
            let words = shown.map(|s| gist::lead(&s, begins)).unwrap_or_default();
            let large = match gist::is_figure(&whole) {
                true => text::display(),
                false => HEAD(),
            };
            let step = between(text::title(), large, turn.leads.part());
            return Some(
                look::words(words, step, 6, look.ink.primary, Scale(1.)).into_any_element(),
            );
        }
        if !turn.came.live {
            return None;
        }
        // One alone is stopped at the field.
        let works = self.runs().filter(|run| {
            let turn = self.turn(*run);
            turn.is_some_and(|t| t.came.live && t.came.aside)
        });
        let several = run != fresh() && works.count() > 1;
        let stop = several.then(|| {
            let id = zephium_ui::element_id(b"stop", u128::from_be_bytes(run.bytes()));
            Button::icon(id, Sign::Stop, "Stop this one")
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Stop(run), cx))
        });
        let row = div().flex().items_center().gap(space::s8()).h(HEAD().line);
        let large = turn.leads.heads_open();
        let reads = turn.reads.news().filter(|_| turn.reading.heads_open());
        let row = match reads {
            Some(page) => row
                .children(
                    self.icon(&page.url)
                        .map(|icon| gpui::img(icon).size(size::icon_l()).rounded(space::s4())),
                )
                .child(div().flex_1().min_w_0().child(look::words(
                    page.title.clone(),
                    text::title(),
                    1,
                    look.ink.primary,
                    Scale(1.),
                ))),
            None => {
                let state = match turn.came.now.is_empty() {
                    true => creature::State::Rests,
                    false => creature::State::Reads,
                };
                // It is at one thing at a time, and is seen there.
                let face = match large && Some(run) == self.last {
                    _ if turn.reading.heads_open() => None,
                    true => Some(self.face(state)),
                    false => Some(creature::small(state, size::icon_l()).into_any_element()),
                };
                row.children(face)
                    .child(div().flex_1().min_w_0().child(look::words(
                        turn.came.now.clone(),
                        text::body(),
                        1,
                        look.ink.secondary,
                        Scale(1.),
                    )))
            }
        };
        Some(row.children(stop).into_any_element())
    }

    fn is_pointed(&self, thing: &Thing) -> bool {
        self.pointed.as_ref().is_some_and(|(card, url)| {
            let same = url.as_deref().zip(thing.url.as_deref());
            thing.card == Some(*card)
                || same.is_some_and(|(a, b)| crate::shell::page::talk::same_page(Some(a), b))
        })
    }

    fn points(&self, thing: &Thing, cx: &Context<Self>) -> (companion::Over, Handler) {
        let (card, url) = (thing.card, thing.url.clone());
        let over = {
            let (this, url) = (cx.weak_entity(), url.clone());
            Rc::new(
                move |over: bool, _: &mut gpui::Window, cx: &mut gpui::App| {
                    let intent = match over {
                        true => TalkIntent::Thing(card, url.clone(), false),
                        false => TalkIntent::Leave,
                    };
                    let _ = this.update(cx, |_, cx| cx.emit(intent));
                },
            )
        };
        let press = Rc::new(self.does(TalkIntent::Thing(card, url, true), cx));
        (over, press)
    }

    fn still(&mut self, thing: &Thing, cx: &mut Context<Self>) -> Still {
        let named = match &thing.url {
            _ if !thing.own => return Still::None,
            Some(url) => self.looks.of(url, cx),
            None => Still::None,
        };
        match (&named, &thing.picture) {
            (Still::None, Some(image)) => Still::Ready {
                image: image.clone(),
                ground: None,
                seen: 1.,
            },
            _ => named,
        }
    }

    /// The things it is about, the one it takes larger. All stand on one
    /// line.
    fn things(&mut self, run: ResourceId, things: &Things, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let many = things.all.len();
        let id = |part: &'static str, n: usize| {
            let run = zephium_ui::element_id(b"thng", u128::from_be_bytes(run.bytes()));
            gpui::ElementId::from((run, SharedString::from(format!("{part}{n}"))))
        };
        // Without a page there is nothing to see of a thing.
        let seen = things.all.iter().filter(|t| t.own && t.url.is_some());
        let seen = seen.count();
        if many > gist::ABREAST || seen < 2 {
            let rows: Vec<_> = (things.all.iter().enumerate())
                .map(|(n, thing)| {
                    let token = match self.still(thing, cx) {
                        Still::None => {
                            let icon = thing.url.as_deref().and_then(|url| self.icon(url));
                            Token::Site(icon, thing.name.clone())
                        }
                        still => Token::Picture(still),
                    };
                    let picked = things.pick == Some(n);
                    let (_, press) = self.points(thing, cx);
                    let line = Line {
                        id: id("row", n),
                        token,
                        came: thing.name.clone(),
                        asked: thing.figures.clone(),
                        press: thing.url.is_some().then_some(press),
                    };
                    div()
                        .p(space::s6())
                        .mx(-space::s6())
                        .rounded(zephium_ui::tokens::radius::card())
                        .when(picked, |el| el.bg(look.fill.slip))
                        .child(line)
                })
                .collect();
            return div().flex().flex_col().children(rows).into_any_element();
        }
        let wide = f32::from(self.wide);
        let (large, small) = sides(many, things.pick.is_some(), wide);
        let side = |n: usize| if things.pick == Some(n) { large } else { small };
        let under = f32::from(companion::Thing::words());
        let mut tiles = vec![];
        for (n, thing) in things.all.iter().enumerate() {
            let still = self.still(thing, cx);
            let (over, press) = self.points(thing, cx);
            let tile = companion::Thing {
                id: id("thing", n),
                name: thing.name.clone(),
                figures: thing.figures.clone(),
                icon: thing.url.as_deref().and_then(|url| self.icon(url)),
                site: thing.site.clone(),
                still,
                picked: things.pick.map(|pick| pick == n),
                lit: self.is_pointed(thing),
                over: (!self.again).then_some(over),
                press: Some(press),
            };
            let name = format!("thing:{}", thing.name);
            tiles.push(self.goes(&name, side(n), side(n) + under, tile));
        }
        let rows = things.rows.iter().map(|(name, values)| {
            let values = values.iter().enumerate().map(|(n, value)| {
                let ink = match things.pick.is_none_or(|pick| pick == n) {
                    true => look.ink.primary,
                    false => look.ink.secondary,
                };
                div()
                    .flex_none()
                    .w(px(side(n)))
                    .lines(3)
                    .step(text::small())
                    .text_color(ink)
                    .child(value.clone())
            });
            div()
                .pt(space::s8())
                .child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(name.clone()),
                )
                .child(div().flex().gap(space::s8()).children(values))
        });
        div()
            .child(div().flex().items_end().gap(space::s8()).children(tiles))
            .children(rows)
            .into_any_element()
    }

    /// The page it is at, large, with the creature at the line it takes. The
    /// others stand small beside it.
    fn reads(&self, turn: &Turn, cx: &Context<Self>) -> Option<AnyElement> {
        const SMALL: f32 = 56.;
        const HIGH: f32 = 172.;
        /// The first line it takes, from the top.
        const AT: f32 = 60.;
        const BESIDE: usize = 3;
        let page = turn.reads.last()?;
        let gap = f32::from(space::s8());
        let others = turn.reads.beside();
        let others = &others[..others.len().min(BESIDE)];
        let wide = f32::from(self.wide);
        let large = match others.is_empty() {
            true => wide,
            false => wide - SMALL - gap,
        };
        let small = ((HIGH - gap * (BESIDE as f32 - 1.)) / BESIDE as f32).floor();
        let drawn = match cx.look().reduce_motion {
            true => 1.,
            false => {
                let seen = turn.reads.seen(cx.background_executor().now());
                seen.as_secs_f32() / motion::pen().as_secs_f32()
            }
        };
        let sheet = Sheet {
            icon: self.icon(&page.url),
            site: page.site.clone(),
            words: page.words.clone(),
            wide: large - f32::from(space::s12()) * 2.,
            drawn: drawn.min(1.),
        };
        let leaves = others.iter().map(|page| {
            let leaf = Leaf {
                icon: self.icon(&page.url),
                site: page.site.clone(),
            };
            self.goes(&format!("page:{}", page.url), SMALL, small, leaf)
        });
        let leaves: Vec<_> = leaves.collect();
        let face = div()
            .absolute()
            .left(-px(FACE / 2.))
            .top(px(AT - FACE / 2.))
            .child(self.face(creature::State::Reads));
        Some(
            div()
                .relative()
                // Room for what the page casts.
                .pb(space::s8())
                .flex()
                .gap(space::s8())
                .child(self.goes(&format!("page:{}", page.url), large, HIGH, sheet))
                .child(div().flex().flex_col().gap(space::s8()).children(leaves))
                .child(face)
                .into_any_element(),
        )
    }

    /// What it has to know from them, with the likely answers. Their own words
    /// go into the field above.
    fn asks(
        &self,
        run: ResourceId,
        (asks, came): (&Asks, &Came),
        n: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let trace = self.trace(run, n, cx);
        let says = SharedString::from(asks.question.clone());
        let says = trace.words(says, HEAD(), 6, look.ink.primary, Scale(1.));
        let answers = asks.answers.iter().enumerate().map(|(i, answer)| {
            let reply = match came.decide {
                true => TalkIntent::Decide(run, i == 0),
                false => {
                    let (words, to) = (answer.clone(), Some(asks.clone()));
                    TalkIntent::Reply(run, zephium_host::cards::runs::Reply { words, to })
                }
            };
            Button::new(("talk-reply", i), answer.clone())
                .kind(ButtonKind::Usual)
                .on_press(self.does(reply, cx))
        });
        let answers: Vec<_> = answers.collect();
        let line = div().flex().flex_wrap().gap(space::s8());
        let why = came.why.clone().map(|why| {
            div()
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(why)
        });
        let says = div().flex().flex_col().gap(space::s4()).child(says);
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .child(says.children(why))
            // Room for what a button casts, which the list would cut.
            .child(line.pb(space::s8()).children(answers))
            .into_any_element()
    }

    /// What it did: the things themselves, not words about them, and the one
    /// way back.
    fn made(&self, run: ResourceId, came: &Came, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let id = |n: usize| -> gpui::ElementId {
            let id = zephium_ui::element_id(b"made", u128::from_be_bytes(run.bytes()));
            (id, SharedString::from(n.to_string())).into()
        };
        let one = |(n, made): (usize, &Made)| {
            let icons = made.sites.iter().filter_map(|url| self.icon(url)).take(3);
            let icons: Vec<_> = icons.collect();
            let lead = match made.done {
                Some(done) => StandMark::new(if done { Stand::Done } else { Stand::Todo })
                    .size(size::icon_m())
                    .into_any_element(),
                None if icons.len() == 1 => companion::Marks(icons.clone()).into_any_element(),
                None => Glyph::new(made.sign)
                    .size(size::icon_m())
                    .color(look.ink.secondary)
                    .into_any_element(),
            };
            let thing = made.card.map(|card| Thing {
                name: made.name.clone(),
                url: None,
                own: false,
                card: Some(card),
                site: SharedString::default(),
                picture: None,
                figures: SharedString::default(),
            });
            let to = made.to.clone().filter(|_| !made.gone);
            companion::Made {
                id: id(n),
                lead,
                name: made.name.clone(),
                line: made.line.clone(),
                end: made.end.clone(),
                marks: match icons.len() {
                    0 | 1 => vec![],
                    _ => icons,
                },
                gone: made.gone,
                lit: thing.as_ref().is_some_and(|thing| self.is_pointed(thing)),
                over: thing.map(|thing| self.points(&thing, cx).0),
                press: to.map(|to| Rc::new(self.does(TalkIntent::Own(to), cx)) as Handler),
            }
        };
        let rows: Vec<_> = came.made.iter().enumerate().map(one).collect();
        let undo = came.back.then(|| {
            Button::new(id(usize::MAX), "Undo")
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::TakeBack(run), cx))
        });
        companion::Deeds { rows, undo }.into_any_element()
    }

    /// It stands on the canvas, and this leads there.
    fn lies(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let came = &turn.came;
        let view = came.view.as_ref();
        let head = view.and_then(|v| v.stands.as_ref()?.head.clone());
        let words = came.lies.clone()?;
        let id = zephium_ui::element_id(b"lies", u128::from_be_bytes(run.bytes()));
        let (name, line) = match head {
            Some(head) => (head.into(), Some(words)),
            None => (words, None),
        };
        let lead = Glyph::new(Sign::Canvas)
            .size(size::icon_m())
            .color(look.ink.secondary);
        Some(
            companion::Made {
                id,
                lead: lead.into_any_element(),
                name,
                line,
                end: came.now.clone(),
                marks: vec![],
                gone: false,
                lit: false,
                over: None,
                press: Some(Rc::new(self.does(TalkIntent::Show(run), cx))),
            }
            .into_any_element(),
        )
    }

    fn stopped(
        &self,
        what: SharedString,
        helps: Vec<(SharedString, TalkIntent)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let ink = cx.look().ink.secondary;
        let helps = helps.into_iter().enumerate();
        let helps = helps.map(|(n, (name, intent))| {
            Button::new(("talk-help", n), name)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .on_press(self.does(intent, cx))
        });
        let helps: Vec<_> = helps.collect();
        let what = look::words(what, text::reading(), 4, ink, Scale(1.));
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .child(what)
            .when(!helps.is_empty(), |el| {
                // Room for what a button casts, which the list would cut.
                let row = div().flex().flex_wrap().gap(space::s8());
                el.child(row.pb(space::s8()).children(helps))
            })
            .into_any_element()
    }

    fn mark(&self, run: ResourceId, n: usize, mark: &Mark, cx: &Context<Self>) -> AnyElement {
        let id = zephium_ui::element_id(b"mark", u128::from_be_bytes(run.bytes()));
        let trace = self.trace(run, 0, cx);
        let (over, open, at) = (trace.over, trace.open, mark.n);
        let link = mark.url.clone().filter(|_| at == 0);
        let press: Rc<dyn Fn(&mut _, &mut _)> = match link {
            // It was read, and no word of the answer says where.
            Some(url) => Rc::new(self.does(TalkIntent::Link(run, url.to_string()), cx)),
            None => Rc::new(move |window, cx| open(at, window, cx)),
        };
        let source = Source {
            id: (id, SharedString::from(n.to_string())).into(),
            icon: mark.url.as_deref().and_then(|url| self.icon(url)),
            name: mark.name.clone(),
            over: Some(Rc::new(move |inside, window, cx| {
                over(inside.then_some(at).filter(|at| *at > 0), window, cx)
            })),
            press: Some(press),
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if n == 0 && self.answered() == Some(run) {
            return located(source, self.cited.clone()).into_any_element();
        }
        source.into_any_element()
    }

    /// The pages it rests on by name, and what can be done with it. That is
    /// seen where the pointer is.
    fn under(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let mut letters = 0;
        let fits = |mark: &&Mark| {
            letters += mark.name.chars().count() + 3;
            letters <= NAMES
        };
        let shown = turn.marks.iter().take(gist::NAMED).take_while(fits).count();
        let shown = shown.max(turn.marks.len().min(1));
        let named = turn.marks[..shown].iter().enumerate();
        let named: Vec<_> = named.map(|(n, m)| self.mark(run, n, m, cx)).collect();
        let pages = turn.came.did.iter();
        let pages = pages.filter(|did| did.url.is_some() && !did.given);
        let pages = match turn.came.made.is_empty() {
            true => pages.count(),
            false => 0,
        };
        let more = turn.marks.len().max(pages).saturating_sub(shown);
        let more = (more > 0 && !turn.came.did.is_empty()).then(|| {
            let words: SharedString = match shown {
                0 => turn.came.read.clone(),
                _ => format!("+{more}").into(),
            };
            let id = zephium_ui::element_id(b"read", u128::from_be_bytes(run.bytes()));
            let this = cx.weak_entity();
            Source {
                id,
                icon: None,
                name: words,
                over: None,
                press: Some(Rc::new(move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if !this.listing.remove(&run) {
                            this.listing.insert(run);
                        }
                        this.anew(cx);
                    });
                })),
            }
        });
        div()
            .flex()
            .items_center()
            .h(size::control_s())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .gap(space::s12())
                    .children(named)
                    .children(more),
            )
            .children(turn.writes().then(|| self.after(run, turn, cx)))
            .into_any_element()
    }

    /// What can be done with an answer.
    fn after(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let icon = |id: &'static str, sign, name: &'static str, intent| {
            Button::icon(id, sign, name)
                .size(ButtonSize::Small)
                .on_press(self.does(intent, cx))
        };
        let kept = turn.came.kept;
        let keep = match kept {
            Some(note) => Button::new("talk-note", "Kept")
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(self.does(TalkIntent::Kept(note), cx)),
            None => icon(
                "talk-note",
                Sign::Note,
                "Keep as a note with source",
                TalkIntent::Keep(run),
            ),
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let keep = match self.answered() == Some(run) {
            true => located(keep, self.keeps.clone()).into_any_element(),
            false => keep.into_any_element(),
        };
        let shows = self.over == Some(run) || kept.is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s2())
            // The last sign stands at the edge, not its button.
            .mr(-space::s4())
            .opacity(if shows { 1. } else { 0. })
            .child(icon(
                "talk-task",
                Sign::Task,
                "Make a task from this answer",
                TalkIntent::Task(run),
            ))
            .child(keep)
            .child(icon(
                "talk-copy",
                Sign::Copy,
                "Copy answer with source",
                TalkIntent::Copy(run),
            ))
            .into_any_element()
    }

    /// Everything it looked at.
    fn did(&self, run: ResourceId, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let each = turn.came.did.iter().map(|did| Did {
            sign: did.sign,
            words: did.words.clone(),
            end: SharedString::default(),
            now: None,
            failed: false,
            press: did.url.clone().map(|url| {
                let go = self.does(TalkIntent::Link(run, url), cx);
                Rc::new(go) as Handler
            }),
        });
        Steps {
            id: "talk-each".into(),
            steps: each.collect(),
            scale: Scale(1.),
        }
        .into_any_element()
    }

    /// One that was said before the last two.
    fn line(&mut self, run: ResourceId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let turn = self.turn(run)?;
        let picked = turn.things.as_ref().and_then(|things| {
            let thing = &things.all[things.pick?];
            thing.url.clone().or_else(|| things.all[0].url.clone())
        });
        // It shows what was seen here. Nothing is asked for only for a line.
        let picture = picked.and_then(|url| self.looks.known(&url));
        let turn = self.turn(run)?;
        let (came, asked) = (
            turn.gist(),
            SharedString::from(turn.asked.replace('\n', " ")),
        );
        let token = match picture {
            Some(image) => Token::Picture(Still::Ready {
                ground: answer::ground(&image),
                image,
                seen: 1.,
            }),
            None => turn.token(|url| self.icon(url)),
        };
        let (came, asked) = match came.is_empty() {
            true => (asked, SharedString::default()),
            false => (came, asked),
        };
        let this = cx.weak_entity();
        Some(
            Line {
                id: zephium_ui::element_id(b"line", u128::from_be_bytes(run.bytes())),
                token,
                came,
                asked,
                press: Some(Rc::new(move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.turn_over(run, cx));
                })),
            }
            .into_any_element(),
        )
    }

    pub(super) fn drawn(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let rows = self.rows.list(move |n, _, cx| {
            let row = this.update(cx, |this, cx| this.row(n, cx)).ok().flatten();
            row.unwrap_or_else(|| div().into_any_element())
        });
        let this = cx.weak_entity();
        let rows = Softened {
            rows: rows.size_full().into_any_element(),
            outer: Rc::new(self.rows.ends()),
            again: Rc::new(move |n, _, cx| {
                let row = this.update(cx, |this, cx| {
                    this.again = true;
                    let row = this.row(n, cx);
                    this.again = false;
                    row
                });
                let row = row.ok().flatten();
                row.unwrap_or_else(|| div().into_any_element())
            }),
        };
        let latest = (self.rows.hidden() > px(FAR)).then(|| {
            let to = cx.weak_entity();
            let button = Button::icon("talk-latest", Sign::Down, "Jump to latest")
                .kind(ButtonKind::Usual)
                .on_press(move |_, cx| {
                    let _ = to.update(cx, |this, cx| {
                        this.go_to_foot();
                        cx.notify();
                    });
                });
            div()
                .absolute()
                .bottom(space::s8())
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(button)
        });
        div()
            .id("page-talk")
            .role(gpui::Role::Log)
            .aria_label(format!("Conversation with {}", creature::called()))
            .relative()
            .size_full()
            .child(rows)
            .children(latest)
    }
}

/// Notes where something came to stand, for a check that points at it.
#[cfg(all(debug_assertions, feature = "check-app"))]
fn located(
    el: impl IntoElement,
    at: Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>,
) -> impl IntoElement {
    div().relative().child(el).child(
        gpui::canvas(
            move |bounds, _, _| at.set(Some(bounds.center())),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0(),
    )
}
