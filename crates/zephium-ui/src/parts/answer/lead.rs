//! The answer itself: what it comes to, why, and the numbers it stands on.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{fresh, words, Cite, Fresh, Scale, Trace};
use crate::material::{Lit, Reach, Relief};
use crate::movement::arrival;
use crate::parts::card::{frame, pane_corner};
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook, Depth, Look, Step};

/// The room inside the sheet.
pub const PAD: f32 = 28.;
/// A picture over the words, and one beside them.
const OVER: f32 = 248.;
const BESIDE: (f32, f32) = (320., 208.);
/// Words are read along lines no longer than this.
const MEASURE: f32 = 600.;
/// What an answer says first.
#[derive(Clone, Default)]
pub struct Told {
    /// What was asked, over the answer to it.
    pub asked: SharedString,
    pub title: SharedString,
    pub words: SharedString,
    pub new: Fresh,
    /// How high the words have been, at their natural size.
    pub high: f32,
    /// Stay at least that high, so what stands under the words keeps its
    /// place while they change.
    pub hold: bool,
}

/// The sheet as it is seen from far off.
pub struct Far {
    pub name: SharedString,
    /// What it goes on to say, where no picture fills it.
    pub says: SharedString,
    pub picture: Still,
    /// How large the sheet is, at its natural size.
    pub size: (f32, f32),
    /// How far it has taken the place of the sheet itself, from 0 to 1.
    pub part: f32,
}

/// The sheet with the answer on it. What stands under its words comes in as
/// it is.
#[derive(IntoElement)]
pub struct Lead {
    pub told: Told,
    pub picture: Still,
    /// The picture stands beside the words and not over them.
    pub beside: bool,
    /// The picture shows something else than the words now do.
    pub past: bool,
    pub under: Vec<AnyElement>,
    /// Told how high the words are, at their natural size.
    pub measure: Option<std::rc::Rc<std::cell::Cell<f32>>>,
    /// What can be done with the answer, at the sheet's foot.
    pub foot: Option<AnyElement>,
    pub far: Option<Far>,
    pub scale: Scale,
}

fn measured(high: std::rc::Rc<std::cell::Cell<f32>>, s: Scale) -> impl IntoElement {
    gpui::canvas(
        move |bounds, _, _| high.set(f32::from(bounds.size.height) / s.0),
        |_, _, _, _| (),
    )
    .absolute()
    .size_full()
}

impl Far {
    /// The largest letters its name fits in, with half of it left for what
    /// it goes on to say.
    fn largest(&self, wide: f32, high: f32) -> Step {
        /// How wide a letter is, as a part of its size.
        const LETTER: f32 = 0.58;
        let room = if self.says.is_empty() {
            high
        } else {
            high / 2.
        };
        let fits = |step: &Step| {
            let across = wide / (f32::from(step.size) * LETTER);
            let longest = self.name.split(' ').map(|w| w.chars().count()).max();
            let lines = (self.name.chars().count() as f32 / across * 1.15).ceil();
            longest.unwrap_or(0) as f32 <= across && lines * f32::from(step.line) <= room
        };
        let steps = [
            text::display(),
            text::heading(),
            text::title(),
            text::small(),
        ];
        steps.into_iter().find(fits).unwrap_or(text::caption())
    }

    /// Its picture and its name fill it, in letters that can be read.
    fn face(self, look: &Look, s: Scale) -> Div {
        let (wide, high) = (self.size.0 * s.0, self.size.1 * s.0);
        let pictured = !self.picture.is_none();
        let pad = (wide * 0.06).clamp(4., 16.);
        let shown = if pictured { high * 0.58 } else { 0. };
        let mut step = match wide {
            _ if !pictured => self.largest(wide - pad * 2., high - pad * 2.),
            w if w >= 190. => text::title(),
            w if w >= 90. => text::small(),
            _ => text::caption(),
        };
        step.weight = text::title().weight;
        let lines = ((high - shown - pad * 2.) / f32::from(step.line)).floor();
        let one = Scale(1.);
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(pictured, |el| {
                el.child(
                    div()
                        .flex_none()
                        .h(one.at(shown))
                        .p(s.of(frame()))
                        .child(Pane {
                            still: self.picture,
                            corner: pane_corner(),
                            scale: s,
                        }),
                )
            })
            .when(lines >= 1., |el| {
                let lines = lines.min(8.) as usize;
                let more = text::body();
                let half = (lines / 2).max(1);
                let most = match pictured || self.says.is_empty() {
                    true => lines,
                    false => half,
                };
                let name = words(self.name, step, most, look.ink.primary, one);
                let left = high - shown - pad * 2. - f32::from(step.line) * most as f32;
                let left = (left / f32::from(more.line)).floor().max(0.) as usize;
                let said = !pictured && !self.says.is_empty() && left > 1;
                el.child(
                    div()
                        .p(one.at(pad))
                        .flex()
                        .flex_col()
                        .gap(one.of(space::s8()))
                        .child(name)
                        .when(said, |el| {
                            let ink = look.ink.secondary;
                            el.child(words(self.says, more, left, ink, one))
                        }),
                )
            })
    }
}

impl RenderOnce for Lead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        // One goes before the other comes, so the two are never read at once.
        let part = self.far.as_ref().map_or(0., |far| far.part);
        let near = 1. - arrival(part * 2., 0.);
        let off = arrival(part * 2. - 1., 0.);
        let sheet = div()
            .relative()
            .w_full()
            .bg(look.tone.raised)
            .rounded(corner)
            .shadow(look.shadow(Depth::Card));
        let edge = look.edge(Relief::Raised, Reach::Panel);
        let far = self.far.filter(|_| off > 0.);
        if near <= 0.
            && let Some(far) = far
        {
            let high = s.at(far.size.1);
            return sheet.h(high).child(far.face(&look, s)).lit(corner, edge);
        }
        let far = far.map(|far| {
            let face = far.face(&look, s);
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .opacity(off)
                .child(face)
        });
        let bare = self.picture.is_none();
        let Told {
            asked,
            title,
            words: why,
            new,
            high,
            hold,
        } = self.told;
        let pane = |still: Still| {
            div()
                .flex_none()
                .when(self.past, |el| el.opacity(0.18))
                .child(Pane {
                    still,
                    corner: pane_corner(),
                    scale: s,
                })
        };
        let (over, beside) = match (bare, self.beside) {
            (true, _) => (None, None),
            (false, false) => (
                Some(pane(self.picture).h(s.at(OVER)).m(s.of(frame())).mb_0()),
                None,
            ),
            (false, true) => (
                None,
                Some(pane(self.picture).w(s.at(BESIDE.0)).h(s.at(BESIDE.1))),
            ),
        };
        let (first, then) = (look.ink.primary, look.ink.secondary);
        let told = !(asked.is_empty() && title.is_empty() && why.is_empty());
        // Words that are the whole answer are its headline.
        let alone = title.is_empty() && why.chars().count() <= 320;
        let says = div()
            .flex_1()
            .min_w_0()
            .max_w(s.at(MEASURE))
            .rounded(s.of(radius::row()))
            .bg(fresh(new, &look))
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .relative()
            .when(hold, |el| el.min_h(s.at(high)))
            .children(self.measure.map(|high| measured(high, s)))
            .when(!asked.is_empty(), |el| {
                el.child(words(asked, text::small(), 2, look.ink.tertiary, s))
            })
            .when(!title.is_empty(), |el| {
                el.child(words(title, text::heading(), 4, first, s))
            })
            .when(!why.is_empty(), |el| {
                let (step, ink) = match alone {
                    true => (text::lead(), first),
                    false => (text::reading(), then),
                };
                el.child(words(why, step, 24, ink, s))
            });
        sheet
            .children(far)
            .child(
                div()
                    .opacity(near)
                    .flex()
                    .flex_col()
                    .children(over)
                    .child(
                        div()
                            .px(s.at(PAD))
                            .pt(s.at(if bare || self.beside { 24. } else { 18. }))
                            .pb(s.at(24.))
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s24()))
                            .when(told, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_start()
                                        .justify_between()
                                        .gap(s.of(space::s32()))
                                        .child(says)
                                        .children(beside),
                                )
                            })
                            .children(self.under),
                    )
                    .children(self.foot),
            )
            .lit(corner, edge)
    }
}

/// One number the answer stands on.
#[derive(Clone)]
pub struct Figure {
    pub value: SharedString,
    pub name: SharedString,
    pub source: Option<Cite>,
    pub new: Fresh,
}

#[derive(IntoElement)]
pub struct Figures {
    pub id: u16,
    pub items: Vec<Figure>,
    /// How wide they can stand together.
    pub room: f32,
    pub trace: Trace,
    pub scale: Scale,
}

impl RenderOnce for Figures {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        /// A number this long still stands large beside two others.
        const SHORT: usize = 11;
        let look = cx.look();
        let s = self.scale;
        let trace = self.trace;
        // One size for all of them, so none looks more important than it is.
        let short = self.items.iter().all(|f| f.value.chars().count() <= SHORT);
        let step = match (short, self.items.len()) {
            // One number is the answer.
            (true, 1) => text::display(),
            (true, _) => text::heading(),
            _ => text::title(),
        };
        // Each takes the room it needs where all of them fit on one line.
        let each = self.items.iter().map(|f| {
            let name = super::wide(&f.name, text::small(), window);
            super::wide(&f.value, step, window).max(name)
        });
        let gaps = (self.items.len().max(1) - 1) as f32 * f32::from(space::s24());
        let one = self.items.len() <= 4 && each.sum::<f32>() + gaps <= self.room;
        let across = match self.items.len() {
            n if one || n < 4 => n,
            4 => 2,
            _ => 3,
        };
        let mut items = self.items.into_iter().enumerate().peekable();
        let mut lines = Vec::new();
        while items.peek().is_some() {
            let line: Vec<_> = items.by_ref().take(across).collect();
            let left = across - line.len();
            lines.push(
                div()
                    .flex()
                    .gap(s.of(if one { space::s24() } else { space::s16() }))
                    .children(line.into_iter().map(|(i, f)| {
                        let lit = trace.is(f.source);
                        let name = format!("{}: {}", f.name, f.value).into();
                        let el = div()
                            .id(("figure", (self.id as usize) << 8 | i))
                            .map(|el| match one {
                                true => el.flex_none(),
                                false => el.flex_1().min_w_0(),
                            })
                            .flex()
                            .flex_col()
                            .child(
                                div().flex().child(
                                    words(f.value, step, 2, look.ink.primary, s)
                                        .figures()
                                        .rounded(s.of(radius::mark()))
                                        .px(s.of(space::s4()))
                                        .mx(-s.of(space::s4()))
                                        .bg(if lit {
                                            look.fill.quiet_on
                                        } else {
                                            fresh(f.new, &look)
                                        }),
                                ),
                            )
                            .child(words(f.name, text::small(), 2, look.ink.tertiary, s));
                        trace.wire(el, f.source, name, s.of(radius::mark()), &look)
                    }))
                    .children((0..left).map(|_| div().flex_1())),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(lines)
    }
}
