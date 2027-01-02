//! An answer and the run that made it, drawn on the canvas. The canvas grows
//! and shrinks, so everything here takes a [`Scale`] and multiplies the
//! look's own lengths. Values come in as they are shown; nothing here works
//! anything out.

mod chart;
mod living;
pub use living::Living;
mod citation;
mod control;
mod day;
mod diagram;
mod each;
mod held;
mod lead;
mod leaf;
pub use leaf::{Leaf, Shown};
mod letter;
mod listing;
mod marked;
mod money;
mod offer;
mod options;
mod page;
mod pair;
mod paper;
mod plan;
mod prose;
mod quote;
mod rests;
mod road;
mod scene;
mod seen;
mod settles;
mod shelf;
pub use seen::{Seen, Sheet, INSET};
mod stop;
mod strip;
mod table;
mod tight;
mod waits;
mod work;

pub use chart::{Bar, Bars};
pub use citation::{citation, cited_text};
pub use control::{Dial, Setting};
pub use day::{at, lasts, Agenda, Event as DayEvent};
pub use diagram::{Diagram, Joint};
pub use each::{Each, Told as EachTold};
pub use held::{Below, Held, HeldRow, Measure, Room, Settling, Under};
pub use lead::{Far, Figure, Figures, Lead, Told, PAD};
pub use letter::Letter;
pub use listing::{Listed, Listings};
pub use marked::Marks;
pub use money::{Money, Share};
pub use offer::{figure, Plate};
pub use options::{Choice, Options};
pub use page::{PageFace, PageTile};
pub use pair::{Pair, Reading};
pub use paper::{Course, Lines, Listing as Opens, Mark, Onward, Snippet, Way};
pub use plan::{Plan, Step as PlanStep};
pub use prose::{Cited, Prose, Run};
pub use quote::Quote;
pub use rests::{rests, Rested};
pub use road::{place, GiveAt, Leg, Made, Road, WHO};
pub use scene::Scene;
pub use settles::Heights;
pub use shelf::{Shelf, Thing};
pub use stop::{Led, Stop};
pub use strip::{Shot, Strip};
pub use table::{Grid, GridCell};
pub use tight::Tight;
pub use waits::{Passed, Then, There, Waiting};
pub use work::{Folded, State, WorkLine};

pub use super::found::Scale;

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, Hsla, InteractiveElement, KeyDownEvent, ParentElement, Pixels, RenderImage,
    Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

pub use super::found::site_mark;
use super::{found::lifted, Handler, Typed as _};
use crate::material::mix;
use crate::tokens::{radius, size, space, text, Look, Step};

/// The place of a source in the answer, from 1.
pub type Cite = u16;

/// Whether words of this size are drawn as letters. Smaller ones are a tone,
/// and only cost.
fn reads(step: Step, scale: Scale) -> bool {
    f32::from(scale.of(step.size)) >= 2.4
}

/// How far the letters stand over the lower end of their line, for words of
/// two sizes that share one.
pub fn under(step: Step) -> f32 {
    // Half of what the letters reach up more than they reach down.
    const MIDDLE: f32 = 0.355;
    f32::from(step.line) / 2. - f32::from(step.size) * MIDDLE
}

/// Words at this scale, on at most `lines` lines. From far off they stay
/// words, as on a page seen from far off.
pub fn words(
    words: impl Into<SharedString>,
    step: Step,
    lines: usize,
    ink: Hsla,
    scale: Scale,
) -> Div {
    let Step { size, line, .. } = scale.step(step);
    let words = words.into();
    if !reads(step, scale) {
        let long = words.chars().count() as f32 * f32::from(size) * 0.5;
        let full = lines.max(1) as f32;
        return div()
            .h(line * full)
            .flex()
            .flex_col()
            .children((0..lines.min(3)).map(|_| {
                div().h(line).flex().items_center().child(
                    div()
                        .w(gpui::px(long))
                        .max_w_full()
                        .h(size * 0.5)
                        .bg(ink.opacity(ink.a * 0.22)),
                )
            }));
    }
    div()
        .min_w_0()
        .step(Step {
            size,
            line,
            weight: step.weight,
        })
        .text_color(ink)
        .lines(lines)
        .child(words)
}

/// How wide words are on one line, at their natural size.
fn wide(words: &str, step: Step, cx: &App) -> f32 {
    let words = super::one_line(words.to_owned());
    let run = gpui::TextRun {
        len: words.len(),
        font: step.font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let line = system.shape_line(words, step.size, &[run], None);
    f32::from(line.width())
}

/// The name of a part, where its line ends.
pub fn part_name(name: impl Into<SharedString>, look: &Look, scale: Scale) -> Div {
    words(name, text::title(), 2, look.ink.primary, scale)
}

pub type Hears<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// What pointing at something does: it says which source it came from.
#[derive(Clone)]
pub struct Trace {
    /// The source being pointed at, here or anywhere in the answer.
    pub lit: Option<Cite>,
    pub over: Hears<Option<Cite>>,
    pub open: Hears<Cite>,
    /// What the person marks of its words, and who draws them again then.
    pub marks: Marks,
    pub marking: Rc<dyn Fn(&mut App)>,
}

impl Trace {
    /// `words` that can be marked and taken along.
    pub fn words(
        &self,
        said: impl Into<SharedString>,
        step: Step,
        lines: usize,
        ink: Hsla,
        scale: Scale,
    ) -> Div {
        let said = said.into();
        if !reads(step, scale) {
            return words(said, step, lines, ink, scale);
        }
        let said = gpui::StyledText::new(said);
        let layout = said.layout().clone();
        let (under, mine) = self.marks.under(layout.clone());
        let over = self.marks.over(layout, mine, self.marking.clone());
        div()
            .relative()
            .min_w_0()
            .step(scale.step(step))
            .text_color(ink)
            .lines(lines)
            .child(under)
            .child(said)
            .child(over)
    }

    pub fn is(&self, source: Option<Cite>) -> bool {
        source.is_some() && self.lit == source
    }

    /// Makes `el` lead to its source.
    pub fn wire(
        &self,
        el: Stateful<Div>,
        source: Option<Cite>,
        name: SharedString,
        corner: Pixels,
        look: &Look,
    ) -> Stateful<Div> {
        let Some(source) = source else { return el };
        let (over, open, key) = (self.over.clone(), self.open.clone(), self.open.clone());
        let ring = look.focus;
        el.role(Role::Link)
            .aria_label(name)
            .tab_index(0)
            .cursor_pointer()
            .rounded(corner)
            .focus_visible(move |el| ringed(el, ring))
            .on_hover(move |inside, window, cx| over(inside.then_some(source), window, cx))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                open(source, window, cx)
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    key(source, window, cx);
                }
            })
    }
}

/// The ring around what has the keyboard, where there is no room for a line.
pub(super) fn ringed(el: gpui::StyleRefinement, ring: Hsla) -> gpui::StyleRefinement {
    el.shadow(vec![gpui::BoxShadow {
        color: ring,
        offset: gpui::point(gpui::px(0.), gpui::px(0.)),
        blur_radius: gpui::px(0.),
        spread_radius: crate::tokens::line::focus(),
        inset: false,
    }])
}

/// How new a value is, from 1 as it changes to 0.
pub type Fresh = f32;

/// The ground behind something that just changed.
pub(super) fn fresh(new: Fresh, look: &Look) -> Hsla {
    look.marked.opacity(look.marked.a * new.clamp(0., 1.))
}

/// Where something in the answer came from.
#[derive(Clone)]
pub struct Origin {
    pub source: Cite,
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    /// What sets its page apart, where another page of the same site is
    /// relied on too. Else empty.
    pub page: SharedString,
}

/// How a way to a source is said.
fn source_name(site: &str, page: &str) -> SharedString {
    match page {
        "" => format!("Source: {site}").into(),
        page => format!("Source: {site}, {page}").into(),
    }
}

/// The sites a part rests on, in one quiet line. Many are only their marks.
pub fn origins(list: Vec<Origin>, trace: &Trace, look: &Look, scale: Scale) -> Div {
    let named = list.len() <= 3;
    sites(list, named, trace, look, scale)
}

/// The sites behind all of it, as their marks; one alone says its name.
pub fn marks(list: Vec<Origin>, trace: &Trace, look: &Look, scale: Scale) -> Div {
    let named = list.len() == 1;
    sites(list, named, trace, look, scale).flex_nowrap()
}

fn sites(list: Vec<Origin>, named: bool, trace: &Trace, look: &Look, scale: Scale) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(scale.of(if named { space::s16() } else { space::s6() }))
        .gap_y(scale.of(space::s4()))
        .children(list.into_iter().enumerate().map(|(i, origin)| {
            let lit = trace.is(Some(origin.source));
            let ink = if lit {
                look.ink.primary
            } else {
                look.ink.tertiary
            };
            let el = div()
                .id(("origin", (origin.source as usize) << 8 | i))
                .flex()
                .flex_none()
                .items_center()
                .gap(scale.of(space::s6()))
                .when(lit && !named, |el| el.bg(look.fill.quiet_on))
                .when(!named, |el| {
                    let name = origin.site.clone();
                    el.p(scale.of(space::s2()))
                        .tooltip(move |_, cx| super::Tooltip::new(name.clone()).view(cx))
                })
                .child(site_mark(origin.icon, 14., look, scale))
                .when(named, |el| {
                    el.child(words(origin.site.clone(), text::small(), 1, ink, scale))
                });
            let name = source_name(&origin.site, &origin.page);
            trace.wire(
                el,
                Some(origin.source),
                name,
                scale.of(radius::mark()),
                look,
            )
        }))
}

/// A button that grows with the canvas.
pub struct Act {
    pub name: SharedString,
    /// As much of it as there is room for, when that is not all.
    pub shown: Option<SharedString>,
    pub sign: Option<crate::sign::Sign>,
    /// Only its sign; the name is read aloud and shown beside it.
    pub bare: bool,
    pub main: bool,
    /// It has been done, and stays as a word.
    pub done: bool,
    pub press: Option<Handler>,
}

impl Act {
    pub fn new(name: impl Into<SharedString>, press: Handler) -> Self {
        Self {
            name: name.into(),
            shown: None,
            sign: None,
            bare: false,
            main: false,
            done: false,
            press: Some(press),
        }
    }
    /// No wider than `wide`. What is left out is told beside it.
    pub fn within(mut self, wide: f32, cx: &App) -> Self {
        let signed = match self.sign {
            Some(_) => f32::from(size::icon_s() + space::s6()),
            None => 0.,
        };
        let room = wide - signed - 2. * f32::from(space::s12());
        let shown = super::found::fit(&self.name, text::label(), room, 1, cx);
        self.shown = (shown != self.name).then_some(shown);
        self
    }
    pub fn sign(mut self, sign: crate::sign::Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    pub fn main(mut self) -> Self {
        self.main = true;
        self
    }
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    /// Its word once it is done, when it can't be pressed again.
    pub fn done(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            shown: None,
            sign: Some(crate::sign::Sign::Tick),
            bare: false,
            main: false,
            done: true,
            press: None,
        }
    }

    pub fn draw(self, id: impl Into<gpui::ElementId>, look: &Look, scale: Scale) -> Stateful<Div> {
        use crate::material::{Reach, Relief};
        use crate::sign::Glyph;
        use crate::tokens::Depth;
        let h = scale.of(size::control_s() + space::s2());
        let round = h / 2.;
        let m = look.main;
        let (ink, sign_ink) = if self.main {
            (look.ink.on_ink, look.ink.on_ink)
        } else if self.done {
            (look.ink.tertiary, look.status.good.text)
        } else {
            (look.ink.secondary, look.ink.secondary)
        };
        let alone = self.bare && self.sign.is_some();
        let (tip, is_cut) = (self.name.clone(), self.shown.is_some());
        let shown = self.shown.unwrap_or_else(|| self.name.clone());
        let hover = if self.main {
            m.hover_top
        } else {
            look.fill.quiet_hover
        };
        let hover_ink = if self.main || self.done {
            ink
        } else {
            look.ink.primary
        };
        let lit = !self.main && !self.bare && !self.done;
        let el = div()
            .id(id)
            .role(Role::Button)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(scale.of(space::s6()))
            .h(h)
            .rounded(round)
            .when(alone, |el| el.w(h))
            .when(!alone && !self.done, |el| el.px(scale.of(space::s12())))
            .when(self.main, |el| {
                el.bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(m.top, 0.),
                    gpui::linear_color_stop(m.bottom, 1.),
                ))
                .shadow(look.shadow(Depth::Control))
            })
            .when(lit, |el| {
                el.bg(look.fill.rest).shadow(look.shadow(Depth::Control))
            })
            .children(self.sign.map(|sign| {
                Glyph::new(sign)
                    .size(scale.of(size::icon_s()))
                    .color(sign_ink)
            }))
            .when(!alone, |el| {
                el.child(
                    words(shown.clone(), text::small(), 1, ink, scale)
                        .font_weight(gpui::FontWeight(text::label().weight)),
                )
            });
        let el = if lit {
            el.child(crate::material::edge_layer(
                round,
                look.edge(Relief::Raised, Reach::Control),
            ))
        } else {
            el
        };
        let el = el.when(alone || is_cut, |el| {
            el.tooltip(move |_, cx| super::Tooltip::new(tip.clone()).wrapped().view(cx))
        });
        let Some(press) = self.press else { return el };
        let key = press.clone();
        el.cursor_pointer()
            .tab_index(0)
            .hover(move |el| el.bg(hover).text_color(hover_ink))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                press(window, cx);
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    key(window, cx);
                }
            })
    }
}

/// A quiet rule between two things on the canvas.
pub fn rule(look: &Look) -> Hsla {
    mix(look.guide, look.ink.faint, 0.35)
}
